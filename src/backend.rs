use core::fmt;
use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};

#[cfg(all(target_os = "macos", macinrender_output))]
mod atmos;
mod controller;
mod discrete;
mod headphones;
pub(crate) use headphones::HeadphoneCompensation;
#[cfg(any(feature = "decode", test))]
mod lfe;
#[cfg(macinrender_output)]
mod macinrender;
mod screen;
mod settings;
mod system_bed;
#[cfg(macinrender_output)]
mod track_gain;
pub use controller::SpatialOutputController;
pub(crate) use screen::ScreenMapping;
pub use screen::{ScreenCoordinates, ScreenGeometry, ScreenSettings};
pub use settings::{
    BinauralRenderer, OutputSettings, ROOM_METRES_PER_UNIT_DEFAULT, ROOM_METRES_PER_UNIT_RANGE,
    RoomChannelOverride, RoomFieldLevel, RoomLevels, RoomQuality, RoomScale, SpeakerLayout,
    SpeakerRenderer,
};
pub(crate) use system_bed::SystemBed;

// Transport and meter tests time the running stream. A small native SOFA keeps
// their deadlines independent of preparing the full D1 in a debug build.
#[cfg(all(test, macinrender_output))]
pub(crate) const TEST_SOFA: &str = concat!(
    env!("MACINRENDER_CORE_SOURCE"),
    "/tests/fixtures/sofa/simple.sofa"
);

#[cfg(all(test, macinrender_output))]
pub(crate) const TEST_ROOM: &str = concat!(
    env!("MACINRENDER_CORE_SOURCE"),
    "/tests/fixtures/room/synthetic/room.json"
);

#[cfg(macinrender_output)]
pub(crate) mod offline;
#[cfg(feature = "decode")]
#[cfg_attr(
    windows_spatial_output,
    allow(
        dead_code,
        reason = "the preview clock is built only where no renderer owns the FIFO"
    )
)]
mod preview;
#[cfg(windows_spatial_output)]
mod source;
// Deliberately not gated on Windows. It is arithmetic over cross-platform
// decoder types, and keeping it out of `source` is what lets its tests run
// everywhere instead of only where the render callback compiles.
#[cfg_attr(
    not(feature = "decode"),
    allow(
        dead_code,
        reason = "element state is resolved by the render callback and by the \
                  scene preview, and neither exists without a decoder"
    )
)]
mod state;
#[cfg(windows_spatial_output)]
mod windows;

use crate::decoder::{SceneQueueReader, SceneSignature};
use crate::scene_view::SceneViewMirror;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum OutputDeviceSelection {
    #[default]
    SystemDefault,
    EndpointId(String),
    /// Runtime binding only. A change in the static routes on the same endpoint
    /// must reopen the stream, without changing the saved device preference.
    #[serde(skip)]
    WindowsDiscrete {
        id: String,
        static_channels: std::collections::BTreeMap<u64, u32>,
    },
    /// Resolved at runtime so a format or endpoint change can use the normal
    /// seek/reopen path even though the user's selection is still `SystemDefault`.
    #[cfg(all(windows_spatial_output, macinrender_output))]
    #[serde(skip)]
    WindowsSystemDefault {
        id: String,
        geometry: macindecode_macinrender::SpeakerGeometry,
    },
}

