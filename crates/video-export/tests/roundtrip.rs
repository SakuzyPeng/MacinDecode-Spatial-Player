#![cfg(any(
    all(target_os = "macos", target_arch = "aarch64"),
    all(target_os = "windows", target_arch = "x86_64")
))]

use macindecode_video_export::{Audio, Config, ContentLevels, Writer};
use std::{
    path::PathBuf,
    process::Command,
    sync::{Arc, atomic::AtomicBool},
};

#[test]
fn bundled_runtime_registers_prores_encoders() {
    macindecode_video_export::verify_prores_encoders().unwrap();
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires Apple ProRes hardware and ffmpeg"]
fn videotoolbox_prores_preserves_p210_planes() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("hardware.mov");
    let c = Config {
        width: 256,
        height: 144,
        fps: 30,
        bitrate: 2_000_000,
        prores: true,
        hdr: false,
        faststart: false,
        audio: Audio::Silent,
        audio_rate: 48_000,
        software: false,
        ffmpeg: "ffmpeg".into(),
    };
    let mut writer = Writer::open(&path, &c, Arc::new(false.into())).unwrap();
    assert_eq!(writer.encoder, "prores_videotoolbox");
    assert_eq!(
        writer.pixel_format(),
        macindecode_video_export::PixelFormat::P210
    );
    let area = (c.width * c.height) as usize;
    let (y, u, v) = (300u16, 384u16, 704u16);
    let pixels: Vec<_> = std::iter::repeat_n(y, area)
        .chain([u, v].into_iter().cycle().take(area))
        .flat_map(|s| (s << 6).to_le_bytes())
        .collect();
    writer.video(&pixels, [0; 3]).unwrap();
    writer.finish().unwrap();
    let decoded = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-pix_fmt", "yuv422p10le", "-f", "rawvideo", "-"])
        .output()
        .unwrap();
    assert!(decoded.status.success());
    assert_eq!(decoded.stdout.len(), area * 4);
    for (bytes, expected) in [
        (&decoded.stdout[..2 * area], y),
        (&decoded.stdout[2 * area..3 * area], u),
        (&decoded.stdout[3 * area..], v),
    ] {
        assert!(
            bytes
                .as_chunks::<2>()
                .0
                .iter()
                .all(|s| u16::from_le_bytes(*s).abs_diff(expected) <= 2)
        );
    }
}

/// The SPS VUI as `trace_headers` prints it, field by field: a player reading
/// the bitstream rather than the container's colr box sees only this.
fn bitstream_vui(path: &std::path::Path) -> Vec<(String, String)> {
    let trace = Command::new("ffmpeg")
        .args(["-v", "trace", "-i"])
        .arg(path)
        .args([
            "-map",
            "0:v:0",
            "-c",
            "copy",
            "-bsf:v",
            "trace_headers",
            "-f",
            "null",
            "-",
        ])
        .output()
        .unwrap();
    assert!(trace.status.success());
    let fields = [
        "colour_primaries",
        "transfer_characteristics",
        "matrix_coefficients",
        "video_full_range_flag",
        "chroma_sample_loc_type_top_field",
    ];
    String::from_utf8_lossy(&trace.stderr)
        .lines()
        .filter_map(|line| {
            let name = fields
                .into_iter()
                .find(|f| line.contains(&format!(" {f} ")))?;
            Some((name.to_owned(), line.rsplit('=').next()?.trim().to_owned()))
        })
        .collect()
}

