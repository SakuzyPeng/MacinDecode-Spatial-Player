//! Objects on a room's virtual speakers. An array gets one channel for each of
//! its speakers, and an object standing in a speaker sounds as that channel does.
use super::*;
use crate::offline::OfflineSession;

const ARRAYS: [SpeakerArray; 3] = [
    SpeakerArray::SevenOneFour,
    SpeakerArray::NineOneSix,
    SpeakerArray::TwentyTwoTwo,
];

fn on(position: Option<[f32; 3]>) -> ObjectState {
    ObjectState {
        active: true,
        gain: 1.0,
        position,
        ..ObjectState::default()
    }
}

fn frame<'a>(
    duration: usize,
    planes: &'a [Plane<'a>],
    initial: &'a [(u64, ObjectState)],
    updates: &'a [Update],
) -> Frame<'a> {
    Frame {
        epoch: 1,
        generation: 1,
        start: 0,
        duration: u32::try_from(duration).unwrap(),
        complete: true,
        planes,
        initial,
        updates,
    }
}

/// What each full-range speaker plays of an object that goes from its position
/// to the one in the updates: its label, and its first and last sample.
fn played(
    array: SpeakerArray,
    from: [f32; 3],
    updates: &[Update],
) -> Vec<(&'static str, f32, f32)> {
    let samples = [1.0; 64];
    let mut mix = SpeakerMix::new(array, 48_000, 1, &[7], &[]).unwrap();
    let planes = [Plane {
        element: 7,
        samples: &samples,
    }];
    mix.render(
        &frame(64, &planes, &[(7, on(Some(from)))], updates),
        |mixed| {
            Ok(array
                .speakers()
                .map(|speaker| {
                    let mut planes = mixed.planes.iter();
                    let plane = planes.find(|p| p.element == speaker.id).unwrap();
                    (speaker.label, plane.samples[0], plane.samples[63])
                })
                .collect())
        },
    )
    .unwrap()
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

#[test]
fn an_object_in_a_speaker_s_place_is_played_by_that_speaker_alone() {
    let common = [
        ([-1.0, 1.0, 0.0], "M+030"),
        ([1.0, 1.0, 0.0], "M-030"),
        ([0.0, 1.0, 0.0], "M+000"),
    ];
    let own: [&[([f32; 3], &str)]; 3] = [
        &[([-1.0, 0.0, 0.0], "M+090"), ([1.0, -1.0, 0.0], "M-135")],
        &[([-1.0, 0.0, 0.0], "M+110"), ([1.0, -1.0, 0.0], "M-150")],
        &[
            ([-1.0, 0.0, 0.0], "M+090"),
            ([0.0, -1.0, 0.0], "M+180"),
            ([0.0, 0.0, 1.0], "T+000"),
            ([0.0, 1.0, -1.0], "B+000"),
        ],
    ];
    for (array, own) in ARRAYS.into_iter().zip(own) {
        for (place, label) in common.iter().chain(own) {
            for (speaker, first, _) in played(array, *place, &[]) {
                let expected = f32::from(u8::from(speaker == *label));
                assert!(
                    close(first, expected),
                    "{array:?} {place:?}: {speaker} {first}"
                );
            }
        }
    }
}

#[test]
fn the_gains_shown_are_the_ones_that_are_mixed() {
    for array in ARRAYS {
        let floor = array == SpeakerArray::TwentyTwoTwo;
        for from in [
            [0.3, 0.7, 0.2],
            [-0.6, -0.4, 0.9],
            [0.0, 0.1, if floor { -0.7 } else { 0.0 }],
        ] {
            let to = [-from[1], from[0], from[2]];
            let moved = Update {
                element: 7,
                offset: 20,
                ramp: 0,
                changed: 4,
                state: on(Some(to)),
            };
            let played = played(array, from, &[moved]);
            let shown = array.gains(from).zip(array.gains(to));
            assert_eq!(played.len(), array.speakers().count());
            for ((label, first, last), (before, after)) in played.into_iter().zip(shown) {
                assert!(
                    close(first, before) && close(last, after),
                    "{array:?} {label}"
                );
            }
        }
        // Mixed at constant power.
        let power: f32 = array.gains([0.3, 0.7, 0.2]).map(|gain| gain * gain).sum();
        assert!((power - 1.0).abs() < 1e-3, "{array:?} {power}");
        // Out of reach it is as at the edge.
        let mut pairs = array.gains([-1.5, 1.2, -2.0]).zip(array.gains([
            -1.0,
            1.0,
            if floor { -1.0 } else { 0.0 },
        ]));
        assert!(pairs.all(|(a, b)| close(a, b)));
    }
}

#[test]
fn the_subwoofers_pass_the_mix_by_and_a_missing_one_is_silent() {
    let samples = [0.5; 32];
    let louder = |element, changed| Update {
        element,
        offset: 8,
        ramp: 4,
        changed,
        state: ObjectState {
            gain: 0.25,
            ..on(Some([0.0, 1.0, 0.0]))
        },
    };
    for array in ARRAYS {
        for sources in [&[][..], &[30], &[30, 31]] {
            let mix = SpeakerMix::new(array, 48_000, 1, &[7], sources);
            if sources.len() > array.lfes() {
                assert!(mix.is_err());
                continue;
            }
            let mut mix = mix.unwrap();
            let planes: Vec<_> = [7]
                .iter()
                .chain(sources)
                .map(|&element| Plane {
                    element,
                    samples: &samples,
                })
                .collect();
            let initial: Vec<_> = planes
                .iter()
                .map(|plane| (plane.element, on(Some([0.0, 1.0, 0.0]))))
                .collect();
            // A place in the scene is nothing to a subwoofer of the array.
            let updates: Vec<_> = sources
                .iter()
                .flat_map(|&id| [louder(id, 4), louder(id, 2 | 4)])
                .collect();
            let whole = array.speakers().count() + array.lfes();
            assert_eq!(mix.elements().len(), whole);
            mix.render(&frame(32, &planes, &initial, &updates), |mixed| {
                assert_eq!((mixed.planes.len(), mixed.initial.len()), (whole, whole));
                assert_eq!(mixed.updates.len(), sources.len());
                assert!(mixed.updates.iter().all(|update| update.changed == 2));
                assert!(
                    mixed
                        .initial
                        .iter()
                        .all(|(_, state)| state.position.is_none())
                );
                let speakers: Vec<_> = array.speakers().map(|speaker| speaker.id).collect();
                let subs: Vec<_> = mixed
                    .planes
                    .iter()
                    .filter(|plane| !speakers.contains(&plane.element))
                    .collect();
                assert_eq!(subs.len(), array.lfes());
                for (index, sub) in subs.iter().enumerate() {
                    let heard = index < sources.len();
                    assert_eq!(sub.samples.len(), if heard { 32 } else { 0 });
                    assert_eq!(
                        heard,
                        mixed.updates.iter().any(|u| u.element == sub.element)
                    );
                }
                Ok(())
            })
            .unwrap();
        }
    }
}

/// The small room with trims of its own for every speaker of each array.
fn calibrated_room() -> tempfile::TempDir {
    let synthetic = PathBuf::from(fixture("synthetic"));
    let source = synthetic.parent().unwrap();
    let dir = tempfile::tempdir().unwrap();
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), dir.path().join(entry.file_name())).unwrap();
    }
    let manifest = source.join("../variant-manifests/speaker-room.json");
    std::fs::copy(manifest, dir.path().join("room.json")).unwrap();
    dir
}

