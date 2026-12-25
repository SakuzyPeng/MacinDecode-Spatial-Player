//! Bind reconstructed rows only after `OpenJOC` has admitted their OAMD identities.
//! The QMF output arrives later than its metadata. Retain each logical AU's
//! object controls until the upstream timeline releases its samples.
use super::{Result, samples};
use crate::backend::{ScreenCoordinates, ScreenGeometry};
use crate::decoder::{
    DecodedSceneBlock, FIELD_ACTIVE, FIELD_GAIN, FIELD_POSITION, FIELD_SCREEN_FACTOR, SceneLfePcm,
    SceneMetadataUpdate, SceneObjectPcm, SpatialObjectState, SpatialPosition,
    metadata::SceneContinuity,
};
use openjoc_eac3::{
    DecodedAccessUnitPcm, ParsedJocAccessUnit, validate_complexity_index, validate_joc_access_unit,
};
use openjoc_emdf::JocValidationProfile;
use openjoc_joc::{AlignedReconstructionOutput, ParsedJocProof, ReconstructionOutputTimeline};
use openjoc_oamd::{
    OAMD_PAYLOAD_ID, OamdDecoderConfig, OamdParseProfile, ParsedOamdProof, Position3,
    ReferenceScreen,
};
use openjoc_scene::{
    BindingCodecProfile, JocFrameInput, MetadataUpdate, PayloadDecoder, PayloadDecoderConfig,
    Position, metadata_updates_for_frame,
};
use std::collections::{BTreeMap, VecDeque};
use std::sync::LazyLock;

// Resolve content against the player's standard authoring screen. The output
// renderer can then map screen-referenced positions to the playback screen.
static REFERENCE_SCREEN: LazyLock<ReferenceScreen> = LazyLock::new(|| {
    let screen = ScreenGeometry::default().converted(ScreenCoordinates::Cartesian);
    let [x, y, z] = screen.centre;
    let height = screen.width / screen.aspect_ratio;
    // OAMD room X and Y span 0..1 (Y increases toward the back), Z spans -1..1.
    ReferenceScreen {
        bottom_left: Position3 {
            x: (1.0 + x - screen.width / 2.0) / 2.0,
            y: (1.0 - y) / 2.0,
            z: z - height / 2.0,
        },
        width: screen.width / 2.0,
        height,
    }
});

#[derive(Clone)]
struct Pending {
    frame: u64,
    presentation: i64,
    ids: Vec<(usize, u64)>,
    events: Vec<MetadataUpdate>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Binding {
    profile: BindingCodecProfile,
    /// True when the player applied its relaxed carrier rule.
    pub(super) relaxed: bool,
    pub(super) count: usize,
}

#[derive(Clone)]
pub(super) struct Objects {
    decoder: PayloadDecoder,
    timeline: ReconstructionOutputTimeline,
    pending: VecDeque<Pending>,
    // Some OAMD starts fall in the following codec frame.
    scheduled: Vec<MetadataUpdate>,
    states: BTreeMap<u64, SpatialObjectState>,
    continuity: SceneContinuity,
    binding: Option<Binding>,
    previous_sequence: Option<u16>,
    next_frame: u64,
    pub(super) full_refresh: bool,
}

impl Objects {
    pub(super) fn new() -> Self {
        Self {
            decoder: PayloadDecoder::streaming(PayloadDecoderConfig {
                reference_screen: Some(*REFERENCE_SCREEN),
                oamd: OamdDecoderConfig::default(),
            }),
            timeline: ReconstructionOutputTimeline::new(),
            pending: VecDeque::new(),
            scheduled: Vec::new(),
            states: BTreeMap::new(),
            continuity: SceneContinuity::default(),
            binding: None,
            previous_sequence: None,
            next_frame: 0,
            full_refresh: false,
        }
    }

    /// The reconstruction latency of the current epoch, Flat7 carrier delay included.
    pub(super) fn latency(&self) -> usize {
        self.timeline.active_qmf_latency_samples()
    }

