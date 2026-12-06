//! Validate or adapt the object metadata actually submitted to live Triple Balance.
use crate::backend::{OutputSettings, SpeakerLayout};
use macindecode_macinrender as native;

const POSITION: u64 = 4;
const HEAD_LOCK: u64 = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct TripleBalanceMetadata {
    layout: SpeakerLayout,
    correct: bool,
}

impl TripleBalanceMetadata {
    pub(super) fn for_output(settings: &OutputSettings) -> Option<Self> {
        settings.uses_triple_balance().then_some(Self {
            layout: settings.layout,
            correct: settings.triple_balance_metadata_compatibility,
        })
    }

    fn apply(
        self,
        id: u64,
        frame: i64,
        fields: u64,
        state: &mut native::ObjectState,
    ) -> Result<(), String> {
        let layout = self.layout.label();
        if fields & POSITION != 0
            && let Some(position) = &mut state.position
        {
            let floor = if self.layout == SpeakerLayout::TwentyTwoTwo {
                -1.0
            } else {
                0.0
            };
            for ((axis, coordinate), min) in ["x", "y", "z"]
                .into_iter()
                .zip(position)
                .zip([-1.0, -1.0, floor])
            {
                if !coordinate.is_finite() {
                    return Err(format!(
                        "Triple Balance {layout}: object {id} has non-finite {axis} at frame {frame}."
                    ));
                }
                if !(min..=1.0).contains(coordinate) {
                    if !self.correct {
                        return Err(format!(
                            "Triple Balance {layout}: object {id} at frame {frame} has {axis}={coordinate} (supported: {min} to 1). Enable Metadata compatibility in Speakers / System."
                        ));
                    }
                    *coordinate = coordinate.clamp(min, 1.0);
                }
            }
        }
        if fields & HEAD_LOCK != 0 && state.head_locked {
            if !self.correct {
                return Err(format!(
                    "Triple Balance {layout}: object {id} at frame {frame} is head-locked. Enable Metadata compatibility in Speakers / System to render it as scene-relative."
                ));
            }
            state.head_locked = false;
        }
        Ok(())
    }

    pub(super) fn prepare(
        self,
        start: i64,
        initial: &mut [(u64, native::ObjectState)],
        updates: &mut Vec<native::Update>,
        lfes: &[u64],
    ) -> Result<(), String> {
        for (id, state) in initial {
            self.apply(*id, start, POSITION | HEAD_LOCK, state)?;
        }
        for update in &mut *updates {
            if !lfes.contains(&update.element) {
                self.apply(
                    update.element,
                    start.saturating_add(i64::from(update.offset)),
                    update.changed,
                    &mut update.state,
                )?;
                if self.correct {
                    update.changed &= !HEAD_LOCK;
                }
            }
        }
        updates.retain(|u| u.changed != 0);
        Ok(())
    }
}

/// Inspect the authored note placements once, without generating or buffering PCM.
pub(in crate::backend) fn demo_incompatibility(layout: SpeakerLayout) -> Option<&'static str> {
    use crate::decoder::demo::stage::{Motion, ORBIT_RADIUS, arrange, element_id, timbres};
    use std::sync::OnceLock;

    static CHECKS: OnceLock<[(SpeakerLayout, Option<String>); 3]> = OnceLock::new();
    let checks = CHECKS.get_or_init(|| {
        let mut score = arrange(crate::decoder::demo::SAMPLE_RATE, &timbres());
        score.placements.sort_by_key(|p| (p.onset, p.slot));
        SpeakerLayout::ALL.map(|layout| {
            let strict = TripleBalanceMetadata {
                layout,
                correct: false,
            };
            let issue = score.placements.iter().find_map(|note| {
                let position = match note.motion {
                    Motion::Fixed(position) => position,
                    // Both horizontal axes have symmetric limits. Check the whole orbit.
                    Motion::Orbit { elevation, .. } => [ORBIT_RADIUS, ORBIT_RADIUS, elevation],
                };
                let mut state = native::ObjectState {
                    position: Some(position),
                    head_locked: note.tracking.head_locked(),
                    ..Default::default()
                };
                strict
                    .apply(
                        element_id(note.slot),
                        note.onset,
                        POSITION | HEAD_LOCK,
                        &mut state,
                    )
                    .err()
                    .map(|error| format!("Demo incompatible: {error}"))
            });
            (layout, issue)
        })
    });
    checks
        .iter()
        .find(|(l, _)| *l == layout)
        .and_then(|(_, issue)| issue.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_reports_the_offending_object_field_value_and_sample() {
        let strict = TripleBalanceMetadata {
            layout: SpeakerLayout::NineOneSix,
            correct: false,
        };
        let mut state = native::ObjectState {
            position: Some([0., 0.5, -0.35]),
            ..Default::default()
        };
        let mut updates = vec![native::Update {
            element: 4,
            offset: 17,
            ramp: 128,
            changed: POSITION,
            state,
        }];
        let error = strict
            .prepare(1000, &mut [], &mut updates, &[])
            .unwrap_err();
        for detail in ["9.1.6", "object 4", "frame 1017", "z=-0.35", "0 to 1"] {
            assert!(error.contains(detail), "{error}");
        }
        state.head_locked = true;
        assert!(
            strict
                .apply(9, 2000, HEAD_LOCK, &mut state)
                .unwrap_err()
                .contains("object 9 at frame 2000 is head-locked")
        );
    }

    #[test]
    fn compatibility_changes_only_supported_fields_and_preserves_the_222_lower_layer() {
        for (layout, floor) in [
            (SpeakerLayout::SevenOneFour, 0.),
            (SpeakerLayout::NineOneSix, 0.),
            (SpeakerLayout::TwentyTwoTwo, -0.5),
        ] {
            let policy = TripleBalanceMetadata {
                layout,
                correct: true,
            };
            let state = native::ObjectState {
                position: Some([1.5, -2., -0.5]),
                head_locked: true,
                active: true,
                gain: 0.25,
                ..Default::default()
            };
            let mut objects = [(4, state)];
            let update = native::Update {
                element: 4,
                offset: 8,
                ramp: 32,
                changed: POSITION | HEAD_LOCK | 2,
                state,
            };
            let mut updates = vec![
                update,
                native::Update {
                    changed: HEAD_LOCK,
                    ..update
                },
                native::Update {
                    element: 22,
                    changed: 2,
                    ..update
                },
            ];
            policy
                .prepare(0, &mut objects, &mut updates, &[22])
                .unwrap();
            assert_eq!(updates.len(), 2);
            for fixed in [objects[0].1, updates[0].state] {
                assert_eq!(fixed.position, Some([1., -1., floor]));
                assert!(!fixed.head_locked && fixed.active);
                assert_eq!(fixed.gain.to_bits(), 0.25_f32.to_bits());
            }
            assert_eq!(
                (updates[0].offset, updates[0].ramp, updates[0].changed),
                (8, 32, POSITION | 2)
            );
            assert_eq!(updates[1].state.position, state.position);
            let mut invalid = native::ObjectState {
                position: Some([f32::INFINITY, 0., 0.]),
                ..state
            };
            assert!(
                policy
                    .apply(4, 0, POSITION, &mut invalid)
                    .unwrap_err()
                    .contains("non-finite")
            );
        }
    }
}
