//! Resolve decoded channel identities against the selected system speaker bed.
use std::ffi::CStr;

use crate::apac::{Destination, FixedLayout};
use crate::decoder::BedSpeaker;
use macindecode_macinrender as native;

fn channels(layout: FixedLayout) -> impl Iterator<Item = (&'static str, &'static CStr)> {
    layout
        .layout()
        .channels
        .iter()
        .zip(layout.labels())
        .filter_map(|(ch, &label)| {
            matches!(ch.destination, Destination::Speaker { .. }).then_some((ch.name, label))
        })
}

fn destination(
    source: Option<FixedLayout>,
    target: FixedLayout,
    speaker: &BedSpeaker,
) -> Option<&'static CStr> {
    // The same speaker has different ADM labels across layouts, e.g. top front
    // left is U+045 in 7.1.4 and U+070 in 9.1.6. Match the role first.
    let role = if let Some(source) = source {
        channels(source)
            .find(|(_, label)| label.to_bytes() == speaker.label.as_bytes())
            .map(|(name, _)| name)
    } else {
        match speaker.label {
            "M+110" => Some("Ls"),
            "M-110" => Some("Rs"),
            "M+150" => Some("Rls"),
            "M-150" => Some("Rrs"),
            "U+030" => Some("Vhl"),
            "U-030" => Some("Vhr"),
            label => channels(FixedLayout::TwentyTwoTwo)
                .find(|(_, l)| l.to_bytes() == label.as_bytes())
                .map(|(name, _)| name),
        }
    };
    channels(target)
        .find(|(name, _)| Some(*name) == role)
        .map(|(_, label)| label)
        .or_else(|| {
            [Some(speaker.label), speaker.alternate]
                .into_iter()
                .flatten()
                .find_map(|wanted| {
                    channels(target)
                        .find(|(_, label)| label.to_bytes() == wanted.as_bytes())
                        .map(|(_, label)| label)
                })
        })
}

pub(super) fn routes(
    signature: &super::SceneSignature,
    layout: &str,
) -> Result<(Vec<u64>, Vec<native::FixedSpeaker>), String> {
    let target = match layout {
        "4+7+0" => FixedLayout::SevenOneFour,
        "9.1.6" => FixedLayout::NineOneSix,
        "9+10+3" => FixedLayout::TwentyTwoTwo,
        _ => return Err(format!("Unknown system speaker layout {layout}")),
    };
    let mut speakers = Vec::new();
    let mut objects = Vec::new();
    for &id in signature.object_element_ids() {
        if let Some(label) = signature
            .bed_speakers
            .iter()
            .find(|speaker| speaker.id == id)
            .and_then(|speaker| destination(signature.apac_array, target, speaker))
        {
            speakers.push(native::FixedSpeaker {
                id,
                label,
                position: None,
            });
        } else {
            objects.push(id);
        }
    }
    Ok((objects, speakers))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decoder::SceneSignature;

    #[test]
    fn every_full_range_apac_channel_has_its_own_matching_system_bus() {
        for (layout, target) in [
            (FixedLayout::SevenOneFour, "4+7+0"),
            (FixedLayout::NineOneSix, "9.1.6"),
            (FixedLayout::TwentyTwoTwo, "9+10+3"),
        ] {
            let block = layout.layout().scene_block(48_000, 0, &[]).unwrap();
            let signature = SceneSignature::from_block(&block);
            let (objects, speakers) = routes(&signature, target).unwrap();
            assert!(objects.is_empty());
            assert_eq!(speakers.len(), signature.bed_speakers.len());
            for speaker in speakers {
                assert_eq!(
                    speaker.label,
                    layout.labels()[usize::try_from(speaker.id - 1).unwrap()]
                );
                assert!(speaker.position.is_none());
            }
        }
    }

    #[test]
    fn preserve_surround_and_height_roles_across_layouts_and_pan_only_missing_roles() {
        let label = |source, target, label| {
            destination(
                source,
                target,
                &BedSpeaker {
                    id: 9,
                    label,
                    alternate: None,
                },
            )
        };
        assert_eq!(
            label(None, FixedLayout::SevenOneFour, "M+110"),
            Some(c"M+090")
        );
        assert_eq!(
            label(None, FixedLayout::NineOneSix, "U-030"),
            Some(c"U-070")
        );
        assert_eq!(
            label(
                Some(FixedLayout::NineOneSix),
                FixedLayout::SevenOneFour,
                "U+150"
            ),
            Some(c"U+135")
        );
        assert_eq!(
            label(
                Some(FixedLayout::NineOneSix),
                FixedLayout::SevenOneFour,
                "U+110"
            ),
            None
        );
        assert_eq!(
            label(
                Some(FixedLayout::TwentyTwoTwo),
                FixedLayout::NineOneSix,
                "B+000"
            ),
            None
        );
    }
}
