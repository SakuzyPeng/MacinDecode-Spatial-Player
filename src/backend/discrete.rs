//! Windows passthrough admission and speaker assignment. Plan from the stable
//! bed labels, never from the instantaneous position of a moving object.
use std::collections::BTreeMap;

use super::OutputDeviceSelection;
use crate::apac::FixedLayout;
use crate::decoder::SceneSignature;

pub(super) struct Plan {
    pub required: u32,
    pub eligible: bool,
    // Element ID -> one Windows AudioObjectType bit. LFE has its own bus.
    channels: BTreeMap<u64, u32>,
}

impl Plan {
    pub fn new(
        count: usize,
        scene: Option<&SceneSignature>,
        capacity: Option<u32>,
        mask: Option<u32>,
    ) -> Self {
        let full = u32::try_from(count).unwrap_or(u32::MAX);
        let mut plan = Self {
            required: full,
            eligible: capacity.is_some_and(|n| n >= full),
            channels: BTreeMap::new(),
        };
        // Preserve listener rotation and the source directions whenever possible.
        if plan.eligible {
            return plan;
        }
        let (Some(scene), Some(available), Some(mut unused)) = (scene, capacity, mask) else {
            return plan;
        };
        if count == 0
            || scene.bed_speakers.len() != count
            || !scene
                .bed_speakers
                .iter()
                .map(|s| s.id)
                .eq(scene.object_element_ids().iter().copied())
            || (scene.lfe_element_id().is_some() && unused & LFE == 0)
        {
            return plan;
        }

        let rear_pair = scene
            .bed_speakers
            .iter()
            .any(|s| matches!(s.label, "M+135" | "M-135" | "M+150" | "M-150"));
        let nine_one_six = scene.apac_array == Some(FixedLayout::NineOneSix);
        for speaker in &scene.bed_speakers {
            let bit = speaker_bit(speaker.label, rear_pair, nine_one_six);
            if unused & bit != 0 {
                plan.channels.insert(speaker.id, bit);
                unused &= !bit;
            }
        }
        plan.required =
            full - u32::try_from(plan.channels.len()).expect("at most 16 static speakers");
        plan.eligible = available >= plan.required;
        plan
    }

    pub fn bind(self, id: &str) -> Option<OutputDeviceSelection> {
        if !self.eligible {
            return None;
        }
        Some(if self.channels.is_empty() {
            OutputDeviceSelection::EndpointId(id.to_owned())
        } else {
            OutputDeviceSelection::WindowsDiscrete {
                id: id.to_owned(),
                static_channels: self.channels,
            }
        })
    }
}

// AudioObjectType bit positions. 5.x uses BackLeft/Right for its only surround
// pair. In APAC 9.1.6 U±110 is the top middle pair and must stay dynamic.
const LFE: u32 = 1 << 4;

fn speaker_bit(label: &str, rear_pair: bool, nine_one_six: bool) -> u32 {
    match label {
        "M+030" => 1 << 1,
        "M-030" => 1 << 2,
        "M+000" => 1 << 3,
        "M+090" => 1 << 5,
        "M-090" => 1 << 6,
        "M+110" if rear_pair => 1 << 5,
        "M-110" if rear_pair => 1 << 6,
        "M+110" | "M+135" | "M+150" => 1 << 7,
        "M-110" | "M-135" | "M-150" => 1 << 8,
        "U+030" | "U+045" | "U+070" => 1 << 9,
        "U-030" | "U-045" | "U-070" => 1 << 10,
        "U+110" if !nine_one_six => 1 << 11,
        "U-110" if !nine_one_six => 1 << 12,
        "U+135" | "U+150" => 1 << 11,
        "U-135" | "U-150" => 1 << 12,
        "B+045" => 1 << 13,
        "B-045" => 1 << 14,
        "M+180" => 1 << 17,
        _ => 0,
    }
}

#[cfg(all(test, feature = "decode"))]
mod tests {
    use super::*;
    use crate::apac::Layout;
    use crate::backend::OutputStreamConfig;
    use apac_core::model::ChannelLayout;

    const BED: u32 = 0x1ffe;

    fn apac(channels: u32) -> SceneSignature {
        let layout =
            Layout::from_core(&ChannelLayout::discrete(channels).unwrap(), channels).unwrap();
        SceneSignature::from_block(&layout.scene_block(48_000, 0, &[]).unwrap())
    }

    fn plan(scene: &SceneSignature, capacity: u32, mask: u32) -> Plan {
        Plan::new(
            scene.object_element_ids().len(),
            Some(scene),
            Some(capacity),
            Some(mask),
        )
    }

