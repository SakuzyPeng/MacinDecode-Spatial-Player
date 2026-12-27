#![cfg(any(
    all(target_os = "macos", target_arch = "aarch64"),
    all(target_os = "windows", target_arch = "x86_64")
))]

use macindecode_video_export::{
    Audio, Config, ContentLevels, Writer,
    remux::{self, Format, Layout, Source},
};
use std::{
    io::Cursor,
    path::Path,
    process::Command,
    sync::{Arc, atomic::AtomicBool},
};

const JOC: &[u8] = include_bytes!("../../../tests/fixtures/openjoc/seek-history.ec3");
const SAMPLES: u64 = 96 * 1536;

fn video(path: &Path, audio: Audio, prores: bool, hdr: bool, samples: u64) {
    let c = Config {
        width: 256,
        height: 144,
        fps: 30,
        bitrate: 2_000_000,
        prores,
        hdr,
        faststart: false,
        audio,
        audio_rate: 48_000,
        software: false,
        ffmpeg: "ffmpeg".into(),
    };
    let mut writer = Writer::open(path, &c, Arc::new(false.into())).unwrap();
    let picture = vec![64; 256 * 144 * if prores { 4 } else { 3 }];
    for i in 0..samples.div_ceil(1600) {
        writer
            .video_with_levels(
                &picture,
                ContentLevels {
                    lms: [0, 2800, 1800],
                    rgb: [0, 3100, 1900],
                },
            )
            .unwrap();
        if audio != Audio::Silent {
            writer
                .audio(&vec![0.05; 2 * (samples - i * 1600).min(1600) as usize])
                .unwrap();
        }
    }
    writer.finish().unwrap();
}

fn layout() -> Layout {
    Layout {
        rate: 48000,
        frames: SAMPLES,
        dual: true,
        original_first: false,
        original_default: false,
        alternate_group: true,
    }
}

fn copy_audio(
    base: &Path,
    dest: &Path,
    input: &[u8],
    layout: Layout,
    stop: &AtomicBool,
) -> Result<(), String> {
    remux::mux(
        base,
        dest,
        Source::File {
            format: Format::RawEc3,
            size: input.len() as u64,
            reader: &mut Cursor::new(input),
        },
        layout,
        stop,
    )
}

#[test]
fn ac4_import_uses_the_selected_trak_even_with_other_audio_first() {
    // Reuse the fixture's three-sample table and 1096-sample edit. Its mdat
    // precedes moov, so appending tracks leaves the chunk offsets intact.
    let mut input =
        include_bytes!("../../../tests/fixtures/openjoc/edited-screen-joc.m4a").to_vec();
    let at = |data: &[u8], tag: &[u8; 4]| data.windows(4).position(|s| s == tag).unwrap();
    let moov = at(&input, b"moov") - 4;
    let payload = at(&input, b"mdat") + 4;
    let first = at(&input, b"trak") - 4;
    let end = at(&input, b"udta") - 4;
    let mut track = input[first..end].to_vec();
    // Container selection only: give the two AC-4 tracks distinct opaque
    // packets and a minimal v1 dac4 header in the former bitrate box.
    let entry = at(&track, b"ec-3");
    track[entry..entry + 4].copy_from_slice(b"ac-4");
    let dec3 = at(&track, b"dec3");
    track[dec3..dec3 + 4].copy_from_slice(b"free");
    let dsi = at(&track, b"btrt");
    track[dsi..dsi + 4].copy_from_slice(b"dac4");
    track[dsi + 4..dsi + 16].fill(0);
    track[dsi + 4..dsi + 6].copy_from_slice(&[0x20, 0xba]);
    let id = at(&track, b"tkhd") + 16;
    let size = at(&track, b"stsz") + 8;
    let chunk = at(&track, b"stco") + 12;
    track[size..size + 4].copy_from_slice(&32_u32.to_be_bytes());
    for (track_id, offset, marker) in [(7_u32, payload, 0xab), (4, payload + 96, 0xcd)] {
        input[offset..offset + 96].fill(marker);
        track[id..id + 4].copy_from_slice(&track_id.to_be_bytes());
        track[chunk..chunk + 4].copy_from_slice(&(offset as u32).to_be_bytes());
        input.extend_from_slice(&track);
    }
    let length = (input.len() - moov) as u32;
    input[moov..moov + 4].copy_from_slice(&length.to_be_bytes());

    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base.mov");
    video(&base, Audio::Alac, true, false, 1096);
    for (track_index, marker, other) in [(1, 0xab, 0xcd), (2, 0xcd, 0xab)] {
        let dest = dir.path().join(format!("track-{track_index}.mov"));
        remux::mux(
            &base,
            &dest,
            Source::File {
                format: Format::Ac4Mp4 { track_index },
                size: input.len() as u64,
                reader: &mut Cursor::new(&input),
            },
            Layout {
                frames: 1096,
                ..layout()
            },
            &AtomicBool::new(false),
        )
        .unwrap();
        let output = std::fs::read(dest).unwrap();
        assert!(output.windows(32).any(|b| b == [marker; 32]));
        assert!(!output.windows(32).any(|b| b == [other; 32]));
    }
}