    pub(super) fn binding(&self) -> Option<Binding> {
        self.binding
    }

    /// Admits one AU's metadata under the binding this epoch opened with.
    fn admit(&self, parsed: &ParsedJocAccessUnit) -> Result<Admitted> {
        let admitted = admit_metadata(parsed)?;
        let (profile, relaxed) = (admitted.3, admitted.4);
        if self
            .binding
            .is_some_and(|old| (old.profile, old.relaxed) != (profile, relaxed))
        {
            return Err("OpenJOC binding profile changed".into());
        }
        Ok(admitted)
    }

    pub(super) fn push(
        &mut self,
        parsed: &ParsedJocAccessUnit,
        base: &DecodedAccessUnitPcm,
        i0_lfe: Option<&[f64]>,
        presentation: i64,
    ) -> Result<Vec<DecodedSceneBlock>> {
        if base.sample_rate != 48_000 {
            return Err("JOC object reconstruction requires 48 kHz".into());
        }
        let (metadata, oamd, syntax, profile, relaxed) = self.admit(parsed)?;
        let joc = ParsedJocProof::parse(&metadata.joc)?;
        let all_matrices = joc.parsed().objects.iter().all(|row| row.present);
        base.validate_joc_downmix_topology(joc.parsed().header.downmix_index)?;
        validate_complexity_index(metadata.complexity_index, oamd.parsed().prefix.object_count)?;
        let sequence = joc.parsed().sequence_count;
        let reset = self
            .previous_sequence
            .is_some_and(|prev| sequence != if prev == 1023 { 1 } else { prev + 1 });
        let mut blocks = if reset {
            // Flush the preceding QMF epoch while its synthesis history still
            // exists. The payload decoder resets its QMF state on this AU.
            let (_, tail) = self
                .decoder
                .clone()
                .finish_streaming_with_reconstruction_tail()?;
            let last = self.timeline.finish(&tail)?;
            let blocks = self.output(last)?;
            self.timeline.reset();
            self.scheduled.clear();
            self.states.clear();
            self.continuity.clear();
            blocks
        } else {
            Vec::new()
        };
        // OpenJOC's logical frame numbers belong to this reconstruction session.
        // The container keeps the absolute AU number for seeking and diagnostics.
        let index = self.next_frame;
        let frame = self.decoder.decode_frame_with_emdf_timing(
            JocFrameInput {
                sample_rate: base.sample_rate,
                downmix_pcm: &base.channels,
                base_lfe_pcm: i0_lfe,
                joc_payload: &metadata.joc,
                oamd_payload: &metadata.oamd,
                frame_index: index,
            },
            syntax,
            profile,
            Some(joc),
            Some(oamd),
            metadata.oamd_sample_offset(),
        )?;
        let binding = frame
            .admitted_decoded_joc_binding()
            .ok_or("OpenJOC could not bind the reconstructed rows to OAMD objects")?;
        let ids: Vec<_> = binding
            .bind_decoded_objects()?
            .into_iter()
            .map(|b| Ok((b.reconstruction_row.0, u64::try_from(b.oamd_total_index.0)?)))
            .collect::<Result<_>>()?;
        if self
            .binding
            .is_some_and(|old| old.count != ids.len() || (frame.decoded.state_reset && !reset))
        {
            return Err("JOC object topology or reconstruction continuity changed".into());
        }
        let opening = self.binding.is_none() || reset;
        self.binding = Some(Binding {
            profile,
            relaxed,
            count: ids.len(),
        });
        self.previous_sequence = Some(sequence);
        let range = frame.sample_range;
        let events =
            metadata_updates_for_frame(&frame.oamd, range.start_sample, Some(*REFERENCE_SCREEN))?;
        // A present JOC row transmits its complete carry-forward matrix. One
        // full OAMD update per bound ID, settled by the end of the frame,
        // also replaces any inherited object state or ramp.
        self.full_refresh = all_matrices
            && events.len() == ids.len() + 1
            && events.iter().enumerate().all(|(id, event)| {
                event.object_id as usize == id
                    && event.start_sample == range.start_sample
                    && base.samples >= event.ramp_duration
            });
        if opening {
            binding.bind_scene_objects(&frame.decoded.reconstruction_basis, &events)?;
        }
        // Validate positions before the first output mode is committed.
        events.iter().try_for_each(|event| state(event).map(drop))?;
        // A Flat7 frame is reconstructed behind a ten-slot carrier delay, so
        // the timeline's latency follows the frame, fixed for each epoch.
        self.timeline.set_flat7_qmf(frame.uses_flat7_qmf())?;
        // The player consumes only the reconstructed objects and independent
        // LFE. The Base channels have already served as decoder input.
        let ready = self.timeline.push_reconstruction_frame(
            index,
            base.sample_rate,
            range.start_sample,
            range.end_sample,
            &frame.decoded.reconstruction_basis,
            i0_lfe,
            false,
        )?;
        self.pending.push_back(Pending {
            frame: index,
            presentation,
            ids,
            events,
        });
        blocks.extend(self.output(ready)?);
        self.next_frame += 1;
        Ok(blocks)
    }