fn on_speakers(room: &tempfile::TempDir, speakers: Option<SpeakerArray>) -> RendererSettings {
    let mut renderer = super::room(None);
    let settings = renderer.room.as_mut().unwrap();
    let manifest = room.path().join("room.json");
    manifest
        .to_str()
        .unwrap()
        .clone_into(&mut settings.manifest);
    settings.speakers = speakers;
    renderer
}

#[test]
fn a_room_plays_objects_on_each_array_and_from_any_source_rate() {
    let dir = calibrated_room();
    for array in ARRAYS {
        probe_player_renderer(&on_speakers(&dir, Some(array)), 48_000).unwrap();
    }
    probe_player_renderer(&on_speakers(&dir, Some(ARRAYS[0])), 44_100).unwrap();
    // The mix has the rate of the programme, so a faster room is no obstacle.
    let mut fast = room(None);
    fast.room.as_mut().unwrap().manifest = fixture("synthetic-96k");
    fast.room.as_mut().unwrap().speakers = Some(SpeakerArray::TwentyTwoTwo);
    probe_player_renderer(&fast, 48_000).unwrap();
    // Triple Balance has its 22.2 at one rate alone, and says so.
    let error = probe_player_renderer(&fast, 96_000).unwrap_err();
    assert!(error.contains("48 kHz"), "{error}");
}

fn noise(frames: usize) -> Vec<f32> {
    let mut state = 1_u32;
    #[allow(clippy::cast_precision_loss, reason = "test noise")]
    (0..frames)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((state >> 16) as f32 / 65_536.0 - 0.5) * 0.25
        })
        .collect()
}

/// Play the samples from the first of these sources, with the others silent.
/// `greedy` submits as long as the stream takes more, and otherwise it is
/// emptied after every block.
fn heard(
    renderer: &RendererSettings,
    configure: impl Fn(&mut Session),
    sources: &[(u64, ObjectState)],
    samples: &[f32],
    greedy: bool,
) -> Vec<f32> {
    const BLOCK: usize = 1024;
    let mut session = OfflineSession::new(renderer, 48_000).unwrap();
    configure(session.producer());
    let mut heard = Vec::new();
    let mut buffer = vec![0.0; 2 * 4096];
    let mut take = |session: &mut OfflineSession| {
        let pull = session.pull(&mut buffer).unwrap();
        heard.extend_from_slice(&buffer[..2 * pull.frames]);
        if pull.frames == 0 && !pull.ended {
            std::thread::sleep(Duration::from_millis(1));
        }
        pull
    };
    let mut start = 0;
    let mut refused = 0;
    for block in samples.chunks(BLOCK) {
        let planes: Vec<_> = (0..)
            .zip(sources)
            .map(|(index, source)| Plane {
                element: source.0,
                samples: if index == 0 { block } else { &[] },
            })
            .collect();
        let block = Frame {
            start,
            ..frame(block.len(), &planes, sources, &[])
        };
        while !session.producer().submit(&block).unwrap() {
            refused += 1;
            take(&mut session);
        }
        while !greedy && session.producer().queued().unwrap() > 0 {
            take(&mut session);
        }
        start += i64::from(block.duration);
    }
    assert_eq!(refused > 0, greedy, "{refused} times without room");
    while !session.producer().flush_input().unwrap() {
        take(&mut session);
    }
    session.producer().end(1, start).unwrap();
    while !take(&mut session).ended {}
    heard
}

