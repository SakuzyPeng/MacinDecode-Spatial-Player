//! Offline ADM BWF input. The reader maps CHNA to canonical 7.1.2 followed by
//! the object tracks. Only metadata is indexed; PCM stays on disk.
use super::{
    ContentHeadTracking, DecodedSceneBlock, FIELD_ACTIVE, FIELD_GAIN, FIELD_HEAD_TRACKING,
    FIELD_POSITION, FIELD_SCREEN_FACTOR, SceneLfePcm, SceneMetadataUpdate, SceneObjectPcm,
    SpatialObjectState, SpatialPosition, metadata::SceneContinuity,
};
use macin_atmos::{
    BED_CHANNELS, BED_LABELS, HeadTracking, LossPolicy, ObjectState, ObjectUpdate, adm::AdmReader,
    damf::AudioSource,
};
use std::{collections::VecDeque, path::Path};

const BLOCK: usize = 1024;
const LFE: usize = 3;
const BED_ID_BASE: u64 = 0x1_0000;
// ADM room-centric Cartesian coordinates. LFE is submitted without a position.
const BED: [[f32; 3]; BED_CHANNELS] = [
    [-1., 1., 0.],
    [1., 1., 0.],
    [0., 1., 0.],
    [0.; 3],
    [-1., 0., 0.],
    [1., 0., 0.],
    [-1., -1., 0.],
    [1., -1., 0.],
    [-1., 0., 1.],
    [1., 0., 1.],
];

pub(crate) struct Stream {
    reader: AdmReader,
    audio: AudioSource,
    pcm: Vec<u8>,
    updates: VecDeque<ObjectUpdate>,
    states: Vec<ObjectState>,
    continuity: SceneContinuity,
    at: u64,
}

fn tracking(value: HeadTracking) -> ContentHeadTracking {
    match value {
        HeadTracking::SceneRelative => ContentHeadTracking::SceneRelative,
        HeadTracking::HeadRelative => ContentHeadTracking::HeadRelative,
        HeadTracking::Undefined => ContentHeadTracking::Unspecified,
    }
}

#[allow(clippy::cast_possible_truncation)]
fn state(s: ObjectState) -> SpatialObjectState {
    let [x, y, z] = s.position.map(|n| n as f32);
    SpatialObjectState::new(
        s.active,
        Some(SpatialPosition::new(x, y, z)),
        Some(s.gain.linear() as f32),
        true,
    )
    .with_tracking(tracking(s.head_tracking))
    .with_screen_reference(s.screen_ref)
}

fn plane(pcm: &[u8], channels: usize, index: usize) -> Vec<f32> {
    pcm.chunks_exact(3 * channels)
        .map(|frame| {
            let i = index * 3;
            let signed = i32::from_le_bytes([0, frame[i], frame[i + 1], frame[i + 2]]);
            #[allow(clippy::cast_precision_loss)]
            let sample = signed as f32 / 2_147_483_648.;
            sample
        })
        .collect()
}

impl Stream {
    pub fn open(path: &Path) -> Result<Self, String> {
        let reader = AdmReader::open(path, LossPolicy::Reject).map_err(|e| e.to_string())?;
        if reader.bed_update_count() != 0 {
            return Err("Animated ADM beds are not supported".into());
        }
        let spec = reader.spec();
        // The reader yields one object's timeline at a time.
        let mut updates = reader
            .updates()
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        updates.sort_by_key(|u| u.sample);
        let states = spec.objects.iter().map(|o| o.initial).collect();
        let audio = reader.audio().map_err(|e| e.to_string())?;
        Ok(Self {
            reader,
            audio,
            pcm: Vec::new(),
            updates: updates.into(),
            states,
            continuity: SceneContinuity::default(),
            at: 0,
        })
    }

    pub fn rate(&self) -> u32 {
        self.reader.spec().sample_rate
    }
    pub fn frames(&self) -> u64 {
        self.audio.frames()
    }
    pub fn objects(&self) -> usize {
        self.states.len()
    }

    pub fn object_names(&self) -> impl Iterator<Item = (u64, &str)> {
        self.reader
            .spec()
            .objects
            .iter()
            .map(|object| (object.id.0, object.name.as_str()))
    }

