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
