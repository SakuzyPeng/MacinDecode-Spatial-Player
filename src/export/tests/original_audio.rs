use super::*;
use config::{AudioMode, AudioTrack};

fn probe(path: &Path, options: &[&str]) -> serde_json::Value {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-show_streams", "-of", "json"])
        .args(options)
        .arg(path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn full_track_job(source: &Path, total: u64, gpu: Gpu) -> Request {
    Request {
        #[cfg(feature = "master-export")]
        master: None,
        source: PlaybackSource::Media(crate::media::MediaSource::new(source)),
        timeline: Timeline {
            start: 0,
            end: total,
            rate: 48_000,
            fps: 30,
        },
        full_length: Some(total),
        stage: Stage::default(),
        settings: Config {
            size: [256, 144],
            fps: 30,
            hdr: true,
            normalize: true,
            audio_mode: AudioMode::Dual,
            first_audio: AudioTrack::Original,
            default_audio: AudioTrack::Binaural,
            ..Config::default()
        },
        audio: OutputSettings {
            sofa: crate::backend::TEST_SOFA.into(),
            binaural_renderer: crate::backend::BinauralRenderer::SafHrtf,
            ..Default::default()
        },
        output: source.with_file_name("双轨.mp4"),
        replace: true,
        gpu,
    }
}

#[cfg(feature = "openjoc")]
#[test]
#[ignore = "requires a GPU, HEVC Main 10, ProRes, ffmpeg and ffprobe"]
fn full_track_exports_roundtrip_spatial_audio_and_reject_clips() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("空间 原曲.ec3");
    let joc = include_bytes!("../../../tests/fixtures/openjoc/seek-history.ec3");
    std::fs::write(&source, joc).unwrap();
    let total = 96 * 1536;
    let mut job = full_track_job(&source, total, gpu());
    let stop = Arc::new(AtomicBool::new(false));
    for (prores, mode) in [(false, AudioMode::Dual), (true, AudioMode::Original)] {
        job.settings.prores = prores;
        job.settings.audio_mode = mode;
        job.output.set_extension(if prores { "mov" } else { "mp4" });
        run(&job, &stop, |_| {}).unwrap();
        let doc = probe(&job.output, &[]);
        let streams = doc["streams"].as_array().unwrap();
        assert_eq!(streams[1]["codec_tag_string"], "ec-3");
        assert_eq!(streams[1]["duration"], "3.072000");
        if mode == AudioMode::Dual {
            assert_eq!(streams.len(), 3);
            assert_eq!(streams[2]["codec_name"], "aac");
            assert_eq!(streams[2]["disposition"]["default"], 1);
            assert_eq!(streams[2]["duration"], streams[1]["duration"]);
        } else {
            assert_eq!(streams.len(), 2);
            assert_eq!(streams[1]["disposition"]["default"], 1);
        }
        let data = Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&job.output)
            .args(["-map", "0:a:0", "-c", "copy", "-f", "data", "-"])
            .output()
            .unwrap();
        assert_eq!(data.stdout.as_slice(), joc);
        let exported = crate::media::MediaSource::new(&job.output);
        assert_eq!(
            exported.open().unwrap().codec().unwrap(),
            crate::media::MediaCodec::Eac3
        );
    }
    let before = std::fs::read(&job.output).unwrap();
    job.full_length = None;
    assert!(run(&job, &stop, |_| {}).unwrap_err().contains("Full"));
    assert_eq!(std::fs::read(&job.output).unwrap(), before);
}

#[test]
#[ignore = "requires a GPU, HEVC Main 10 and ffprobe"]
fn full_track_apac_preserves_packets_cookie_and_priming_from_caf_and_mp4() {
    use crate::apac::test_media::{caf, fixtures, hex};
    let gpu = gpu();
    let dir = tempfile::tempdir().unwrap();
    let fixture = fixtures()
        .into_iter()
        .find(|f| f["channels"] == 12)
        .unwrap();
    let cookie = hex(fixture["cookie"].as_str().unwrap());
    let packet = hex(fixture["first"].as_str().unwrap());
    let mp4: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/apac-mp4.json")).unwrap();
    for (name, bytes) in [
        ("test.caf", caf(&cookie, &packet, 6)),
        ("test.m4a", hex(mp4["hex"].as_str().unwrap())),
    ] {
        let source = dir.path().join(name);
        std::fs::write(&source, &bytes).unwrap();
        let mut job = full_track_job(&source, 5644, gpu.clone());
        job.settings.hdr = false;
        job.settings.normalize = false;
        job.settings.first_audio = AudioTrack::Binaural;
        job.settings.default_audio = AudioTrack::Original;
        run(&job, &Arc::new(AtomicBool::new(false)), |_| {}).unwrap();
        let output = std::fs::read(&job.output).unwrap();
        let doc = probe(&job.output, &["-select_streams", "a:1", "-show_packets"]);
        let original = &doc["streams"][0];
        assert_eq!(original["codec_tag_string"], "apac");
        assert_eq!(original["disposition"]["default"], 1);
        assert_eq!(original["duration_ts"], 5644);
        let packets = doc["packets"].as_array().unwrap();
        assert_eq!(packets.len(), 6);
        assert_eq!(packets[0]["pts"], -300);
        let dapa = bytes.windows(4).position(|w| w == b"dapa").unwrap() - 4;
        let length = u32::from_be_bytes(bytes[dapa..dapa + 4].try_into().unwrap()) as usize;
        assert!(
            output
                .windows(length)
                .any(|w| w == &bytes[dapa..dapa + length])
        );
        let mut payload = vec![];
        for p in packets {
            let index = |k: &str| p[k].as_str().unwrap().parse::<usize>().unwrap();
            payload.extend_from_slice(&output[index("pos")..][..index("size")]);
        }
        assert!(bytes.windows(payload.len()).any(|w| w == payload));
    }
}

#[cfg(feature = "openjoc")]
#[test]
#[ignore = "requires a GPU, HEVC Main 10 and ffprobe"]
fn full_track_dual_preserves_edits_and_mixed_sample_clocks() {
    let gpu = gpu();
    let dir = tempfile::tempdir().unwrap();
    for (name, total, rate, start) in [
        ("edited-screen-joc.m4a", 1096, 48000, "0.002000"),
        ("44100-2ch.ec3", 12288, 44100, "0.000000"),
    ] {
        let source = dir.path().join(name);
        std::fs::copy(Path::new("tests/fixtures/openjoc").join(name), &source).unwrap();
        let mut job = full_track_job(&source, total, gpu.clone());
        job.settings.hdr = false;
        job.settings.normalize = false;
        job.timeline.rate = rate;
        run(&job, &Arc::new(AtomicBool::new(false)), |_| {}).unwrap();
        let doc = probe(&job.output, &["-select_streams", "a"]);
        let original = &doc["streams"][0];
        let binaural = &doc["streams"][1];
        assert_eq!(original["start_time"], start);
        assert_eq!(original["duration_ts"], total);
        assert_eq!(original["time_base"], format!("1/{rate}"));
        assert_eq!(binaural["time_base"], "1/48000");
        let rendered = binaural["duration_ts"].as_u64().unwrap();
        assert!((rendered * u64::from(rate)).abs_diff(total * 48000) < u64::from(rate));
    }
}