    #[test]
    fn discrete_beds_keep_every_main_channel_and_only_reserve_unmatched_roles() {
        for (count, remaining) in [(1, 0), (2, 0), (6, 0), (8, 0), (12, 0), (16, 4), (24, 11)] {
            let scene = apac(count);
            let route = plan(&scene, remaining, BED);
            assert_eq!(route.required, remaining);
            let device = route.bind("hdmi").unwrap();
            let OutputDeviceSelection::WindowsDiscrete {
                static_channels, ..
            } = &device
            else {
                panic!("expected a static speaker assignment for {count} channels");
            };
            assert_eq!(
                static_channels.len() + remaining as usize,
                scene.object_element_ids().len()
            );
            let bits = static_channels.values().fold(0, |acc, bit| acc | bit);
            assert_eq!(bits.count_ones() as usize, static_channels.len());
            assert_eq!(bits & LFE, 0);
            if count >= 12 {
                assert_eq!(bits, BED & !LFE);
            }
            let config = OutputStreamConfig::new(1, 1, 0, 48_000, scene, device).unwrap();
            assert_eq!(config.reserved_dynamic_objects(), remaining);
            assert_eq!(config.has_lfe, count >= 6);
        }
    }

    #[test]
    fn apac_surround_and_top_pairs_follow_roles_instead_of_channel_order() {
        let surround = plan(&apac(6), 0, BED);
        assert_eq!(surround.channels[&5], 1 << 7);
        assert_eq!(surround.channels[&6], 1 << 8);
        let nine = plan(&apac(16), 4, BED);
        assert_eq!(nine.channels[&5], 1 << 5);
        assert_eq!(nine.channels[&7], 1 << 7);
        assert_eq!(nine.channels[&11], 1 << 9);
        assert_eq!(nine.channels[&15], 1 << 11);
        for id in [9, 10, 13, 14] {
            assert!(!nine.channels.contains_key(&id));
        }
        let large = plan(&apac(24), 20, BED);
        assert_eq!(large.channels[&7], 1 << 1);
        assert_eq!(large.channels[&11], 1 << 5);
        assert_eq!(large.channels[&5], 1 << 7);
        assert_eq!(large.channels[&17], 1 << 11);
        for id in [1, 2, 4, 9, 10, 15, 16, 19, 20, 21, 22, 23, 24] {
            assert!(!large.channels.contains_key(&id));
        }
    }

    #[test]
    fn partial_masks_require_enough_dynamic_capacity_and_a_real_lfe() {
        let scene = apac(24);
        let fronts = (1 << 1) | (1 << 2);
        assert!(!plan(&scene, 19, fronts | LFE).eligible);
        let partial = plan(&scene, 20, fronts | LFE);
        assert!(partial.eligible);
        assert_eq!(partial.required, 20);
        assert!(!plan(&scene, 20, BED & !LFE).eligible);
        assert!(!plan(&scene, 10, BED).eligible);
        assert!(!Plan::new(22, Some(&scene), None, Some(BED)).eligible);
        assert!(!Plan::new(22, Some(&scene), Some(20), None).eligible);
        assert_eq!(plan(&scene, 8, 0x3_fffe).required, 8);
    }

    #[test]
    fn labeled_non_apac_beds_leave_unknown_or_duplicate_roles_dynamic() {
        use crate::decoder::BedSpeaker;
        let labels = [
            "M+030", "M-030", "M+000", "M+110", "M-110", "U+030", "U-030", "U+135", "U-135",
            "M+015", "U+045",
        ];
        let mut scene = SceneSignature::new(1, 0, None, (1..=11).collect(), Some(12));
        scene.bed_speakers = (1..)
            .zip(labels)
            .map(|(id, label)| BedSpeaker {
                id,
                label,
                alternate: None,
            })
            .collect();
        let route = plan(&scene, 2, BED);
        assert!(route.eligible);
        assert_eq!(route.channels[&4], 1 << 7);
        assert_eq!(route.channels[&6], 1 << 9);
        assert_eq!(route.channels[&9], 1 << 12);
        assert!(!route.channels.contains_key(&10));
        assert!(!route.channels.contains_key(&11));
        assert!(!plan(&scene, 1, BED).eligible);
    }

    #[test]
    fn all_dynamic_is_preferred_and_changing_routes_requires_reopening() {
        let scene = apac(24);
        let full = plan(&scene, 22, BED).bind("a").unwrap();
        assert_eq!(full, OutputDeviceSelection::EndpointId("a".into()));
        let config = |epoch, device| {
            OutputStreamConfig::new(1, epoch, 0, 48_000, scene.clone(), device).unwrap()
        };
        let mixed = config(1, plan(&scene, 20, BED).bind("a").unwrap());
        assert!(!mixed.stream_compatible(&config(2, full)));
        assert!(mixed.stream_compatible(&config(2, plan(&scene, 11, BED).bind("a").unwrap())));
        assert!(!mixed.stream_compatible(&config(
            2,
            plan(&scene, 20, BED & !(1 << 2)).bind("a").unwrap()
        )));
    }

    #[test]
    fn unlabeled_and_mixed_scenes_never_borrow_speakers() {
        let mut scene = apac(24);
        scene.bed_speakers.pop();
        assert!(!plan(&scene, 20, BED).eligible);
        scene.bed_speakers.clear();
        assert!(!plan(&scene, 20, BED).eligible);
        assert!(!Plan::new(20, None, Some(16), Some(BED)).eligible);
        assert_eq!(
            plan(&scene, 22, 0).bind("a"),
            Some(OutputDeviceSelection::EndpointId("a".into()))
        );
    }
}