    /// Scan the entire mapped programme, even for a prefix export. A single
    /// nonzero sample anywhere keeps the bed channel visible for the shot.
    /// LFE has no position and stays on its own path.
    pub fn sounding_bed(mut self) -> Result<Vec<u64>, String> {
        let width = self.reader.spec().channels() * 3;
        let mut found = [false; BED_CHANNELS];
        let mut remaining = self.frames();
        while remaining > 0 {
            let n = self
                .audio
                .read_s24(8192, &mut self.pcm)
                .map_err(|e| e.to_string())?;
            if n == 0 || self.pcm.len() != n * width {
                return Err("Incomplete PCM during ADM bed scan".into());
            }
            for frame in self.pcm.chunks_exact(width) {
                for (hit, sample) in found.iter_mut().zip(frame.as_chunks::<3>().0) {
                    *hit |= *sample != [0, 0, 0];
                }
            }
            remaining -= n as u64;
            if found.iter().all(|hit| *hit) {
                break;
            }
        }
        Ok(found
            .into_iter()
            .enumerate()
            .filter(|(i, hit)| *hit && *i != LFE)
            .map(|(i, _)| BED_ID_BASE + i as u64)
            .collect())
    }

    #[allow(clippy::cast_possible_truncation)]
    pub fn next_block(&mut self) -> Result<Option<DecodedSceneBlock>, String> {
        let n = self
            .audio
            .read_s24(BLOCK, &mut self.pcm)
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(None);
        }
        let end = self.at + n as u64;
        let spec = self.reader.spec();
        let channels = spec.channels();
        if self.pcm.len() != n * channels * 3 {
            return Err("Unexpected master channel count".into());
        }
        let mut objects = Vec::with_capacity(channels - 1);
        let mut lfe = None;
        for (i, bed) in spec.bed.iter().enumerate() {
            let [x, y, z] = BED[i];
            let value = SpatialObjectState::new(
                bed.active,
                (i != LFE).then(|| SpatialPosition::new(x, y, z)),
                Some(bed.gain.linear() as f32),
                true,
            )
            .with_tracking(tracking(bed.head_tracking));
            let samples = plane(&self.pcm, channels, i);
            // Reserve a separate ID range so even a reordered master cannot
            // collide with the original 1-based object track IDs.
            let id = BED_ID_BASE + i as u64;
            if i == LFE {
                lfe = Some(
                    SceneLfePcm::new(id, Some(value), samples).with_channel_label(BED_LABELS[i]),
                );
            } else {
                let mut channel = SceneObjectPcm::new(id, Some(value), samples);
                channel.channel_label = Some(BED_LABELS[i]);
                objects.push(channel);
            }
        }
        for (i, obj) in spec.objects.iter().enumerate() {
            objects.push(SceneObjectPcm::new(
                obj.id.0,
                Some(state(self.states[i])),
                plane(&self.pcm, channels, BED_CHANNELS + i),
            ));
        }
        let mut events = Vec::new();
        while let Some(u) = self.updates.pop_front_if(|u| u.sample < end) {
            let i = spec
                .objects
                .iter()
                .position(|o| o.id == u.track)
                .ok_or("Unknown ADM track")?;
            let p = u.patch;
            self.states[i] = p.apply(self.states[i]);
            let mut fields = 0;
            if p.position.is_some() {
                fields |= FIELD_POSITION;
            }
            if p.gain.is_some() {
                fields |= FIELD_GAIN;
            }
            if p.active.is_some() {
                fields |= FIELD_ACTIVE;
            }
            if p.head_tracking.is_some() {
                fields |= FIELD_HEAD_TRACKING;
            }
            if p.screen_ref.is_some() {
                fields |= FIELD_SCREEN_FACTOR;
            }
            if fields != 0 {
                events.push(SceneMetadataUpdate::new(
                    u.track.0,
                    (u.sample - self.at) as u32,
                    u32::try_from(u.ramp_samples.unwrap_or(0)).map_err(|_| "ADM ramp too long")?,
                    fields,
                    state(self.states[i]),
                ));
            }
        }
        let mut block = DecodedSceneBlock::new(
            self.rate(),
            i64::try_from(self.at).map_err(|_| "ADM timeline overflow")?,
            n as u32,
            1,
            0,
            None,
            true,
            objects,
            lfe,
            events,
        );
        self.continuity.normalize(&mut block);
        self.at = end;
        Ok(Some(block))
    }
}

