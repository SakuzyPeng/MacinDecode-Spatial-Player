use super::*;
use crate::decoder::{DecodePhase, DecoderController, metadata::element_state_at};
use crate::media::{MediaCodec, MediaSource};
use std::{
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/openjoc")
        .join(name)
}

// Drain the production worker's FIFO; the callback can stop at a prefix.
fn consume(
    player: &mut DecoderController,
    mut take: impl FnMut(DecodedSceneBlock) -> bool,
) -> std::result::Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(240);
    loop {
        player.poll();
        while let Some(block) = player.try_pop_scene_block() {
            if !take(block) {
                return Ok(());
            }
        }
        match player.snapshot().phase() {
            DecodePhase::Failed => {
                return Err(player.snapshot().detail().unwrap_or_default().to_owned());
            }
            DecodePhase::EndOfStream if player.scene_reader().is_end_of_stream() => return Ok(()),
            _ => {}
        }
        assert!(
            Instant::now() < deadline,
            "decode timed out: {:?}",
            player.snapshot()
        );
        thread::sleep(Duration::from_millis(1));
    }
}

fn wait_seekable(player: &mut DecoderController, target: u64) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !player
        .snapshot()
        .metrics()
        .is_some_and(|m| m.can_seek_to(target))
    {
        player.poll();
        assert!(
            Instant::now() < deadline,
            "seek unavailable: {:?}",
            player.snapshot()
        );
        thread::sleep(Duration::from_millis(1));
    }
}

fn assert_same_block(block: &DecodedSceneBlock, reference: &DecodedSceneBlock) {
    assert_eq!(block.start_frame(), reference.start_frame());
    assert_eq!(block.sample_rate(), reference.sample_rate());
    assert_eq!(block.duration_frames(), reference.duration_frames());
    assert_eq!(block.metadata_updates(), reference.metadata_updates());
    assert_eq!(block.objects().len(), reference.objects().len());
    assert_eq!(block.lfes().len(), reference.lfes().len());
    for (a, b) in block.objects().iter().zip(reference.objects()) {
        assert_eq!(a.element_id(), b.element_id());
        assert_eq!(a.initial_state(), b.initial_state());
        assert_eq!(a.samples(), b.samples());
    }
    for (a, b) in block.lfes().iter().zip(reference.lfes()) {
        assert_eq!(a.element_id(), b.element_id());
        assert_eq!(a.initial_state(), b.initial_state());
        assert_eq!(a.samples(), b.samples());
    }
}

fn check_seek(player: &mut DecoderController, reference: &DecodedSceneBlock, target: u64) {
    wait_seekable(player, target);
    let epoch = player.playback_epoch();
    player.seek(target).unwrap();
    assert!(player.playback_epoch() > epoch);
    let mut seen = false;
    consume(player, |block| {
        assert_same_block(&block, reference);
        seen = true;
        false
    })
    .unwrap();
    assert!(seen);
}

fn compare_suffix(
    player: &mut DecoderController,
    reference: &[DecodedSceneBlock],
    target: u64,
) -> u64 {
    let mut expected = reference.iter().filter(|b| {
        b.start_frame() + i64::from(b.duration_frames()) > i64::try_from(target).unwrap()
    });
    consume(player, |block| {
        assert_same_block(&block, expected.next().expect("extra PCM after seek"));
        true
    })
    .unwrap();
    assert!(expected.next().is_none(), "incomplete PCM after seek");
    let metrics = player.snapshot().metrics().unwrap();
    assert_eq!(metrics.target_frame(), target);
    metrics.decoded_access_units()
}

