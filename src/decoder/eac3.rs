//! Experimental third-party E-AC-3 decode feeding the player's owned Scene FIFO.
mod channels;
mod input;
mod objects;
mod refusal;
mod seek;
pub(super) mod stream;

use super::DecodedSceneBlock;
pub(crate) use super::OPENJOC_LABEL as LABEL;
use crate::media::OpenedMedia;
use openjoc_container::RawEac3AccessUnit as Au;
use openjoc_eac3::{
    ChannelLocation, DecodedAccessUnitPcm, DynamicRangeControl, InternalBasePolicy,
    JocAccessUnitPcmDecoder, StreamType, extract_joc_addbsi_access_unit,
    inspect_programme_channels, parse_bsi, parse_joc_access_unit, programme_layout_name,
};
use std::sync::{Arc, LazyLock};

use input::Input;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

// Match the pinned session's repeatable dither sequence on opens and seeks.
static DITHER: LazyLock<Vec<f64>> = LazyLock::new(|| {
    let mut state = 0x6d2b_79f5_u32;
    (0..32_768)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (f64::from(state) / f64::from(u32::MAX) - 0.5) * 0.5
        })
        .collect()
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Info {
    pub(super) mode: Mode,
    pub(super) rate: u32,
    encoded: String,
    output: String,
    fallback: Option<Fallback>,
    /// Set when the player rather than the upstream classifier admitted the binding.
    relaxed: Option<&'static str>,
    /// Samples of input read past the presentation end; the QMF output lags
    /// its causal input by this much in object mode and not at all otherwise.
    pub(super) lookahead: usize,
}
/// Why the whole track plays I0 instead of its JOC objects.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Fallback {
    reason: String,
    /// What the carrier looked like, when binding itself was refused.
    evidence: Vec<refusal::Row>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Objects,
    Channels,
    Compatibility,
}

impl Info {
    pub(super) fn label(&self) -> String {
        match self.mode {
            Mode::Objects => format!("JOC objects · {}", self.output),
            Mode::Channels => format!("E-AC-3 channels · {}", self.output),
            Mode::Compatibility => format!("JOC compatibility {}", self.output),
        }
    }
}

pub(crate) fn inspect(
    file: Arc<OpenedMedia>,
) -> std::result::Result<crate::inspection::FieldReport, String> {
    let raw = file.is_raw_ec3();
    let input = Input::new(file)?;
    let mut cursor = input.cursor()?;
    let (au, pts) = cursor.next(0)?.ok_or("Empty E-AC-3 track")?;
    let (_, info, _) =
        Engine::start(&au, pts, cursor.joc_hint()).map_err(|e| format!("{LABEL} · AU 0: {e}"))?;
    let mut fields = vec![
        ("Decoder".into(), LABEL.into()),
        (
            "Container".into(),
            if raw { "Raw E-AC-3" } else { "MP4 / ec-3" }.into(),
        ),
        ("Encoded layout".into(), info.encoded.clone()),
        ("Playback".into(), info.label()),
        ("Sample rate".into(), format!("{} Hz", info.rate)),
    ];
    if let Some(fallback) = &info.fallback {
        fields.push(("I0 compatibility playback".into(), fallback.reason.clone()));
        fields.extend(
            fallback
                .evidence
                .iter()
                .map(|(name, value)| ((*name).into(), value.clone())),
        );
    }
    if let Some(note) = info.relaxed {
        fields.push(("Object binding".into(), note.into()));
    }
    Ok(crate::inspection::FieldReport {
        summary: [LABEL.into(), info.encoded.clone(), info.label()],
        fields,
    })
}

#[derive(Clone)]
pub(super) struct Engine {
    core: JocAccessUnitPcmDecoder,
    objects: Option<Box<objects::Objects>>,
    config: EngineConfig,
}

#[derive(Clone)]
struct EngineConfig {
    mode: Mode,
    layout: (Vec<ChannelLocation>, Option<ChannelLocation>),
    rate: u32,
    binding: Option<objects::Binding>,
}