/// The whole way: the delay, the level and the reflections are those of the
/// speaker, as in a programme that comes with a channel for it.
#[test]
fn an_object_in_a_speaker_sounds_as_that_channel_of_a_programme_does() {
    let samples = noise(48_000);
    let dir = calibrated_room();
    let labels = [
        (5, c"M+090"),
        (1, c"M+030"),
        (2, c"M-030"),
        (3, c"M+000"),
        (6, c"M-090"),
        (7, c"M+135"),
        (8, c"M-135"),
        (9, c"U+045"),
        (10, c"U-045"),
        (11, c"U+135"),
        (12, c"U-135"),
    ];
    let speakers = labels.map(|(id, label)| FixedSpeaker {
        id,
        label,
        position: None,
    });
    let mut channels = labels.map(|(id, _)| (id, on(None))).to_vec();
    channels.push((4, on(None)));
    let channel = heard(
        &on_speakers(&dir, None),
        |session| {
            let configured = session.configure_elements(1, 1, &[], &[4], &speakers);
            configured.unwrap();
        },
        &channels,
        &samples,
        false,
    );
    let object = |greedy| {
        heard(
            &on_speakers(&dir, Some(ARRAYS[0])),
            |session| {
                let configured = session.configure_on_speakers(1, 1, ARRAYS[0], &[70], &[]);
                configured.unwrap();
            },
            &[(70, on(Some([-1.0, 0.0, 0.0])))],
            &samples,
            greedy,
        )
    };
    let calm = object(false);
    assert!(channel.iter().any(|sample| sample.abs() > 1e-3));
    assert_eq!(channel.len(), calm.len());
    for (index, (a, b)) in channel.iter().zip(&calm).enumerate() {
        assert!((a - b).abs() < 1e-6, "sample {index}: {a} and {b}");
    }
    // A full queue holds a frame back before it is mixed, never after.
    let hurried = object(true);
    let bits = |pcm: &[f32]| -> Vec<u32> { pcm.iter().map(|sample| sample.to_bits()).collect() };
    assert_eq!(calm.len(), hurried.len());
    assert!(bits(&calm).iter().eq(bits(&hurried).iter()));
}

#[test]
fn oversized_frames_fail_before_mixing_even_with_an_empty_queue() {
    for (name, frames) in [
        ("synthetic", INPUT_QUEUE + 1),
        ("synthetic-96k", INPUT_QUEUE / 2 + 1),
    ] {
        let mut renderer = room(None);
        renderer.room.as_mut().unwrap().manifest = fixture(name);
        let mut stream = OfflineSession::new(&renderer, 48_000).unwrap();
        let session = stream.producer();
        session
            .configure_on_speakers(1, 1, ARRAYS[0], &[7], &[])
            .unwrap();
        let states = [(7, on(Some([0., 1., 0.])))];
        let oversized = frame(frames as usize, &[], &states, &[]);
        let error = session.submit(&oversized).unwrap_err();
        assert!(error.contains("queue budget"), "{error}");
        assert!(session.mixed().all(|plane| plane.samples.is_empty()));
        assert!(session.submit(&frame(64, &[], &states, &[])).unwrap());
    }
}

/// The mix has the rate of the programme and the room has its own, so the
/// frames wait in the converter between them.
#[test]
fn a_full_queue_leaves_the_mix_as_it_is_in_a_room_with_another_rate() {
    let mut fast = room(None);
    fast.room.as_mut().unwrap().manifest = fixture("synthetic-96k");
    let samples = noise(48_000);
    let object = |greedy| {
        heard(
            &fast,
            |session| {
                let configured = session.configure_on_speakers(1, 1, ARRAYS[0], &[70], &[]);
                configured.unwrap();
            },
            &[(70, on(Some([-0.4, 0.7, 0.3])))],
            &samples,
            greedy,
        )
    };
    let (calm, hurried) = (object(false), object(true));
    assert!(calm.iter().any(|sample| sample.abs() > 1e-3));
    assert_eq!(calm.len(), hurried.len());
    let mut pairs = calm.iter().zip(&hurried);
    assert!(pairs.all(|(a, b)| a.to_bits() == b.to_bits()));
}