#[test]
fn joc_seeks_restore_sparse_matrices_and_crossing_ramps_or_use_local_preroll() {
    let path = fixture("seek-history.ec3");
    let mut linear = DecoderController::new();
    linear.ensure_open(&path);
    let mut reference = Vec::new();
    consume(&mut linear, |block| {
        reference.push(block);
        true
    })
    .unwrap();
    assert_eq!(reference.len(), 96);
    let au = input::AU_SAMPLES;
    assert!(
        reference[72]
            .objects()
            .iter()
            .any(|o| o.samples().iter().any(|&s| s != 0.0))
    );

    let mut cold = DecoderController::new();
    cold.ensure_open(&path);
    let target = 94 * au + 11;
    wait_seekable(&mut cold, target);
    cold.seek(72 * au).unwrap();
    cold.seek(target).unwrap();
    // Even with an empty cache the final full-refresh interval is directly seekable.
    assert!(compare_suffix(&mut cold, &reference, target) <= 5);

    for target in [72 * au + 101, 86 * au + 793] {
        linear.seek(target).unwrap();
        // The checkpoint at AU 64 carries state older than the local preroll.
        let decoded = compare_suffix(&mut linear, &reference, target);
        assert!(decoded < 48, "replayed {decoded} AUs");
    }
    // A safe start may be followed immediately by frames that inherit matrices.
    let target = 5 * au + 17;
    check_seek(&mut linear, &reference[5], target);
    let end = 96 * au;
    linear.seek(end).unwrap();
    assert_eq!(compare_suffix(&mut linear, &reference, end), 0);
    assert!(
        linear
            .snapshot()
            .metrics()
            .unwrap()
            .scene_signature()
            .is_some()
    );
    check_seek(&mut linear, &reference[86], 86 * au);
}

#[test]
fn channel_seeks_use_raw_byte_offsets_and_edited_mp4_presentation_times() {
    let temp = tempfile::tempdir().unwrap();
    let raw = temp.path().join("variable-size.ec3");
    let stereo = std::fs::read(fixture("48000-2ch.ec3")).unwrap();
    let mut sequence = std::fs::read(fixture("non-joc-addbsi.ec3")).unwrap();
    sequence.extend(stereo);
    std::fs::write(&raw, sequence.repeat(12)).unwrap();

    let mp4 = temp.path().join("primed.m4a");
    let mut bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/audio/atmos-assist-source.m4a"),
    )
    .unwrap();
    for (tag, offset) in [(b"elst", 12), (b"tkhd", 24), (b"mvhd", 20)] {
        let pos = bytes.windows(4).position(|b| b == tag).unwrap() + offset;
        bytes[pos..pos + 4].copy_from_slice(&3_200_u32.to_be_bytes());
    }
    let media_time = bytes.windows(4).position(|b| b == b"elst").unwrap() + 16;
    bytes[media_time..media_time + 4].copy_from_slice(&48_017_u32.to_be_bytes());
    std::fs::write(&mp4, bytes).unwrap();

    for (path, target) in [
        (raw, 106 * input::AU_SAMPLES + 51),
        (mp4, 3_200 * 48 - 2_000),
    ] {
        let mut player = DecoderController::new();
        player.ensure_open(&path);
        let mut tail = Vec::new();
        consume(&mut player, |b| {
            if b.start_frame() + i64::from(b.duration_frames()) > i64::try_from(target).unwrap() {
                tail.push(b);
            }
            true
        })
        .unwrap();
        assert!(!tail.is_empty());
        wait_seekable(&mut player, target);
        player.seek(target).unwrap();
        assert!(compare_suffix(&mut player, &tail, target) <= 4);
    }
}

#[test]
fn ordinary_pcm_keeps_sample_rate_speaker_identity_and_level() {
    for (name, rate, frequencies) in [
        ("32000-2ch.ec3", 32000, &[311, 719][..]),
        ("44100-2ch.ec3", 44100, &[311, 719][..]),
        ("48000-2ch.ec3", 48000, &[311, 719][..]),
        // Scene object order is L R C Ls Rs; LFE is carried separately.
        ("48000-6ch.ec3", 48000, &[311, 467, 719, 997, 1297, 59][..]),
    ] {
        let path = fixture(name);
        let mut player = DecoderController::new();
        player.ensure_open(&path);
        let mut signals = vec![Vec::new(); frequencies.len()];
        consume(&mut player, |block| {
            assert_eq!(block.sample_rate(), rate);
            assert_eq!(block.objects().len() + block.lfes().len(), signals.len());
            assert!(
                block.objects()[0]
                    .initial_state()
                    .unwrap()
                    .position()
                    .unwrap()
                    .x()
                    < 0.0
            );
            assert!(
                block.objects()[1]
                    .initial_state()
                    .unwrap()
                    .position()
                    .unwrap()
                    .x()
                    > 0.0
            );
            for (dst, src) in signals.iter_mut().zip(
                block
                    .objects()
                    .iter()
                    .map(crate::decoder::SceneObjectPcm::samples)
                    .chain(
                        block
                            .lfes()
                            .iter()
                            .map(crate::decoder::SceneLfePcm::samples),
                    ),
            ) {
                dst.extend_from_slice(src);
            }
            true
        })
        .unwrap();
        assert!(
            player
                .snapshot()
                .metrics()
                .unwrap()
                .openjoc_mode()
                .unwrap()
                .starts_with("E-AC-3 channels")
        );
        for (wave, &frequency) in signals.iter().zip(frequencies) {
            let segment = &wave[1536..wave.len() - 1536];
            let (mut re, mut im) = (0.0, 0.0);
            for (index, &value) in segment.iter().enumerate() {
                let phase = std::f64::consts::TAU
                    * f64::from(frequency)
                    * f64::from(u32::try_from(index).unwrap())
                    / f64::from(rate);
                re += f64::from(value) * phase.cos();
                im += f64::from(value) * phase.sin();
            }
            let amplitude = 2.0 * re.hypot(im) / f64::from(u32::try_from(segment.len()).unwrap());
            // The 44.1 kHz control signals dialnorm -25. All four have the same source level.
            assert!(
                (amplitude - 0.05).abs() < 0.004,
                "{name} {frequency} Hz: {amplitude}"
            );
        }
    }
}