fn encoded_layout(au: &Au) -> Result<String> {
    let mut entries = au.frames.iter();
    let first = entries.next().ok_or("Missing independent substream")?;
    let bsi = parse_bsi(&au.bytes[first.offset..first.offset + first.header.frame_size])?;
    let dependents = entries
        .take_while(|f| f.header.stream_type == StreamType::Dependent)
        .map(|f| parse_bsi(&au.bytes[f.offset..f.offset + f.header.frame_size]))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let (channels, lfe) = inspect_programme_channels(&bsi, &dependents)?;
    Ok(programme_layout_name(&channels, lfe))
}

const RELAXED_BINDING: &str = "Player-relaxed binding. OpenJOC has not validated the mapping \
    from reconstructed PCM rows to OAMD dynamic objects.";

// Preserve programme level in all three modes. Disable OpenJOC's bitstream
// DRC and leave the separately reported dialnorm unapplied.
const POLICY: InternalBasePolicy = InternalBasePolicy::DynamicRange(DynamicRangeControl::Disabled);

impl Engine {
    fn can_restart_here(&self) -> bool {
        self.objects
            .as_ref()
            .is_none_or(|objects| objects.full_refresh && objects.binding() == self.config.binding)
    }

    fn fresh(config: EngineConfig) -> Self {
        let objects = (config.mode == Mode::Objects).then(|| Box::new(objects::Objects::new()));
        Self {
            core: JocAccessUnitPcmDecoder::new(),
            objects,
            config,
        }
    }

    pub(super) fn start(
        au: &Au,
        start: i64,
        container_hint: bool,
    ) -> Result<(Self, Info, Vec<DecodedSceneBlock>)> {
        if !matches!(
            au.frames[0].header.stream_type,
            StreamType::Independent | StreamType::LegacyIndependent
        ) {
            return Err("Expected Enhanced AC-3 independent substream 0".into());
        }
        let rate = au.unit.sample_rate;
        let encoded = encoded_layout(au);
        let mut core = JocAccessUnitPcmDecoder::new();
        let parsed = parse_joc_access_unit(&au.bytes, &au.frames, au.unit);
        let signalled = container_hint
            || extract_joc_addbsi_access_unit(&au.bytes, &au.frames, au.unit)
                .is_ok_and(|v| v.is_some());
        if !signalled && let Err(error) = &parsed {
            return Err(error.to_string().into());
        }
        if matches!(parsed, Ok(None)) && !signalled {
            let pcm = core.decode_with_policy(&au.bytes, &au.frames, au.unit, &DITHER, POLICY)?;
            return Self::channel_start(core, &pcm, start, encoded?, None);
        }
        let candidate = (|| -> Result<_> {
            let parsed = parsed?.ok_or("JOC signalled but object payload is missing")?;
            let planes = core
                .decode_pcm_planes_with_policy(&au.bytes, &au.frames, au.unit, &DITHER, POLICY)?;
            let layout = (
                planes.joc_input_pcm.channel_locations.clone(),
                planes.joc_input_pcm.lfe_location,
            );
            let mut decoder = Box::new(objects::Objects::new());
            let blocks = decoder.push(
                &parsed,
                &planes.joc_input_pcm,
                planes.compatibility_pcm.lfe.as_deref(),
                start,
            )?;
            let binding = decoder.binding().ok_or("Missing JOC object binding")?;
            Ok((decoder, binding, blocks, layout))
        })();
        match candidate {
            Ok((decoder, binding, blocks, layout)) => {
                let mode = Mode::Objects;
                let output = format!("{} objects + LFE", binding.count);
                let lookahead = decoder.latency();
                let relaxed = binding.relaxed.then_some(RELAXED_BINDING);
                Ok((
                    Self {
                        core,
                        objects: Some(decoder),
                        config: EngineConfig {
                            mode,
                            layout,
                            rate,
                            binding: Some(binding),
                        },
                    },
                    Info {
                        mode,
                        rate,
                        encoded: encoded?,
                        output,
                        fallback: None,
                        relaxed,
                        lookahead,
                    },
                    blocks,
                ))
            }
            Err(reason) => {
                // Start a fresh decoder so a failed speculative JOC decode cannot
                // advance the I0 transform history twice.
                let mut core = JocAccessUnitPcmDecoder::new();
                let pcm = decode_i0(&mut core, au)?;
                Self::channel_start(
                    core,
                    &pcm,
                    start,
                    encoded.unwrap_or_else(|e| format!("Unknown ({e})")),
                    Some(Fallback {
                        reason: reason.to_string(),
                        evidence: reason
                            .downcast::<refusal::Refusal>()
                            .map_or_else(|_| Vec::new(), |refusal| refusal.0),
                    }),
                )
            }
        }
    }