impl OutputDeviceSelection {
    pub fn static_channels(&self) -> Option<&std::collections::BTreeMap<u64, u32>> {
        match self {
            Self::WindowsDiscrete {
                static_channels, ..
            } => Some(static_channels),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputDeviceInfo {
    id: String,
    label: String,
    is_default: bool,
    max_dynamic_objects: Option<u32>,
    #[cfg(windows_spatial_output)]
    pub(crate) native_static_mask:
        Option<Result<macindecode_windows_spatial_audio::NativeStaticMask, String>>,
    #[cfg(windows_spatial_output)]
    pub(crate) active_format:
        Option<Result<macindecode_windows_spatial_audio::ActiveSpatialFormat, String>>,
    spatial_error: Option<String>,
}

#[cfg(all(windows_spatial_output, macinrender_output))]
#[derive(Default)]
struct SystemEndpointCatalog {
    geometry: std::collections::HashMap<String, macindecode_macinrender::SpeakerGeometry>,
    selection: OutputDeviceSelection,
}

#[cfg(all(windows_spatial_output, macinrender_output))]
impl SystemEndpointCatalog {
    fn update(&mut self, devices: &[OutputDeviceInfo]) {
        use macindecode_macinrender::SpeakerGeometry as G;
        use macindecode_windows_spatial_audio::ActiveSpatialFormat as F;
        // A device can change format while another endpoint is the default.
        // Only successful reads replace the last observation for that ID.
        for device in devices {
            let Some(Ok(format)) = &device.active_format else {
                continue;
            };
            let geometry = match format {
                F::Off => G::WindowsSpatialOff,
                F::WindowsSonic => G::WindowsSonic,
                F::DolbyAtmosHeadphones => G::DolbyAtmosHeadphones,
                F::DtsHeadphoneX => G::DtsHeadphoneX,
                F::Other(_) => G::Standard,
            };
            self.geometry.insert(device.id.clone(), geometry);
        }
        self.selection = devices.iter().find(|d| d.is_default).map_or(
            OutputDeviceSelection::SystemDefault,
            |d| OutputDeviceSelection::WindowsSystemDefault {
                id: d.id.clone(),
                geometry: self.geometry.get(&d.id).copied().unwrap_or(G::Standard),
            },
        );
    }
}

impl OutputDeviceInfo {
    fn passthrough_plan(
        &self,
        source_count: usize,
        scene: Option<&SceneSignature>,
    ) -> discrete::Plan {
        #[cfg(windows_spatial_output)]
        let mask = self
            .native_static_mask
            .as_ref()
            .and_then(|value| value.as_ref().ok())
            .map(|m| m.0);
        #[cfg(not(windows_spatial_output))]
        let mask = None;
        discrete::Plan::new(source_count, scene, self.max_dynamic_objects, mask)
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub const fn is_default(&self) -> bool {
        self.is_default
    }

    pub const fn max_dynamic_objects(&self) -> Option<u32> {
        self.max_dynamic_objects
    }

    pub fn spatial_error(&self) -> Option<&str> {
        self.spatial_error.as_deref()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SpatialBackendKind {
    #[default]
    Automatic,
    WindowsSpatialAudio,
    #[serde(alias = "AppleAuSpatialMixer")]
    SystemSpatial,
    SafBinaural,
}

impl SpatialBackendKind {
    pub const ALL: [Self; 4] = [
        Self::Automatic,
        Self::WindowsSpatialAudio,
        Self::SystemSpatial,
        Self::SafBinaural,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::WindowsSpatialAudio => "Windows object passthrough",
            Self::SystemSpatial => "System spatial audio",
            Self::SafBinaural => "Software binaural",
        }
    }

    pub const fn availability(self) -> &'static str {
        match self {
            Self::Automatic => "Windows object passthrough / macOS system spatial audio",
            Self::WindowsSpatialAudio => "Dynamic objects, discrete speakers and one static LFE",
            Self::SystemSpatial => "Speaker bed through the system spatializer",
            Self::SafBinaural => "Stereo headphone output with SAF HRTF or Room",
        }
    }

    pub const fn resolved(self) -> Self {
        match self {
            Self::Automatic if cfg!(windows_spatial_output) => Self::WindowsSpatialAudio,
            Self::Automatic if cfg!(macinrender_output) => Self::SystemSpatial,
            _ => self,
        }
    }

    pub const fn supported(self) -> bool {
        match self {
            Self::Automatic => true,
            Self::WindowsSpatialAudio => cfg!(windows_spatial_output),
            Self::SystemSpatial | Self::SafBinaural => cfg!(macinrender_output),
        }
    }

    /// Whether the listener's orientation is this program's to hold.
    ///
    /// Under system spatial audio the system spatializer holds it and never
    /// says where it put it; with no output at all there is nothing to orient.
    /// Either way the tracker is left disabled and publishes an identity pose,
    /// so everything that offers or draws an orientation has to agree about
    /// when that pose means anything — the tracker's own enable, the Head page,
    /// the sensor window and the scene header puck all ask here.
    ///
    /// Ask a [`Self::resolved`] mode: `Automatic` is not an answer.
    pub const fn carries_head_orientation(self) -> bool {
        matches!(self, Self::SafBinaural | Self::WindowsSpatialAudio)
    }
}

impl fmt::Display for SpatialBackendKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.label())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(
    dead_code,
    reason = "one cross-platform phase is necessarily dormant on each target"
)]
pub enum OutputPhase {
    Unavailable,
    Idle,
    Initializing,
    Ready,
    Playing,
    Paused,
    Ended,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(
    dead_code,
    reason = "clock variants depend on the compiled output backends"
)]
enum OutputClock {
    Unknown,
    Callback,
    SystemMedia,
    Preview,
}

/// What the headphone compensation is doing to one ear, in player-owned terms.
///
/// The renderer's own status struct stays behind `backend/macinrender.rs`, the
/// same way `windows` and `raw` types do: this crosses into the UI, which is
/// compiled on platforms that have no renderer at all.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HptfReadout {
    pub enabled: bool,
    pub bands: u32,
    /// The rate the renderer designed the sections at; zero when nothing runs.
    pub rate: u32,
    pub preamp_db: f32,
    pub auto_trim_db: f32,
    /// Peak of the designed response over the audible band, preamp included.
    /// Above zero the profile can drive the feed into the output's ceiling.
    pub max_response_db: f32,
}

/// The renderer's own reading of a profile, handed back in player-owned terms
/// so it can be compared against `hptf_profile`'s.
///
/// It needs no output and opens no file, so the two readings can be checked
/// against each other the moment a profile is looked at rather than only once
/// one is playing. Both parsers get the same text rather than the same path,
/// which rules out "the file changed in between".
///
/// `None` means there is no renderer in this binary to ask. That is not the
/// same as agreement, but the panel treats both the same way — it says nothing
/// — because a cross-check can only ever report the difference it found.
/// Everything that decides what the headphone feed runs: the file, the preamp
/// policy, and the listener's own two knobs.
///
/// The knobs are kept beside the profile rather than folded into it, all the
/// way down to the renderer: a cascade is submitted as the file's bands
/// followed by the derived ones, so what the file asked for and what the
/// listener asked for never have to be told apart afterwards.
#[cfg(macinrender_output)]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HptfRequest {
    pub settings: macindecode_macinrender::HptfSettings,
    pub adjustment: crate::hptf_profile::Adjustment,
}

#[cfg(macinrender_output)]
impl HptfRequest {
    /// Hand this request to an output, synchronously. Call it from a
    /// preparation thread: both entrypoints design coefficients on the caller.
    pub fn apply(
        &self,
        control: &macindecode_macinrender::Control,
        revision: u64,
    ) -> Result<bool, String> {
        // With the knobs at rest there is nothing to append, so the renderer
        // reads the file itself — through the v1.39 entrypoint that does not
        // hold the output's controls while it does. Turning them back to zero
        // therefore restores exactly the path a build without knobs takes.
        if self.adjustment.is_flat() || self.settings.is_off() {
            return control.set_hptf(&self.settings, revision);
        }
        let left = tuned_profile(&self.settings.profile, self.adjustment)?;
        match &self.settings.right {
            None => control.set_hptf_parameters(&left, self.settings.auto_trim, revision),
            // The knobs are the listener's, not the headphone's, so both ears
            // take them — an ear with no profile of its own included.
            Some(right) => control.set_hptf_stereo_parameters(
                &left,
                &tuned_profile(right, self.adjustment)?,
                self.settings.auto_trim,
                revision,
            ),
        }
    }
}