#[test]
fn dialnorm_and_line_drc_leave_channels_and_compatibility_pcm_unchanged() {
    let source = MediaSource::new(&fixture("48000-6ch.ec3")).open().unwrap();
    let input = Input::new(source).unwrap();
    let (plain, _) = input.cursor().unwrap().next(0).unwrap().unwrap();
    let mut tagged = plain.clone();
    // First 5.1 syncframe: dialnorm -14, block 0 dynrng 0xe0 (half gain).
    // The presence bit is byte-aligned. Consume one byte of stuffing and update CRC.
    let bytes = &mut tagged.bytes;
    assert_eq!(bytes.len(), 1792);
    assert_eq!(&bytes[5..7], &[0x87, 0xc0]);
    assert_eq!(bytes[18], 0x1f);
    bytes[5..7].copy_from_slice(&[0x83, 0x80]);
    bytes.copy_within(18..1789, 19);
    bytes[18] = 0xf0;
    bytes[1790..].copy_from_slice(&[0xd3, 0x22]);

    // A JOC hint with no object payload selects the independent I0 fallback.
    for (hint, mode) in [(false, Mode::Channels), (true, Mode::Compatibility)] {
        let (mut reference, _, original) = Engine::start(&plain, 0, hint).unwrap();
        let (mut engine, info, actual) = Engine::start(&tagged, 0, hint).unwrap();
        assert_eq!(info.mode, mode);
        assert_same_block(&actual[0], &original[0]);
        let next = engine.decode(&tagged, 1536).unwrap();
        let expected = reference.decode(&plain, 1536).unwrap();
        assert_same_block(&next[0], &expected[0]);
    }
}

#[test]
fn bound_synthetic_joc_drains_the_qmf_tail_and_seeks_sample_exactly() {
    let path = fixture("idx2.ec3");
    let input = Input::new(MediaSource::new(&path).open().unwrap()).unwrap();
    let mut cursor = input.cursor().unwrap();
    let mut expected = 0;
    while let Some((au, _)) = cursor.next(expected).unwrap() {
        expected += u64::from(au.unit.samples);
    }
    let mut player = DecoderController::new();
    player.ensure_open(&path);
    let mut last = None;
    let mut end = 0;
    consume(&mut player, |block| {
        assert_eq!(block.start_frame(), end);
        assert_eq!(block.objects().len(), 15);
        assert_eq!(block.lfes().len(), 1);
        assert!(!block.metadata_updates().is_empty());
        end += i64::from(block.duration_frames());
        last = Some(block);
        true
    })
    .unwrap();
    assert_eq!(u64::try_from(end).unwrap(), expected);
    assert!(
        player
            .snapshot()
            .metrics()
            .unwrap()
            .openjoc_mode()
            .unwrap()
            .starts_with("JOC objects")
    );
    check_seek(&mut player, &last.unwrap(), expected - 1);
}