#[test]
fn one_raw_ec3_unit_keeps_exactly_one_packet_and_its_joc_signaling() {
    let dir = tempfile::tempdir().unwrap();
    let single = include_bytes!("../../../tests/fixtures/openjoc/idx2.ec3");
    let stereo = include_bytes!("../../../tests/fixtures/openjoc/non-joc-addbsi.ec3");
    for audio in [Audio::Silent, Audio::Alac] {
        let base = dir.path().join("base.mov");
        video(&base, audio, true, false, 1536);
        let layout = Layout {
            frames: 1536,
            dual: audio != Audio::Silent,
            ..layout()
        };
        for (input, joc) in [(single.as_slice(), true), (stereo.as_slice(), false)] {
            let dest = dir.path().join("mux.mov");
            copy_audio(&base, &dest, input, layout, &AtomicBool::new(false)).unwrap();
            let bytes = std::fs::read(dest).unwrap();
            assert_eq!(
                bytes.windows(input.len()).filter(|b| *b == input).count(),
                1
            );
            let dec3 = bytes.windows(4).position(|b| b == b"dec3").unwrap() - 4;
            let size = u32::from_be_bytes(bytes[dec3..dec3 + 4].try_into().unwrap());
            if joc {
                assert_eq!(size, 16);
                assert_eq!(&bytes[dec3 + 14..dec3 + 16], &[1, 16]);
            } else {
                assert_eq!(size, 13);
            }
        }
        let bad = dir.path().join("truncated.mov");
        assert!(
            copy_audio(
                &base,
                &bad,
                &single[..single.len() - 1],
                layout,
                &AtomicBool::new(false)
            )
            .is_err()
        );
    }
}

#[test]
fn raw_joc_keeps_its_signal_and_has_independent_order_and_default() {
    remux::verify_runtime().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base.mov");
    video(&base, Audio::Alac, true, false, SAMPLES);
    for alternate_group in [true, false] {
        for original_first in [true, false] {
            for original_default in [true, false] {
                let dest = dir.path().join(format!(
                    "双轨 {alternate_group} {original_first} {original_default}.mov"
                ));
                copy_audio(
                    &base,
                    &dest,
                    JOC,
                    Layout {
                        original_first,
                        original_default,
                        alternate_group,
                        ..layout()
                    },
                    &AtomicBool::new(false),
                )
                .unwrap();
                let data = std::fs::read(dest).unwrap();
                let find = |needle: &[u8]| {
                    data.windows(needle.len())
                        .position(|s| s == needle)
                        .unwrap()
                };
                assert_eq!(find(b"Original") < find(b"Binaural"), original_first);
                let dec3 = find(b"dec3");
                assert_eq!(&data[dec3 + 10..dec3 + 12], &[1, 16]);
            }
        }
    }
    let dest = dir.path().join("cancelled.mov");
    assert!(copy_audio(&base, &dest, JOC, layout(), &AtomicBool::new(true)).is_err());
    assert!(!dest.exists());
}

fn data(file: &Path, track: &str) -> Vec<u8> {
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(file)
        .args(["-map", track, "-c", "copy", "-f", "data", "-"])
        .output()
        .unwrap();
    assert!(out.status.success() && !out.stdout.is_empty());
    out.stdout
}

