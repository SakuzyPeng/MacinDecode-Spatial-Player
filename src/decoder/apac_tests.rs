#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "the synthetic fixtures have small, known channel and frame counts"
)]
use super::*;
use crate::apac::test_media::{caf, fixtures, hex};
use crate::decoder::DecoderController;
use apac_core::model::ChannelLayout;
use std::time::{Duration, Instant};

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|sample| sample.to_bits()).collect()
}

fn interleave(block: &DecodedSceneBlock, channels: usize) -> Vec<f32> {
    let mut pcm = vec![0.0; block.duration_frames() as usize * channels];
    for (id, samples) in block
        .objects()
        .iter()
        .map(|o| (o.element_id(), o.samples()))
        .chain(block.lfes().iter().map(|o| (o.element_id(), o.samples())))
    {
        for (frame, &sample) in samples.iter().enumerate() {
            pcm[frame * channels + id as usize - 1] = sample;
        }
    }
    pcm
}

fn drain(controller: &mut DecoderController, channels: usize) -> (Vec<f32>, Option<i64>) {
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut pcm = Vec::new();
    let mut first = None;
    loop {
        controller.poll();
        assert_ne!(
            controller.snapshot().phase(),
            DecodePhase::Failed,
            "{:?}",
            controller.snapshot()
        );
        while let Some(block) = controller.try_pop_scene_block() {
            first.get_or_insert(block.start_frame());
            assert_eq!(block.objects().len() + block.lfes().len(), channels);
            pcm.extend(interleave(&block, channels));
        }
        // Also check the independent background scan on these valid fixtures.
        if controller.snapshot().phase() == DecodePhase::EndOfStream
            && let Some(metrics) = controller.snapshot().metrics()
            && !metrics.is_indexing()
        {
            assert!(
                metrics.index_error().is_none(),
                "APAC index failed: {:?}",
                metrics.index_error()
            );
            return (pcm, first);
        }
        assert!(
            Instant::now() < deadline,
            "APAC worker or seek index stalled: {:?}",
            controller.snapshot()
        );
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn discrete_channel_routing_preserves_every_sample_and_both_lfes() {
    for channels in [1, 2, 6, 8, 12, 16, 24] {
        let layout =
            Layout::from_core(&ChannelLayout::discrete(channels).unwrap(), channels).unwrap();
        // An impulse unique to each channel exposes swaps and unwanted mixing.
        let pcm: Vec<_> = (0..channels * channels)
            .map(|i| {
                if i / channels == i % channels {
                    1.0
                } else {
                    0.0
                }
            })
            .collect();
        let block = layout.scene_block(48_000, 17, &pcm).unwrap();
        assert_eq!(interleave(&block, channels as usize), pcm);
        let signature = SceneSignature::from_block(&block);
        for object in block.objects() {
            let index = usize::try_from(object.element_id() - 1).unwrap();
            assert_eq!(object.channel_label, Some(layout.channels[index].name));
        }
        if channels == 24 {
            assert_eq!(signature.lfe_channel_labels, [Some("LFE2"), Some("LFE3")]);
        }
        if matches!(channels, 12 | 16 | 24) {
            let array = signature.apac_array.expect("qualified fixed speaker array");
            let labels = array.labels();
            assert_eq!(labels.len(), channels as usize);
            assert_eq!(labels[3], c"LFE1");
            if channels == 24 {
                assert_eq!(labels[9], c"LFE2");
            }
            for object in block.objects() {
                let index = usize::try_from(object.element_id() - 1).unwrap();
                assert!(!labels[index].to_bytes().starts_with(b"LFE"));
                let p = object.initial_state().unwrap().position().unwrap();
                assert_eq!(
                    Some([p.x(), p.y(), p.z()]),
                    array.layout().channels[index].destination.position()
                );
            }
        } else {
            assert!(signature.apac_array.is_none());
        }
        assert_eq!(
            block.lfes().len(),
            if channels == 24 {
                2
            } else {
                usize::from(channels >= 6)
            }
        );
        if channels == 24 {
            assert_eq!(
                block
                    .lfes()
                    .iter()
                    .map(SceneLfePcm::element_id)
                    .collect::<Vec<_>>(),
                [4, 10]
            );
            assert_eq!(block.objects().len(), 22);
        }
        if channels > 1 {
            let left = block.objects()[0]
                .initial_state()
                .unwrap()
                .position()
                .unwrap();
            assert!(left.x() < 0.0 && left.y() > 0.0);
        }
    }
    let hoa = ChannelLayout::tagged((190 << 16) | 16, 16, None);
    assert!(Layout::from_core(&hoa, 16).unwrap_err().contains("HOA"));
    let mut wrong = ChannelLayout::discrete(16).unwrap();
    wrong.tag = (128 << 16) | 16;
    assert!(Layout::from_core(&wrong, 16).is_err());
}

#[test]
fn caf_worker_matches_core_pcm_and_frame_exact_seeks_for_all_layouts() {
    let directory = tempfile::tempdir().unwrap();
    for fixture in fixtures() {
        let channels = fixture["channels"].as_u64().unwrap() as usize;
        let cookie = hex(fixture["cookie"].as_str().unwrap());
        let packet = hex(fixture["first"].as_str().unwrap());
        let mut decoder = apac_core::Decoder::from_cookie(&cookie).unwrap();
        let mut reference = Vec::new();
        for _ in 0..6 {
            reference.extend(decoder.decode_vec(&packet).unwrap());
        }
        let reference = &reference[300 * channels..reference.len() - 200 * channels];
        // A renamed CAF must still be recognized by its bytes.
        let path = directory.path().join(format!("{channels}.m4a"));
        std::fs::write(&path, caf(&cookie, &packet, 6)).unwrap();
        let media = MediaSource::new(&path);
        let opened = media.open().unwrap();
        assert_eq!(opened.codec().unwrap(), crate::media::MediaCodec::Apac);
        let report = crate::apac::inspect(Source::new(&opened, Arc::new(|| false))).unwrap();
        assert!(report.summary[0].contains("APAC"));
        assert_eq!(
            report.fields.iter().any(|(label, _)| label == "22.2 LFE"),
            channels == 24,
            "{channels} channels"
        );
        assert_eq!(report.render_text().contains("CICP_13"), channels == 24);
        let mut controller = DecoderController::new();
        controller.ensure_open(&path);
        let (actual, start) = drain(&mut controller, channels);
        assert_eq!(start, Some(0));
        assert_eq!(bits(&actual), bits(reference), "{channels} channels");
        let duration = (reference.len() / channels) as u64;
        for target in [1025, 33, duration - 1, duration, 0] {
            controller.seek(target).unwrap();
            let (actual, first) = drain(&mut controller, channels);
            assert_eq!(
                bits(&actual),
                bits(&reference[target as usize * channels..]),
                "{channels} channels at {target}"
            );
            assert_eq!(
                first,
                (target < duration).then_some(i64::try_from(target).unwrap())
            );
            assert_eq!(
                controller.snapshot().metrics().unwrap().lfe_count(),
                usize::from(channels >= 6) + usize::from(channels == 24)
            );
        }
    }
}

#[test]
fn apac_mp4_is_detected_and_decoded_and_cancellation_interrupts_input() {
    let data: serde_json::Value =
        serde_json::from_str(include_str!("../../tests/fixtures/apac-mp4.json")).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("apac.mp4");
    std::fs::write(&path, hex(data["hex"].as_str().unwrap())).unwrap();
    let opened = MediaSource::new(&path).open().unwrap();
    assert_eq!(opened.codec().unwrap(), crate::media::MediaCodec::Apac);
    assert!(Media::open(Source::new(&opened, Arc::new(|| true))).is_err());
    let media = Media::open(Source::new(&opened, Arc::new(|| false))).unwrap();
    let channels = media.track().channels as usize;
    let mut reference = Playback::open(media).unwrap();
    let mut expected = Vec::new();
    let mut buffer = vec![0.0; 1024 * channels];
    loop {
        let frames = reference.read(&mut buffer).unwrap();
        if frames == 0 {
            break;
        }
        expected.extend_from_slice(&buffer[..frames * channels]);
    }
    let mut controller = DecoderController::new();
    controller.ensure_open(&path);
    let (actual, _) = drain(&mut controller, channels);
    assert_eq!(bits(&actual), bits(&expected));
    assert_eq!(
        controller.snapshot().metrics().unwrap().container(),
        DecodeContainer::ApacMp4
    );
}

#[test]
fn seek_uses_partial_checkpoints_and_returns_exact_pcm_before_index_completion() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("partial-index.caf");
    let fixture = &fixtures()[0];
    let cookie = hex(fixture["cookie"].as_str().unwrap());
    let packet = hex(fixture["first"].as_str().unwrap());
    std::fs::write(&path, caf(&cookie, &packet, 180)).unwrap();
    let media = MediaSource::new(&path);

    let key = PlaybackKey::new(1, 0);
    let queue = SharedSceneQueue::new();
    queue.reset(key);
    let (events, _progress) = mpsc::channel();
    let mut stream = Stream::open(key, &media, &events, &queue).unwrap();
    // Give the playback only the first batch, regardless of scanner speed.
    let (batches, partial_index) = mpsc::channel();
    let index = std::mem::replace(&mut stream.index, partial_index);
    let first = index.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(!first.is_complete());
    assert!(!first.is_empty());
    batches.send(first).unwrap();

    let target = stream.playback.frames() - 137;
    let (_commands, pending) = mpsc::channel();
    assert!(matches!(
        stream.decode_from(key, target, &pending, &events, &queue),
        RunControl::Complete
    ));
    assert!(!stream.playback.index_complete());
    assert!(stream.playback.stats().restored_checkpoints > 0);
    let block = queue.try_pop(key).unwrap();
    assert_eq!(block.start_frame(), i64::try_from(target).unwrap());
    let channels = stream.layout.channels.len();
    let mut reference = apac_core::Decoder::from_cookie(&cookie).unwrap();
    for _ in 0..179 {
        reference.decode_vec(&packet).unwrap();
    }
    let last = reference.decode_vec(&packet).unwrap();
    assert_eq!(
        bits(&interleave(&block, channels)),
        bits(&last[(1024 - 200 - 137) * channels..(1024 - 200) * channels])
    );
}

#[cfg(video_export)]
#[test]
fn apac_and_fractional_rate_eac3_stay_sample_aligned_in_offline_export() {
    use crate::backend::{
        BinauralRenderer, OutputSettings,
        offline::{self, Event, Pictures, Timeline},
    };
    use crate::decoder::PlaybackSource;
    use std::path::PathBuf;
    let directory = tempfile::tempdir().unwrap();
    let apac = directory.path().join("scene.caf");
    let fixture = fixtures()
        .into_iter()
        .find(|f| f["channels"] == 12)
        .unwrap();
    std::fs::write(
        &apac,
        caf(
            &hex(fixture["cookie"].as_str().unwrap()),
            &hex(fixture["first"].as_str().unwrap()),
            8,
        ),
    )
    .unwrap();
    let settings = OutputSettings {
        sofa: crate::backend::TEST_SOFA.into(),
        binaural_renderer: BinauralRenderer::SafHrtf,
        ..Default::default()
    };
    for (path, rate) in [
        (apac, 48_000),
        (
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/openjoc/44100-2ch.ec3"),
            44_100,
        ),
    ] {
        let t = Timeline {
            start: 287,
            end: 5001,
            rate,
            fps: 120,
        };
        let mut frames = 0;
        let mut samples = 0;
        offline::walk(
            &PlaybackSource::Media(MediaSource::new(&path)),
            t,
            Some((&settings).into()),
            Pictures::Scene,
            &false.into(),
            |event| {
                match event {
                    Event::Picture(i, _) => {
                        assert_eq!(i, frames);
                        frames += 1;
                    }
                    Event::Stereo(pcm) => samples += pcm.len() / 2,
                    Event::Position(_) => {}
                }
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(
            samples as u64,
            t.at_rate(t.end, 48_000) - t.at_rate(t.start, 48_000)
        );
        assert_eq!(frames, t.frame_count());
    }
}

#[cfg(macinrender_output)]
#[test]
fn a_mix_to_speakers_names_its_channels_and_keeps_the_subwoofers() {
    use crate::decoder::SceneMetadataUpdate;
    let state = SpatialObjectState::new(true, None, Some(1.0), true);
    let update = |id| SceneMetadataUpdate::new(id, 4, 0, 2, state);
    let subwoofer = SceneLfePcm::new(2, Some(state), vec![0.5; 8]).with_channel_label("LFE");
    let source = DecodedSceneBlock::new(
        48_000,
        100,
        8,
        3,
        0,
        None,
        true,
        vec![SceneObjectPcm::new(1, Some(state), vec![0.25; 8])],
        None,
        vec![update(1), update(2)],
    )
    .with_lfes(vec![subwoofer]);
    // Left, centre and the left side, with the LFE's place left out.
    let speakers = [(0, 0.1), (2, 0.2), (4, 0.3)];
    let speakers = speakers.map(|(index, level)| (index, [level, 1.0, 0.0], vec![level; 8]));
    let layout = crate::apac::FixedLayout::SevenOneFour.layout();
    let mixed = layout.mixed_block(&source, speakers.clone().into_iter());
    assert_eq!(
        (mixed.start_frame(), mixed.duration_frames()),
        (source.start_frame(), source.duration_frames())
    );
    // Numbers that the subwoofer does not have, in the order of the layout.
    let channels = mixed.objects().iter();
    assert!(
        channels
            .clone()
            .map(SceneObjectPcm::element_id)
            .eq([1, 3, 4])
    );
    assert!(
        channels
            .clone()
            .filter_map(|c| c.channel_label)
            .eq(["L", "C", "Ls"])
    );
    for (channel, (_, place, samples)) in channels.zip(speakers) {
        let position = channel.initial_state().unwrap().position().unwrap();
        assert!(
            [position.x(), position.y(), position.z()]
                .iter()
                .zip(place)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
        assert_eq!(channel.samples(), samples);
    }
    let [lfe] = mixed.lfes() else {
        panic!("one LFE")
    };
    assert_eq!((lfe.element_id(), lfe.channel_label), (2, Some("LFE")));
    assert_eq!(lfe.samples(), source.lfes()[0].samples());
    assert_eq!(mixed.metadata_updates(), [update(2)]);
}
