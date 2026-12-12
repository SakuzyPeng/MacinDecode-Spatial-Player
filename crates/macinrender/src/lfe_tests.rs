use super::*;
use std::time::{Duration, Instant};

#[repr(C)]
#[derive(Default)]
struct PullResult {
    size: u32,
    flags: u32,
    epoch: u64,
    first: u64,
    media_frames: u32,
    requested_frames: u32,
}

unsafe extern "C" {
    fn adm_scene_stream_pull(
        stream: *mut std::ffi::c_void,
        output: *mut f32,
        frames: u32,
        result: *mut PullResult,
    ) -> i32;
}

#[test]
fn apple_22_2_keeps_two_lfe_inputs_in_separate_output_channels() {
    check_lfe_output(false, 0.125, -0.25, [0.125, -0.25]);
}

#[test]
fn native_equal_power_copy_splits_a_single_lfe_bus() {
    let half_power = std::f32::consts::FRAC_1_SQRT_2;
    check_renderer_lfe_output(
        SpeakerRenderer::SafVbap,
        "9+10+3",
        true,
        &[0.125],
        [0.125 * half_power; 2],
    );
}

#[test]
fn triple_balance_player_capabilities_cover_speaker_layouts() {
    for layout in ["4+7+0", "8.1.4.4", "9.1.6", "9+10+3"] {
        probe_player_renderer(
            &RendererSettings {
                endpoint_geometry: Some(SpeakerGeometry::Standard),
                speaker_renderer: SpeakerRenderer::TripleBalance,
                binaural: false,
                layout: layout.into(),
                sofa: String::new(),
                split_lfe: false,
                room: None,
            },
            48_000,
        )
        .unwrap_or_else(|error| panic!("{layout} capability probe: {error}"));
    }
}