/// Split only after submitting the intact block for audio. Move PCM planes
/// into stable groups, keeping the LFE on the first view. Each preview uses
/// the same per-element metadata lookup, so events for other IDs are inert.
pub(crate) fn views(mut block: DecodedSceneBlock) -> Vec<DecodedSceneBlock> {
    use crate::scene_view::MAX_VIEW_OBJECTS;
    let mut groups = Vec::new();
    block.objects.sort_by_key(SceneObjectPcm::element_id);
    while block.objects.len() > MAX_VIEW_OBJECTS {
        let tail = block.objects.split_off(MAX_VIEW_OBJECTS);
        let next = DecodedSceneBlock::new(
            block.sample_rate,
            block.start_frame,
            block.duration_frames,
            block.configuration_generation,
            block.presentation_index,
            block.presentation_id,
            block.state_complete,
            tail,
            None,
            block.metadata_updates.clone(),
        );
        groups.push(block);
        block = next;
    }
    groups.push(block);
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::offline::{self, Event, Input, Timeline};
    use crate::decoder::metadata::element_state_at;
    use macin_atmos::{MasterSpec, MasterWriter, ObjectPatch, ObjectSpec, PcmBlock, TrackId};

    #[test]
    fn compact_bed_scan_keeps_a_late_signal_and_ignores_lfe() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("bed.wav");
        let mut pcm = vec![0.; BED_CHANNELS * 8193];
        pcm[LFE] = 0.25;
        *pcm.last_mut().unwrap() = -0.125;
        let mut writer = MasterWriter::create(&file, MasterSpec::default()).unwrap();
        writer
            .write_block(PcmBlock::F32Interleaved(&pcm), &[])
            .unwrap();
        writer.finish().unwrap();
        let stream = Stream::open(&file).unwrap();
        assert_eq!(stream.sounding_bed().unwrap(), [BED_ID_BASE + 9]);
    }

    #[test]
    fn master_preserves_pcm_ids_and_motion_across_blocks() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("scene.wav");
        let spec = MasterSpec {
            objects: (1..=34)
                .map(|id| ObjectSpec::new(TrackId(id), format!("Point {id}")))
                .collect(),
            ..Default::default()
        };
        let mut pcm = vec![0.; 44 * 2401];
        pcm[3] = -0.5;
        pcm[43] = 0.25;
        let mut writer = MasterWriter::create(&file, spec).unwrap();
        writer
            .write_block(
                PcmBlock::F32Interleaved(&pcm),
                &[ObjectUpdate {
                    track: TrackId(34),
                    sample: 512,
                    ramp_samples: Some(1024),
                    patch: ObjectPatch {
                        position: Some([1., 0., 0.]),
                        ..ObjectPatch::default()
                    },
                }],
            )
            .unwrap();
        writer.finish().unwrap();
        let mut stream = Stream::open(&file).unwrap();
        let first = stream.next_block().unwrap().unwrap();
        assert_eq!(first.objects().len(), 43);
        assert_eq!(first.lfes().len(), 1);
        assert!((first.lfes()[0].samples()[0] + 0.5).abs() < 1e-6);
        let last = first
            .objects()
            .iter()
            .find(|o| o.element_id() == 44)
            .unwrap();
        assert!((last.samples()[0] - 0.25).abs() < 1e-6);
        let groups = views(first);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].objects().len(), 22);
        assert_eq!(groups[1].objects().len(), 21);
        assert_eq!(groups[1].objects()[11].element_id(), 44);
        assert_eq!(groups[0].lfes().len(), 1);
        assert!(groups[1].lfes().is_empty());
        let second = stream.next_block().unwrap().unwrap();
        let initial = second
            .objects()
            .iter()
            .find(|o| o.element_id() == 44)
            .unwrap()
            .initial_state();
        let x = |offset| {
            element_state_at(&second, 44, initial, offset)
                .unwrap()
                .position()
                .unwrap()
                .x()
        };
        assert!((x(0) - 0.5).abs() < 1e-5);
        assert!((x(512) - 1.).abs() < 1e-5);
        assert_eq!(stream.next_block().unwrap().unwrap().duration_frames(), 353);
        assert!(stream.next_block().unwrap().is_none());

        // The last track must remain visible on the second view, on the
        // same sample clock as the first one, even on the one-sample tail.
        let mut pictures = 0;
        let t = Timeline {
            start: 0,
            end: 2401,
            rate: 48000,
            fps: 60,
        };
        offline::walk(
            Input::Master(&file),
            t,
            None,
            offline::Pictures::Scene,
            &std::sync::atomic::AtomicBool::new(false),
            |event| {
                if let Event::Picture(index, picture) = event {
                    pictures += 1;
                    assert_eq!(picture.scene.objects().len(), 22);
                    assert_eq!(picture.scene.lfes().count(), 1);
                    let scene = &picture.additional[0].0;
                    assert_eq!(scene.objects().len(), 21);
                    assert_eq!(scene.objects()[11].element_id, 44);
                    let x = scene.objects()[11].position[0];
                    let expected = [0., 0.28125, 1., 1.][usize::try_from(index).unwrap()];
                    assert!((x - expected).abs() < 1e-5, "frame {index}: {x}");
                }
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(pictures, 4);
    }
}
