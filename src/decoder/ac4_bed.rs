//! Core delivers a native channel presentation as one labelled PCM bed.
use macindecode_ac4_bitstream::topology::Ac4Topology;
use macindecode_ac4_decode::native::resampler::OutputRate;
use macindecode_ac4_metadata::selection::{PresentationCandidate, select_candidate};
use macindecode_ac4_scene::{PresentationSelection, SpeakerLabel};

use super::{SceneLfePcm, SceneObjectPcm, SpatialObjectState, SpatialPosition, validate_samples};
use crate::decoder::speaker_direction;

/// Use the same presentation and native resampling clock as the Scene decoder.
pub(super) fn raw_frame_samples(topology: &Ac4Topology) -> Result<u16, String> {
    let base = topology
        .toc
        .codec_frame_len_base(1)
        .ok_or("Cannot derive raw AC-4 frame length")?;
    let presentations = topology.presentations();
    let candidates: Vec<_> = presentations
        .iter()
        .enumerate()
        .map(|(index, info)| {
            PresentationCandidate::from_info(
                u32::try_from(index).expect("bounded AC-4 presentation count"),
                info,
            )
        })
        .collect();
    let selected = select_candidate(&candidates, PresentationSelection::AutoUnique)
        .map_err(|error| error.to_string())?;
    let native = presentations[selected.index as usize]
        .group_indices()
        .iter()
        .all(|&index| {
            topology
                .groups()
                .get(index as usize)
                .is_some_and(|group| group.channel_coded)
        });
    if !native {
        return Ok(base);
    }
    OutputRate::from_toc(&topology.toc)
        .and_then(|rate| rate.frame_samples(base))
        .ok_or_else(|| "Unsupported native AC-4 output sample-rate conversion".into())
}

pub(super) fn channels<'a>(
    planes: impl Iterator<Item = (SpeakerLabel, &'a [f32])>,
    frames: usize,
) -> Result<(Vec<SceneObjectPcm>, Option<SceneLfePcm>), String> {
    let mut objects = Vec::new();
    let mut lfe = None;
    for (label, samples) in planes {
        validate_samples(samples, frames)?;
        if label == SpeakerLabel::Lfe {
            if lfe.is_some() {
                return Err("Duplicate LFE in native AC-4 bed".into());
            }
            let state = SpatialObjectState::new(true, None, Some(1.0), true);
            lfe =
                Some(SceneLfePcm::new(4, Some(state), samples.to_vec()).with_channel_label("LFE"));
            continue;
        }
        // Channel identities stay stable if Core reorders the planes or changes layout.
        let (id, name, speaker, alternate, azimuth, elevation) = match label {
            SpeakerLabel::Left => (1, "L", "M+030", None, 30., 0.),
            SpeakerLabel::Right => (2, "R", "M-030", None, -30., 0.),
            SpeakerLabel::Center => (3, "C", "M+000", None, 0., 0.),
            SpeakerLabel::LeftSurround => (5, "Ls", "M+110", Some("M+090"), 110., 0.),
            SpeakerLabel::RightSurround => (6, "Rs", "M-110", Some("M-090"), -110., 0.),
            SpeakerLabel::LeftRear => (7, "Lrs", "M+150", Some("M+135"), 150., 0.),
            SpeakerLabel::RightRear => (8, "Rrs", "M-150", Some("M-135"), -150., 0.),
            SpeakerLabel::TopFrontLeft => (9, "Ltf", "U+045", Some("U+030"), 45., 45.),
            SpeakerLabel::TopFrontRight => (10, "Rtf", "U-045", Some("U-030"), -45., 45.),
            SpeakerLabel::TopRearLeft => (11, "Ltr", "U+135", Some("U+110"), 135., 45.),
            SpeakerLabel::TopRearRight => (12, "Rtr", "U-135", Some("U-110"), -135., 45.),
            _ => return Err(format!("Unsupported native AC-4 speaker {label:?}")),
        };
        let [x, y, z] = speaker_direction(azimuth, elevation);
        let state =
            SpatialObjectState::new(true, Some(SpatialPosition::new(x, y, z)), Some(1.0), true);
        objects.push(
            SceneObjectPcm::new(id, Some(state), samples.to_vec())
                .with_bed_label(speaker, alternate, name),
        );
    }
    Ok((objects, lfe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_labels_route_planar_pcm_to_distinct_speakers_and_lfe() {
        let planes = [
            (SpeakerLabel::TopRearRight, [0.125]),
            (SpeakerLabel::Lfe, [0.5]),
            (SpeakerLabel::Left, [-0.25]),
        ];
        let (objects, lfe) = channels(
            planes.iter().map(|(label, pcm)| (*label, pcm.as_slice())),
            1,
        )
        .unwrap();
        let lfe = lfe.unwrap();
        assert_eq!(objects[0].channel_label, Some("Rtr"));
        assert_eq!(objects[1].channel_label, Some("L"));
        assert_eq!(lfe.channel_label, Some("LFE"));
        assert_eq!(lfe.samples(), [0.5]);
        assert!(lfe.initial_state().unwrap().position().is_none());
        assert_eq!(objects[0].samples(), [0.125]);
        assert_eq!(objects[1].samples(), [-0.25]);
        let rear = objects[0].initial_state().unwrap().position().unwrap();
        let left = objects[1].initial_state().unwrap().position().unwrap();
        assert!(rear.x() > 0. && rear.y() < 0. && rear.z() > 0.);
        assert!(left.x() < 0. && left.y() > 0.);
        assert_ne!(objects[0].element_id(), objects[1].element_id());
        assert_ne!(objects[1].element_id(), lfe.element_id());
    }
}
