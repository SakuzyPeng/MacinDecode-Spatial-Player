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
pub enum Quality {
    Standard,
    High,
    Archival,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent persisted export controls"
)]
pub struct Config {
    #[serde(with = "crate::playlist::native_path")]
    pub directory: PathBuf,
    pub base_camera: Option<crate::scene3d::camera::CameraState>,
    pub size: [u32; 2],
    pub fps: u32,
    pub samples: u32,
    pub hdr: bool,
    pub peak: u32,
    pub prores: bool,
    pub quality: Quality,
    pub software: bool,
    #[serde(with = "crate::playlist::native_path")]
    pub ffmpeg: PathBuf,
    pub sound: bool,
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
    pub room: bool,
    pub readout: MeterReadout,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            directory: PathBuf::new(),
            base_camera: None,
            size: [1920, 1080],
            fps: 60,
            samples: 4,
            hdr: false,
            peak: 600,
            prores: false,
            quality: Quality::High,
            software: false,
            ffmpeg: "ffmpeg".into(),
            sound: true,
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
            room: true,
            readout: MeterReadout::Momentary,
        }
    }
}
pub const SIZES: [[u32; 2]; 5] = [
    [1920, 1080],
    [2560, 1440],
    [3840, 2160],
    [1080, 1080],
    [1080, 1920],
];
impl Config {
    pub const PRORES_AVAILABLE: bool = false;
    const DOLBY_VISION_AVAILABLE: bool = false;

    pub fn hdr_available(&self) -> bool {
        self.prores || Self::DOLBY_VISION_AVAILABLE
    }

    pub fn validate(&mut self) {
        // Older preferences may select formats that are disabled in the export window.
        self.prores &= Self::PRORES_AVAILABLE;
        self.hdr &= self.hdr_available();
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
            audio: if self.sound {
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
