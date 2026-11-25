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

fn check_seek(player: &mut DecoderController, reference: &DecodedSceneBlock, target: u64) {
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
    let epoch = player.playback_epoch();
    player.seek(target).unwrap();
    assert!(player.playback_epoch() > epoch);
    let mut seen = false;
    consume(player, |block| {
        assert_eq!(block.start_frame(), reference.start_frame());
        assert_eq!(block.duration_frames(), reference.duration_frames());
        assert_eq!(block.metadata_updates(), reference.metadata_updates());
        assert_eq!(block.objects().len(), reference.objects().len());
        assert_eq!(block.lfes().len(), reference.lfes().len());
        let offset = u32::try_from(i64::try_from(target).unwrap() - block.start_frame()).unwrap();
        for (a, b) in block.objects().iter().zip(reference.objects()) {
            assert_eq!(a.element_id(), b.element_id());
            assert_eq!(a.samples(), b.samples());
            assert_eq!(
                element_state_at(&block, a.element_id(), a.initial_state(), offset),
                element_state_at(reference, b.element_id(), b.initial_state(), offset)
            );
        }
        for (a, b) in block.lfes().iter().zip(reference.lfes()) {
            assert_eq!(a.initial_state(), b.initial_state());
            assert_eq!(a.samples(), b.samples());
        }
        seen = true;
        false
    })
    .unwrap();
    assert!(seen);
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
            let level = if rate == 44_100 {
                0.05 * 10.0_f64.powf(-6.0 / 20.0)
            } else {
                0.05
            };
            assert!(
                (amplitude - level).abs() < 0.004,
                "{name} {frequency} Hz: {amplitude}"
            );
        }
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
fn unbound_bed_uses_i0_in_the_mp4_reader_and_inspector() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/audio/atmos-assist-source.m4a");
    let source = MediaSource::new(&path).open().unwrap();
    assert_eq!(source.codec().unwrap(), MediaCodec::Eac3);
    let report = inspect(source).unwrap();
    assert!(report.render_text().contains("JOC compatibility 5.1"));
    assert!(report.render_text().contains("declared 12"));
    let mut player = DecoderController::new();
    player.ensure_open(&path);
    consume(&mut player, |block| {
        assert_eq!(block.objects().len(), 5);
        assert_eq!(block.lfes().len(), 1);
        false
    })
    .unwrap();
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
    let mut player = DecoderController::new();
    player.ensure_open(&fixture("idx2.ec3"));
    let mut original = None;
    consume(&mut player, |block| {
        original = Some(block);
        false
    })
    .unwrap();
    let original = original.unwrap();
    player.ensure_open(&fixture("edited-joc.m4a"));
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
    assert_eq!(
        player.snapshot().metrics().unwrap().duration_frames(),
        Some(1096)
    );
}
