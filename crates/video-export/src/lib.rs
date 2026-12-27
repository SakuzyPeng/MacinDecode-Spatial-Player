#![cfg(any(
    all(target_os = "macos", target_arch = "aarch64"),
    all(target_os = "windows", target_arch = "x86_64")
))]

mod bridge;
mod external;
pub mod remux;

pub use bridge::runtime;
use bridge::{Api, Handle, Options};
use dolby_vision::rpu::{
    dovi_rpu::DoviRpu,
    extension_metadata::{
        blocks::{
            ExtMetadataBlock, ExtMetadataBlockLevel1, ExtMetadataBlockLevel3,
            ExtMetadataBlockLevel9,
        },
        primaries::MasteringDisplayPrimaries,
    },
    generate::{GenerateConfig, GenerateProfile},
    vdr_dm_data::CmVersion,
};
use std::{
    collections::HashSet,
    ffi::{CStr, CString},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, atomic::AtomicBool},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    P010,
    Yuv422P10,
    P210,
}

/// Check the packaged ProRes encoders without requiring available hardware sessions.
pub fn verify_prores_encoders() -> Result<(), String> {
    let api = Api::load()?;
    let check = |name: &CStr| {
        api.check(
            unsafe { (api.check_encoder)(name.as_ptr()) },
            name.to_str().unwrap(),
        )
    };
    check(c"prores_ks")?;
    #[cfg(target_os = "macos")]
    check(c"prores_videotoolbox")?;
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct ProbeKey {
    encoder: &'static str,
    width: i32,
    height: i32,
    fps: i32,
    prores: i32,
    hdr: i32,
    dv_level: i32,
    bitrate: i64,
}

fn probe_cached(
    encoder: &'static str,
    opts: &Options,
    probe: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    static PASSED: LazyLock<Mutex<HashSet<ProbeKey>>> = LazyLock::new(Mutex::default);
    let key = ProbeKey {
        encoder,
        width: opts.width,
        height: opts.height,
        fps: opts.fps,
        prores: opts.prores,
        hdr: opts.hdr,
        dv_level: opts.dv_level,
        bitrate: opts.bitrate,
    };
    if !PASSED.lock().unwrap().contains(&key) {
        // Hardware sessions can be busy. Leave failures eligible for the next export.
        probe()?;
        PASSED.lock().unwrap().insert(key);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audio {
    Silent,
    Aac,
    Alac,
    Flac,
}
pub struct Config {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate: i64,
    pub prores: bool,
    pub hdr: bool,
    pub faststart: bool,
    pub audio: Audio,
    pub audio_rate: u32,
    pub software: bool,
    pub ffmpeg: PathBuf,
}
fn level(c: &Config) -> Result<i32, String> {
    if c.prores || !c.hdr {
        return Ok(0);
    }
    let pps = u64::from(c.width) * u64::from(c.height) * u64::from(c.fps);
    for (i, (width, pixels, mbps)) in [
        (1280, 1280 * 720 * 24, 50),
        (1280, 1280 * 720 * 30, 50),
        (1920, 1920 * 1080 * 24, 70),
        (2560, 1920 * 1080 * 30, 70),
        (3840, 1920 * 1080 * 60, 70),
        (3840, 3840 * 2160 * 24, 130),
        (3840, 3840 * 2160 * 30, 130),
        (3840, 3840 * 2160 * 48, 130),
        (3840, 3840 * 2160 * 60, 130),
        (3840, 3840 * 2160 * 120, 240),
    ]
    .into_iter()
    .enumerate()
    {
        if c.width <= width && pps <= pixels && c.bitrate <= mbps * 1_000_000 {
            return Ok(i as i32 + 1);
        }
    }
    Err("Output exceeds supported Dolby Vision level".into())
}

/// Profile 8.4 over the HLG base layer. The picture is drawn from sRGB colours,
/// so its gamut is BT.709 inside the BT.2020 container; L9 says so rather than
/// the generator's DCI-P3 default, which would have a display gamut-map colours
/// that are not there.
fn profile84() -> GenerateConfig {
    GenerateConfig {
        profile: GenerateProfile::Profile84,
        default_metadata_blocks: vec![ExtMetadataBlock::Level9(ExtMetadataBlockLevel9 {
            length: 1,
            source_primary_index: MasteringDisplayPrimaries::BT709 as u8,
            ..Default::default()
        })],
        ..Default::default()
    }
}

/// Shot measurements in 12-bit PQ codes, in minimum, maximum, mean order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContentLevels {
    pub lms: [u16; 3],
    pub rgb: [u16; 3],
}

impl ContentLevels {
    fn blocks(self) -> (ExtMetadataBlockLevel1, ExtMetadataBlockLevel3) {
        let levels = |[min, max, avg]: [u16; 3]| {
            ExtMetadataBlockLevel1::from_stats_cm_version(min, max, avg, CmVersion::V40)
        };
        // Apply the RPU analysis limits before computing offsets between the two curves.
        let l1 = levels(self.lms);
        let rgb = levels(self.rgb);
        // ETSI TS 103 572 §4.3: L1 uses 4095 codes per normalized PQ unit.
        // L3 encodes a signed offset at 2048 codes per unit with a bias of 2048.
        let offset = |base: u16, target: u16| {
            let delta = (i32::from(target) - i32::from(base)) * 2048;
            let rounded = (delta + delta.signum() * 2047) / 4095;
            u16::try_from((2048 + rounded).clamp(0, 4095)).unwrap()
        };
        let l3 = ExtMetadataBlockLevel3 {
            min_pq_offset: offset(l1.min_pq, rgb.min_pq),
            max_pq_offset: offset(l1.max_pq, rgb.max_pq),
            avg_pq_offset: offset(l1.avg_pq, rgb.avg_pq),
        };
        (l1, l3)
    }
}

pub struct Writer {
    api: Arc<Api>,
    handle: Handle,
    external: Option<external::External>,
    template: Option<DoviRpu>,
    frame: i64,
    image_bytes: usize,
    pixel_format: PixelFormat,
    pub encoder: String,
}
impl Writer {
    pub fn open(path: &Path, c: &Config, cancel: Arc<AtomicBool>) -> Result<Self, String> {
        let names: &[&str] = if c.prores {
            if cfg!(target_os = "macos") {
                &["prores_videotoolbox", "prores_ks"]
            } else {
                &["prores_ks"]
            }
        } else if c.software {
            &[""]
        } else if cfg!(target_os = "macos") {
            &["hevc_videotoolbox", ""]
        } else {
            &["hevc_nvenc", "hevc_qsv", "hevc_amf", "hevc_mf", ""]
        };
        Self::open_with_encoders(path, c, cancel, names)
    }

    fn open_with_encoders(
        path: &Path,
        c: &Config,
        cancel: Arc<AtomicBool>,
        names: &[&'static str],
    ) -> Result<Self, String> {
        if c.width == 0
            || c.height == 0
            || c.width > 4096
            || c.height > 4096
            || !c.width.is_multiple_of(2)
            || !c.height.is_multiple_of(2)
            || !(1..=120).contains(&c.fps)
            || c.audio_rate > 192000
            || (c.audio != Audio::Silent && c.audio_rate == 0)
        {
            return Err("Invalid export dimensions, frame rate or sample rate".into());
        }
        let api = Api::load()?;
        let path = CString::new(path.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
        let dv_level = level(c)?;
        let template = (dv_level != 0)
            .then(|| DoviRpu::profile84_config(&profile84()))
            .transpose()
            .map_err(|e| e.to_string())?;
        let opts = Options {
            width: c.width as i32,
            height: c.height as i32,
            fps: c.fps as i32,
            prores: c.prores.into(),
            hdr: c.hdr.into(),
            dv_level,
            audio_codec: c.audio as i32,
            audio_rate: c.audio_rate as i32,
            faststart: (c.faststart && !c.prores).into(),
            bitrate: c.bitrate,
        };
        let mut errors = Vec::new();
        for &name in names {
            let mut handle = std::ptr::null_mut();
            let n = CString::new(name).unwrap();
            let needs_probe = !name.is_empty() && name != "prores_ks";
            if needs_probe
                && let Err(e) = probe_cached(name, &opts, || {
                    api.check(unsafe { (api.probe)(&opts, n.as_ptr()) }, name)
                })
            {
                errors.push(e);
                continue;
            }
            let code = unsafe { (api.open)(&opts, path.as_ptr(), n.as_ptr(), &raw mut handle) };
            if let Err(e) = api.check(code, name) {
                unsafe { (api.free)(handle) };
                errors.push(e);
                continue;
            }
            let pixel_format = if !c.prores {
                PixelFormat::P010
            } else if name == "prores_videotoolbox" {
                PixelFormat::P210
            } else {
                PixelFormat::Yuv422P10
            };
            let mut writer = Self {
                api,
                handle,
                external: None,
                template,
                frame: 0,
                image_bytes: c.width as usize * c.height as usize * if c.prores { 4 } else { 3 },
                pixel_format,
                encoder: name.into(),
            };
            if name.is_empty() {
                writer.encoder = "libx265 · external ffmpeg".into();
                writer.external = Some(
                    external::External::open(writer.api.clone(), &c.ffmpeg, c, cancel)
                        .map_err(|e| format!("{} {e}", errors.join("; ")))?,
                );
            }
            return Ok(writer);
        }
        Err(errors.join("; "))
    }
    #[must_use]
    pub const fn pixel_format(&self) -> PixelFormat {
        self.pixel_format
    }
    /// Pixels are tightly packed in [`Self::pixel_format`]: P010, YUV422P10LE, or P210LE.
    /// L1 is the final picture's minimum, maximum and average 12-bit PQ value.
    pub fn video(&mut self, pixels: &[u8], l1: [u16; 3]) -> Result<(), String> {
        self.video_with_levels(pixels, ContentLevels { lms: l1, rgb: l1 })
    }

    /// Writes a picture with backwards-compatible LMS L1 and CM 4.0 RGB offsets.
    pub fn video_with_levels(
        &mut self,
        pixels: &[u8],
        levels: ContentLevels,
    ) -> Result<(), String> {
        if pixels.len() != self.image_bytes {
            return Err("Unexpected video frame length".into());
        }
        if let Some(rpu) = &mut self.template {
            let dm = rpu
                .vdr_dm_data
                .as_mut()
                .ok_or("Missing profile 8.4 display metadata")?;
            dm.set_scene_cut(self.frame == 0);
            let (l1, l3) = levels.blocks();
            dm.replace_metadata_block(ExtMetadataBlock::Level1(l1))
                .and_then(|()| dm.replace_metadata_block(ExtMetadataBlock::Level3(l3)))
                .map_err(|e| e.to_string())?;
            rpu.modified = true;
            let nal = rpu.write_hevc_unspec62_nalu().map_err(|e| e.to_string())?;
            self.api.check(
                unsafe { (self.api.metadata)(self.handle, self.frame, nal.as_ptr(), nal.len()) },
                "Queue frame RPU",
            )?;
        }
        if let Some(ext) = &mut self.external {
            ext.push(self.handle, pixels)?
        } else {
            self.api.check(
                unsafe { (self.api.video)(self.handle, pixels.as_ptr(), pixels.len(), self.frame) },
                "Encode video frame",
            )?;
        }
        self.frame += 1;
        Ok(())
    }
    pub fn audio(&mut self, stereo: &[f32]) -> Result<(), String> {
        if !stereo.len().is_multiple_of(2) {
            return Err("Incomplete stereo sample".into());
        }
        self.api.check(
            unsafe { (self.api.audio)(self.handle, stereo.as_ptr(), stereo.len() / 2) },
            "Encode audio",
        )
    }
    pub fn finish(mut self) -> Result<(), String> {
        if let Some(ext) = &mut self.external {
            ext.finish(self.handle)?
        }
        self.api.check(
            unsafe { (self.api.finish)(self.handle, self.frame) },
            "Finalize video",
        )
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        drop(self.external.take());
        unsafe { (self.api.free)(self.handle) }
    }
}

/// Audio-only MP4/MOV writer used when replacing audio tracks on an existing
/// video container without initializing a video encoder or GPU.
pub struct AudioWriter {
    api: Arc<Api>,
    handle: Handle,
}

impl AudioWriter {
    pub fn open(
        path: &Path,
        prores: bool,
        audio: Audio,
        audio_rate: u32,
        fps: u32,
    ) -> Result<Self, String> {
        if audio == Audio::Silent
            || (audio == Audio::Flac && prores)
            || audio_rate == 0
            || audio_rate > 192_000
            || !(1..=120).contains(&fps)
        {
            return Err("Invalid audio-only export settings".into());
        }
        let api = Api::load()?;
        let path = CString::new(path.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
        let opts = Options {
            width: 0,
            height: 0,
            fps: fps as i32,
            prores: prores.into(),
            hdr: 0,
            dv_level: 0,
            audio_rate: audio_rate as i32,
            audio_codec: audio as i32,
            faststart: 0,
            bitrate: 0,
        };
        let mut handle = std::ptr::null_mut();
        let code = unsafe { (api.open_audio)(&opts, path.as_ptr(), &raw mut handle) };
        if let Err(e) = api.check(code, "Open audio encoder") {
            unsafe { (api.free)(handle) };
            return Err(e);
        }
        Ok(Self { api, handle })
    }

    pub fn audio(&mut self, stereo: &[f32]) -> Result<(), String> {
        if !stereo.len().is_multiple_of(2) {
            return Err("Incomplete stereo sample".into());
        }
        self.api.check(
            unsafe { (self.api.audio)(self.handle, stereo.as_ptr(), stereo.len() / 2) },
            "Encode audio",
        )
    }

    pub fn finish(self) -> Result<(), String> {
        self.api.check(
            unsafe { (self.api.finish)(self.handle, 0) },
            "Finalize audio",
        )
    }
}

impl Drop for AudioWriter {
    fn drop(&mut self) {
        unsafe { (self.api.free)(self.handle) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_restore_rgb_from_the_signalled_lms_levels() {
        for (base, target, expected) in [(2492, 2851, 2228), (2851, 2492, 1868), (2492, 2492, 2048)]
        {
            let (l1, l3) = ContentLevels {
                lms: [0, base, 1900],
                rgb: [0, target, 1900],
            }
            .blocks();
            assert_eq!(l1.max_pq, base);
            assert_eq!(l3.max_pq_offset, expected);
            assert_eq!((l3.min_pq_offset, l3.avg_pq_offset), (2048, 2048));
            let reconstructed = f64::from(base) + (f64::from(expected) - 2048.0) * 4095.0 / 2048.0;
            assert!((reconstructed - f64::from(target)).abs() <= 1.0);
        }
    }

    #[test]
    fn profile84_rpu_matches_the_source_primaries_and_analysis_matrix() {
        let rpu = DoviRpu::profile84_config(&profile84()).unwrap();
        // Through the bitstream, as a player reads it.
        let nal = rpu.write_hevc_unspec62_nalu().unwrap();
        let dm = DoviRpu::parse_unspec62_nalu(&nal)
            .unwrap()
            .vdr_dm_data
            .unwrap();
        let l9: Vec<_> = dm.level_blocks_iter(9).collect();
        let [ExtMetadataBlock::Level9(l9)] = l9[..] else {
            panic!("expected one L9, got {l9:?}")
        };
        assert_eq!(
            l9.source_primary_index,
            MasteringDisplayPrimaries::BT709 as u8
        );
        assert_eq!((dm.source_min_pq, dm.source_max_pq), (62, 3079));
        // These are the Q14 rows used by analysis_codes in pack.wgsl.
        assert_eq!(
            [
                dm.rgb_to_lms_coef0,
                dm.rgb_to_lms_coef1,
                dm.rgb_to_lms_coef2,
                dm.rgb_to_lms_coef3,
                dm.rgb_to_lms_coef4,
                dm.rgb_to_lms_coef5,
                dm.rgb_to_lms_coef6,
                dm.rgb_to_lms_coef7,
                dm.rgb_to_lms_coef8,
            ],
            [7222, 8771, 390, 2654, 12430, 1300, 0, 422, 15962]
        );
    }

    #[cfg(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64")
    ))]
    #[test]
    #[ignore = "requires independent ffmpeg with 10-bit libx265 and ffprobe"]
    fn unavailable_hardware_falls_back_to_external_hevc() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fallback.mp4");
        let c = Config {
            width: 128,
            height: 96,
            fps: 30,
            bitrate: 1_000_000,
            prores: false,
            hdr: true,
            faststart: true,
            audio: Audio::Silent,
            audio_rate: 48_000,
            software: false,
            ffmpeg: "ffmpeg".into(),
        };
        let mut writer = Writer::open_with_encoders(
            &path,
            &c,
            Arc::new(AtomicBool::default()),
            &["unavailable-hevc-encoder", ""],
        )
        .unwrap();
        assert_eq!(writer.encoder, "libx265 · external ffmpeg");
        writer
            .video(&vec![64; 128 * 96 * 3], [0, 2500, 1800])
            .unwrap();
        writer.finish().unwrap();
        let probe = std::process::Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=codec_name,nb_frames",
                "-of",
                "json",
            ])
            .arg(path)
            .output()
            .unwrap();
        assert!(probe.status.success());
        let doc: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
        assert_eq!(doc["streams"][0]["codec_name"], "hevc");
        assert_eq!(doc["streams"][0]["nb_frames"], "1");
    }

    #[test]
    fn hardware_probe_retries_failures_and_checks_each_bitrate() {
        let mut opts = Options {
            width: 1920,
            height: 1080,
            fps: 60,
            prores: 0,
            hdr: 0,
            dv_level: 0,
            audio_rate: 48_000,
            audio_codec: 0,
            faststart: 1,
            bitrate: 18_000_000,
        };
        const NAME: &str = "test-hardware-encoder";
        assert!(probe_cached(NAME, &opts, || Err("busy".into())).is_err());
        probe_cached(NAME, &opts, || Ok(())).unwrap();
        probe_cached(NAME, &opts, || panic!("successful probe was repeated")).unwrap();
        opts.bitrate = 30_000_000;
        assert!(probe_cached(NAME, &opts, || Err("unsupported bitrate".into())).is_err());
    }
}