#[test]
#[ignore = "requires HEVC Main 10, ffmpeg and ffprobe"]
fn track_order_and_defaults_preserve_video_rpu_and_both_audio_payloads() {
    let dir = tempfile::tempdir().unwrap();
    for (prores, hdr, audio) in [
        (false, true, Audio::Aac),
        (false, false, Audio::Flac),
        (true, true, Audio::Alac),
        (true, false, Audio::Silent),
    ] {
        let ext = if prores { "mov" } else { "mp4" };
        let base = dir.path().join(format!("base.{ext}"));
        video(&base, audio, prores, hdr, SAMPLES);
        let dual = audio != Audio::Silent;
        for (first, default, alternate_group) in [
            (true, false, true),
            (false, true, true),
            (true, true, true),
            (false, false, true),
            (false, false, false),
            (true, false, false),
        ] {
            let dest = dir.path().join(format!("mux.{ext}"));
            copy_audio(
                &base,
                &dest,
                JOC,
                Layout {
                    dual,
                    original_first: first,
                    original_default: default,
                    alternate_group,
                    ..layout()
                },
                &AtomicBool::new(false),
            )
            .unwrap();
            let probe = Command::new("ffprobe")
                .args(["-v", "error", "-show_streams", "-of", "json"])
                .arg(&dest)
                .output()
                .unwrap();
            assert!(
                probe.status.success(),
                "ffprobe {prores} {hdr} {audio:?} {first} {default} {alternate_group}: {}",
                String::from_utf8_lossy(&probe.stderr)
            );
            let parsed: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
            let tracks = parsed["streams"].as_array().unwrap();
            assert_eq!(tracks.len(), if dual { 3 } else { 2 });
            assert_eq!(data(&dest, "0:v:0"), data(&base, "0:v:0"));
            if hdr {
                assert_eq!(tracks[0]["color_transfer"], "arib-std-b67");
                if !prores {
                    let dovi = tracks[0]["side_data_list"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|d| d["dv_profile"] == 8)
                        .unwrap();
                    assert_eq!(dovi["dv_bl_signal_compatibility_id"], 4);
                }
            }
            let orig = if dual && !first { 2 } else { 1 };
            assert_eq!(tracks[orig]["tags"]["handler_name"], "Original");
            assert_eq!(
                tracks[orig]["disposition"]["default"],
                i32::from(!dual || !alternate_group || default)
            );
            assert_eq!(data(&dest, if orig == 1 { "0:a:0" } else { "0:a:1" }), JOC);
            if dual {
                assert_eq!(tracks[3 - orig]["tags"]["handler_name"], "Binaural");
                assert_eq!(
                    tracks[3 - orig]["disposition"]["default"],
                    i32::from(!alternate_group || !default)
                );
                assert_eq!(
                    data(&dest, if orig == 1 { "0:a:1" } else { "0:a:0" }),
                    data(&base, "0:a:0")
                );
            } else {
                break;
            }
        }
    }
}

#[test]
fn replacement_never_truncates_inputs_or_publishes_a_partial_file() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let src = root.join("source.mov");
    video(&src, Audio::Alac, true, false, 1600);
    let before = fs::read(&src).unwrap();
    fs::create_dir(root.join("sub")).unwrap();
    let link = root.join("hardlink.mov");
    fs::hard_link(&src, &link).unwrap();
    let check = |dest: &Path| {
        let err =
            remux::replace_audio(&src, None, dest, None, &AtomicBool::new(false)).unwrap_err();
        assert!(err.contains("already exists"), "{err}");
        assert_eq!(fs::read(&src).unwrap(), before);
    };
    check(&src);
    check(&root.join("sub/../source.mov"));
    check(&link);
    #[cfg(unix)]
    {
        let alias = root.join("alias.mov");
        std::os::unix::fs::symlink(&src, &alias).unwrap();
        check(&alias);
    }
    let out = root.join("new.mov");
    let count = fs::read_dir(root).unwrap().count();
    // A video is not a valid audio-only source. Fail after opening the movie.
    assert!(remux::replace_audio(&src, Some(&src), &out, None, &AtomicBool::new(false)).is_err());
    assert!(!out.exists());
    assert_eq!(fs::read(&src).unwrap(), before);
    assert_eq!(fs::read_dir(root).unwrap().count(), count);
}

#[test]
fn replacement_checks_the_video_clock_and_both_audio_sources() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("video.mov");
    let out = dir.path().join("out.mov");
    let stop = AtomicBool::new(false);
    // 30 fps rounds this up to 93 frames, slightly longer than the audio.
    video(&src, Audio::Silent, true, false, SAMPLES);
    remux::check_video(&src, SAMPLES, 48_000).unwrap();
    remux::check_video(&src, SAMPLES * 2, 96_000).unwrap();
    for frames in [48_000, 6 * 48_000] {
        let error = remux::check_video(&src, frames, 48_000).unwrap_err();
        assert!(error.contains("Duration mismatch"), "{error}");
    }

    let bin = dir.path().join("one-second.mov");
    let mut writer =
        macindecode_video_export::AudioWriter::open(&bin, true, Audio::Alac, 48_000, 30).unwrap();
    writer.audio(&vec![0.; 96_000]).unwrap();
    writer.finish().unwrap();
    let error = remux::replace_audio(&src, Some(&bin), &out, None, &stop).unwrap_err();
    assert!(error.contains("Duration mismatch"), "{error}");
    assert!(!out.exists());

    let short = dir.path().join("short.mov");
    video(&short, Audio::Silent, true, false, 24_000);
    let error = remux::replace_audio(
        &short,
        None,
        &out,
        Some((
            Source::File {
                format: Format::RawEc3,
                size: JOC.len() as u64,
                reader: &mut Cursor::new(JOC),
            },
            Layout {
                dual: false,
                ..layout()
            },
        )),
        &stop,
    )
    .unwrap_err();
    assert!(error.contains("Duration mismatch"), "{error}");
    assert!(!out.exists());
}