#[test]
fn legacy_joc_plays_emdf_split_across_adjacent_skip_fields() {
    let path = fixture("split-skip-joc.ec3");
    let input = Input::new(MediaSource::new(&path).open().unwrap()).unwrap();
    let mut cursor = input.cursor().unwrap();
    cursor.next(0).unwrap().unwrap();
    let (split, pts) = cursor.next(input::AU_SAMPLES).unwrap().unwrap();
    let (_, info, _) = Engine::start(&split, pts, cursor.joc_hint()).unwrap();
    assert_eq!(info.mode, Mode::Objects);

    let mut player = DecoderController::new();
    player.ensure_open(&path);
    let mut blocks = Vec::new();
    consume(&mut player, |block| {
        blocks.push(block);
        true
    })
    .unwrap();
    let [first, second] = &blocks[..] else {
        panic!("expected two complete object frames");
    };
    for (block, start) in [(first, 0), (second, 1536)] {
        assert_eq!(
            (block.start_frame(), block.duration_frames()),
            (start, 1536)
        );
        assert_eq!((block.objects().len(), block.lfes().len()), (15, 1));
    }
    check_seek(&mut player, second, input::AU_SAMPLES);
}

#[test]
fn legacy_flat7_schedules_offset_updates_across_frames_and_seeks() {
    let path = fixture("offset-flat7.ec3");
    let report = inspect(MediaSource::new(&path).open().unwrap()).unwrap();
    assert!(report.render_text().contains(RELAXED_BINDING));
    let mut player = DecoderController::new();
    player.ensure_open(&path);
    let mut blocks = Vec::new();
    consume(&mut player, |block| {
        blocks.push(block);
        true
    })
    .unwrap();
    assert_eq!(blocks.len(), 3);
    // The opening updates at 0 and 512 gain the outer offset of 1312.
    // The next AU's update at 523 lands in the third block of output.
    for (block, expected) in blocks.iter().zip([1312, 288, 299]) {
        assert_eq!(block.objects().len(), 15);
        assert_eq!(block.lfes().len(), 1);
        let offsets: Vec<_> = block
            .metadata_updates()
            .iter()
            .filter(|update| update.offset_frames() != 0)
            .map(|update| update.offset_frames())
            .collect();
        assert_eq!(offsets, [expected; 16]);
    }
    check_seek(&mut player, &blocks[2], 2 * input::AU_SAMPLES + 299);
}

#[test]
fn flat7_object_pcm_ignores_dialnorm_and_keeps_headroom_through_tail_flush() {
    let mut player = DecoderController::new();
    player.ensure_open(&fixture("flat7-headroom.ec3"));
    let mut blocks = 0;
    consume(&mut player, |block| {
        assert_eq!(block.objects().len(), 15);
        assert_eq!(block.duration_frames(), 1536);
        // The same tone reaches this window via lookahead in the first AU
        // and the QMF tail in the second. Dialnorm -19 would lower it to 0.797.
        let peak = block
            .objects()
            .iter()
            .flat_map(|object| &object.samples()[768..1024])
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        assert!((3.15..3.20).contains(&peak), "AU {blocks} peak {peak}");
        blocks += 1;
        true
    })
    .unwrap();
    assert_eq!(blocks, 2);
}

#[test]
fn warp3_refusal_distinguishes_an_explicit_zero_alternate_id_from_an_absent_id() {
    let path = fixture("warp3-alternate-id.ec3");
    let report = inspect(MediaSource::new(&path).open().unwrap()).unwrap();
    assert_eq!(report.summary[2], "JOC compatibility 5.1");
    let fields: std::collections::HashMap<_, _> = report.fields.into_iter().collect();
    assert_eq!(
        fields["Binding refused because"],
        "Opaque warp=3 trim must omit alternate_data_id"
    );
    assert_eq!(
        fields["OAMD elements"],
        "1: objects, alternate_data_id=0; 2: opaque trim, warp=3, alternate_data_id=0"
    );
}

#[test]
fn a_later_row_binding_failure_does_not_report_a_carrier_refusal() {
    let path = fixture("warp3-no-oamd-lfe.ec3");
    let report = inspect(MediaSource::new(&path).open().unwrap()).unwrap();
    assert_eq!(report.summary[2], "JOC compatibility 5.1");
    let fields: std::collections::HashMap<_, _> = report.fields.into_iter().collect();
    assert_eq!(
        fields["I0 compatibility playback"],
        "OpenJOC could not bind the reconstructed rows to OAMD objects"
    );
    assert!(!fields.contains_key("Binding refused because"));
    assert!(!fields.contains_key("OAMD elements"));
}