/// One ear's profile with the knobs appended, in the renderer's terms. An
/// empty path is an ear with no profile, which still takes the knobs.
#[cfg(macinrender_output)]
fn tuned_profile(
    path: &str,
    adjustment: crate::hptf_profile::Adjustment,
) -> Result<macindecode_macinrender::HptfProfile, String> {
    let base = if path.is_empty() {
        crate::hptf_profile::Profile::default()
    } else {
        let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
        crate::hptf_profile::Profile::parse(&text)?
    };
    let profile = base.with(adjustment)?;
    Ok(macindecode_macinrender::HptfProfile {
        preamp_db: profile.preamp_db,
        bands: profile
            .cascade()
            .iter()
            .map(|band| macindecode_macinrender::HptfBand {
                kind: hptf_band_kind(band.kind),
                // Everything this side keeps is the cascade itself; a band that
                // was switched off never got this far.
                enabled: true,
                fc_hz: band.fc,
                gain_db: band.gain_db,
                q: band.q,
            })
            .collect(),
    })
}

/// The two halves of one mapping, kept adjacent so they cannot drift apart.
#[cfg(macinrender_output)]
fn hptf_band_kind(kind: crate::hptf_profile::BandType) -> macindecode_macinrender::HptfBandKind {
    use crate::hptf_profile::BandType;
    use macindecode_macinrender::HptfBandKind;
    match kind {
        BandType::Peaking => HptfBandKind::Peaking,
        BandType::LowShelf => HptfBandKind::LowShelf,
        BandType::HighShelf => HptfBandKind::HighShelf,
        BandType::LowPass => HptfBandKind::LowPass,
        BandType::HighPass => HptfBandKind::HighPass,
        BandType::BandPass => HptfBandKind::BandPass,
        BandType::Notch => HptfBandKind::Notch,
    }
}

#[cfg(macinrender_output)]
fn hptf_band_type(kind: macindecode_macinrender::HptfBandKind) -> crate::hptf_profile::BandType {
    use crate::hptf_profile::BandType;
    use macindecode_macinrender::HptfBandKind;
    match kind {
        HptfBandKind::Peaking => BandType::Peaking,
        HptfBandKind::LowShelf => BandType::LowShelf,
        HptfBandKind::HighShelf => BandType::HighShelf,
        HptfBandKind::LowPass => BandType::LowPass,
        HptfBandKind::HighPass => BandType::HighPass,
        HptfBandKind::BandPass => BandType::BandPass,
        HptfBandKind::Notch => BandType::Notch,
    }
}

#[cfg(macinrender_output)]
#[allow(
    clippy::unnecessary_wraps,
    reason = "the Option is the answer to \"is there a renderer to ask\", which \
              is only ever None on the build below"
)]
pub fn hptf_parse(text: &str) -> Option<Result<crate::hptf_profile::Profile, String>> {
    use crate::hptf_profile::Band;
    Some(
        macindecode_macinrender::parse_parametric_eq(text).map(|parsed| {
            crate::hptf_profile::Profile::of_bands(
                parsed.preamp_db,
                parsed
                    .bands
                    .iter()
                    // Only the switched-on bands: those are the cascade, and the
                    // cascade is what the other side keeps and draws. A disabled
                    // band reaches neither the audio nor the picture.
                    .filter(|band| band.enabled)
                    .map(|band| Band {
                        kind: hptf_band_type(band.kind),
                        fc: band.fc_hz,
                        gain_db: band.gain_db,
                        q: band.q,
                    })
                    .collect(),
            )
        }),
    )
}