    pub(super) fn finish(mut self) -> Result<Vec<DecodedSceneBlock>> {
        let decoder = std::mem::replace(&mut self.decoder, Self::new().decoder);
        let (_, tail) = decoder.finish_streaming_with_reconstruction_tail()?;
        let ready = self.timeline.finish(&tail)?;
        let blocks = self.output(ready)?;
        if !self.pending.is_empty() {
            return Err("Missing aligned JOC tail".into());
        }
        Ok(blocks)
    }

    fn output(
        &mut self,
        ready: Vec<AlignedReconstructionOutput>,
    ) -> Result<Vec<DecodedSceneBlock>> {
        let mut blocks = Vec::with_capacity(ready.len());
        for output in ready {
            let pending = self
                .pending
                .pop_front()
                .filter(|p| p.frame == output.frame_index)
                .ok_or("JOC timeline and metadata do not match")?;
            let start = output.timeline.logical_start_sample;
            let end = output.timeline.logical_end_sample;
            self.scheduled.extend(pending.events);
            self.scheduled.sort_by_key(|u| u.start_sample);
            let split = self.scheduled.partition_point(|u| u.start_sample < end);
            let mut initial = self.states.clone();
            let mut updates = Vec::new();
            for event in self.scheduled.drain(..split) {
                let id = u64::from(event.object_id);
                let offset = u32::try_from(
                    event
                        .start_sample
                        .checked_sub(start)
                        .ok_or("Nonmonotonic JOC event")?,
                )?;
                let target = state(&event)?;
                if offset == 0 {
                    initial.entry(id).or_insert(target);
                }
                self.states.insert(id, target);
                updates.push(SceneMetadataUpdate::new(
                    id,
                    offset,
                    u32::from(event.ramp_duration),
                    FIELD_ACTIVE | FIELD_POSITION | FIELD_GAIN | FIELD_SCREEN_FACTOR,
                    target,
                ));
            }
            let frames = u32::try_from(end - start)?;
            let rows = &output.reconstruction_basis.rows;
            let mut objects = Vec::with_capacity(pending.ids.len());
            let initial_state = |id| {
                Some(initial.get(&id).copied().unwrap_or(SpatialObjectState::new(
                    false,
                    None,
                    Some(0.0),
                    true,
                )))
            };
            for (row, id) in pending.ids {
                let plane = rows.get(row).ok_or("Missing bound JOC PCM row")?;
                objects.push(SceneObjectPcm::new(
                    id,
                    initial_state(id),
                    samples(plane, frames)?,
                ));
            }
            // The admitted binding has exactly one leading Base LFE at OAMD index 0.
            let plane = output.lfe_pcm.ok_or("Missing aligned Base LFE")?;
            let lfe = SceneLfePcm::new(0, initial_state(0), samples(&plane, frames)?);
            let mut block = DecodedSceneBlock::new(
                output.timeline.sample_rate,
                pending.presentation,
                frames,
                0,
                0,
                None,
                true,
                objects,
                Some(lfe),
                updates,
            );
            self.continuity.normalize(&mut block);
            blocks.push(block);
        }
        Ok(blocks)
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "Scene uses f32 after validating OAMD coordinates"
)]
fn state(event: &MetadataUpdate) -> Result<SpatialObjectState> {
    let p = match &event.position {
        Position::Room(p)
        | Position::RoomAtInfinity {
            boundary_intersection: p,
        }
        | Position::Screen {
            interpolated_room: p,
            ..
        } => Some(p),
        Position::Speaker(openjoc_scene::SpeakerLabel::RcLfe) if event.object_id == 0 => None,
        _ => return Err("Unsupported bound OAMD position".into()),
    };
    let position = p.map(|p| {
        SpatialPosition::new(
            (2.0 * p.x - 1.0) as f32,
            (1.0 - 2.0 * p.y) as f32,
            p.z as f32,
        )
    });
    let gain = event.gain_db.map_or(0.0, |db| 10.0_f64.powf(db / 20.0)) as f32;
    if !gain.is_finite()
        || position.is_some_and(|p| ![p.x(), p.y(), p.z()].into_iter().all(f32::is_finite))
    {
        return Err("Non-finite OAMD position or gain".into());
    }
    Ok(
        SpatialObjectState::new(event.active, position, Some(gain), true)
            .with_screen_reference(matches!(event.position, Position::Screen { .. })),
    )
}

// Strict first, falling back only to the explicit observed-vendor syntax. The
// codec profile must independently admit PCM-to-OAMD binding in either case.
// The flag records when the player supplies the row binding for a compat carrier.
type Admitted = (
    openjoc_eac3::JocMetadataFrame,
    ParsedOamdProof,
    OamdParseProfile,
    BindingCodecProfile,
    bool,
);

fn admit_metadata(parsed: &ParsedJocAccessUnit) -> Result<Admitted> {
    let config = OamdDecoderConfig::default();
    let strict = validate_joc_access_unit(parsed, JocValidationProfile::EtsiStrict)
        .ok()
        .and_then(|m| {
            ParsedOamdProof::parse_with_config(&m.oamd, config)
                .ok()
                .map(|proof| (m, proof, OamdParseProfile::EtsiStrict))
        });
    let (metadata, oamd, syntax) = if let Some(strict) = strict {
        strict
    } else {
        let m = validate_joc_access_unit(parsed, JocValidationProfile::ObservedVendorCompat)?;
        let proof = ParsedOamdProof::parse_with_profile(
            &m.oamd,
            config,
            OamdParseProfile::ObservedVendorCompat,
            OAMD_PAYLOAD_ID,
        )?;
        (m, proof, OamdParseProfile::ObservedVendorCompat)
    };
    let profile = openjoc_api::classify_binding_codec_profile_for_frame(
        &metadata,
        oamd.parsed(),
        metadata.validation_profile,
        syntax,
    );
    if profile != BindingCodecProfile::Unsupported {
        return Ok((metadata, oamd, syntax, profile, false));
    }
    // The fork validates the exact offset-bearing EMDF pair here and checks
    // Flat 7.1, the object layout and timing in decode_frame_with_emdf_timing.
    // Use the ordinary row mapping for this single object element, keeping
    // its relaxed binding distinct from both strict and warp-3 streams.
    let relaxed_profile = if syntax == OamdParseProfile::ObservedVendorCompat
        && metadata.oamd_sample_offset() == Some(1312)
    {
        BindingCodecProfile::EAc3JocObservedOrdinary
    } else if openjoc_api::admits_relaxed_compat_subset_for_frame(
        &metadata,
        oamd.parsed(),
        metadata.validation_profile,
        syntax,
    ) {
        BindingCodecProfile::EAc3JocObservedOrdinaryCompatWarp3
    } else {
        return Err("OpenJOC does not admit object binding for this carrier profile".into());
    };
    Ok((metadata, oamd, syntax, relaxed_profile, true))
}
