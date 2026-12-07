#![cfg(any(
    all(target_os = "macos", target_arch = "aarch64"),
    all(target_os = "windows", target_arch = "x86_64")
))]

use macindecode_video_export::{Audio, Config, Writer};
use std::{
    path::PathBuf,
    process::Command,
    sync::{Arc, atomic::AtomicBool},
};

#[test]
#[ignore = "requires an independent ffmpeg/ffprobe and a Main 10 encoder"]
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
            audio,
            audio_rate: 48_000,
            software,
            ffmpeg: PathBuf::from("ffmpeg"),
        };
        let mut w = Writer::open(&path, &conf, Arc::new(AtomicBool::default())).unwrap();
        let pixels = vec![64; 256 * 144 * if prores { 4 } else { 3 }];
        let mut expected = Vec::new();
        for i in 0..16 {
            w.video(&pixels, [0, 3100, 1800 + i]).unwrap();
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