#[cfg(not(macinrender_output))]
pub fn hptf_parse(_text: &str) -> Option<Result<crate::hptf_profile::Profile, String>> {
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputSnapshot {
    #[cfg(all(target_os = "macos", macinrender_output))]
    atmos_assist: Option<String>,
    queued_output_frames: Option<u64>,
    buffering: bool,
    clock: OutputClock,
    phase: OutputPhase,
    device_label: String,
    max_dynamic_objects: u32,
    reserved_dynamic_objects: u32,
    active_dynamic_objects: u32,
    render_updates: u64,
    submitted_frames: u64,
    playhead_frames: u64,
    object_buffer_submissions: u64,
    position_updates: u64,
    underruns: u64,
    error: Option<String>,
    /// Whether this is the scene preview rather than a real audio stream.
    ///
    /// A flag rather than an `OutputPhase` variant on purpose: the preview
    /// moves through Ready/Playing/Paused/Ended exactly like playback does, and
    /// every consumer that gates on phase — the transport, the timeline, the
    /// repaint cadence — should treat it the same. Only the words differ.
    preview: bool,
}

impl OutputSnapshot {
    #[cfg(all(target_os = "macos", macinrender_output))]
    pub fn atmos_assist_status(&self) -> Option<&str> {
        self.atmos_assist.as_deref()
    }

    fn idle() -> Self {
        Self {
            #[cfg(all(target_os = "macos", macinrender_output))]
            atmos_assist: None,
            queued_output_frames: None,
            buffering: false,
            clock: OutputClock::Unknown,
            phase: OutputPhase::Idle,
            device_label: "Default Windows audio endpoint".to_owned(),
            max_dynamic_objects: 0,
            reserved_dynamic_objects: 0,
            active_dynamic_objects: 0,
            render_updates: 0,
            submitted_frames: 0,
            playhead_frames: 0,
            object_buffer_submissions: 0,
            position_updates: 0,
            underruns: 0,
            error: None,
            preview: false,
        }
    }

    /// The scene view running without an audio device behind it.
    #[cfg(feature = "decode")]
    fn preview(phase: OutputPhase, reserved_dynamic_objects: u32, playhead_frames: u64) -> Self {
        Self {
            clock: OutputClock::Preview,
            phase,
            device_label: "Scene preview · no audio output".to_owned(),
            reserved_dynamic_objects,
            playhead_frames,
            preview: true,
            ..Self::idle()
        }
    }

    #[cfg(windows_spatial_output)]
    fn initializing(reserved_dynamic_objects: u32, playhead_frames: u64) -> Self {
        Self {
            phase: OutputPhase::Initializing,
            reserved_dynamic_objects,
            playhead_frames,
            ..Self::idle()
        }
    }

    #[cfg(not(windows_spatial_output))]
    fn unavailable(reason: impl Into<String>) -> Self {
        Self {
            phase: OutputPhase::Unavailable,
            error: Some(reason.into()),
            ..Self::idle()
        }
    }

    #[cfg(windows_spatial_output)]
    fn failed(error: impl Into<String>) -> Self {
        Self {
            phase: OutputPhase::Failed,
            error: Some(error.into()),
            ..Self::idle()
        }
    }

    /// Whether the scene is being previewed rather than played.
    pub const fn is_preview(&self) -> bool {
        self.preview
    }

    pub const fn phase(&self) -> OutputPhase {
        self.phase
    }

    pub fn device_label(&self) -> &str {
        &self.device_label
    }

    pub const fn max_dynamic_objects(&self) -> u32 {
        self.max_dynamic_objects
    }

    pub const fn reserved_dynamic_objects(&self) -> u32 {
        self.reserved_dynamic_objects
    }

    pub const fn active_dynamic_objects(&self) -> u32 {
        self.active_dynamic_objects
    }

    pub const fn render_updates(&self) -> u64 {
        self.render_updates
    }

    pub const fn submitted_frames(&self) -> u64 {
        self.submitted_frames
    }

    pub const fn playhead_frames(&self) -> u64 {
        self.playhead_frames
    }

    pub const fn object_buffer_submissions(&self) -> u64 {
        self.object_buffer_submissions
    }

    pub const fn position_updates(&self) -> u64 {
        self.position_updates
    }

    pub const fn underruns(&self) -> u64 {
        self.underruns
    }

    pub const fn queued_output_frames(&self) -> Option<u64> {
        self.queued_output_frames
    }
    pub const fn is_buffering(&self) -> bool {
        self.buffering
    }
    pub const fn clock_label(&self) -> &'static str {
        match self.clock {
            OutputClock::Unknown => "Unavailable",
            OutputClock::Callback => "Callback estimate",
            OutputClock::SystemMedia => "System media clock",
            OutputClock::Preview => "Scene preview clock",
        }
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub const fn is_playing(&self) -> bool {
        matches!(self.phase, OutputPhase::Playing)
    }

    pub const fn can_play(&self) -> bool {
        matches!(
            self.phase,
            OutputPhase::Ready | OutputPhase::Paused | OutputPhase::Playing
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputStreamConfig {
    request_id: u64,
    playback_epoch: u64,
    start_frame: u64,
    sample_rate: u32,
    scene_object_count: u32,
    has_lfe: bool,
    scene_signature: SceneSignature,
    output_device: OutputDeviceSelection,
}

impl OutputStreamConfig {
    #[cfg(any(windows_spatial_output, all(test, feature = "decode")))]
    fn reserved_dynamic_objects(&self) -> u32 {
        let fixed = self
            .output_device
            .static_channels()
            .map_or(0, std::collections::BTreeMap::len);
        self.scene_object_count - u32::try_from(fixed).expect("validated subset of the scene")
    }

    pub fn new(
        request_id: u64,
        playback_epoch: u64,
        start_frame: u64,
        sample_rate: u32,
        scene_signature: SceneSignature,
        output_device: OutputDeviceSelection,
    ) -> Result<Self, String> {
        let scene_object_count = u32::try_from(scene_signature.object_element_ids().len())
            .map_err(|_| "Scene object count exceeds the Windows API range".to_owned())?;
        if let Some(channels) = output_device.static_channels()
            && (channels.is_empty()
                || scene_signature.bed_speakers.len() != scene_object_count as usize
                || channels.keys().any(|id| {
                    scene_signature
                        .object_element_ids()
                        .binary_search(id)
                        .is_err()
                }))
        {
            return Err("Static speaker assignments do not match the discrete scene".into());
        }
        let has_lfe = scene_signature.lfe_element_id().is_some();
        Ok(Self {
            request_id,
            playback_epoch,
            start_frame,
            sample_rate,
            scene_object_count,
            has_lfe,
            scene_signature,
            output_device,
        })
    }

    #[cfg_attr(not(windows_spatial_output), allow(dead_code))]
    fn stream_compatible(&self, other: &Self) -> bool {
        self.request_id == other.request_id
            && self.sample_rate == other.sample_rate
            && self.scene_object_count == other.scene_object_count
            && self.has_lfe == other.has_lfe
            && self.scene_signature == other.scene_signature
            && self.output_device == other.output_device
    }
}

pub struct NativeOutputController {
    pose: Arc<crate::head_tracking::PoseMirror>,
    #[cfg(windows_spatial_output)]
    renderer: Option<macindecode_windows_spatial_audio::Renderer>,
    #[cfg(windows_spatial_output)]
    device_catalog: windows::DeviceCatalogWorker,
    #[cfg(all(windows_spatial_output, macinrender_output))]
    system_endpoint: SystemEndpointCatalog,
    config: Option<OutputStreamConfig>,
    /// The render callback's object positions, for the scene view. Held here
    /// rather than per stream so a device recovery or a compatible seek — both
    /// of which build a fresh render source — keep publishing into the same
    /// mirror instead of leaving the view blank until the next quantum.
    scene_view: Arc<SceneViewMirror>,
    /// Drives the scene view where no renderer does. Present only when this
    /// build has no spatial output backend, which is what keeps exactly one
    /// consumer popping the Scene FIFO.
    #[cfg(feature = "decode")]
    preview: Option<preview::ScenePreview>,
    snapshot: OutputSnapshot,
    #[cfg_attr(
        not(feature = "decode"),
        allow(dead_code, reason = "inspection-only builds have no output revisions")
    )]
    revision: u64,
    master_gain: f32,
    preferred_device: OutputDeviceSelection,
    devices: Vec<OutputDeviceInfo>,
    device_catalog_ready: bool,
    device_catalog_error: Option<String>,
}

#[cfg(any(windows_spatial_output, test))]
const fn output_phase_allows_source_replacement(phase: OutputPhase) -> bool {
    matches!(
        phase,
        OutputPhase::Initializing
            | OutputPhase::Ready
            | OutputPhase::Playing
            | OutputPhase::Paused
            | OutputPhase::Ended
    )
}

impl NativeOutputController {
    pub fn new() -> Self {
        #[cfg(windows_spatial_output)]
        let snapshot = OutputSnapshot::idle();
        // Two ways to have no output, and saying which one it is saves the
        // Windows user staring at a message about the wrong platform.
        #[cfg(not(target_os = "windows"))]
        let snapshot = OutputSnapshot::unavailable(
            "Windows Spatial Audio is only available in the Windows build",
        );
        #[cfg(all(target_os = "windows", not(feature = "decode")))]
        let snapshot = OutputSnapshot::unavailable(
            "This build has the decode feature off, so there is nothing to play",
        );
        Self {
            pose: Arc::new(crate::head_tracking::PoseMirror::default()),
            #[cfg(windows_spatial_output)]
            renderer: None,
            #[cfg(windows_spatial_output)]
            device_catalog: windows::DeviceCatalogWorker::spawn(),
            #[cfg(all(windows_spatial_output, macinrender_output))]
            system_endpoint: SystemEndpointCatalog::default(),
            config: None,
            scene_view: Arc::new(SceneViewMirror::new()),
            #[cfg(feature = "decode")]
            preview: None,
            snapshot,
            revision: 0,
            master_gain: 1.0,
            preferred_device: OutputDeviceSelection::SystemDefault,
            devices: Vec::new(),
            device_catalog_ready: false,
            device_catalog_error: None,
        }
    }

    pub fn ensure_configured(&mut self, config: &OutputStreamConfig, reader: SceneQueueReader) {
        #[cfg(windows_spatial_output)]
        if self.config.as_ref() == Some(config)
            && self.renderer.is_some()
            && output_phase_allows_source_replacement(self.snapshot.phase)
        {
            return;
        }
        #[cfg(not(windows_spatial_output))]
        if self.config.as_ref() == Some(config) {
            return;
        }
        #[cfg(windows_spatial_output)]
        if output_phase_allows_source_replacement(self.snapshot.phase)
            && let (Some(current), Some(renderer)) = (self.config.as_ref(), self.renderer.as_ref())
            && current.stream_compatible(config)
            && windows::replace_source(
                renderer,
                config,
                reader.clone(),
                Arc::clone(&self.scene_view),
                Arc::clone(&self.pose),
            )
            .is_ok()
        {
            self.config = Some(config.clone());
            return;
        }
        #[cfg(windows_spatial_output)]
        let restore_phase = self.snapshot.phase;
        self.reset();
        #[cfg(windows_spatial_output)]
        match windows::spawn(
            config,
            reader,
            Arc::clone(&self.scene_view),
            Arc::clone(&self.pose),
        ) {
            Ok(renderer) => {
                self.config = Some(config.clone());
                renderer.set_master_gain(self.master_gain);
                match restore_phase {
                    OutputPhase::Playing => renderer.play(),
                    OutputPhase::Paused => renderer.pause(),
                    _ => {}
                }
                self.renderer = Some(renderer);
                self.set_snapshot(OutputSnapshot::initializing(
                    config.reserved_dynamic_objects(),
                    config.start_frame,
                ));
            }
            Err(error) => self.set_snapshot(OutputSnapshot::failed(error)),
        }
        #[cfg(not(windows_spatial_output))]
        {
            self.config = Some(config.clone());
            #[cfg(feature = "decode")]
            {
                // Nothing else will drain this FIFO, so the preview both feeds
                // the stage and keeps the decoder from stalling at its bound.
                self.preview = Some(preview::ScenePreview::new(
                    reader,
                    Arc::clone(&self.scene_view),
                    config.scene_signature.clone(),
                    config.sample_rate,
                    config.start_frame,
                ));
                self.set_snapshot(OutputSnapshot::preview(
                    OutputPhase::Ready,
                    config.scene_object_count,
                    config.start_frame,
                ));
            }
            #[cfg(not(feature = "decode"))]
            drop(reader);
        }
    }

    /// The scene view's window onto the render callback.
    ///
    /// On builds without spatial output the preview writes this same mirror.
    #[must_use]
    pub fn scene_view(&self) -> &SceneViewMirror {
        &self.scene_view
    }

    pub fn reset(&mut self) {
        #[cfg(windows_spatial_output)]
        {
            self.renderer = None;
        }
        self.config = None;
        #[cfg(feature = "decode")]
        {
            self.preview = None;
        }
        #[cfg(feature = "decode")]
        self.set_snapshot(OutputSnapshot::idle());
    }

    #[cfg_attr(
        not(windows_spatial_output),
        allow(
            clippy::unused_self,
            reason = "the native renderer needs both Windows and a decoder"
        )
    )]
    pub fn poll(&mut self) {
        #[cfg(windows_spatial_output)]
        {
            if let Some(update) = self.device_catalog.poll() {
                match update {
                    Ok(devices) => {
                        #[cfg(macinrender_output)]
                        self.system_endpoint.update(&devices);
                        self.devices = devices;
                        self.device_catalog_ready = true;
                        self.device_catalog_error = None;
                    }
                    Err(error) => self.device_catalog_error = Some(error),
                }
            }
            if let Some(renderer) = self.renderer.as_ref() {
                self.set_snapshot(windows::snapshot(renderer.snapshot()));
            }
        }
    }

    /// Move the scene preview forward by one UI frame.
    ///
    /// A no-op wherever a renderer owns the FIFO: there the render callback is
    /// the clock, and a second consumer would steal blocks from it.
    #[cfg_attr(
        not(feature = "decode"),
        allow(
            unused_variables,
            clippy::unused_self,
            reason = "the preview has no decoded blocks to walk without the decode feature"
        )
    )]
    pub fn advance_preview(&mut self, playing: bool, now: Instant) {
        #[cfg(feature = "decode")]
        {
            let reserved = self.snapshot.reserved_dynamic_objects;
            let was_ready = self.snapshot.phase == OutputPhase::Ready;
            let Some(preview) = self.preview.as_mut() else {
                return;
            };
            preview.tick(playing, now);
            let phase = if preview.error().is_some() {
                OutputPhase::Failed
            } else if preview.has_ended() {
                OutputPhase::Ended
            } else if playing {
                OutputPhase::Playing
            } else if was_ready {
                // Nothing has been asked of it yet, so it is still merely ready
                // rather than paused partway through.
                OutputPhase::Ready
            } else {
                OutputPhase::Paused
            };
            let mut snapshot = OutputSnapshot::preview(phase, reserved, preview.playhead_frames());
            snapshot.error = preview.error().map(str::to_owned);
            self.set_snapshot(snapshot);
        }
    }

    #[cfg_attr(
        not(windows_spatial_output),
        allow(
            clippy::unused_self,
            reason = "the native renderer needs both Windows and a decoder"
        )
    )]
    pub fn play(&self) {
        #[cfg(windows_spatial_output)]
        if let Some(renderer) = self.renderer.as_ref() {
            renderer.play();
        }
    }

    #[cfg_attr(
        not(windows_spatial_output),
        allow(
            clippy::unused_self,
            reason = "the native renderer needs both Windows and a decoder"
        )
    )]
    pub fn pause(&self) {
        #[cfg(windows_spatial_output)]
        if let Some(renderer) = self.renderer.as_ref() {
            renderer.pause();
        }
    }

    pub fn set_master_gain(&mut self, gain: f32) {
        let gain = if gain.is_finite() {
            gain.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if (self.master_gain - gain).abs() <= f32::EPSILON {
            return;
        }
        self.master_gain = gain;
        #[cfg(windows_spatial_output)]
        if let Some(renderer) = self.renderer.as_ref() {
            renderer.set_master_gain(self.master_gain);
        }
    }

    pub const fn snapshot(&self) -> &OutputSnapshot {
        &self.snapshot
    }

    #[cfg(all(test, feature = "decode", not(windows_spatial_output)))]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub fn is_configured_for_playback(&self, request_id: u64, playback_epoch: u64) -> bool {
        self.config.as_ref().is_some_and(|config| {
            config.request_id == request_id && config.playback_epoch == playback_epoch
        })
    }

    #[cfg(test)]
    pub fn preferred_device(&self) -> &OutputDeviceSelection {
        &self.preferred_device
    }

    pub fn set_preferred_device(&mut self, selection: OutputDeviceSelection) -> bool {
        if self.preferred_device == selection {
            return false;
        }
        self.preferred_device = selection;
        true
    }

    pub fn devices(&self) -> &[OutputDeviceInfo] {
        &self.devices
    }

    pub fn device_catalog_error(&self) -> Option<&str> {
        self.device_catalog_error.as_deref()
    }

    pub const fn device_catalog_ready(&self) -> bool {
        self.device_catalog_ready
    }

    pub fn resolved_device(
        &self,
        source_count: usize,
        scene: Option<&SceneSignature>,
    ) -> Option<OutputDeviceSelection> {
        let resolve = |device: &OutputDeviceInfo| {
            device
                .passthrough_plan(source_count, scene)
                .bind(&device.id)
        };
        if let OutputDeviceSelection::EndpointId(id) = &self.preferred_device
            && let Some(preferred) = self.devices.iter().find(|d| d.id == *id).and_then(resolve)
        {
            return Some(preferred);
        }
        if let Some(default) = self.devices.iter().find(|d| d.is_default).and_then(resolve) {
            return Some(default);
        }
        // Wait for the first inventory so a discrete file doesn't optimistically
        // open an all-dynamic stream before the speaker mask is known.
        #[cfg(windows_spatial_output)]
        if scene.is_some_and(|s| !s.bed_speakers.is_empty()) {
            return None;
        }
        (!self.device_catalog_ready).then_some(OutputDeviceSelection::SystemDefault)
    }

    pub fn configured_device(&self) -> Option<&OutputDeviceSelection> {
        self.config.as_ref().map(|config| &config.output_device)
    }

    #[cfg(feature = "decode")]
    fn set_snapshot(&mut self, snapshot: OutputSnapshot) {
        if self.snapshot != snapshot {
            self.snapshot = snapshot;
            self.revision = self.revision.saturating_add(1);
        }
    }
}