#[test]
fn unbound_bed_plays_the_full_i0_presentation() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/audio/atmos-assist-source.m4a");
    let source = MediaSource::new(&path).open().unwrap();
    assert_eq!(source.codec().unwrap(), MediaCodec::Eac3);
    let report = inspect(source).unwrap();
    assert!(report.render_text().contains("JOC compatibility 5.1"));
    // 0.23 recognizes the legacy bed syntax. The carrier still has no
    // admitted object binding, so it must take the independent I0 path.
    assert!(report.fields.iter().any(|(field, reason)| {
        field == "I0 compatibility playback"
            && reason == "OpenJOC does not admit object binding for this carrier profile"
    }));
    // The report says what the carrier looked like, enough to describe it upstream.
    for (name, expected) in [
        (
            "Binding refused because",
            "OAMD elements are not exactly one object element and one opaque warp=3 trim element",
        ),
        ("OAMD elements", "1: objects; 2: trim, warp None"),
        ("OAMD objects", "12 bed or ISF, 0 dynamic"),
        (
            "OAMD strict parse",
            "OAMD object count mismatch: declared 12, described 0",
        ),
        ("OAMD sample offset", "None"),
    ] {
        let value = report.fields.iter().find(|(field, _)| field == name);
        assert_eq!(value.map(|(_, value)| value.as_str()), Some(expected));
    }
    assert!(report.fields.iter().any(|(field, value)| {
        field == "JOC carrier deviations" && value.contains("JOC codecdatae=0 (ETSI 1)")
    }));
    let mut player = DecoderController::new();
    player.ensure_open(&path);
    let mut end = 0;
    let mut channel_energy = [0.0_f64; 5];
    consume(&mut player, |block| {
        assert_eq!(block.start_frame(), end);
        assert_eq!(block.objects().len(), 5);
        assert_eq!(block.lfes().len(), 1);
        end += i64::from(block.duration_frames());
        for (energy, object) in channel_energy.iter_mut().zip(block.objects()) {
            *energy += object
                .samples()
                .iter()
                .map(|&s| f64::from(s).powi(2))
                .sum::<f64>();
        }
        true
    })
    .unwrap();
    assert_eq!(end, 1_440_768);
    // Whole-track RMS of the independent FFmpeg decode, in Scene speaker order.
    for (energy, expected) in channel_energy
        .into_iter()
        .zip([0.009_903, 0.008_567, 0.006_501, 0.011_313, 0.010_402])
    {
        let rms = (energy / 1_440_768.0).sqrt();
        assert!((rms - expected).abs() < 0.000_05, "{rms} vs {expected}");
    }
}

#[cfg(macinrender_output)]
#[test]
fn room_surround_override_targets_only_the_decoded_eac3_bed() {
    use crate::backend::{RoomChannelOverride, RoomLevels};
    use crate::decoder::SceneSignature;

    let mut levels = RoomLevels::default();
    let mut surround = RoomChannelOverride::default();
    surround.early.muted = true;
    levels.set_channel("M+110", surround);

    let mut player = DecoderController::new();
    player.ensure_open(&fixture("48000-6ch.ec3"));
    consume(&mut player, |block| {
        let signature = SceneSignature::from_block(&block);
        let levels = levels.source_levels_json(&signature.bed_speakers).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&levels).unwrap(),
            serde_json::json!([{"id": 4, "early_gain": 0.0, "late_send_gain": 1.0}])
        );
        false
    })
    .unwrap();

    let dynamic = crate::decoder::demo::DemoProgram::new(48_000).block_at(0);
    let signature = SceneSignature::from_block(&dynamic);
    assert!(signature.object_element_ids().contains(&4));
    assert!(levels.source_levels_json(&signature.bed_speakers).is_none());
}