#[test]
#[ignore = "requires ffmpeg to create a leading empty edit"]
fn a_leading_empty_video_edit_cannot_shift_the_replacement_audio() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("source.mov");
    video(&src, Audio::Silent, true, false, SAMPLES);
    let shifted = dir.path().join("shifted.mov");
    let result = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&src)
        .args(["-c", "copy", "-output_ts_offset", "2"])
        .arg(&shifted)
        .status()
        .unwrap();
    assert!(result.success());
    let error = remux::check_video(&shifted, SAMPLES, 48_000).unwrap_err();
    assert!(error.contains("start at zero"), "{error}");
}

#[test]
#[ignore = "requires ffmpeg and ffprobe to create and inspect a ProRes timecode track"]
fn replacement_preserves_timecode_payload_and_video_reference() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let src = root.join("source.mov");
    let base = root.join("timecode.mov");
    video(&src, Audio::Silent, true, false, SAMPLES);
    let result = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&src)
        .args(["-c", "copy", "-timecode", "10:00:00:00"])
        .arg(&base)
        .status()
        .unwrap();
    assert!(result.success());
    let bin = root.join("bin.mov");
    let mut writer =
        macindecode_video_export::AudioWriter::open(&bin, true, Audio::Alac, 48_000, 30).unwrap();
    writer.audio(&vec![0.25; 2 * SAMPLES as usize]).unwrap();
    writer.finish().unwrap();
    let stop = AtomicBool::new(false);
    let mut input = base.clone();
    for first in [false, true] {
        let out = root.join(format!("new-{first}.mov"));
        remux::replace_audio(
            &input,
            Some(&bin),
            &out,
            Some((
                Source::File {
                    format: Format::RawEc3,
                    size: JOC.len() as u64,
                    reader: &mut Cursor::new(JOC),
                },
                Layout {
                    original_first: first,
                    ..layout()
                },
            )),
            &stop,
        )
        .unwrap();
        assert_eq!(data(&base, "0:v:0"), data(&out, "0:v:0"));
        assert_eq!(data(&base, "0:d:0"), data(&out, "0:d:0"));
        let probe = Command::new("ffprobe")
            .args(["-v", "error", "-show_streams", "-of", "json"])
            .arg(&out)
            .output()
            .unwrap();
        let info: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
        let tracks = info["streams"].as_array().unwrap();
        assert_eq!(tracks.len(), 4);
        assert_eq!(tracks[0]["tags"]["timecode"], "10:00:00:00");
        assert_eq!(tracks[3]["codec_tag_string"], "tmcd");
        assert_eq!(tracks[if first { 1 } else { 2 }]["codec_name"], "eac3");
        input = out;
    }
}

