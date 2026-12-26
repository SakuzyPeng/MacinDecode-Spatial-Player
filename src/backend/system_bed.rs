//! The channel bed delivered to the system spatializer. Discrete programmes
//! choose it from the decoder's speaker identities, independently of object settings.
use super::SpeakerLayout;
use crate::{apac::FixedLayout, decoder::SceneSignature};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SystemBed {
    FiveOne,
    SevenOne,
    FiveOneTwo,
    FiveOneFour,
    Immersive(SpeakerLayout),
}

impl SystemBed {
    /// Room plays the programme's exact channels. The system bed can have
    /// extra silent buses, e.g. stereo on 5.1 or Windows 7.1 on 7.1.4.
    pub(crate) fn source_label(scene: &SceneSignature) -> Option<String> {
        let bed = Self::from_scene(scene)?;
        if scene.apac_array.is_some() {
            return Some(bed.label().to_owned());
        }
        let upper = scene
            .bed_speakers
            .iter()
            .filter(|s| s.label.starts_with(['U', 'T']))
            .count();
        let middle = scene.bed_speakers.len() - upper;
        let subs = scene.lfe_element_ids().len();
        Some(if upper == 0 {
            format!("{middle}.{subs}")
        } else {
            format!("{middle}.{subs}.{upper}")
        })
    }

    pub(crate) fn from_scene(scene: &SceneSignature) -> Option<Self> {
        if scene.bed_speakers.is_empty()
            || scene.bed_speakers.len() != scene.object_element_ids().len()
        {
            return None;
        }
        if let Some(array) = scene.apac_array {
            return Some(Self::Immersive(match array {
                FixedLayout::SevenOneFour => SpeakerLayout::SevenOneFour,
                FixedLayout::NineOneSix => SpeakerLayout::NineOneSix,
                FixedLayout::TwentyTwoTwo => SpeakerLayout::TwentyTwoTwo,
            }));
        }
        let has = |labels: &[&str]| scene.bed_speakers.iter().any(|s| labels.contains(&s.label));
        let rear = has(&["M+150", "M-150", "M+135", "M-135"]);
        let top_rear = has(&["U+135", "U-135"]);
        let top = top_rear || has(&["U+045", "U-045", "U+030", "U-030"]);
        Some(
            if has(&[
                "T+000", "U+000", "M+180", "M+060", "M-060", "U+090", "U-090",
            ]) {
                Self::Immersive(SpeakerLayout::TwentyTwoTwo)
            } else if rear && (top || cfg!(target_os = "windows")) {
                // The Windows system endpoint has no 7.1 descriptor.
                Self::Immersive(SpeakerLayout::SevenOneFour)
            } else if rear {
                Self::SevenOne
            } else if top_rear || (top && cfg!(target_os = "windows")) {
                Self::FiveOneFour
            } else if top {
                Self::FiveOneTwo
            } else {
                // Also carries mono and stereo. Unused speaker buses stay silent.
                Self::FiveOne
            },
        )
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::FiveOne => "5.1",
            Self::SevenOne => "7.1",
            Self::FiveOneTwo => "5.1.2",
            Self::FiveOneFour => "5.1.4",
            Self::Immersive(layout) => layout.label(),
        }
    }

    #[cfg(macinrender_output)]
    pub(super) const fn core_id(self) -> &'static str {
        match self {
            Self::FiveOne => "0+5+0",
            Self::SevenOne => "wav71",
            Self::FiveOneTwo => "2+5+0",
            Self::FiveOneFour => "4+5+0",
            Self::Immersive(layout) => layout.core_id(),
        }
    }

    pub(super) const fn dynamic_budget(self) -> u32 {
        match self {
            Self::Immersive(layout) => layout.dynamic_budget(),
            _ => 0,
        }
    }

    #[cfg(macinrender_output)]
    pub(super) fn channel_label(
        self,
        speaker: &crate::decoder::BedSpeaker,
    ) -> Option<&'static std::ffi::CStr> {
        let labels: &[&std::ffi::CStr] = match self {
            Self::FiveOne => &[c"M+030", c"M-030", c"M+000", c"M+110", c"M-110"],
            Self::SevenOne => &[
                c"M+030", c"M-030", c"M+000", c"M+090", c"M-090", c"M+135", c"M-135",
            ],
            Self::FiveOneTwo => &[
                c"M+030", c"M-030", c"M+000", c"M+110", c"M-110", c"U+030", c"U-030",
            ],
            Self::FiveOneFour => &[
                c"M+030", c"M-030", c"M+000", c"M+110", c"M-110", c"U+030", c"U-030", c"U+110",
                c"U-110",
            ],
            Self::Immersive(SpeakerLayout::SevenOneFour) => FixedLayout::SevenOneFour.labels(),
            // This bed is only offered for object rendering. from_scene always
            // chooses a source layout for discrete channels.
            Self::Immersive(SpeakerLayout::EightOneFourFour) => return None,
            Self::Immersive(SpeakerLayout::NineOneSix) => FixedLayout::NineOneSix.labels(),
            Self::Immersive(SpeakerLayout::TwentyTwoTwo) => FixedLayout::TwentyTwoTwo.labels(),
        };
        let equivalent = match speaker.label {
            "M+110" => Some("M+090"),
            "M-110" => Some("M-090"),
            "M+150" => Some("M+135"),
            "M-150" => Some("M-135"),
            "U+030" => Some("U+045"),
            "U-030" => Some("U-045"),
            _ => None,
        };
        [Some(speaker.label), speaker.alternate, equivalent]
            .into_iter()
            .flatten()
            .find_map(|name| {
                labels
                    .iter()
                    .copied()
                    .find(|label| label.to_bytes() == name.as_bytes())
            })
    }
}

#[cfg(all(test, macinrender_output))]
mod tests {
    use super::*;
    use crate::apac::Layout;
    use apac_core::model::ChannelLayout;

    #[test]
    fn small_channel_programmes_keep_distinct_buses() {
        for (count, expected) in [
            (1, SystemBed::FiveOne),
            (2, SystemBed::FiveOne),
            (6, SystemBed::FiveOne),
            (
                8,
                if cfg!(target_os = "windows") {
                    SystemBed::Immersive(SpeakerLayout::SevenOneFour)
                } else {
                    SystemBed::SevenOne
                },
            ),
        ] {
            let layout =
                Layout::from_core(&ChannelLayout::discrete(count).unwrap(), count).unwrap();
            let block = layout.scene_block(48_000, 0, &[]).unwrap();
            let scene = SceneSignature::from_block(&block);
            let bed = SystemBed::from_scene(&scene).unwrap();
            assert_eq!(bed, expected);
            let buses: std::collections::BTreeSet<_> = scene
                .bed_speakers
                .iter()
                .map(|s| bed.channel_label(s).unwrap())
                .collect();
            assert_eq!(buses.len(), scene.bed_speakers.len());
        }
    }
}