impl Default for NativeOutputController {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(all(test, feature = "decode", not(windows_spatial_output)))]
mod preview_tests {
    use super::*;
    use crate::decoder::{
        DecodedSceneBlock, PlaybackKey, SceneObjectPcm, SharedSceneQueue, SpatialObjectState,
        SpatialPosition, scene_queue_pair,
    };
    use std::time::Duration;

    fn block(start: i64, id: u64) -> DecodedSceneBlock {
        DecodedSceneBlock::new(
            48_000,
            start,
            2048,
            1,
            0,
            None,
            true,
            vec![SceneObjectPcm::new(
                id,
                Some(SpatialObjectState::new(
                    true,
                    Some(SpatialPosition::new(0.0, 0.0, 0.0)),
                    Some(1.0),
                    true,
                )),
                vec![0.0; 2048],
            )],
            None,
            Vec::new(),
        )
    }

    fn configure(
        output: &mut NativeOutputController,
        epoch: u64,
        start: u64,
        blocks: Vec<DecodedSceneBlock>,
    ) -> SharedSceneQueue {
        let key = PlaybackKey::new(1, epoch);
        let config = OutputStreamConfig::new(
            1,
            epoch,
            start,
            48_000,
            SceneSignature::from_block(blocks.first().expect("initial block")),
            OutputDeviceSelection::SystemDefault,
        )
        .expect("preview config");
        let (queue, reader) = scene_queue_pair(key);
        for block in blocks {
            queue.try_push(key, block).expect("queue block");
        }
        output.ensure_configured(&config, reader);
        queue
    }

