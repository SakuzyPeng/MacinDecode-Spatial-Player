#![allow(dead_code)]
use std::ffi::{c_char, c_void};

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Diagnostic {
    pub size: u32,
    pub level: i32,
    pub code: i32,
    pub reserved: u32,
    pub epoch: u64,
    pub generation: u64,
    pub element: u64,
    pub fields: u64,
    pub message: *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct RendererConfig {
    pub size: u32,
    pub renderer: i32,
    pub layout: *const c_char,
    pub sofa: *const c_char,
    pub geometry: i32,
    pub speaker_spread: i32,
    pub binaural_spread: i32,
    pub lfe: i32,
    pub smoothing: u32,
}
/// `adm_room_config_t` (v1.53). `metres_per_unit` 0 asks for automatic room
/// mapping (v1.49); a positive value is a fixed scale.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RoomConfig {
    pub size: u32,
    pub reserved: u32,
    pub room: *const c_void,
    pub hrir: *const c_char,
    pub metres_per_unit: f64,
    pub late_level_db: f64,
    pub source_levels_json: *const c_char,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct StreamConfig {
    pub size: u32,
    pub rendering: RendererConfig,
    pub input_rate: u32,
    pub output_rate: u32,
    pub input_samples: u32,
    pub output_frames: u32,
    pub watermark: u32,
    pub reserved: u32,
    pub input_bytes: u64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Element {
    pub size: u32,
    pub role: i32,
    pub id: u64,
    pub label: *const c_char,
    pub flags: u64,
    pub has_position: i32,
    pub reserved: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub identity: *const c_void,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct State {
    pub size: u32,
    pub reserved: u32,
    pub valid: u64,
    pub active: i32,
    pub gain: f32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub width: f32,
    pub height: f32,
    pub depth: f32,
    pub diffuse: f32,
    pub divergence: f32,
    pub channel_lock: i32,
    pub screen: i32,
    pub head_locked: i32,
    pub divergence_azimuth: f32,
    pub divergence_position: f32,
    pub has_lock_distance: i32,
    pub lock_distance: f32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Plane {
    pub size: u32,
    pub reserved: u32,
    pub id: u64,
    pub samples: *const f32,
    pub count: u32,
    pub stride: u32,
    pub has_signal: i32,
    pub reserved2: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Initial {
    pub size: u32,
    pub reserved: u32,
    pub id: u64,
    pub state: State,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Update {
    pub size: u32,
    pub reserved: u32,
    pub id: u64,
    pub offset: u32,
    pub ramp: u32,
    pub jump: i32,
    pub reserved2: u32,
    pub changed: u64,
    pub state: State,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Frame {
    pub size: u32,
    pub flags: u32,
    pub epoch: u64,
    pub generation: u64,
    pub start: i64,
    pub duration: u32,
    pub plane_count: u32,
    pub planes: *const Plane,
    pub initial_count: u32,
    pub update_count: u32,
    pub initial: *const Initial,
    pub updates: *const Update,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct OutputConfig {
    pub size: u32,
    pub kind: i32,
    pub layout: *const c_char,
    pub device: *const c_char,
    pub geometry: i32,
    pub reserved: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct OutputStatus {
    pub size: u32,
    pub state: i32,
    pub epoch: u64,
    pub consumed: u64,
    pub presented: u64,
    pub queued: u64,
    pub underruns: u64,
    pub clock: i32,
    pub recovering: i32,
    pub failed: i32,
    pub ended: i32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct HeadSample {
    pub size: u32,
    pub state: i32,
    pub sequence: u64,
    pub timestamp: f64,
    pub w: f64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct HptfConfig {
    pub size: u32,
    pub profile: *const c_char,
    pub preamp_mode: i32,
    pub reserved: u32,
    pub revision: u64,
}
/// One band of an editable cascade. `size` is the array stride, set on **every**
/// element, which is how the renderer walks a caller-owned array it did not
/// allocate. `kind` is `adm_hptf_band_type_t`; shelves carry `Q`, not slope `S`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct HptfBand {
    pub size: u32,
    pub kind: i32,
    pub enabled: i32,
    pub reserved: u32,
    pub fc_hz: f64,
    pub gain_db: f64,
    pub q: f64,
}
/// A complete, sample-rate-independent snapshot of a cascade. Nothing here is
/// retained past the setter that reads it.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct HptfParameters {
    pub size: u32,
    pub band_count: u32,
    pub bands: *const HptfBand,
    pub preamp_db: f64,
    pub preamp_mode: i32,
    pub reserved: u32,
    pub revision: u64,
}
/// v1.50: a profile file for each ear, applied as one revision.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HptfStereoConfig {
    pub size: u32,
    pub preamp_mode: i32,
    pub left: *const c_char,
    pub right: *const c_char,
    pub revision: u64,
}
/// v1.50: a cascade for each ear, applied as one revision.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HptfStereoParameters {
    pub size: u32,
    pub preamp_mode: i32,
    pub left_count: u32,
    pub right_count: u32,
    pub left_bands: *const HptfBand,
    pub right_bands: *const HptfBand,
    pub left_preamp_db: f64,
    pub right_preamp_db: f64,
    pub revision: u64,
}
/// v1.50: both ears of one applied revision. Only the outer `size` is set.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct HptfStereoInfo {
    pub size: u32,
    pub reserved: u32,
    pub left: HptfInfo,
    pub right: HptfInfo,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct HptfInfo {
    pub size: u32,
    pub enabled: i32,
    pub band_count: u32,
    pub sample_rate: u32,
    pub preamp_db: f32,
    pub auto_trim_db: f32,
    pub max_response_db: f32,
    pub reserved: u32,
    pub applied_revision: u64,
}

#[repr(C)]
#[derive(Default)]
pub struct OutputFormat {
    pub size: u32,
    pub sample_format: i32,
    pub sample_rate: u32,
    pub channels: u32,
    pub interleaved: i32,
    pub reserved: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct StreamStatus {
    pub size: u32,
    pub state: i32,
    pub epoch: u64,
    pub generation: u64,
    /// Samples submitted and not rendered yet.
    pub queued_samples: u64,
    pub queued_bytes: u64,
    pub buffered_frames: u64,
    pub media_frames_pulled: u64,
    pub underruns: u64,
    pub semantic_degradations: u64,
    pub semantic_policy_revision: u64,
    pub ring_fill: f32,
    pub ended: i32,
    pub failed: i32,
}

#[repr(C)]
#[derive(Default)]
pub struct PullResult {
    pub size: u32,
    pub flags: u32,
    pub epoch: u64,
    pub first_frame: u64,
    pub media_frames: u32,
    pub requested_frames: u32,
}