#[test]
fn replace_audio_swaps_tracks_and_keeps_mov_video_verbatim() {
    let dir = tempfile::tempdir().unwrap();
    let video_src = dir.path().join("source.mov");
    video(&video_src, Audio::Alac, true, false, SAMPLES);

    let bin_file = dir.path().join("new-binaural.mov");
    let mut aw =
        macindecode_video_export::AudioWriter::open(&bin_file, true, Audio::Alac, 48_000, 30)
            .unwrap();
    let stereo = vec![0.25_f32; 2 * SAMPLES as usize];
    aw.audio(&stereo).unwrap();
    aw.finish().unwrap();

    // Dual replacement with ungrouped enabled tracks.
    let dual_out = dir.path().join("replaced-dual.mov");
    remux::replace_audio(
        &video_src,
        Some(&bin_file),
        &dual_out,
        Some((
            Source::File {
                format: Format::RawEc3,
                size: JOC.len() as u64,
                reader: &mut Cursor::new(JOC),
            },
            Layout {
                alternate_group: false,
                ..layout()
            },
        )),
        &AtomicBool::new(false),
    )
    .unwrap();
    let bytes = std::fs::read(&dual_out).unwrap();
    let find = |needle: &[u8]| bytes.windows(needle.len()).position(|s| s == needle);
    assert!(find(b"Binaural").unwrap() < find(b"Original").unwrap());
    let dec3 = find(b"dec3").unwrap();
    assert_eq!(&bytes[dec3 + 10..dec3 + 12], &[1, 16]);

    // Binaural-only replacement strips original track and keeps video.
    let bin_out = dir.path().join("replaced-bin.mov");
    remux::replace_audio(
        &dual_out,
        Some(&bin_file),
        &bin_out,
        None,
        &AtomicBool::new(false),
    )
    .unwrap();
    let bytes = std::fs::read(&bin_out).unwrap();
    assert!(bytes.windows(8).any(|s| s == b"Binaural"));
    assert!(!bytes.windows(8).any(|s| s == b"Original"));

    // Video-only strips all audio tracks.
    let silent_out = dir.path().join("replaced-silent.mov");
    remux::replace_audio(&dual_out, None, &silent_out, None, &AtomicBool::new(false)).unwrap();
    let bytes = std::fs::read(&silent_out).unwrap();
    assert!(!bytes.windows(8).any(|s| s == b"Binaural"));
    assert!(!bytes.windows(8).any(|s| s == b"Original"));
}

#[test]
#[ignore = "requires HEVC Main 10, ffmpeg and ffprobe"]
fn replace_audio_preserves_dv84_video_rpu_and_lossless_flac() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base-dv84.mp4");
    video(&base, Audio::Aac, false, true, SAMPLES);
    let orig_video_bytes = data(&base, "0:v:0");

    // Encode a fresh 24-bit FLAC track with an exact known PCM pattern.
    let bin_file = dir.path().join("fresh-binaural.mp4");
    let mut aw =
        macindecode_video_export::AudioWriter::open(&bin_file, false, Audio::Flac, 48_000, 30)
            .unwrap();
    let mut expected_s32 = Vec::with_capacity(SAMPLES as usize * 8);
    let mut pcm = Vec::with_capacity(SAMPLES as usize * 2);
    for i in 0..(SAMPLES as usize * 2) {
        let word = ((i as i32 % 4096) - 2048) * 1024;
        expected_s32.extend_from_slice(&(word * 256).to_le_bytes());
        pcm.push(word as f32 / 8_388_608.0);
    }
    aw.audio(&pcm).unwrap();
    aw.finish().unwrap();

    for alternate_group in [true, false] {
        let out = dir.path().join(format!("dv84-dual-{alternate_group}.mp4"));
        remux::replace_audio(
            &base,
            Some(&bin_file),
            &out,
            Some((
                Source::File {
                    format: Format::RawEc3,
                    size: JOC.len() as u64,
                    reader: &mut Cursor::new(JOC),
                },
                Layout {
                    dual: true,
                    original_first: false,
                    original_default: false,
                    alternate_group,
                    ..layout()
                },
            )),
            &AtomicBool::new(false),
        )
        .unwrap();
        // Video stream is byte-for-byte identical, including DV 8.4 RPU.
        assert_eq!(data(&out, "0:v:0"), orig_video_bytes);
        let probe = Command::new("ffprobe")
            .args(["-v", "error", "-show_streams", "-of", "json"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(probe.status.success());
        let doc: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
        let streams = doc["streams"].as_array().unwrap();
        assert_eq!(streams.len(), 3);
        let dovi = streams[0]["side_data_list"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["dv_profile"] == 8)
            .unwrap();
        assert_eq!(dovi["dv_bl_signal_compatibility_id"], 4);
        assert_eq!(streams[1]["codec_name"], "flac");
        assert_eq!(streams[1]["bits_per_raw_sample"], "24");
        assert_eq!(streams[1]["disposition"]["default"], 1);
        assert_eq!(streams[2]["codec_tag_string"], "ec-3");
        assert_eq!(
            streams[2]["disposition"]["default"],
            i32::from(!alternate_group)
        );
        // Decoded 24-bit FLAC matches input PCM sample-for-sample with zero truncation.
        let decoded = Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&out)
            .args(["-map", "0:a:0", "-f", "s32le", "-"])
            .output()
            .unwrap();
        assert!(decoded.status.success());
        assert_eq!(decoded.stdout, expected_s32);
        // Original E-AC-3 JOC stream is byte-for-byte intact.
        assert_eq!(data(&out, "0:a:1"), JOC);
    }
}