#[test]
fn ordinary_addbsi_preserves_the_channel_pcm() {
    let mut player = DecoderController::new();
    let mut first_block = |name| {
        player.ensure_open(&fixture(name));
        let mut first = None;
        consume(&mut player, |block| {
            first.get_or_insert(block);
            true
        })
        .unwrap();
        first.unwrap()
    };
    let original = first_block("48000-2ch.ec3");
    let extended = first_block("non-joc-addbsi.ec3");
    assert_eq!(original.objects().len(), extended.objects().len());
    for (a, b) in original.objects().iter().zip(extended.objects()) {
        assert_eq!(a.element_id(), b.element_id());
        assert_eq!(a.initial_state(), b.initial_state());
        assert_eq!(a.samples(), b.samples());
    }
    assert_eq!(
        player.snapshot().metrics().unwrap().openjoc_mode(),
        Some("E-AC-3 channels · 2.0")
    );
}

#[test]
fn room_to_screen_transition_keeps_objects_and_replays_their_positions() {
    let mut player = DecoderController::new();
    player.ensure_open(&fixture("screen-transition.ec3"));
    let mut blocks = Vec::new();
    consume(&mut player, |block| {
        blocks.push(block);
        true
    })
    .unwrap();
    let [room, screen] = &blocks[..] else {
        panic!("expected two object frames")
    };
    let state = |block: &DecodedSceneBlock| {
        let object = block
            .objects()
            .iter()
            .find(|object| object.element_id() == 1)
            .unwrap();
        element_state_at(block, 1, object.initial_state(), 0).unwrap()
    };
    assert!(!state(room).screen_reference());
    assert!(state(screen).screen_reference());
    let (a, b) = (
        state(room).position().unwrap(),
        state(screen).position().unwrap(),
    );
    assert!(a.x() < b.x() && b.x() < 0.0);
    assert!((a.y() - b.y()).abs() < 1e-6);
    assert!(a.z() > b.z() && b.z() > 0.0);
    check_seek(&mut player, screen, 1536);
}

#[test]
fn channel_mp4_edit_ends_before_the_next_packet_is_read() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/audio/atmos-assist-source.m4a");
    let mut bytes = std::fs::read(path).unwrap();
    // The seed has one version-0 edit, a 1 kHz movie clock and 1536-byte AUs.
    for (tag, offset) in [(b"elst", 12), (b"tkhd", 24), (b"mvhd", 20)] {
        let pos = bytes.windows(4).position(|b| b == tag).unwrap() + offset;
        assert_eq!(bytes[pos..pos + 4], 30_016_u32.to_be_bytes());
        bytes[pos..pos + 4].copy_from_slice(&32_u32.to_be_bytes());
    }
    let second = bytes.windows(4).position(|b| b == b"mdat").unwrap() + 4 + 1536;
    assert_eq!(bytes[second..second + 2], [0x0b, 0x77]);
    bytes[second..second + 2].fill(0);
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("first-au.m4a");
    std::fs::write(&path, bytes).unwrap();
    let mut player = DecoderController::new();
    player.ensure_open(&path);
    let mut frames = 0;
    consume(&mut player, |block| {
        frames += block.duration_frames();
        true
    })
    .unwrap();
    assert_eq!(frames, 1536);
    assert_eq!(
        player.snapshot().metrics().unwrap().decoded_access_units(),
        1
    );
}