#[test]
fn triple_balance_plays_objects_with_an_lfe_only_bed() {
    for (layout, lfes) in [
        ("4+7+0", &[8][..]),
        ("9.1.6", &[8][..]),
        ("9+10+3", &[8][..]),
    ] {
        let mut session = Session::new(&Config {
            renderer: RendererSettings {
                endpoint_geometry: None,
                speaker_renderer: SpeakerRenderer::TripleBalance,
                binaural: false,
                layout: layout.into(),
                sofa: String::new(),
                split_lfe: false,
                room: None,
            },
            output: OutputKind::Null,
            device_id: String::new(),
            input_rate: 48_000,
        })
        .unwrap();
        session.reset(1, 0).unwrap();
        session
            .configure_lfes(1, 0, &[7], lfes)
            .unwrap_or_else(|error| panic!("{layout} with independent LFEs {lfes:?}: {error}"));
        let pcm = [0.01; 1024];
        let planes: Vec<_> = std::iter::once(7)
            .chain(lfes.iter().copied())
            .map(|element| Plane {
                element,
                samples: &pcm,
            })
            .collect();
        let initial: Vec<_> = std::iter::once(7)
            .chain(lfes.iter().copied())
            .map(|element| {
                (
                    element,
                    ObjectState {
                        active: true,
                        gain: 1.0,
                        position: (element == 7).then_some([0.0, 1.0, 0.0]),
                        head_locked: false,
                        screen_reference: None,
                    },
                )
            })
            .collect();
        session
            .submit(&Frame {
                epoch: 1,
                generation: 0,
                start: 0,
                duration: 1024,
                complete: true,
                planes: &planes,
                initial: &initial,
                updates: &[],
            })
            .unwrap();
        session.end(1, 1024).unwrap();
        let control = session.control();
        control.play(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let status = control.status().unwrap();
            assert!(
                status.phase != Phase::Failed,
                "{layout} with LFE {lfes:?}: {}",
                control.failure_message()
            );
            if status.phase == Phase::Ended {
                assert_eq!(status.presented, 1024);
                break;
            }
            assert!(Instant::now() < deadline, "{layout} stalled: {status:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

fn check_lfe_output(split: bool, first: f32, second: f32, expected: [f32; 2]) {
    check_renderer_lfe_output(
        SpeakerRenderer::SafVbap,
        "9+10+3",
        split,
        &[first, second],
        expected,
    );
}

#[test]
fn triple_balance_ignores_lfe_positions_but_preserves_gain_updates() {
    let mut offline = offline::OfflineSession::new(
        &RendererSettings {
            endpoint_geometry: None,
            speaker_renderer: SpeakerRenderer::TripleBalance,
            binaural: false,
            layout: "9.1.6".into(),
            sofa: String::new(),
            split_lfe: false,
            room: None,
        },
        48_000,
    )
    .unwrap();
    let session = offline.producer();
    let element = 169;
    session.configure_lfes(1, 1, &[], &[element]).unwrap();
    let state = ObjectState {
        active: true,
        gain: 1.,
        position: Some([0., 1., 0.]),
        ..Default::default()
    };
    let movement = Update {
        element,
        offset: 256,
        ramp: 64,
        changed: 4,
        state: ObjectState {
            position: Some([1., 0., 0.]),
            ..state
        },
    };
    assert!(
        session
            .submit(&Frame {
                epoch: 1,
                generation: 1,
                start: 0,
                duration: 4096,
                complete: true,
                planes: &[Plane {
                    element,
                    samples: &[0.25; 4096]
                }],
                initial: &[(element, state)],
                updates: &[
                    movement,
                    Update {
                        offset: 1024,
                        changed: 2 | 4,
                        state: ObjectState { gain: 0.5, ..state },
                        ..movement
                    },
                ],
            })
            .unwrap()
    );
    session.end(1, 4096).unwrap();
    let mut expected = [0.; 16];
    expected[3] = 0.125;
    assert_output(session, &expected);
}

#[test]
fn triple_balance_silent_bed_routes_only_lfe_energy_at_the_expected_level() {
    for layout in ["4+7+0", "8.1.4.4", "9.1.6", "9+10+3"] {
        check_renderer_lfe_output(
            SpeakerRenderer::TripleBalance,
            layout,
            false,
            &[0.125],
            [0.125, 0.0],
        );
    }
    check_renderer_lfe_output(
        SpeakerRenderer::TripleBalance,
        "9+10+3",
        true,
        &[0.125],
        [0.125 * std::f32::consts::FRAC_1_SQRT_2; 2],
    );
}

fn check_renderer_lfe_output(
    renderer: SpeakerRenderer,
    layout: &str,
    split: bool,
    inputs: &[f32],
    expected: [f32; 2],
) {
    let channels = match layout {
        "4+7+0" => 12,
        "9.1.6" => 16,
        "8.1.4.4" => 17,
        _ => 24,
    };
    let mut session = Session::new(&Config {
        renderer: RendererSettings {
            endpoint_geometry: (layout == "8.1.4.4")
                .then_some(SpeakerGeometry::DolbyAtmosHeadphones),
            speaker_renderer: renderer,
            binaural: false,
            layout: layout.into(),
            sofa: String::new(),
            split_lfe: split,
            room: None,
        },
        // Leave output paused and pull the native PCM directly for inspection.
        output: OutputKind::Null,
        device_id: String::new(),
        input_rate: 48_000,
    })
    .unwrap();
    session.reset(1, 0).unwrap();
    detach_output(&mut session);
    let ids = &[4, 10][..inputs.len()];
    session.configure_lfes(1, 0, &[], ids).unwrap();
    let samples: Vec<_> = inputs.iter().map(|value| vec![*value; 4096]).collect();
    let planes: Vec<_> = ids
        .iter()
        .zip(&samples)
        .map(|(&element, samples)| Plane { element, samples })
        .collect();
    let state = ObjectState {
        active: true,
        gain: 1.0,
        position: None,
        head_locked: false,
        screen_reference: None,
    };
    assert!(
        session
            .submit(&Frame {
                epoch: 1,
                generation: 0,
                start: 0,
                duration: 4096,
                complete: true,
                planes: &planes,
                initial: &ids.iter().map(|id| (*id, state)).collect::<Vec<_>>(),
                updates: &[],
            })
            .unwrap()
    );
    session.end(1, 4096).unwrap();
    let mut expected_channels = vec![0.; channels];
    expected_channels[3] = expected[0];
    if channels == 24 {
        expected_channels[9] = expected[1];
    }
    assert_output(&session, &expected_channels);
}

fn detach_output(session: &mut Session) {
    let inner = Arc::get_mut(&mut session.inner).expect("no control handles yet");
    // SAFETY: this test exclusively owns the paused output. Its destruction
    // releases the stream's consumer reservation before direct PCM pulls.
    unsafe {
        (inner.api.adm_destroy_scene_output)(inner.output);
    }
    inner.output = std::ptr::null_mut();
}

fn assert_output(session: &Session, expected: &[f32]) {
    check_output_frames(session, expected.len(), |frame| {
        for (channel, (&sample, &wanted)) in frame.iter().zip(expected).enumerate() {
            if wanted == 0. {
                assert!(
                    sample.abs() < 1e-6,
                    "signal leaked to channel {channel}: {sample}"
                );
            }
        }
        frame
            .iter()
            .zip(expected)
            .all(|(sample, wanted)| (sample - wanted).abs() < 1e-6)
    });
}

fn check_output_frames(session: &Session, channels: usize, matches: impl Fn(&[f32]) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut received = 0;
    let mut full_level = 0;
    while received < 4096 {
        let mut pcm = vec![0.0; 256 * channels];
        let mut result = PullResult {
            size: size::<PullResult>(),
            ..Default::default()
        };
        {
            let inner = &session.inner;
            let _guard = inner.gate.lock().unwrap();
            // SAFETY: the output was detached and there is one consumer; buffers
            // cover 256 frames of the selected native layout.
            let code = unsafe {
                adm_scene_stream_pull(inner.stream, pcm.as_mut_ptr(), 256, &raw mut result)
            };
            inner.error(code, 1).unwrap();
        }
        assert_eq!(
            result.flags & 8,
            0,
            "{}",
            session.control().failure_message()
        );
        for frame in pcm
            .chunks_exact(channels)
            .take(result.media_frames as usize)
        {
            if matches(frame) {
                full_level += 1;
            }
        }
        received += result.media_frames;
        assert!(
            Instant::now() < deadline,
            "native render stalled at {received}"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        full_level > 2048,
        "only {full_level} frames matched the expected channel levels"
    );
}

#[test]
fn system_label_routes_pcm_to_one_bus_even_when_frame_positions_disagree() {
    let mut session = Session::new(&Config {
        renderer: RendererSettings {
            endpoint_geometry: None,
            binaural: false,
            speaker_renderer: SpeakerRenderer::SafVbap,
            layout: "4+7+0".into(),
            sofa: String::new(),
            split_lfe: false,
            room: None,
        },
        output: OutputKind::Null,
        device_id: String::new(),
        input_rate: 48_000,
    })
    .unwrap();
    session.reset(1, 0).unwrap();
    detach_output(&mut session);
    session
        .configure_elements(
            1,
            0,
            &[],
            &[],
            &[FixedSpeaker {
                id: 17,
                label: c"U-135",
                position: None,
            }],
        )
        .unwrap();
    let state = ObjectState {
        active: true,
        gain: 0.5,
        position: Some([0., 1., 0.]),
        ..Default::default()
    };
    let samples = [0.25; 4096];
    assert!(
        session
            .submit(&Frame {
                epoch: 1,
                generation: 0,
                start: 0,
                duration: 4096,
                complete: true,
                planes: &[Plane {
                    element: 17,
                    samples: &samples
                }],
                initial: &[(17, state)],
                updates: &[Update {
                    element: 17,
                    offset: 1024,
                    ramp: 0,
                    changed: 4,
                    state: ObjectState {
                        position: Some([1., 0., 0.]),
                        ..state
                    }
                }]
            })
            .unwrap()
    );
    session.end(1, 4096).unwrap();
    let mut expected = [0.; 12];
    expected[11] = 0.125;
    assert_output(&session, &expected);
}

#[test]
fn discrete_22_2_preserves_all_24_outputs_including_a_silent_first_lfe() {
    let mut session = Session::new(&Config {
        renderer: RendererSettings {
            endpoint_geometry: None,
            binaural: false,
            speaker_renderer: SpeakerRenderer::SafVbap,
            layout: "9+10+3".into(),
            sofa: String::new(),
            split_lfe: false,
            room: None,
        },
        output: OutputKind::Null,
        device_id: String::new(),
        input_rate: 48_000,
    })
    .unwrap();
    session.reset(1, 0).unwrap();
    detach_output(&mut session);
    let labels = [
        c"M+060", c"M-060", c"M+000", c"LFE1", c"M+135", c"M-135", c"M+030", c"M-030", c"M+180",
        c"LFE2", c"M+090", c"M-090", c"U+045", c"U-045", c"U+000", c"T+000", c"U+135", c"U-135",
        c"U+090", c"U-090", c"U+180", c"B+000", c"B+045", c"B-045",
    ];
    let speakers: Vec<_> = (0_u8..24)
        .filter(|i| !matches!(i, 3 | 9))
        .map(|i| FixedSpeaker {
            id: u64::from(i),
            label: labels[usize::from(i)],
            position: None,
        })
        .collect();
    session
        .configure_elements(1, 0, &[], &[3, 9], &speakers)
        .unwrap();
    let expected: Vec<_> = (0_u8..24)
        .map(|i| {
            if i == 3 {
                0.
            } else {
                (f32::from(i) + 1.) / 64.
            }
        })
        .collect();
    let pcm: Vec<_> = expected.iter().map(|v| vec![*v; 4096]).collect();
    let planes: Vec<_> = (0_u8..24)
        .map(|i| Plane {
            element: u64::from(i),
            samples: &pcm[usize::from(i)],
        })
        .collect();
    let initial: Vec<_> = (0_u8..24)
        .map(|i| {
            (
                u64::from(i),
                ObjectState {
                    active: true,
                    gain: 1.,
                    position: (!matches!(i, 3 | 9)).then_some([0., 1., 0.]),
                    ..Default::default()
                },
            )
        })
        .collect();
    assert!(
        session
            .submit(&Frame {
                epoch: 1,
                generation: 0,
                start: 0,
                duration: 4096,
                complete: true,
                planes: &planes,
                initial: &initial,
                updates: &[]
            })
            .unwrap()
    );
    session.end(1, 4096).unwrap();
    assert_output(&session, &expected);
}

#[test]
fn static_8144_has_one_saf_lfe_bus_for_both_input_labels() {
    // The player's gain/active handling precedes this final bus sum.
    check_renderer_lfe_output(
        SpeakerRenderer::SafVbap,
        "8.1.4.4",
        false,
        &[0., 0.125],
        [0.125, 0.],
    );
    let gain = std::f32::consts::FRAC_1_SQRT_2;
    check_renderer_lfe_output(
        SpeakerRenderer::SafVbap,
        "8.1.4.4",
        false,
        &[0.125 * gain, 0.25 * gain],
        [0.375 * gain, 0.],
    );
}

#[test]
fn static_8144_objects_reach_the_four_bottom_speakers_and_back_center() {
    for renderer in [SpeakerRenderer::SafVbap, SpeakerRenderer::TripleBalance] {
        // Unit vectors for the preset's floor directions at azimuth ±45/±135 and elevation −45°.
        let floor = -std::f32::consts::FRAC_1_SQRT_2;
        for (slot, position) in [
            (12, [-0.5, 0.5, floor]),
            (13, [0.5, 0.5, floor]),
            (14, [-0.5, -0.5, floor]),
            (15, [0.5, -0.5, floor]),
            (16, [0., -1., 0.]),
        ] {
            // Triple Balance uses a bounded room. Approach each floor corner
            // on its lower plane, while VBAP takes the radial direction above.
            let position = if renderer == SpeakerRenderer::TripleBalance && slot != 16 {
                [position[0] * 0.5, position[1] * 0.5, -1.]
            } else {
                position
            };
            let mut session = Session::new(&Config {
                renderer: RendererSettings {
                    endpoint_geometry: Some(SpeakerGeometry::DolbyAtmosHeadphones),
                    speaker_renderer: renderer,
                    binaural: false,
                    layout: "8.1.4.4".into(),
                    sofa: String::new(),
                    split_lfe: false,
                    room: None,
                },
                output: OutputKind::Null,
                device_id: String::new(),
                input_rate: 48_000,
            })
            .unwrap();
            session.reset(1, 0).unwrap();
            detach_output(&mut session);
            session.configure_lfes(1, 0, &[1], &[]).unwrap();
            let samples = [0.125; 4096];
            assert!(
                session
                    .submit(&Frame {
                        epoch: 1,
                        generation: 0,
                        start: 0,
                        duration: 4096,
                        complete: true,
                        planes: &[Plane {
                            element: 1,
                            samples: &samples
                        }],
                        initial: &[(
                            1,
                            ObjectState {
                                active: true,
                                gain: 1.,
                                position: Some(position),
                                ..Default::default()
                            }
                        )],
                        updates: &[],
                    })
                    .unwrap()
            );
            session.end(1, 4096).unwrap();
            check_output_frames(&session, 17, |frame| {
                let power: f32 = frame.iter().map(|sample| sample * sample).sum();
                frame[3].abs() < 1e-6 && power > 0.001 && frame[slot] * frame[slot] > 0.8 * power
            });
        }
    }
}