    #[test]
    fn resetting_a_preview_disables_transport_and_updates_revision() {
        let mut output = NativeOutputController::new();
        let _queue = configure(&mut output, 0, 0, vec![block(0, 7)]);
        let now = Instant::now();
        output.advance_preview(true, now);
        output.advance_preview(true, now + Duration::from_millis(10));
        assert!(output.snapshot().is_playing());
        let revision = output.revision();
        output.reset();
        assert!(!output.snapshot().can_play());
        assert!(!output.snapshot().is_preview());
        assert_eq!(output.snapshot().playhead_frames(), 0);
        assert!(output.revision() > revision);
        output.advance_preview(true, now + Duration::from_secs(10));
        assert_eq!(output.snapshot().phase(), OutputPhase::Idle);
    }

    #[test]
    fn a_topology_failure_can_be_reconfigured_into_a_fresh_preview() {
        let mut output = NativeOutputController::new();
        let _old_queue = configure(&mut output, 0, 0, vec![block(0, 7), block(2048, 8)]);
        let now = Instant::now();
        output.advance_preview(true, now);
        output.advance_preview(true, now + Duration::from_millis(100));
        assert_eq!(output.snapshot().phase(), OutputPhase::Failed);
        assert_eq!(output.snapshot().playhead_frames(), 2048);
        assert!(output.snapshot().is_preview());
        assert!(
            output
                .snapshot()
                .error()
                .is_some_and(|error| error.starts_with("Scene dynamic-object element IDs changed"))
        );

        let _new_queue = configure(&mut output, 1, 2048, vec![block(2048, 8)]);
        let resumed = now + Duration::from_secs(10);
        output.advance_preview(true, resumed);
        assert_eq!(
            output.snapshot().playhead_frames(),
            2048,
            "reconfiguration resets the clock"
        );
        output.advance_preview(true, resumed + Duration::from_millis(10));
        assert_eq!(output.snapshot().phase(), OutputPhase::Playing);
        assert!(output.snapshot().error().is_none());
        let frame = output
            .scene_view()
            .read(PlaybackKey::new(1, 1))
            .expect("new epoch scene");
        assert_eq!(frame.objects()[0].element_id, 8);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `windows_spatial_output` is emitted by `build.rs`, so nothing in the compiler
    /// checks that it still means what it is documented to mean. A typo in the
    /// env var it reads would not fail any build: every `#[cfg(windows_spatial_output)]`
    /// item would simply vanish, and the Windows build would compile cleanly
    /// with no audio path at all. This test is the only thing standing between
    /// that mistake and a silent release.
    #[test]
    fn the_derived_gate_is_exactly_windows_and_a_decoder() {
        assert_eq!(
            cfg!(windows_spatial_output),
            cfg!(target_os = "windows") && cfg!(feature = "decode"),
        );
    }

    fn signature(generation: u32, ids: &[u64]) -> SceneSignature {
        SceneSignature::new(generation, 0, Some(7), ids.to_vec(), None)
    }

    fn device(id: &str, is_default: bool, capacity: Option<u32>) -> OutputDeviceInfo {
        OutputDeviceInfo {
            id: id.to_owned(),
            label: id.to_owned(),
            is_default,
            max_dynamic_objects: capacity,
            #[cfg(windows_spatial_output)]
            native_static_mask: None,
            #[cfg(windows_spatial_output)]
            active_format: None,
            spatial_error: capacity.is_none().then(|| "unsupported".to_owned()),
        }
    }

    #[cfg(all(windows_spatial_output, macinrender_output))]
    #[test]
    fn system_geometry_tracks_the_actual_endpoint_and_keeps_transient_errors_local() {
        use macindecode_macinrender::SpeakerGeometry as G;
        use macindecode_windows_spatial_audio::ActiveSpatialFormat as F;
        let mut catalog = SystemEndpointCatalog::default();
        let mut a = device("a", true, Some(0));
        let mut b = device("b", false, Some(0));
        let binding = |id: &str, geometry| OutputDeviceSelection::WindowsSystemDefault {
            id: id.into(),
            geometry,
        };
        for (format, expected) in [
            (F::Off, G::WindowsSpatialOff),
            (F::WindowsSonic, G::WindowsSonic),
            (F::DolbyAtmosHeadphones, G::DolbyAtmosHeadphones),
            (F::DtsHeadphoneX, G::DtsHeadphoneX),
            (F::Other("HDMI".into()), G::Standard),
        ] {
            a.active_format = Some(Ok(format));
            catalog.update(std::slice::from_ref(&a));
            assert_eq!(catalog.selection, binding("a", expected));
            a.active_format = Some(Err("temporarily unavailable".into()));
            catalog.update(std::slice::from_ref(&a));
            assert_eq!(catalog.selection, binding("a", expected));
        }
        a.active_format = Some(Ok(F::DolbyAtmosHeadphones));
        b.active_format = Some(Ok(F::WindowsSonic));
        catalog.update(&[a.clone(), b.clone()]);
        // B was observed before it became the default. A then disconnects.
        b.is_default = true;
        b.active_format = None;
        catalog.update(&[b]);
        assert_eq!(catalog.selection, binding("b", G::WindowsSonic));
        catalog.update(&[]);
        assert_eq!(catalog.selection, OutputDeviceSelection::SystemDefault);
        a.active_format = Some(Err("reconnecting".into()));
        catalog.update(&[a]);
        assert_eq!(catalog.selection, binding("a", G::DolbyAtmosHeadphones));
        catalog.update(&[device("new", true, Some(0))]);
        assert_eq!(catalog.selection, binding("new", G::Standard));
    }

    #[test]
    fn backend_labels_are_unique_and_non_empty() {
        for (index, backend) in SpatialBackendKind::ALL.iter().enumerate() {
            assert!(!backend.label().is_empty());
            assert!(
                SpatialBackendKind::ALL[..index]
                    .iter()
                    .all(|previous| previous.label() != backend.label())
            );
        }
    }

    #[test]
    fn unavailable_preferred_device_temporarily_resolves_to_default() {
        let mut output = NativeOutputController::new();
        output.devices = vec![device("default", true, Some(16))];
        output.preferred_device = OutputDeviceSelection::EndpointId("headphones".to_owned());
        assert_eq!(
            output.resolved_device(8, None),
            Some(OutputDeviceSelection::EndpointId("default".to_owned()))
        );

        output.devices.push(device("headphones", false, Some(16)));
        assert_eq!(
            output.resolved_device(8, None),
            Some(OutputDeviceSelection::EndpointId("headphones".to_owned()))
        );
    }

    #[test]
    fn insufficient_endpoint_capacity_falls_back_without_forgetting_preference() {
        let mut output = NativeOutputController::new();
        output.devices = vec![
            device("default", true, Some(32)),
            device("small", false, Some(4)),
        ];
        output.preferred_device = OutputDeviceSelection::EndpointId("small".to_owned());
        assert_eq!(
            output.resolved_device(8, None),
            Some(OutputDeviceSelection::EndpointId("default".to_owned()))
        );
        assert_eq!(
            output.preferred_device(),
            &OutputDeviceSelection::EndpointId("small".to_owned())
        );
    }

    #[cfg(windows_spatial_output)]
    #[test]
    fn discrete_admission_uses_the_selected_endpoints_own_speakers() {
        use macindecode_windows_spatial_audio::NativeStaticMask;
        let block = crate::apac::FixedLayout::TwentyTwoTwo
            .layout()
            .scene_block(48_000, 0, &[])
            .unwrap();
        let scene = SceneSignature::from_block(&block);
        let mut output = controller::SpatialOutputController::new();
        output.install_settings(OutputSettings {
            mode: SpatialBackendKind::WindowsSpatialAudio,
            native_device: OutputDeviceSelection::EndpointId("hdmi".into()),
            ..Default::default()
        });
        assert_eq!(output.resolved_device(22, Some(&scene)), None);
        let mut hdmi = device("hdmi", false, Some(20));
        hdmi.native_static_mask = Some(Ok(NativeStaticMask(0x1ffe)));
        assert_eq!(
            output.required_dynamic_objects(22, Some(&scene), Some(&hdmi)),
            Some(11)
        );
        let mut stereo = device("stereo", true, Some(128));
        stereo.native_static_mask = Some(Err("probe unavailable".into()));
        assert_eq!(
            output.required_dynamic_objects(22, Some(&scene), Some(&stereo)),
            Some(22)
        );
        let mut native = NativeOutputController::new();
        native.set_preferred_device(output.preferred_device().clone());
        native.devices = vec![stereo, hdmi];
        let route = native.resolved_device(22, Some(&scene)).unwrap();
        assert!(
            matches!(route, OutputDeviceSelection::WindowsDiscrete { id, static_channels } if id == "hdmi" && static_channels.len() == 11)
        );
        native.devices[1].native_static_mask = None;
        assert_eq!(
            native.resolved_device(22, Some(&scene)),
            Some(OutputDeviceSelection::EndpointId("stereo".into()))
        );
        native.devices[1].max_dynamic_objects = Some(22);
        assert_eq!(
            native.resolved_device(22, Some(&scene)),
            Some(OutputDeviceSelection::EndpointId("hdmi".into()))
        );
    }

    #[test]
    fn preferred_device_round_trips_through_persistent_json() {
        let selection = OutputDeviceSelection::EndpointId("endpoint-id".to_owned());
        let encoded = serde_json::to_string(&selection).expect("serialize device selection");
        let decoded: OutputDeviceSelection =
            serde_json::from_str(&encoded).expect("deserialize device selection");
        assert_eq!(decoded, selection);
    }

    #[test]
    fn source_replacement_requires_the_complete_scene_signature() {
        let first = OutputStreamConfig::new(
            1,
            1,
            0,
            48_000,
            signature(3, &[10, 20]),
            OutputDeviceSelection::SystemDefault,
        )
        .expect("first config");
        let same_scene_new_epoch = OutputStreamConfig::new(
            1,
            2,
            96_000,
            48_000,
            signature(3, &[20, 10]),
            OutputDeviceSelection::SystemDefault,
        )
        .expect("replacement config");
        let changed_ids = OutputStreamConfig::new(
            1,
            2,
            96_000,
            48_000,
            signature(3, &[10, 30]),
            OutputDeviceSelection::SystemDefault,
        )
        .expect("changed config");
        assert!(first.stream_compatible(&same_scene_new_epoch));
        assert!(!first.stream_compatible(&changed_ids));
    }

    #[test]
    fn failed_output_is_not_eligible_for_source_replacement() {
        assert!(!output_phase_allows_source_replacement(OutputPhase::Failed));
        assert!(output_phase_allows_source_replacement(OutputPhase::Ended));
    }

    #[test]
    fn known_incompatible_default_endpoint_waits_for_recovery() {
        let mut output = NativeOutputController::new();
        output.device_catalog_ready = true;
        output.devices = vec![device("default", true, Some(2))];
        assert_eq!(output.resolved_device(8, None), None);

        output.devices = vec![device("default", true, Some(16))];
        assert_eq!(
            output.resolved_device(8, None),
            Some(OutputDeviceSelection::EndpointId("default".to_owned()))
        );
    }
}