    fn channel_start(
        core: JocAccessUnitPcmDecoder,
        pcm: &DecodedAccessUnitPcm,
        start: i64,
        encoded: String,
        fallback: Option<Fallback>,
    ) -> Result<(Self, Info, Vec<DecodedSceneBlock>)> {
        let mode = if fallback.is_some() {
            Mode::Compatibility
        } else {
            Mode::Channels
        };
        let rate = pcm.sample_rate;
        let output = programme_layout_name(&pcm.channel_locations, pcm.lfe_location);
        let layout = (pcm.channel_locations.clone(), pcm.lfe_location);
        Ok((
            Self {
                core,
                objects: None,
                config: EngineConfig {
                    mode,
                    rate,
                    layout,
                    binding: None,
                },
            },
            Info {
                mode,
                rate,
                encoded,
                output,
                fallback,
                relaxed: None,
                lookahead: 0,
            },
            vec![channels::block(pcm, start)?],
        ))
    }

    pub(super) fn decode(&mut self, au: &Au, start: i64) -> Result<Vec<DecodedSceneBlock>> {
        if au.unit.sample_rate != self.config.rate {
            return Err("E-AC-3 sample rate changed".into());
        }
        if let Some(objects) = &mut self.objects {
            let planes = self
                .core
                .decode_pcm_planes_with_policy(&au.bytes, &au.frames, au.unit, &DITHER, POLICY)?;
            Self::check_layout(&self.config.layout, &planes.joc_input_pcm)?;
            let payload = parse_joc_access_unit(&au.bytes, &au.frames, au.unit)?
                .ok_or("JOC payload disappeared")?;
            return objects.push(
                &payload,
                &planes.joc_input_pcm,
                planes.compatibility_pcm.lfe.as_deref(),
                start,
            );
        }
        let pcm = if self.config.mode == Mode::Compatibility {
            decode_i0(&mut self.core, au)?
        } else {
            self.core
                .decode_with_policy(&au.bytes, &au.frames, au.unit, &DITHER, POLICY)?
        };
        Self::check_layout(&self.config.layout, &pcm)?;
        Ok(vec![channels::block(&pcm, start)?])
    }

    fn check_layout(
        layout: &(Vec<ChannelLocation>, Option<ChannelLocation>),
        pcm: &DecodedAccessUnitPcm,
    ) -> Result<()> {
        if layout.0 != pcm.channel_locations || layout.1 != pcm.lfe_location {
            return Err("E-AC-3 channel layout changed".into());
        }
        Ok(())
    }
    pub(super) fn finish(self) -> Result<Vec<DecodedSceneBlock>> {
        self.objects
            .map_or_else(|| Ok(vec![]), |objects| objects.finish())
    }
}

fn decode_i0(core: &mut JocAccessUnitPcmDecoder, au: &Au) -> Result<DecodedAccessUnitPcm> {
    // OpenJOC retains the independent plane *before* merging D0..Dn.
    // The complete AU is also required for the Annex J AC-3-core carrier.
    Ok(core
        .decode_pcm_planes_with_policy(&au.bytes, &au.frames, au.unit, &DITHER, POLICY)?
        .compatibility_pcm)
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "Scene sample format is f32; overflow is checked after conversion"
)]
fn samples(plane: &[f64], frames: u32) -> Result<Vec<f32>> {
    let pcm: Vec<_> = plane.iter().map(|&v| v as f32).collect();
    if pcm.len() != frames as usize || pcm.iter().any(|v| !v.is_finite()) {
        return Err("Invalid OpenJOC PCM plane".into());
    }
    Ok(pcm)
}

#[cfg(test)]
mod tests;