// A local, media-free manifest drives the same controller used by the UI.
// Each row supplies path, expected mode, and either an AU limit, expected EOS
// length, or a failure substring. A seek compares PCM and metadata on replay.
#[test]
#[ignore = "set MACINDECODE_OPENJOC_CASES and MACINDECODE_OPENJOC_RESULTS to qualify local media"]
fn qualify_local_media() {
    use serde_json::{Value, json};
    let manifest = std::fs::read(std::env::var_os("MACINDECODE_OPENJOC_CASES").unwrap()).unwrap();
    let cases: Vec<Value> = serde_json::from_slice(&manifest).unwrap();
    let mut results = Vec::new();
    for case in cases {
        let path = Path::new(case["path"].as_str().unwrap());
        let expected = case["mode"].as_str().unwrap();
        let mut player = DecoderController::new();
        let mut label = String::new();
        let mut blocks = 0;
        let mut first = None;
        let mut end = 0;
        let mut reference = None;
        let target = case["seek"].as_u64();
        let report = inspect(MediaSource::new(path).open().unwrap());
        if let Ok(report) = &report {
            label.clone_from(&report.summary[2]);
        }
        player.ensure_open(path);
        let result = consume(&mut player, |block| {
            if label == "JOC compatibility 5.1" {
                assert_eq!((block.objects().len(), block.lfes().len()), (5, 1));
                assert!(block.metadata_updates().is_empty());
            }
            blocks += 1;
            first.get_or_insert(block.start_frame());
            end = block.start_frame() + i64::from(block.duration_frames());
            if let Some(t) = target.and_then(|n| i64::try_from(n).ok())
                && t >= block.start_frame()
                && t < end
            {
                reference = Some(block);
            }
            case["limit"].as_u64().is_none_or(|n| blocks < n)
        });
        player.poll();
        let error = result.err();
        let actual_mode = player
            .snapshot()
            .metrics()
            .and_then(crate::decoder::DecodeMetrics::openjoc_mode);
        let playback_matches = actual_mode.map_or_else(
            || error.as_ref().is_some_and(|e| e.contains(&label)),
            |m| m == label,
        );
        let mut ok = playback_matches
            && label.starts_with(expected)
            && blocks > 0
            && match case["failure"].as_str() {
                Some(want) => error.as_deref().is_some_and(|e| e.contains(want)),
                None => error.is_none(),
            };
        if let Some(want) = case["end"].as_i64() {
            ok &= end == want;
        }
        if let Some(want) = case["limit"].as_u64() {
            ok &= blocks == want;
        }
        if let (Some(target), Some(reference)) = (target, reference.as_ref())
            && ok
        {
            check_seek(&mut player, reference, target);
        } else if target.is_some() {
            ok = false;
        }
        let row = json!({"case":case,"mode":label,"report":report.map(|r|r.fields),"error":error,"blocks":blocks,"first":first,"end":end,"pass":ok});
        if !ok {
            eprintln!("{row}");
        }
        results.push(row);
    }
    std::fs::write(
        std::env::var_os("MACINDECODE_OPENJOC_RESULTS").unwrap(),
        serde_json::to_vec_pretty(&results).unwrap(),
    )
    .unwrap();
    assert!(results.iter().all(|v| v["pass"] == true));
}

#[test]
fn a_joc_sequence_reset_flushes_the_preceding_epoch() {
    let au = std::fs::read(fixture("idx2.ec3")).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let joined = temp.path().join("joined.ec3");
    std::fs::write(&joined, au.repeat(2)).unwrap();
    let mut player = DecoderController::new();
    player.ensure_open(&joined);
    let mut position = 0_i64;
    consume(&mut player, |block| {
        assert_eq!(block.start_frame(), position);
        assert_eq!(block.objects().len(), 15);
        position += i64::from(block.duration_frames());
        true
    })
    .unwrap();
    let frames = openjoc_eac3::index_syncframes(&au).unwrap();
    let expected: i64 = openjoc_eac3::group_access_units(&frames)
        .unwrap()
        .iter()
        .map(|au| i64::from(au.samples))
        .sum();
    assert_eq!(position, 2 * expected);
}

#[test]
fn mp4_empty_edit_and_priming_select_the_same_object_pcm_and_state_as_raw() {
    for (raw, mp4, needed_aus) in [
        ("idx2.ec3", "edited-joc.m4a", 1),
        ("screen-transition.ec3", "edited-screen-joc.m4a", 2),
    ] {
        let mut player = DecoderController::new();
        player.ensure_open(&fixture(raw));
        let mut original = None;
        consume(&mut player, |block| {
            original = Some(block);
            false
        })
        .unwrap();
        let original = original.unwrap();
        player.ensure_open(&fixture(mp4));
        let mut count = 0;
        consume(&mut player, |block| {
            count += 1;
            assert_eq!((block.start_frame(), block.duration_frames()), (96, 1000));
            for (object, raw) in block.objects().iter().zip(original.objects()) {
                assert_eq!(object.element_id(), raw.element_id());
                assert_eq!(object.samples(), &raw.samples()[200..1200]);
                assert_eq!(
                    element_state_at(&block, object.element_id(), object.initial_state(), 0),
                    element_state_at(&original, raw.element_id(), raw.initial_state(), 200)
                );
            }
            assert_eq!(
                block.lfes()[0].samples(),
                &original.lfes()[0].samples()[200..1200]
            );
            true
        })
        .unwrap();
        assert_eq!(count, 1);
        let metrics = player.snapshot().metrics().unwrap();
        assert_eq!(metrics.duration_frames(), Some(1096));
        assert_eq!(metrics.decoded_access_units(), needed_aus);
    }
}
