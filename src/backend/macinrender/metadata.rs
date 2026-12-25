//! Validate or adapt the object metadata actually submitted to live Triple Balance.
use crate::backend::{OutputSettings, ScreenMapping, SpeakerLayout};
use macindecode_macinrender as native;

const POSITION: u64 = 4;
const HEAD_LOCK: u64 = 256;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct TripleBalanceMetadata {
    layout: SpeakerLayout,
    correct: bool,
    /// Where the room has the screen that objects refer to. The panner has
    /// none, so they move with it on the way there.
    screen: Option<ScreenMapping>,
}

impl TripleBalanceMetadata {
    pub(super) fn for_output(
        settings: &OutputSettings,
        renderer: &native::RendererSettings,
    ) -> Option<Self> {
        if let Some(layout) = settings.virtual_speakers() {
            // Speakers stand in the room. They have nothing beyond themselves
            // to play from, and no head to follow.
            return Some(Self {
                layout,
                correct: true,
                screen: settings.room_screen.mapping(),
            });
        }
        (renderer.speaker_renderer == native::SpeakerRenderer::TripleBalance).then_some(Self {
            layout: settings.layout,
            correct: settings.triple_balance_metadata_compatibility,
            screen: None,
        })
    }

    fn lower_bounds(self) -> [f32; 3] {
        let floor = if matches!(
            self.layout,
            SpeakerLayout::TwentyTwoTwo | SpeakerLayout::EightOneFourFour
        ) {
            -1.0
        } else {
            0.0
        };
        [-1.0, -1.0, floor]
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
            for ((axis, coordinate), min) in ["x", "y", "z"]
                .into_iter()
                .zip(position)
                .zip(self.lower_bounds())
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
        duration: u32,
        initial: &mut [(u64, native::ObjectState)],
        updates: &mut Vec<native::Update>,
        lfes: &[u64],
    ) -> Result<(), String> {
        if self.correct
            && updates
                .iter()
                .any(|u| u.changed & POSITION != 0 && u.ramp > 0)
        {
            split_clipped_ramps(self.lower_bounds(), duration, initial, updates);
        }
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

impl TripleBalanceMetadata {
    /// Polar projection is nonlinear. Use the decoder's original ramp clock
    /// for every object that refers to the screen in this block, even when a
    /// seek starts after it let go of the screen. A new interpolation from a
    /// trimmed position can land on the other side of a panner grid line.
    pub(super) fn project_screens(
        self,
        block: &crate::decoder::DecodedSceneBlock,
        offset: u32,
        initial: &mut [(u64, native::ObjectState)],
        updates: &mut Vec<native::Update>,
    ) {
        let Some(screen) = self.screen else { return };
        for u in &mut *updates {
            u.changed &= !native::FIELD_SCREEN_REFERENCE;
            u.state.screen_reference = None;
        }
        let original = updates.len();
        for ((id, state), object) in initial.iter_mut().zip(block.objects()) {
            state.screen_reference = None;
            let referenced = object
                .initial_state()
                .is_some_and(crate::decoder::SpatialObjectState::screen_reference)
                || block.metadata_updates().iter().any(|u| {
                    u.element_id() == *id
                        && u.changed_fields() & crate::decoder::FIELD_SCREEN_FACTOR != 0
                        && u.state().screen_reference()
                });
            if !referenced {
                continue;
            }
            // Keep simultaneous gain and activation changes on their own clocks.
            for u in &mut updates[..original] {
                if u.element == *id {
                    u.changed &= !POSITION;
                }
            }
            crate::decoder::metadata::visit_positions(block, object, offset, |at, p, on| {
                let position = [p.x(), p.y(), p.z()];
                let position = Some(if on {
                    screen.scene_position(position)
                } else {
                    position
                });
                if at == offset {
                    state.position = position;
                } else {
                    updates.push(native::Update {
                        element: *id,
                        offset: at - offset,
                        ramp: 0,
                        changed: POSITION,
                        state: native::ObjectState {
                            position,
                            ..Default::default()
                        },
                    });
                }
            });
        }
    }
}

/// A clamped linear trajectory has a corner each time an axis enters or
/// leaves the room. Give the native interpolator those corners, so a decoder
/// block boundary (or a seek into the ramp) cannot change the rendered path.
fn split_clipped_ramps(
    lower: [f32; 3],
    duration: u32,
    initial: &[(u64, native::ObjectState)],
    updates: &mut Vec<native::Update>,
) {
    let mut segments = Vec::new();
    let mut corners = Vec::new();
    for (id, state) in initial {
        let position = state.position.unwrap_or([0., 1., 0.]);
        let mut previous = PositionRamp {
            from: position,
            to: position,
            frames: 0,
        };
        let mut previous_offset = 0;
        let mut positions = updates
            .iter_mut()
            .filter(|u| u.element == *id && u.changed & POSITION != 0 && u.state.position.is_some())
            .peekable();
        while let Some(update) = positions.next() {
            let ramp = PositionRamp {
                from: previous.at(update.offset - previous_offset),
                to: update.state.position.expect("position update"),
                frames: update.ramp,
            };
            previous = ramp;
            previous_offset = update.offset;
            ramp.corners(lower, &mut corners);
            if corners.is_empty() {
                continue;
            }
            let stop = positions.peek().map_or(duration, |next| next.offset);
            let mut elapsed = 0;
            for end in corners.iter().copied().chain([ramp.frames]) {
                if elapsed >= stop.saturating_sub(update.offset) {
                    break;
                }
                let mut segment = *update;
                segment.offset += elapsed;
                segment.ramp = end - elapsed;
                segment.changed = POSITION;
                segment.state.position = Some(ramp.at(end));
                segments.push(segment);
                elapsed = end;
            }
            // Gain and other simultaneous updates keep the authored duration.
            update.changed &= !POSITION;
        }
    }
    if !segments.is_empty() {
        updates.append(&mut segments);
        updates.sort_by_key(|u| u.offset);
    }
}

#[derive(Clone, Copy)]
struct PositionRamp {
    from: [f32; 3],
    to: [f32; 3],
    frames: u32,
}

impl PositionRamp {
    #[allow(clippy::cast_possible_truncation)]
    fn at(self, elapsed: u32) -> [f32; 3] {
        if elapsed >= self.frames {
            return self.to;
        }
        let t = f64::from(elapsed) / f64::from(self.frames);
        std::array::from_fn(|i| {
            let from = f64::from(self.from[i]);
            (from + (f64::from(self.to[i]) - from) * t) as f32
        })
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn corners(self, lower: [f32; 3], result: &mut Vec<u32>) {
        result.clear();
        if self.frames < 2 || !self.from.into_iter().chain(self.to).all(f32::is_finite) {
            return;
        }
        for ((from, to), low) in self.from.into_iter().zip(self.to).zip(lower) {
            for bound in [low, 1.0] {
                if from.min(to) < bound && bound < from.max(to) {
                    let fraction =
                        (f64::from(bound) - f64::from(from)) / (f64::from(to) - f64::from(from));
                    let crossing = fraction * f64::from(self.frames);
                    // A crossing between samples needs both neighbours to keep
                    // all three coordinates exact at integer sample times.
                    for frame in [crossing.floor() as u32, crossing.ceil() as u32] {
                        if frame > 0 && frame < self.frames {
                            result.push(frame);
                        }
                    }
                }
            }
        }
        result.sort_unstable();
        result.dedup();
    }
}

/// Inspect the authored note placements once, without generating or buffering PCM.
pub(in crate::backend) fn demo_incompatibility(layout: SpeakerLayout) -> Option<&'static str> {
    use crate::decoder::demo::stage::{Motion, ORBIT_RADIUS, arrange, element_id, timbres};
    use std::sync::OnceLock;

    static CHECKS: OnceLock<[(SpeakerLayout, Option<String>); SpeakerLayout::ALL.len()]> =
        OnceLock::new();
    let checks = CHECKS.get_or_init(|| {
        let mut score = arrange(crate::decoder::demo::SAMPLE_RATE, &timbres());
        score.placements.sort_by_key(|p| (p.onset, p.slot));
        SpeakerLayout::ALL.map(|layout| {
            let strict = TripleBalanceMetadata {
                layout,
                correct: false,
                screen: None,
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
    fn objects_on_the_screen_go_where_the_room_has_it() {
        use crate::backend::{BinauralRenderer, ObjectInput, SpatialBackendKind};
        use crate::decoder::{
            ContentHeadTracking, DecodedSceneBlock, FIELD_SCREEN_FACTOR, SceneMetadataUpdate,
            SceneObjectPcm, SpatialObjectState, SpatialPosition,
        };
        let mut settings = OutputSettings {
            mode: SpatialBackendKind::SafBinaural,
            binaural_renderer: BinauralRenderer::Room,
            room_objects: ObjectInput::Speakers,
            ..Default::default()
        };
        settings.room_screen.reproduction_enabled = true;
        settings.room_screen.reproduction.width = 90.0;
        let renderer = settings.renderer();
        let policy = TripleBalanceMetadata::for_output(&settings, &renderer).unwrap();
        let state = |referenced| {
            SpatialObjectState::new(
                true,
                Some(SpatialPosition::new(0.25, 0.9, 0.1)),
                Some(1.),
                true,
            )
            .with_screen_reference(referenced)
            .with_tracking(ContentHeadTracking::HeadRelative)
        };
        let objects = vec![
            SceneObjectPcm::new(1, Some(state(true)), vec![0.; 100]),
            SceneObjectPcm::new(2, Some(state(false)), vec![0.; 100]),
        ];
        let updates = vec![SceneMetadataUpdate::new(
            2,
            10,
            0,
            FIELD_SCREEN_FACTOR,
            state(true),
        )];
        let block =
            DecodedSceneBlock::new(48_000, 0, 100, 1, 0, None, true, objects, None, updates);
        let (objects, updates) =
            super::super::with_scene_frame(1, &block, 0, &renderer, false, Some(policy), |frame| {
                Ok(([frame.initial[0], frame.initial[1]], frame.updates.to_vec()))
            })
            .unwrap();
        let [(_, on), (_, off)] = objects;
        let (wide, narrow) = (on.position.unwrap(), off.position.unwrap());
        assert!(wide[0] > narrow[0] + 0.05, "{wide:?} and {narrow:?}");
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6);
        assert!(near(narrow, [0.25, 0.9, 0.1]));
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].changed, POSITION);
        assert!(near(updates[0].state.position.unwrap(), wide));
        // The panner takes neither the reference nor a head to follow.
        assert!(!on.head_locked && !off.head_locked);
        for state in [on, off, updates[0].state] {
            assert!(state.screen_reference.is_none());
        }
    }

    #[test]
    fn strict_reports_the_offending_object_field_value_and_sample() {
        let strict = TripleBalanceMetadata {
            layout: SpeakerLayout::NineOneSix,
            correct: false,
            screen: None,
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
            .prepare(1000, 256, &mut [], &mut updates, &[])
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
    fn crossing_ramps_follow_the_same_clamped_path_with_any_block_split() {
        let policy = TripleBalanceMetadata {
            layout: SpeakerLayout::SevenOneFour,
            correct: true,
            screen: None,
        };
        let authored = |frame: u32| {
            let t = f32::from(u16::try_from(frame).unwrap()) / 10.;
            [2. * t, -1.5 + 3. * t, 0.5 - t]
        };
        let render = |first: u32, end: u32| {
            let state = native::ObjectState {
                position: Some(authored(first)),
                ..Default::default()
            };
            let mut initial = [(4, state)];
            let mut updates = vec![native::Update {
                element: 4,
                offset: 0,
                ramp: 10 - first,
                changed: POSITION | 2,
                state: native::ObjectState {
                    position: Some(authored(10)),
                    ..state
                },
            }];
            policy
                .prepare(
                    i64::from(first),
                    end - first,
                    &mut initial,
                    &mut updates,
                    &[],
                )
                .unwrap();
            let gain = updates
                .iter()
                .filter(|u| u.changed & 2 != 0)
                .collect::<Vec<_>>();
            assert_eq!(gain.len(), 1);
            assert_eq!((gain[0].offset, gain[0].ramp), (0, 10 - first));
            let mut current = initial[0].1.position.unwrap();
            let mut samples = Vec::new();
            for event in updates.iter().filter(|u| u.changed & POSITION != 0) {
                assert_eq!(event.offset as usize, samples.len());
                let target = event.state.position.unwrap();
                for frame in 0..event.ramp.min(end - first - event.offset) {
                    let t = f32::from(u16::try_from(frame).unwrap())
                        / f32::from(u16::try_from(event.ramp).unwrap());
                    samples.push(std::array::from_fn::<_, 3, _>(|i| {
                        current[i] + (target[i] - current[i]) * t
                    }));
                }
                current = target;
            }
            assert_eq!(samples.len(), (end - first) as usize);
            samples
        };
        for split in 1..10 {
            let samples = [render(0, split), render(split, 10)].concat();
            for (i, p) in samples.iter().enumerate() {
                let [x, y, z] = authored(u32::try_from(i).unwrap());
                let expected = [x.clamp(-1., 1.), y.clamp(-1., 1.), z.clamp(0., 1.)];
                for (actual, expected) in p.iter().zip(expected) {
                    assert!(
                        (actual - expected).abs() < 1e-6,
                        "split {split}, frame {i}: {p:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_new_position_update_cancels_future_corners_of_the_previous_ramp() {
        let state = native::ObjectState {
            position: Some([0., 0., 1.]),
            ..Default::default()
        };
        let mut objects = [(1, state)];
        let update = native::Update {
            element: 1,
            offset: 0,
            ramp: 100,
            changed: POSITION,
            state: native::ObjectState {
                position: Some([0., 0., -1.]),
                ..state
            },
        };
        let mut updates = vec![
            update,
            native::Update {
                offset: 20,
                ramp: 0,
                state,
                ..update
            },
        ];
        TripleBalanceMetadata {
            layout: SpeakerLayout::NineOneSix,
            correct: true,
            screen: None,
        }
        .prepare(0, 100, &mut objects, &mut updates, &[])
        .unwrap();
        assert_eq!(
            updates
                .iter()
                .map(|u| (u.offset, u.ramp))
                .collect::<Vec<_>>(),
            [(0, 50), (20, 0)]
        );
    }

    #[test]
    fn strict_static_8144_accepts_the_lower_plane() {
        let strict = TripleBalanceMetadata {
            layout: SpeakerLayout::EightOneFourFour,
            correct: false,
            screen: None,
        };
        let mut state = native::ObjectState {
            position: Some([0., -1., -1.]),
            ..Default::default()
        };
        strict.apply(7, 10, POSITION, &mut state).unwrap();
        assert_eq!(state.position, Some([0., -1., -1.]));
        state.position = Some([0., -1., -1.1]);
        assert!(strict.apply(7, 10, POSITION, &mut state).is_err());
    }

    #[test]
    fn compatibility_changes_only_supported_fields_and_preserves_lower_layers() {
        for (layout, floor) in [
            (SpeakerLayout::SevenOneFour, 0.),
            (SpeakerLayout::NineOneSix, 0.),
            (SpeakerLayout::TwentyTwoTwo, -0.5),
            (SpeakerLayout::EightOneFourFour, -0.5),
        ] {
            let policy = TripleBalanceMetadata {
                layout,
                correct: true,
                screen: None,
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
                .prepare(0, 128, &mut objects, &mut updates, &[22])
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
