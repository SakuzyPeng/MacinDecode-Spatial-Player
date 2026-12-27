use crate::{
    app::MeterReadout,
    scene3d::camera::{Camera, angle_delta},
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Motion {
    Static,
    Sway,
    Orbit,
    Pan,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Curve {
    Sine,
    EaseSquared,
    Linear,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sound {
    Aac,
    Alac,
    Flac,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioMode {
    VideoOnly,
    Binaural,
    Original,
    Dual,
}

impl AudioMode {
    pub const fn binaural(self) -> bool {
        matches!(self, Self::Binaural | Self::Dual)
    }
    pub const fn original(self) -> bool {
        matches!(self, Self::Original | Self::Dual)
    }
}

// Older preferences stored a single "sound" boolean.
fn read_audio_mode<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<AudioMode, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Mode(AudioMode),
        Legacy(bool),
    }
    Ok(match Stored::deserialize(deserializer)? {
        Stored::Mode(mode) => mode,
        Stored::Legacy(true) => AudioMode::Binaural,
        Stored::Legacy(false) => AudioMode::VideoOnly,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioTrack {
    Binaural,
    Original,
}
impl AudioTrack {
    pub const fn other(self) -> Self {
        match self {
            Self::Binaural => Self::Original,
            Self::Original => Self::Binaural,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    Standard,
    High,
    Archival,
}
/// How a highlight that is brighter than its colour allows reaches its level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rolloff {
    /// Scale the colour until its strongest primary reaches the level. The hue
    /// stays exact; a saturated orange's luminance stays well below the level.
    Hue,
    /// Scale until the luminance reaches the level, and where a primary would
    /// pass Peak, spend the rest on white: the highlight warms toward a glow.
    Luminance,
}

/// What each part of an HDR picture is allowed to reach, in nits on the HLG
/// reference display. The two papers are where the light, unlit surfaces sit;
/// the three highlights are the ceilings loud content rises to, each capped by
/// [`Config::peak`] when used but stored as set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Levels {
    pub lyrics: u32,
    pub artwork: u32,
    pub sung: u32,
    pub stage: u32,
    pub panel: u32,
    /// The meter panel follows the stage paper.
    pub linked: bool,
    pub objects: u32,
    pub trails: u32,
    pub tips: u32,
    pub rolloff: Rolloff,
}
impl Default for Levels {
    fn default() -> Self {
        Self {
            lyrics: 160,
            artwork: 100,
            sung: 320,
            stage: 100,
            panel: 100,
            linked: true,
            objects: 600,
            trails: 220,
            tips: 320,
            rolloff: Rolloff::Luminance,
        }
    }
}
/// The paper sliders' range; 203 nits is BT.2408's graphics white.
pub const PAPER_NITS: std::ops::RangeInclusive<u32> = 50..=203;
/// The highlight sliders' floor. Their top is the selected Peak.
pub const HIGHLIGHT_FLOOR_NITS: u32 = 80;
/// The signal's diffuse white: linear 1.0 in the composite.
pub const REFERENCE_WHITE_NITS: f32 = 203.0;

impl Levels {
    fn validate(&mut self) {
        let paper = |n: &mut u32| *n = (*n).clamp(*PAPER_NITS.start(), *PAPER_NITS.end());
        paper(&mut self.stage);
        paper(&mut self.panel);
        paper(&mut self.lyrics);
        paper(&mut self.artwork);
        for n in [
            &mut self.objects,
            &mut self.trails,
            &mut self.tips,
            &mut self.sung,
        ] {
            *n = (*n).clamp(HIGHLIGHT_FLOOR_NITS, 1000);
        }
    }
    pub fn panel(&self) -> u32 {
        if self.linked { self.stage } else { self.panel }
    }
    /// The levels a picture is made with: highlights capped by `peak`.
    #[allow(clippy::cast_precision_loss, reason = "nit levels are at most 1000")]
    pub fn resolve(&self, peak: u32) -> Resolved {
        let relative = |nits: u32| nits as f32 / REFERENCE_WHITE_NITS;
        Resolved {
            lyrics: relative(self.lyrics),
            artwork: relative(self.artwork),
            sung: relative(self.sung.min(peak)),
            stage: relative(self.stage),
            panel: relative(self.panel()),
            objects: relative(self.objects.min(peak)),
            trails: relative(self.trails.min(peak)),
            tips: relative(self.tips.min(peak)),
            peak: relative(peak),
            luminance: self.rolloff == Rolloff::Luminance,
        }
    }
}

/// [`Levels`] for one picture, relative to the 203-nit diffuse white that is
/// linear 1.0 in the composite.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Resolved {
    pub lyrics: f32,
    pub artwork: f32,
    pub sung: f32,
    pub stage: f32,
    pub panel: f32,
    pub objects: f32,
    pub trails: f32,
    pub tips: f32,
    pub peak: f32,
    pub luminance: bool,
}

impl Resolved {
    /// The same ink and reference measure feed the monitor headroom bound
    /// and the scene shader. Peak fitting happens once after blending.
    pub fn lyric_lights(self) -> ([f32; 3], f32) {
        let rgb = eframe::egui::Rgba::from(crate::theme::ACCENT);
        let gain = self.sung / super::render::measure(rgb, self.luminance);
        (
            [self.lyrics, self.artwork, gain],
            (gain * super::render::measure(rgb, false)).min(self.peak),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent persisted export controls"
)]
pub struct Config {
    pub lyrics: crate::lyrics::Style,
    pub cover_badge: bool,
    #[serde(skip)]
    pub lyric_offset: i32,
    #[serde(skip)]
    pub lyric_page: usize,
    #[serde(with = "crate::playlist::native_path")]
    pub directory: PathBuf,
    pub base_camera: Option<crate::scene3d::camera::CameraState>,
    pub size: [u32; 2],
    pub fps: u32,
    pub samples: u32,
    pub hdr: bool,
    pub peak: u32,
    pub levels: Levels,
    pub prores: bool,
    pub quality: Quality,
    pub software: bool,
    #[serde(with = "crate::playlist::native_path")]
    pub ffmpeg: PathBuf,
    #[serde(alias = "sound", deserialize_with = "read_audio_mode")]
    pub audio_mode: AudioMode,
    pub first_audio: AudioTrack,
    pub default_audio: AudioTrack,
    /// Group dual audio tracks into a mutually exclusive alternate group
    /// (enabled only on `default_audio`). Disable to leave both tracks enabled
    /// and ungrouped for ingest pipelines that skip disabled tracks.
    pub alternate_group: bool,
    pub mp4_audio: Sound,
    pub mov_audio: Sound,
    pub headphones: bool,
    pub normalize: bool,
    pub motion: Motion,
    pub curve: Curve,
    pub sway: [f32; 2],
    pub sway_period: f32,
    pub orbit_period: f32,
    pub orbit_pitch: f32,
    pub clockwise: bool,
    pub pan: [[f32; 2]; 2],
    pub labels: bool,
    pub db: bool,
    pub trails: bool,
    pub meters: bool,
    pub right: bool,
    pub hud: bool,
    /// The plan of what is beside and behind, in the listener's view.
    pub plan: bool,
    pub room: bool,
    pub readout: MeterReadout,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            lyrics: crate::lyrics::Style {
                mode: crate::lyrics::Mode::Off,
                ..Default::default()
            },
            cover_badge: false,
            lyric_offset: 0,
            lyric_page: 0,
            directory: PathBuf::new(),
            base_camera: None,
            size: [1920, 1080],
            fps: 60,
            samples: 4,
            hdr: false,
            peak: 600,
            levels: Levels::default(),
            prores: false,
            quality: Quality::High,
            software: false,
            ffmpeg: "ffmpeg".into(),
            audio_mode: AudioMode::Binaural,
            first_audio: AudioTrack::Binaural,
            default_audio: AudioTrack::Binaural,
            alternate_group: true,
            mp4_audio: Sound::Aac,
            mov_audio: Sound::Alac,
            headphones: false,
            normalize: false,
            motion: Motion::Sway,
            curve: Curve::Sine,
            sway: [18.0, 5.0],
            sway_period: 16.0,
            orbit_period: 44.0,
            orbit_pitch: 6.0,
            clockwise: true,
            pan: [[-32.0, 18.0], [42.0, 34.0]],
            labels: true,
            db: false,
            trails: true,
            meters: true,
            right: false,
            hud: true,
            plan: true,
            room: true,
            readout: MeterReadout::Momentary,
        }
    }
}
pub const SIZES: [[u32; 2]; 6] = [
    [1920, 1080],
    [2560, 1440],
    [3840, 2160],
    [1080, 1080],
    [1440, 1440],
    [1080, 1920],
];
impl Config {
    pub fn validate(&mut self) {
        if !SIZES.contains(&self.size) {
            self.size = [1920, 1080];
        }
        if ![30, 60, 120].contains(&self.fps) {
            self.fps = 60;
        }
        if self.samples != 8 {
            self.samples = 4;
        }
        if ![400, 600, 1000].contains(&self.peak) {
            self.peak = 600;
        }
        self.levels.validate();
        if self.mov_audio == Sound::Flac {
            self.mov_audio = Sound::Alac;
        }
        self.sway_period = self.sway_period.clamp(4.0, 60.0);
        self.orbit_period = self.orbit_period.clamp(12.0, 120.0);
    }
    #[allow(
        clippy::cast_possible_truncation,
        reason = "camera control angles are bounded f32 values evaluated on an f64 time axis"
    )]
    pub fn camera(&self, base: Camera, seconds: f64, duration: f64) -> Camera {
        // The last picture remains on screen through the end of its audio.
        // For a single-frame clip that picture is also the start of the pan.
        let seconds = seconds.min(duration);
        let az = base.azimuth_degrees();
        let el = base.elevation_degrees();
        let tau = std::f64::consts::TAU;
        let (yaw, pitch) = match self.motion {
            Motion::Static => return base,
            Motion::Sway => {
                let phase = tau * seconds / f64::from(self.sway_period.max(1.0));
                let sine = phase.sin();
                let y = match self.curve {
                    Curve::Sine => sine,
                    Curve::EaseSquared => sine.signum() * sine * sine,
                    Curve::Linear => sine.asin() * 2.0 / std::f64::consts::PI,
                };
                (
                    az + self.sway[0] * y as f32,
                    el + self.sway[1] * (phase * 0.5 + 0.4).sin() as f32,
                )
            }
            Motion::Orbit => {
                let turns = seconds / f64::from(self.orbit_period.max(1.0));
                (
                    az + (turns * 360.0 * if self.clockwise { 1.0 } else { -1.0 }) as f32,
                    el + self.orbit_pitch * (turns * tau).sin() as f32,
                )
            }
            Motion::Pan => {
                let t = (seconds / duration.max(1e-9)).clamp(0.0, 1.0) as f32;
                let u = t * t * (3.0 - 2.0 * t);
                (
                    self.pan[0][0] + angle_delta(self.pan[0][0], self.pan[1][0]) * u,
                    self.pan[0][1] + (self.pan[1][1] - self.pan[0][1]) * u,
                )
            }
        };
        base.with_angles(yaw, pitch)
    }
    pub fn bitrate(&self) -> i64 {
        let base = match self.quality {
            Quality::Standard => 10_000_000,
            Quality::High => 18_000_000,
            Quality::Archival => 30_000_000,
        };
        (base * i64::from(self.size[0]) * i64::from(self.size[1]) * i64::from(self.fps)
            / (1920 * 1080 * 60))
            .min(240_000_000)
    }
    pub fn encoder(&self, audio_rate: u32) -> macindecode_video_export::Config {
        use macindecode_video_export::Audio;
        let codec = if self.prores {
            self.mov_audio
        } else {
            self.mp4_audio
        };
        macindecode_video_export::Config {
            width: self.size[0],
            height: self.size[1],
            fps: self.fps,
            bitrate: self.bitrate(),
            prores: self.prores,
            hdr: self.hdr,
            // GPAC remuxes original/dual exports with moov ahead of mdat already;
            // standalone MP4 exports rely on FFmpeg faststart to move moov forward.
            faststart: !self.prores && !self.audio_mode.original(),
            audio: if self.audio_mode.binaural() {
                match codec {
                    Sound::Aac => Audio::Aac,
                    Sound::Alac => Audio::Alac,
                    Sound::Flac => Audio::Flac,
                }
            } else {
                Audio::Silent
            },
            audio_rate,
            software: self.software,
            ffmpeg: self.ffmpeg.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_binaural_heading_holds_the_last_picture_even_for_a_single_frame() {
        use crate::backend::offline::Timeline;
        use crate::scene3d::camera::Preset;
        let mut base = Camera::default();
        base.apply_preset(Preset::Listener, 1.);
        base.advance(1.);
        for end in [640, 1440] {
            let time = Timeline {
                start: 0,
                end,
                rate: 48_000,
                fps: 60,
            };
            let duration = time.motion_duration();
            for motion in [Motion::Pan, Motion::Orbit, Motion::Sway] {
                let settings = Config {
                    motion,
                    ..Default::default()
                };
                let last = settings.camera(base, duration, duration);
                assert_eq!(
                    settings.camera(base, duration + 320. / 48_000., duration),
                    last
                );
                if motion == Motion::Pan {
                    let [az, el] = settings.pan[usize::from(end > 800)];
                    assert_eq!(last, base.with_angles(az, el));
                }
            }
        }
    }

    #[test]
    fn migrate_legacy_audio_and_remember_track_order_separately_from_default() {
        for (old, mode) in [(true, AudioMode::Binaural), (false, AudioMode::VideoOnly)] {
            let loaded: Config = serde_json::from_value(serde_json::json!({"sound": old})).unwrap();
            assert_eq!(loaded.audio_mode, mode);
            assert_eq!(loaded.first_audio, AudioTrack::Binaural);
            assert_eq!(loaded.default_audio, AudioTrack::Binaural);
            assert!(loaded.alternate_group);
        }
        let config = Config {
            audio_mode: AudioMode::Dual,
            first_audio: AudioTrack::Original,
            default_audio: AudioTrack::Binaural,
            alternate_group: false,
            ..Default::default()
        };
        let loaded: Config =
            serde_json::from_value(serde_json::to_value(&config).unwrap()).unwrap();
        assert_eq!(loaded.audio_mode, config.audio_mode);
        assert_eq!(loaded.first_audio, config.first_audio);
        assert_eq!(loaded.default_audio, config.default_audio);
        assert!(!loaded.alternate_group);
    }

    #[test]
    fn faststart_is_enabled_only_for_standalone_mp4_exports() {
        for (prores, audio_mode, expected) in [
            (false, AudioMode::Binaural, true),
            (false, AudioMode::VideoOnly, true),
            (false, AudioMode::Original, false),
            (false, AudioMode::Dual, false),
            (true, AudioMode::Binaural, false),
            (true, AudioMode::Dual, false),
        ] {
            let config = Config {
                prores,
                audio_mode,
                ..Default::default()
            };
            assert_eq!(
                config.encoder(48_000).faststart,
                expected,
                "prores={prores}, mode={audio_mode:?}"
            );
        }
    }

    #[test]
    fn highlights_are_capped_by_peak_but_stored_as_set() {
        let mut config = Config {
            peak: 400,
            ..Default::default()
        };
        config.validate();
        assert_eq!(config.levels.objects, 600, "the stored value survives");
        let at = config.levels.resolve(config.peak);
        assert!((at.objects - 400. / REFERENCE_WHITE_NITS).abs() < 1e-6);
        assert!((at.peak - at.objects).abs() < 1e-6);
        assert!((at.trails - 220. / REFERENCE_WHITE_NITS).abs() < 1e-6);
        let at = config.levels.resolve(1000);
        assert!((at.objects - 600. / REFERENCE_WHITE_NITS).abs() < 1e-6);
    }

    #[test]
    fn the_meter_panel_follows_the_stage_paper_while_linked() {
        let mut levels = Levels {
            stage: 120,
            panel: 80,
            ..Default::default()
        };
        assert_eq!(levels.panel(), 120);
        levels.linked = false;
        assert_eq!(levels.panel(), 80);
        let at = levels.resolve(600);
        assert!((at.panel - 80. / REFERENCE_WHITE_NITS).abs() < 1e-6);
    }

    #[test]
    fn levels_are_clamped_and_default_when_absent_from_saved_settings() {
        let mut config: Config =
            serde_json::from_str(r#"{"hdr": true, "peak": 1000}"#).expect("older settings load");
        assert_eq!(config.levels, Levels::default());
        config.levels = Levels {
            stage: 10,
            panel: 900,
            objects: 5000,
            trails: 1,
            ..Default::default()
        };
        config.validate();
        let l = config.levels;
        assert_eq!(
            (l.stage, l.panel, l.objects, l.trails),
            (50, 203, 1000, HIGHLIGHT_FLOOR_NITS)
        );
    }
}