#[test]
#[ignore = "requires a hardware Main 10 encoder and independent ffmpeg with libx265/ffprobe"]
fn media_roundtrips() {
    let temp = tempfile::tempdir().unwrap();
    for (prores, hdr, audio, software) in [
        (false, false, Audio::Alac, false),
        (false, true, Audio::Flac, false),
        (true, false, Audio::Alac, false),
        (true, true, Audio::Aac, false),
        (false, true, Audio::Flac, true),
        (false, false, Audio::Silent, false),
    ] {
        let path = temp
            .path()
            .join(if prores { "test.mov" } else { "test.mp4" });
        let conf = Config {
            width: 256,
            height: 144,
            fps: 30,
            bitrate: 2_000_000,
            prores,
            hdr,
            faststart: !prores,
            audio,
            audio_rate: 48_000,
            software,
            ffmpeg: PathBuf::from("ffmpeg"),
        };
        let mut w = Writer::open(&path, &conf, Arc::new(AtomicBool::default())).unwrap();
        if !prores && !software {
            assert!(
                matches!(
                    w.encoder.as_str(),
                    "hevc_videotoolbox" | "hevc_nvenc" | "hevc_qsv" | "hevc_amf" | "hevc_mf"
                ),
                "hardware VUI case used {}",
                w.encoder
            );
        }
        let pixels = vec![64; 256 * 144 * if prores { 4 } else { 3 }];
        let mut expected = Vec::new();
        for i in 0..16 {
            w.video_with_levels(
                &pixels,
                ContentLevels {
                    lms: [0, 2800, 1800 + i],
                    rgb: [0, 3100, 1900 + 3 * i],
                },
            )
            .unwrap();
            if audio != Audio::Silent {
                let pcm = (0..3200)
                    .map(|n| {
                        let word = (i32::from(i) * 3200 + n - 10_000) * 97;
                        expected.extend_from_slice(&(word * 256).to_le_bytes());
                        word as f32 / 8_388_608.0
                    })
                    .collect::<Vec<_>>();
                w.audio(&pcm).unwrap();
            }
        }
        w.finish().unwrap();
        eprintln!("case: prores={prores}, hdr={hdr}, audio={audio:?}, software={software}");
        let probe = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_streams",
                "-show_frames",
                "-of",
                "json",
            ])
            .arg(&path)
            .output()
            .unwrap();
        assert!(probe.status.success());
        let json: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
        let s = &json["streams"][0];
        assert_eq!(s["codec_tag_string"], if prores { "apcn" } else { "hvc1" });
        assert_eq!(s["profile"], if prores { "Standard" } else { "Main 10" });
        assert_eq!(
            s["color_transfer"],
            if hdr { "arib-std-b67" } else { "bt709" }
        );
        let frames = json["frames"].as_array().unwrap();
        assert_eq!(frames.len(), 16);
        if !prores {
            let raw = std::fs::read(&path).unwrap();
            let moov = raw.windows(4).position(|b| b == b"moov").unwrap();
            let mdat = raw.windows(4).position(|b| b == b"mdat").unwrap();
            assert!(
                moov < mdat,
                "standalone MP4 should place moov ({moov}) before mdat ({mdat})"
            );
            let (primaries, transfer, matrix) = if hdr {
                ("9", "18", "9")
            } else {
                ("1", "1", "1")
            };
            let vui = bitstream_vui(&path);
            for (name, want) in [
                ("colour_primaries", primaries),
                ("transfer_characteristics", transfer),
                ("matrix_coefficients", matrix),
                ("video_full_range_flag", "0"),
                ("chroma_sample_loc_type_top_field", "0"),
            ] {
                let got: Vec<_> = vui.iter().filter(|(n, _)| n == name).collect();
                assert!(
                    !got.is_empty() && got.iter().all(|(_, v)| v == want),
                    "{name} in the bitstream: {got:?}, expected {want}"
                );
            }
        }
        if hdr && !prores {
            assert_eq!(s["side_data_list"][0]["dv_bl_signal_compatibility_id"], 4);
            let file = std::fs::read(&path).unwrap();
            for (i, f) in frames.iter().enumerate() {
                let start: usize = f["pkt_pos"].as_str().unwrap().parse().unwrap();
                let size: usize = f["pkt_size"].as_str().unwrap().parse().unwrap();
                let mut sample = &file[start..start + size];
                let mut metadata = 0;
                while !sample.is_empty() {
                    let n = u32::from_be_bytes(sample[..4].try_into().unwrap()) as usize;
                    let nal = &sample[4..4 + n];
                    if nal[0] >> 1 == 62 {
                        use dolby_vision::rpu::{
                            dovi_rpu::DoviRpu, extension_metadata::blocks::ExtMetadataBlock,
                        };
                        let dm = DoviRpu::parse_unspec62_nalu(nal)
                            .unwrap()
                            .vdr_dm_data
                            .unwrap();
                        let ExtMetadataBlock::Level1(l1) = &dm.metadata_blocks(1).unwrap()[0]
                        else {
                            panic!("missing L1")
                        };
                        assert_eq!(
                            usize::from(l1.avg_pq),
                            1800 + i,
                            "RPU attached to wrong picture"
                        );
                        assert_eq!(l1.max_pq, 2800);
                        let ExtMetadataBlock::Level3(l3) = &dm.metadata_blocks(3).unwrap()[0]
                        else {
                            panic!("missing L3");
                        };
                        assert_eq!(l3.max_pq_offset, 2198);
                        assert_eq!(usize::from(l3.avg_pq_offset), 2098 + i);
                        metadata += 1;
                    }
                    sample = &sample[4 + n..];
                }
                assert_eq!(metadata, 1);
                assert!(
                    f["side_data_list"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|d| d["side_data_type"] == "Dolby Vision Metadata")
                );
            }
        }
        if audio == Audio::Alac || audio == Audio::Flac {
            let decoded = Command::new("ffmpeg")
                .args(["-v", "error", "-i"])
                .arg(&path)
                .args(["-map", "0:a:0", "-f", "s32le", "-"])
                .output()
                .unwrap();
            assert!(decoded.status.success());
            assert_eq!(decoded.stdout.len(), expected.len());
            assert!(decoded.stdout == expected);
        }
    }
}
