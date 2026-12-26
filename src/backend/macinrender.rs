use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::state::{
    KWeighting, element_state_at, lfe_render_state, listener_render_state, remaining_ramps,
    state_at_updates, unclamped_listener_render_state, validate_block,
};
use super::{
    OutputDeviceInfo, OutputDeviceSelection, OutputPhase, OutputSettings, OutputSnapshot,
    OutputStreamConfig, SpatialBackendKind,
};
use crate::decoder::{
    DecodedSceneBlock, SceneMetadataUpdate, SceneQueueReader, SceneSignature, SpatialObjectState,
};
use crate::head_tracking::NativeTarget;
use crate::room_package::RoomGeometry;
use crate::scene_view::{
    LFE_METER_SLOT, LfeView, LoudnessBin, MAX_VIEW_OBJECTS, METER_SLOTS, ObjectEnergy, ObjectView,
    SceneViewMirror, loudness_bin_frames,
};
use macindecode_macinrender as native;

#[cfg(all(test, posebridge_input))]
#[path = "macinrender/underrun_probe.rs"]
mod underrun_probe;

mod metadata;
use metadata::TripleBalanceMetadata;
pub(super) use metadata::demo_incompatibility;

const HISTORY_BYTES: usize = 16 * 1024 * 1024;

pub(super) struct PreparedSession {
    config: native::Config,
    session: Option<native::Session>,
}
impl PreparedSession {
    pub fn new(
        settings: &OutputSettings,
        sample_rate: u32,
        device: &OutputDeviceSelection,
        scene: Option<&SceneSignature>,
    ) -> Result<Self, String> {
        let config = native_config(settings, sample_rate, device, scene);
        let session = create_session(&config)?;
        Ok(Self {
            config,
            session: Some(session),
        })
    }
    fn take(mut self, config: &native::Config) -> Result<native::Session, String> {
        if self.config.output == native::OutputKind::SystemSpatial
            && config.output == self.config.output
            && (self.config.device_id != config.device_id
                || self.config.renderer.endpoint_geometry != config.renderer.endpoint_geometry)
        {
            // The OS default can change during the asynchronous seek/handoff.
            drop(self);
            return create_session(config);
        }
        if &self.config != config {
            // Preparation can straddle a seek into another bed layout. Keep
            // validating the device and other settings, but bind the new IDs.
            if let (Some(prepared), Some(current)) =
                (&mut self.config.renderer.room, &config.renderer.room)
            {
                prepared
                    .source_levels_json
                    .clone_from(&current.source_levels_json);
            } else if !self.config.renderer.binaural && !config.renderer.binaural {
                self.config
                    .renderer
                    .layout
                    .clone_from(&config.renderer.layout);
                self.config.renderer.speaker_renderer = config.renderer.speaker_renderer;
                self.config.renderer.split_lfe = config.renderer.split_lfe;
            }
            if &self.config == config {
                drop(self);
                return create_session(config);
            }
            return Err(
                "The prepared output no longer matches the playback format or device".into(),
            );
        }
        Ok(self
            .session
            .take()
            .expect("prepared session is consumed once"))
    }
}
impl Drop for PreparedSession {
    fn drop(&mut self) {
        if let Some(session) = self.session.take() {
            // A cancelled device can take time to shut down. Never join its
            // native callbacks on the UI thread.
            let _ = thread::Builder::new()
                .name("discard-prepared-output".into())
                .spawn(move || drop(session));
        }
    }
}

impl OutputDeviceSelection {
    #[cfg_attr(
        not(windows_spatial_output),
        allow(
            clippy::unused_self,
            reason = "only Windows associates geometry with the resolved endpoint"
        )
    )]
    pub(super) fn renderer_for(
        &self,
        settings: &OutputSettings,
        scene: Option<&SceneSignature>,
    ) -> native::RendererSettings {
        let base = settings.renderer_for(scene);
        #[cfg(all(windows_spatial_output, macinrender_output))]
        if let Self::WindowsSystemDefault { geometry, .. } = self
            && settings.mode.resolved() == SpatialBackendKind::SystemSpatial
        {
            return native::RendererSettings {
                endpoint_geometry: Some(*geometry),
                ..base
            };
        }
        base
    }
}

fn native_config(
    settings: &OutputSettings,
    sample_rate: u32,
    device: &OutputDeviceSelection,
    scene: Option<&SceneSignature>,
) -> native::Config {
    let kind = if settings.mode.resolved() == SpatialBackendKind::SafBinaural {
        native::OutputKind::Stereo
    } else {
        native::OutputKind::SystemSpatial
    };
    #[cfg(test)]
    let kind = if settings.null_output {
        native::OutputKind::Null
    } else {
        kind
    };
    native::Config {
        renderer: device.renderer_for(settings, scene),
        output: kind,
        device_id: match (kind, device) {
            #[cfg(all(windows_spatial_output, macinrender_output))]
            (
                native::OutputKind::SystemSpatial,
                OutputDeviceSelection::WindowsSystemDefault { id, .. },
            ) => id.clone(),
            (native::OutputKind::Stereo, OutputDeviceSelection::EndpointId(id)) => id.clone(),
            _ => String::new(),
        },
        input_rate: sample_rate,
    }
}

/// The room's virtual speakers that play this programme. One in channels has
/// speakers already and keeps those.
fn virtual_speakers(
    renderer: &native::RendererSettings,
    signature: &SceneSignature,
) -> Option<native::SpeakerArray> {
    let room = renderer.room.as_ref().filter(|_| renderer.binaural)?;
    room.speakers
        .filter(|_| super::SystemBed::from_scene(signature).is_none())
}

fn adaptive_lfe_copy(renderer: &native::RendererSettings) -> bool {
    !renderer.binaural
        && renderer.layout == "9+10+3"
        && renderer.split_lfe
        && renderer.speaker_renderer == native::SpeakerRenderer::SafVbap
}

/// Reserve both slots even when a room switch changes how many subwoofers
/// they drive. The generation stays the same through the crossfade.
fn paired_lfes(renderer: &native::RendererSettings, signature: &SceneSignature) -> bool {
    adaptive_lfe_copy(renderer)
        || virtual_speakers(renderer, signature).is_some_and(|array| array.lfes() == 2)
}

/// Whether two LFEs have one destination between them.
fn folds_lfes(renderer: &native::RendererSettings, signature: &SceneSignature) -> bool {
    signature.lfe_element_ids().len() > 1
        && (renderer.speaker_renderer == native::SpeakerRenderer::TripleBalance
            || virtual_speakers(renderer, signature).is_some_and(|array| array.lfes() == 1))
}

fn independent_lfe_destinations(
    renderer: &native::RendererSettings,
    source: Option<crate::apac::FixedLayout>,
    room_spatial_lfe: bool,
) -> bool {
    if !renderer.binaural {
        return renderer.layout == "9+10+3";
    }
    room_spatial_lfe
        && source == Some(crate::apac::FixedLayout::TwentyTwoTwo)
        && renderer
            .room
            .as_ref()
            .is_some_and(|room| room.metres_per_unit.is_none())
}

pub(super) fn session_renderer(renderer: &native::RendererSettings) -> native::RendererSettings {
    let mut native = renderer.clone();
    if adaptive_lfe_copy(renderer) {
        // The player supplies both destinations. Core's unconditional split
        // would sum them again and erase independent dual-LFE content.
        native.split_lfe = false;
    }
    native
}

/// The running session can switch its package and reflection levels. Keep
/// the initial listener binding, quality, scale and screens in its reuse key.
fn room_session(renderer: &native::RendererSettings) -> Option<(bool, native::RoomSettings)> {
    let mut room = renderer.room.clone().filter(|_| renderer.binaural)?;
    let builtin_hrir = room.manifest.is_empty() && room.hrir.is_empty();
    room.manifest.clear();
    room.early_db = Some(0);
    room.late_db = Some(0);
    room.source_levels_json = None;
    Some((builtin_hrir, room))
}

fn create_session(config: &native::Config) -> Result<native::Session, String> {
    let mut native = config.clone();
    native.renderer = session_renderer(&config.renderer);
    native::Session::new(&native)
}

fn renderer_lfes(
    signature: &SceneSignature,
    renderer: &native::RendererSettings,
) -> Result<Vec<u64>, String> {
    let lfes = signature.lfe_element_ids();
    if folds_lfes(renderer, signature) {
        // The folded PCM carries the first ID. Source meters keep both IDs.
        return Ok(lfes[..1].to_vec());
    }
    let mut ids = lfes.to_vec();
    if paired_lfes(renderer, signature) && lfes.len() == 1 {
        let mut id = u64::MAX;
        while signature.object_element_ids().contains(&id) || lfes.contains(&id) {
            id = id.checked_sub(1).ok_or("No free Scene ID for second LFE")?;
        }
        ids.push(id);
    }
    Ok(ids)
}

pub(super) fn configure_generation(
    session: &mut native::Session,
    epoch: u64,
    signature: &SceneSignature,
    renderer: &native::RendererSettings,
) -> Result<(), String> {
    let generation = u64::from(signature.configuration_generation());
    let lfes = renderer_lfes(signature, renderer)?;
    if let Some(array) = virtual_speakers(renderer, signature) {
        let objects = signature.object_element_ids();
        return session.configure_on_speakers(epoch, generation, array, objects, &lfes);
    }
    if !renderer.binaural
        && let Some(layout) = super::SystemBed::from_scene(signature)
    {
        let mut speakers = Vec::new();
        let mut objects = Vec::new();
        for channel in &signature.bed_speakers {
            if let Some(label) = layout.channel_label(channel).filter(|l| {
                l.to_bytes() == channel.label.as_bytes()
                    || !signature
                        .bed_speakers
                        .iter()
                        .any(|other| other.label.as_bytes() == l.to_bytes())
            }) {
                speakers.push(native::FixedSpeaker {
                    id: channel.id,
                    label,
                    position: None,
                });
            } else {
                // Rare positions without a named system bus retain their nominal direction.
                objects.push(channel.id);
            }
        }
        return session.configure_elements(epoch, generation, &objects, &lfes, &speakers);
    }
    if renderer.room.is_some()
        && let Some(array) = signature.apac_array
    {
        let speakers = array
            .layout()
            .channels
            .iter()
            .zip(array.labels())
            .enumerate()
            .filter_map(|(i, (ch, label))| {
                ch.destination
                    .position()
                    .map(|position| native::FixedSpeaker {
                        id: i as u64 + 1,
                        label,
                        position: Some(position),
                    })
            })
            .collect::<Vec<_>>();
        return session.configure_elements(epoch, generation, &[], &lfes, &speakers);
    }
    session.configure_lfes(epoch, generation, signature.object_element_ids(), &lfes)
}

pub(super) fn validate_source(
    settings: &OutputSettings,
    config: &OutputStreamConfig,
) -> Result<(), String> {
    let renderer = settings.renderer_for(Some(&config.scene_signature));
    renderer_lfes(&config.scene_signature, &renderer)?;
    if renderer.speaker_renderer == native::SpeakerRenderer::TripleBalance
        && !config.scene_signature.lfe_element_ids().is_empty()
        && config.sample_rate != 48_000
    {
        return Err(
            "Triple Balance's LFE bed requires 48 kHz input; use SAF VBAP for this sample rate"
                .into(),
        );
    }
    if virtual_speakers(&renderer, &config.scene_signature)
        == Some(native::SpeakerArray::TwentyTwoTwo)
        && config.sample_rate != 48_000
    {
        return Err(
            "22.2 virtual speakers require 48 kHz input; use 7.1.4 or 9.1.6 for this sample rate"
                .into(),
        );
    }
    Ok(())
}

#[derive(Clone)]
struct SourceRequest {
    config: OutputStreamConfig,
    reader: SceneQueueReader,
}

// One lock makes replacing the source and hiding its old snapshot atomic.
// Serial numbers order holds and replacements; readers retain their PlaybackKey.
struct SourceState {
    serial: u64,
    pending: Option<SourceRequest>,
    desired: Option<SourceRequest>,
    holding: bool,
    reset_failed: bool,
    next_layout: Option<SourceRequest>,
    snapshot: OutputSnapshot,
}

enum RoomSwitchStage {
    Loading {
        settings: native::RoomSettings,
        result: mpsc::Receiver<Result<(native::RoomPackage, bool), String>>,
    },
    Requested {
        revision: u64,
        spatial_lfe: bool,
    },
}

struct RoomSwitch {
    epoch: u64,
    stage: RoomSwitchStage,
    next_poll: Instant,
    spatial_lfe_transition: bool,
}

impl RoomSwitch {
    fn start(settings: native::RoomSettings, epoch: u64) -> Result<Self, String> {
        let (send, result) = mpsc::channel();
        let requested = settings.clone();
        thread::Builder::new()
            .name("room-loading".into())
            .spawn(move || {
                let result = native::RoomPackage::load_for(&requested).map(|package| {
                    let spatial_lfe = RoomGeometry::parse(&package.manifest_json())
                        .is_ok_and(|room| room.spatial_lfe);
                    (package, spatial_lfe)
                });
                let _ = send.send(result);
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            epoch,
            stage: RoomSwitchStage::Loading { settings, result },
            next_poll: Instant::now(),
            spatial_lfe_transition: false,
        })
    }

    fn poll(&mut self, control: &native::Control, epoch: u64) -> Option<Result<bool, String>> {
        let cancelled = || Err("Playback changed before the room could be applied".into());
        let now = Instant::now();
        if self.epoch == epoch && now < self.next_poll {
            return None;
        }
        self.next_poll = now + Duration::from_millis(25);
        let (revision, spatial_lfe) = match &self.stage {
            RoomSwitchStage::Requested {
                revision,
                spatial_lfe,
            } => (*revision, *spatial_lfe),
            RoomSwitchStage::Loading { settings, result } => {
                if self.epoch != epoch {
                    return Some(cancelled());
                }
                match result.try_recv() {
                    Ok(Ok((package, spatial_lfe))) => {
                        match control.request_room(settings, &package) {
                            Ok(revision) => {
                                self.stage = RoomSwitchStage::Requested {
                                    revision,
                                    spatial_lfe,
                                };
                                (revision, spatial_lfe)
                            }
                            Err(error) => return Some(Err(error)),
                        }
                    }
                    Ok(Err(error)) => return Some(Err(error)),
                    Err(mpsc::TryRecvError::Empty) => return None,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        return Some(Err("Room loading stopped unexpectedly".into()));
                    }
                }
            }
        };
        let status = match control.try_room_status() {
            Ok(Some(status)) => status,
            Ok(None) => return Some(Err("This output renders no room".into())),
            Err(error) => return Some(Err(error)),
        };
        // A seek can commit an incoming room whose crossfade already began.
        // Check the applied revision before treating an epoch change as cancellation.
        if status.applied_revision == revision {
            return Some(Ok(spatial_lfe));
        }
        if status.requested_revision != revision || self.epoch != epoch {
            return Some(cancelled());
        }
        // Both rooms consume the same input during a crossfade. Keep separate
        // feeds at unity while either audible room has independent subwoofers.
        self.spatial_lfe_transition = spatial_lfe
            && matches!(
                status.state,
                native::RoomState::Transitioning | native::RoomState::Draining
            );
        match status.state {
            native::RoomState::Failed => Some(Err(if status.message.is_empty() {
                "The room could not be prepared".into()
            } else {
                status.message
            })),
            // At end of input Core drops a request that has yet to enter its
            // crossfade and reports the previous room as applied.
            native::RoomState::Applied => Some(Err(
                "The programme ended before the room could be applied".into(),
            )),
            _ => None,
        }
    }
}

struct Shared {
    stop: AtomicBool,
    playing: AtomicBool,
    volume: AtomicU32,
    source: Mutex<SourceState>,
    switch: Mutex<Option<native::RendererSettings>>,
    switch_result: Mutex<Option<Result<(), String>>>,
    initial_room: Mutex<Option<Arc<RoomGeometry>>>,
    hptf: Mutex<Option<(super::HptfRequest, u64)>>,
    hptf_result: Mutex<Option<(u64, Result<bool, String>)>>,
    hptf_busy: AtomicBool,
    consuming: AtomicBool,
    /// The revision handed to the renderer, and the one its audio callback
    /// has taken up. A profile swap blends over two windows, so they differ
    /// for a while and the producer polls only across that gap.
    hptf_requested: AtomicU64,
    hptf_applied: AtomicU64,
    hptf_status: Mutex<native::HptfStatus>,
    control: NativeTarget,
}
/// Where the picture of what is heard goes: the programme's own elements and,
/// when its objects are mixed to virtual speakers, those as well.
#[derive(Clone)]
pub(super) struct Views {
    pub scene: Arc<SceneViewMirror>,
    pub speakers: Arc<SceneViewMirror>,
}
pub(super) struct Runtime {
    metadata_policy: Option<TripleBalanceMetadata>,
    format: native::Config,
    pub(super) signature: SceneSignature,
    shared: Arc<Shared>,
    join: Option<JoinHandle<()>>,
}
impl Runtime {
    #[cfg(test)]
    pub fn spawn(
        config: OutputStreamConfig,
        settings: &OutputSettings,
        reader: SceneQueueReader,
        mirror: Arc<SceneViewMirror>,
        playing: bool,
        gain: f32,
    ) -> Result<Self, String> {
        let views = Views {
            scene: mirror,
            speakers: Arc::default(),
        };
        Self::spawn_prepared(config, settings, reader, views, playing, gain, None)
    }
    pub fn spawn_prepared(
        config: OutputStreamConfig,
        settings: &OutputSettings,
        reader: SceneQueueReader,
        views: Views,
        playing: bool,
        gain: f32,
        prepared: Option<PreparedSession>,
    ) -> Result<Self, String> {
        validate_source(settings, &config)?;
        let mut snapshot = OutputSnapshot::idle();
        snapshot.phase = OutputPhase::Initializing;
        snapshot.device_label = settings.mode.resolved().label().into();
        snapshot.playhead_frames = config.start_frame;
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            playing: AtomicBool::new(playing),
            volume: AtomicU32::new(gain.to_bits()),
            source: Mutex::new(SourceState {
                serial: 0,
                pending: None,
                desired: Some(SourceRequest {
                    config: config.clone(),
                    reader: reader.clone(),
                }),
                holding: false,
                reset_failed: false,
                next_layout: None,
                snapshot,
            }),
            switch: Mutex::new(None),
            switch_result: Mutex::new(None),
            initial_room: Mutex::new(None),
            hptf: Mutex::new(None),
            hptf_result: Mutex::new(None),
            hptf_busy: AtomicBool::new(false),
            consuming: AtomicBool::new(false),
            hptf_requested: AtomicU64::new(0),
            hptf_applied: AtomicU64::new(0),
            hptf_status: Mutex::new(native::HptfStatus::default()),
            control: Arc::new(Mutex::new(None)),
        });
        let signature = config.scene_signature.clone();
        let format = native_config(
            settings,
            config.sample_rate,
            &config.output_device,
            Some(&signature),
        );
        let worker_format = format.clone();
        let metadata_policy = TripleBalanceMetadata::for_output(settings, &format.renderer);
        let worker = Arc::clone(&shared);
        let join = thread::Builder::new()
            .name("macinrender-scene-producer".into())
            .spawn(move || {
                if let Err(error) = run(
                    &worker,
                    &config,
                    &worker_format,
                    &reader,
                    &views,
                    prepared,
                    metadata_policy,
                ) {
                    let mut source = worker
                        .source
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    // A terminated worker affects the latest request too, even
                    // if another seek superseded the operation that failed.
                    source.snapshot.phase = OutputPhase::Failed;
                    source.snapshot.error = Some(error);
                }
                *worker
                    .control
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            format,
            metadata_policy,
            signature,
            shared,
            join: Some(join),
        })
    }
    pub fn started_consuming(&self) -> bool {
        self.shared.consuming.load(Ordering::Acquire)
    }
    pub fn control_slot(&self) -> NativeTarget {
        Arc::clone(&self.shared.control)
    }
    pub fn snapshot(&self) -> OutputSnapshot {
        self.shared
            .source
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .snapshot
            .clone()
    }
    /// Reuse the device and prepared renderer across playback keys, including
    /// different media and different object/LFE topologies.
    pub fn replace_source(
        &mut self,
        config: &OutputStreamConfig,
        settings: &OutputSettings,
        reader: SceneQueueReader,
    ) -> bool {
        let format = native_config(
            settings,
            config.sample_rate,
            &config.output_device,
            Some(&config.scene_signature),
        );
        if format.renderer.room.is_some()
            && !settings.same_room_channels(&self.signature, &config.scene_signature)
        {
            return false;
        }
        // The room package itself follows the settings through `switch`, the
        // way the SOFA does; what the room session fixed has to match.
        if self.metadata_policy != TripleBalanceMetadata::for_output(settings, &format.renderer)
            || room_session(&self.format.renderer) != room_session(&format.renderer)
            || self.format.input_rate != format.input_rate
            || self.format.output != format.output
            || self.format.device_id != format.device_id
            || self.format.renderer.binaural != format.renderer.binaural
            || self.format.renderer.layout != format.renderer.layout
            || self.format.renderer.speaker_renderer != format.renderer.speaker_renderer
            || self.format.renderer.endpoint_geometry != format.renderer.endpoint_geometry
            || self.format.renderer.split_lfe != format.renderer.split_lfe
            || self.join.as_ref().is_none_or(JoinHandle::is_finished)
        {
            return false;
        }
        let mut source = self
            .shared
            .source
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if source.snapshot.phase == OutputPhase::Failed {
            return false;
        }
        let Some(serial) = source.serial.checked_add(1) else {
            return false;
        };
        self.signature.clone_from(&config.scene_signature);
        source.serial = serial;
        source.next_layout = None;
        let request = SourceRequest {
            config: config.clone(),
            reader,
        };
        source.pending = Some(request.clone());
        source.desired = Some(request);
        source.holding = false;
        source.snapshot = OutputSnapshot::idle();
        source.snapshot.phase = OutputPhase::Initializing;
        source.snapshot.device_label = settings.mode.resolved().label().into();
        source.snapshot.playhead_frames = config.start_frame;
        true
    }
    /// Stop consuming the old song while its successor is being decoded.
    pub fn hold_source(&self) {
        self.play(false);
        let mut source = self
            .shared
            .source
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !source.holding {
            source.serial = source.serial.saturating_add(1);
            source.pending = None;
            source.desired = None;
            source.next_layout = None;
            source.holding = true;
            source.snapshot = OutputSnapshot::idle();
        }
    }
    pub fn take_layout_change(&self) -> Option<(OutputStreamConfig, SceneQueueReader)> {
        self.shared
            .source
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .next_layout
            .take()
            .map(|request| (request.config, request.reader))
    }

    pub fn take_reset_failure(&self) -> Option<(OutputStreamConfig, SceneQueueReader)> {
        let mut source = self
            .shared
            .source
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !source.reset_failed || source.snapshot.phase != OutputPhase::Failed {
            return None;
        }
        source.reset_failed = false;
        source
            .desired
            .clone()
            .map(|request| (request.config, request.reader))
    }
    pub fn play(&self, playing: bool) {
        self.shared.playing.store(playing, Ordering::Relaxed);
    }
    pub fn volume(&self, gain: f32) {
        self.shared.volume.store(gain.to_bits(), Ordering::Relaxed);
    }
    pub fn switch(&self, settings: native::RendererSettings) {
        if room_session(&self.format.renderer) != room_session(&settings) {
            self.shared.finish_switch(Err(
                "Changing the room renderer or its session settings requires a new output".into(),
            ));
            return;
        }
        if self.format.renderer.speaker_renderer != settings.speaker_renderer {
            *self
                .shared
                .switch_result
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Err(
                "Changing speaker renderer requires preparing a new output".into(),
            ));
            return;
        }
        if !self.format.renderer.binaural
            && self.format.renderer.layout == "9+10+3"
            && settings.split_lfe != self.format.renderer.split_lfe
        {
            *self
                .shared
                .switch_result
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Err(
                "Changing LFE routing requires preparing a new output".into(),
            ));
            return;
        }
        *self
            .shared
            .switch
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(settings);
    }
    /// Ask the output to load, replace or drop headphone compensation. The
    /// renderer parses and designs coefficients on the calling thread, so the
    /// request is handed to a preparation thread rather than run here.
    pub fn set_hptf(&self, request: super::HptfRequest, revision: u64) {
        *self
            .shared
            .hptf
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((request, revision));
    }
    /// `Ok(false)` means this output has no headphone feed to compensate.
    pub fn take_hptf_result(&self) -> Option<(u64, Result<bool, String>)> {
        self.shared
            .hptf_result
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }
    pub fn hptf_status(&self) -> native::HptfStatus {
        *self
            .shared
            .hptf_status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn take_switch_result(&self) -> Option<Result<(), String>> {
        let result = self
            .shared
            .switch_result
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        result.or_else(|| {
            self.join
                .as_ref()
                .is_some_and(JoinHandle::is_finished)
                .then(|| Err("The output stopped before applying the renderer settings".into()))
        })
    }

    pub fn initial_room(&self) -> Option<Arc<RoomGeometry>> {
        self.shared
            .initial_room
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}
impl Shared {
    fn finish_switch(&self, result: Result<(), String>) {
        *self
            .switch_result
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(result);
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let initialized = self
                .shared
                .control
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .is_some();
            if initialized {
                // Stop an active consumer before its successor is attached.
                let _ = join.join();
            }
            // A still-preparing worker owns no FIFO consumer or playing device.
            // It observes stop before publishing its controls or starting audio.
        }
    }
}

/// What this path keeps about a block after its PCM has gone to the renderer.
///
/// Loudness is measured here, at submit time, and stored — it is a measurement
/// rather than PCM, so it belongs in the metadata-only history by the same
/// argument that keeps the samples out of it. It has to be stored because this
/// path resolves the picture at the device's *presentation* position: a
/// stateful meter could only ever answer "how loud is it now", and what the
/// view needs is "how loud was it where the listener currently is".
///
/// Bins are indexed from block offset zero, not from the submit offset, because
/// `start`/`duration` here are the untrimmed ones and the publish path computes
/// its offsets against them. A trimmed head therefore leaves its bins empty,
/// which reads as "not measured" rather than as silence — correct, because that
/// audio was never rendered.
struct MetadataFrame {
    start: i64,
    duration: u32,
    complete: bool,
    objects: Vec<(u64, Option<SpatialObjectState>, Option<&'static str>)>,
    lfes: Vec<(u64, Option<SpatialObjectState>)>,
    updates: Vec<SceneMetadataUpdate>,
    /// Object-major; a final channel of K-weighted bins follows for the LFE.
    energy: Vec<LoudnessBin>,
    bins: usize,
    /// The same block as the virtual speakers play it.
    mixed: Option<Box<MetadataFrame>>,
}

/// The instant a picture is of, and the measurements that are new in it.
struct Moment {
    key: crate::decoder::PlaybackKey,
    time: i64,
    sample_rate: u32,
    /// From the start of the frame, and that of the picture before.
    offset: u32,
    previous: u32,
    bins: Option<(usize, usize)>,
    render_state: fn(Option<SpatialObjectState>) -> (bool, [f32; 3], f32),
    screen_mapping: bool,
}

impl MetadataFrame {
    fn new(
        block: &DecodedSceneBlock,
        offset: u32,
        loudness: &mut [KWeighting; METER_SLOTS],
        bin_frames: u32,
    ) -> Self {
        let mut objects: Vec<_> = block
            .objects()
            .iter()
            .map(|object| {
                (
                    object.element_id(),
                    object.initial_state(),
                    object.channel_label,
                )
            })
            .collect();
        objects.sort_unstable_by_key(|(id, ..)| *id);

        let span = usize::try_from(bin_frames.max(1)).unwrap_or(usize::MAX);
        let bins = usize::try_from(block.duration_frames().div_ceil(bin_frames.max(1)))
            .unwrap_or(usize::MAX)
            .max(1);
        let head = usize::try_from(offset).unwrap_or(usize::MAX);
        let channels = objects.len() + block.lfes().len();
        let mut energy = vec![LoudnessBin::default(); channels * bins];
        for (slot, (element_id, ..)) in objects.iter().enumerate().take(MAX_VIEW_OBJECTS) {
            let (Some(filter), Some(object)) = (
                loudness.get_mut(slot),
                block
                    .objects()
                    .iter()
                    .find(|object| object.element_id() == *element_id),
            ) else {
                continue;
            };
            let samples = object.samples();
            for bin in 0..bins {
                let to = bin
                    .saturating_add(1)
                    .saturating_mul(span)
                    .min(samples.len());
                let from = bin.saturating_mul(span).max(head);
                if from >= to {
                    continue;
                }
                // Resolve the gain where the bin starts, the way the Windows
                // quantum resolves it once at its own start: one gain per
                // measured window, so a ramp quantises the same way on both.
                let state = element_state_at(
                    block,
                    *element_id,
                    object.initial_state(),
                    u32::try_from(from).unwrap_or(u32::MAX),
                );
                let (_, _, gain) = listener_render_state(state);
                let measured = filter.measure(&samples[from..to], gain);
                if let Some(cell) = energy.get_mut(slot * bins + bin) {
                    cell.sum_squares = measured.sum_squares;
                    cell.frames = measured.frames;
                    cell.peak = measured.peak;
                }
            }
        }

        for (index, lfe) in block.lfes().iter().enumerate() {
            Self::measure_lfe_bins(
                block,
                lfe,
                head,
                span,
                &mut energy[(objects.len() + index) * bins..(objects.len() + index + 1) * bins],
                &mut loudness[LFE_METER_SLOT + index],
            );
        }
        Self {
            start: block.start_frame(),
            duration: block.duration_frames(),
            complete: block.state_complete(),
            objects,
            lfes: block
                .lfes()
                .iter()
                .map(|lfe| (lfe.element_id(), lfe.initial_state()))
                .collect(),
            updates: block.metadata_updates().to_vec(),
            energy,
            bins,
            mixed: None,
        }
    }

    fn measure_lfe_bins(
        block: &DecodedSceneBlock,
        lfe: &crate::decoder::SceneLfePcm,
        head: usize,
        span: usize,
        bins: &mut [LoudnessBin],
        filter: &mut KWeighting,
    ) {
        for (bin, cell) in bins.iter_mut().enumerate() {
            let from = bin.saturating_mul(span).max(head);
            let to = bin
                .saturating_add(1)
                .saturating_mul(span)
                .min(lfe.samples().len());
            if from >= to {
                continue;
            }
            let state = element_state_at(
                block,
                lfe.element_id(),
                lfe.initial_state(),
                u32::try_from(from).unwrap_or(u32::MAX),
            );
            let (active, gain) = lfe_render_state(state);
            let measured = filter.measure(
                &lfe.samples()[from..to],
                if active && block.state_complete() {
                    gain
                } else {
                    0.0
                },
            );
            *cell = LoudnessBin {
                sum_squares: measured.sum_squares,
                frames: measured.frames,
                peak: measured.peak,
            };
        }
    }
    fn bytes(&self) -> usize {
        size_of::<Self>()
            + std::mem::size_of_val(self.objects.as_slice())
            + self.lfes.len() * size_of::<(u64, Option<SpatialObjectState>)>()
            + self.updates.len() * size_of::<SceneMetadataUpdate>()
            + self.energy.len() * size_of::<LoudnessBin>()
            + self.mixed.as_ref().map_or(0, |mixed| mixed.bytes())
    }
    /// Show the frame as it is at this moment.
    fn show(&self, mirror: &SceneViewMirror, at: &Moment) {
        let energy = |slot| {
            at.bins.map_or_else(ObjectEnergy::default, |(first, last)| {
                self.energy_over(slot, first, last)
            })
        };
        let lfes = self
            .lfes
            .iter()
            .copied()
            .enumerate()
            .map(|(index, (id, initial))| {
                let (active, gain) =
                    lfe_render_state(state_at_updates(&self.updates, id, initial, at.offset));
                LfeView {
                    element_id: id,
                    active: active && self.complete,
                    gain,
                    energy: energy(self.objects.len() + index),
                }
            });
        let objects = self
            .objects
            .iter()
            .enumerate()
            .map(|(slot, (id, initial, label))| {
                let state = state_at_updates(&self.updates, *id, *initial, at.offset);
                let (active, position, gain) = (at.render_state)(state);
                ObjectView {
                    channel_label: *label,
                    element_id: *id,
                    active: active && self.complete,
                    position,
                    gain,
                    tracking: state.map_or_default(SpatialObjectState::tracking),
                    screen_reference: at.screen_mapping
                        && state.is_some_and(SpatialObjectState::screen_reference),
                    jumped: self.updates.iter().any(|u| {
                        u.element_id() == *id
                            && u.changed_fields() & crate::decoder::FIELD_POSITION != 0
                            && u.ramp_frames() == 0
                            && u.offset_frames() >= at.previous
                            && u.offset_frames() <= at.offset
                    }),
                    energy: energy(slot),
                }
            });
        mirror.write_with_lfes(at.key, objects, lfes, at.time, at.sample_rate);
    }
    /// Energy in bins `first..=last` for the object in `slot`.
    fn energy_over(&self, slot: usize, first: usize, last: usize) -> ObjectEnergy {
        let mut total = ObjectEnergy::default();
        for bin in first..=last.min(self.bins.saturating_sub(1)) {
            let Some(cell) = self.energy.get(slot * self.bins + bin) else {
                break;
            };
            total.absorb(ObjectEnergy {
                sum_squares: cell.sum_squares,
                frames: cell.frames,
                peak: cell.peak,
            });
        }
        total
    }
    fn end(&self) -> i64 {
        self.start.saturating_add(i64::from(self.duration))
    }
}

fn own_state(state: Option<SpatialObjectState>, screen_mapping: bool) -> native::ObjectState {
    state.map_or(
        native::ObjectState {
            active: false,
            gain: 0.0,
            position: None,
            head_locked: false,
            screen_reference: screen_mapping.then_some(false),
        },
        |state| native::ObjectState {
            active: state.metadata_active() && state.semantic_complete(),
            gain: state.linear_gain().unwrap_or(1.0),
            position: state.position().map(|p| [p.x(), p.y(), p.z()]),
            head_locked: state.tracking().head_locked(),
            screen_reference: screen_mapping.then_some(state.screen_reference()),
        },
    )
}

fn renderer_fields(core: u32) -> u64 {
    u64::from(core & crate::decoder::FIELD_ACTIVE != 0)
        | (u64::from(core & crate::decoder::FIELD_GAIN != 0) << 1)
        | (u64::from(core & crate::decoder::FIELD_POSITION != 0) << 2)
        | (u64::from(core & crate::decoder::FIELD_SCREEN_FACTOR != 0)
            * native::FIELD_SCREEN_REFERENCE)
        | (u64::from(core & crate::decoder::FIELD_HEAD_TRACKING != 0) << 8)
}

fn submit_block(
    session: &mut native::Session,
    epoch: u64,
    block: &DecodedSceneBlock,
    offset: u32,
    renderer: &native::RendererSettings,
    room_spatial_lfe: bool,
    metadata_policy: Option<TripleBalanceMetadata>,
) -> Result<bool, String> {
    with_scene_frame(
        epoch,
        block,
        offset,
        renderer,
        room_spatial_lfe,
        metadata_policy,
        |frame| session.submit(frame),
    )
}

pub(super) fn submit_offline(
    session: &mut native::Session,
    block: &DecodedSceneBlock,
    offset: u32,
    renderer: &native::RendererSettings,
    spatial_lfe: bool,
    settings: &OutputSettings,
) -> Result<bool, String> {
    let policy = TripleBalanceMetadata::for_output(settings, renderer);
    submit_block(session, 1, block, offset, renderer, spatial_lfe, policy)
}

/// Resolve controls into PCM only when copying or folding the source.
fn routed_lfes(
    block: &DecodedSceneBlock,
    offset: u32,
    renderer: &native::RendererSettings,
    signature: &SceneSignature,
    room_spatial_lfe: bool,
) -> Option<Vec<Vec<f32>>> {
    if paired_lfes(renderer, signature) && !block.lfes().is_empty() {
        if !renderer.binaural || room_spatial_lfe {
            return Some(Vec::from(super::lfe::copy_or_direct(block, offset)));
        }
        // A shared bus sums both slots. Leave one silent for a lone source.
        // A pair gets the same normalization as discrete 22.2.
        if block.lfes().len() == 1 {
            return Some(vec![super::lfe::fold(block, offset), Vec::new()]);
        }
    }
    folds_lfes(renderer, signature).then(|| vec![super::lfe::fold(block, offset)])
}

fn with_scene_frame<T>(
    epoch: u64,
    block: &DecodedSceneBlock,
    offset: u32,
    renderer: &native::RendererSettings,
    room_spatial_lfe: bool,
    metadata_policy: Option<TripleBalanceMetadata>,
    submit: impl FnOnce(&native::Frame<'_>) -> Result<T, String>,
) -> Result<T, String> {
    let screen_mapping = renderer
        .room
        .as_ref()
        .is_some_and(|room| room.screens.is_some());
    let from = usize::try_from(offset).map_err(|_| "Scene trim offset overflow")?;
    let (mut planes, mut initial): (Vec<_>, Vec<_>) = block
        .objects()
        .iter()
        .map(|object| {
            let element = object.element_id();
            let state = element_state_at(block, element, object.initial_state(), offset);
            (
                native::Plane {
                    element,
                    samples: &object.samples()[from..],
                },
                (element, own_state(state, screen_mapping)),
            )
        })
        .unzip();
    let signature = SceneSignature::from_block(block);
    let lfes = renderer_lfes(&signature, renderer)?;
    let routed = routed_lfes(block, offset, renderer, &signature, room_spatial_lfe);
    let gain = if routed.is_none()
        && !independent_lfe_destinations(renderer, signature.apac_array, room_spatial_lfe)
    {
        super::lfe::normalization(block, offset)
    } else {
        1.0
    };
    let scaled: Vec<Vec<f32>> = if gain < 1.0 {
        block
            .lfes()
            .iter()
            .map(|lfe| {
                lfe.samples()[from..]
                    .iter()
                    .map(|sample| sample * gain)
                    .collect()
            })
            .collect()
    } else {
        Vec::new()
    };
    for (index, &element) in lfes.iter().enumerate() {
        planes.push(native::Plane {
            element,
            samples: routed.as_ref().map_or_else(
                || {
                    scaled
                        .get(index)
                        .map_or(&block.lfes()[index].samples()[from..], Vec::as_slice)
                },
                |pcm| pcm[index].as_slice(),
            ),
        });
        initial.push((
            element,
            if routed.is_some() {
                native::ObjectState {
                    active: true,
                    gain: 1.0,
                    position: None,
                    head_locked: false,
                    screen_reference: None,
                }
            } else {
                own_state(
                    element_state_at(block, element, block.lfes()[index].initial_state(), offset),
                    false,
                )
            },
        ));
    }
    let start = block.start_frame().saturating_add(i64::from(offset));
    let duration = block.duration_frames() - offset;
    let mut updates = frame_updates(block, offset, &initial, routed.is_some(), screen_mapping);
    // In a room it is for the panner, and channels do not go through that.
    let panned = !renderer.binaural || virtual_speakers(renderer, &signature).is_some();
    if let Some(policy) = metadata_policy.filter(|_| panned) {
        let objects = &mut initial[..block.objects().len()];
        let source_lfes = signature.lfe_element_ids();
        policy.project_screens(block, offset, objects, &mut updates);
        policy.prepare(start, duration, objects, &mut updates, source_lfes)?;
    }
    submit(&native::Frame {
        epoch,
        generation: u64::from(block.configuration_generation()),
        start,
        duration,
        complete: block.state_complete(),
        planes: &planes,
        initial: &initial,
        updates: &updates,
    })
}

fn frame_updates(
    block: &DecodedSceneBlock,
    offset: u32,
    initial: &[(u64, native::ObjectState)],
    resolved_lfes: bool,
    screen_mapping: bool,
) -> Vec<native::Update> {
    let mut updates = Vec::new();
    // A trimmed block can begin inside a ramp: synthesize its remaining target
    // at offset zero instead of freezing at the interpolated initial state.
    for (id, state) in initial {
        if resolved_lfes
            && !block
                .objects()
                .iter()
                .any(|object| object.element_id() == *id)
        {
            continue;
        }
        for update in remaining_ramps(block, *id, offset).into_iter().flatten() {
            updates.push(native::Update {
                element: *id,
                offset: 0,
                ramp: update.ramp_frames(),
                changed: renderer_fields(update.changed_fields()),
                state: own_state(Some(update.state()), state.screen_reference.is_some()),
            });
        }
    }
    updates.extend(
        block
            .metadata_updates()
            .iter()
            .filter(|u| u.offset_frames() >= offset)
            .filter(|u| {
                !resolved_lfes
                    || !block
                        .lfes()
                        .iter()
                        .any(|lfe| lfe.element_id() == u.element_id())
            })
            .map(|u| native::Update {
                element: u.element_id(),
                offset: u.offset_frames() - offset,
                ramp: u.ramp_frames(),
                changed: renderer_fields(u.changed_fields()),
                state: own_state(
                    Some(u.state()),
                    screen_mapping
                        && !block
                            .lfes()
                            .iter()
                            .any(|lfe| lfe.element_id() == u.element_id()),
                ),
            }),
    );
    filter_updates(initial, &mut updates, block.duration_frames() - offset);
    updates
}

fn filter_updates(
    initial: &[(u64, native::ObjectState)],
    updates: &mut Vec<native::Update>,
    duration: u32,
) {
    let mut discrete: Vec<_> = initial
        .iter()
        .map(|(id, state)| (*id, state.head_locked, state.screen_reference))
        .collect();
    // Changes to policy details and to the strength of an already-enabled
    // screen reference should leave continuous gain and position ramps alone.
    for update in updates.iter_mut() {
        if update.changed & (256 | native::FIELD_SCREEN_REFERENCE) != 0
            && let Some((_, head_locked, screen_reference)) =
                discrete.iter_mut().find(|(id, _, _)| *id == update.element)
        {
            if update.changed & 256 != 0 {
                if *head_locked == update.state.head_locked {
                    update.changed &= !256;
                }
                *head_locked = update.state.head_locked;
            }
            if update.changed & native::FIELD_SCREEN_REFERENCE != 0 {
                if *screen_reference == update.state.screen_reference {
                    update.changed &= !native::FIELD_SCREEN_REFERENCE;
                }
                *screen_reference = update.state.screen_reference;
            }
        }
        if update.state.position.is_none() {
            update.changed &= !4;
        }
        if update.state.screen_reference.is_none() {
            update.changed &= !native::FIELD_SCREEN_REFERENCE;
        }
    }
    updates.retain(|update| update.changed != 0 && update.offset < duration);
}

/// What the room's virtual speakers play of the block that was just taken from
/// this offset on. None when it did not go through any. `restore` undoes what
/// was done to the samples on their way to the session.
pub(super) fn mixed_block(
    session: &native::Session,
    renderer: &native::RendererSettings,
    block: &DecodedSceneBlock,
    offset: u32,
    restore: impl Fn(&mut [f32]),
) -> Option<DecodedSceneBlock> {
    let array = virtual_speakers(renderer, &SceneSignature::from_block(block))?;
    let speakers = session.mixed();
    Some(channels_of(array, speakers, block, offset, restore))
}

/// Speakers that an object is not panned to still play rounding errors of it,
/// 16 orders of magnitude down. A meter would never come to rest on those.
/// This is -160 dBFS, which no converter reaches.
const FAINTEST_SAMPLE: f32 = 1e-8;

/// The speakers' samples from this offset on as a block of channels.
fn channels_of<'a>(
    array: native::SpeakerArray,
    speakers: impl Iterator<Item = native::Plane<'a>>,
    block: &DecodedSceneBlock,
    offset: u32,
    restore: impl Fn(&mut [f32]),
) -> DecodedSceneBlock {
    use crate::apac::FixedLayout;
    let layout = match array {
        native::SpeakerArray::SevenOneFour => FixedLayout::SevenOneFour,
        native::SpeakerArray::NineOneSix => FixedLayout::NineOneSix,
        native::SpeakerArray::TwentyTwoTwo => FixedLayout::TwentyTwoTwo,
    };
    let speakers = array.speakers().zip(speakers).map(|(speaker, plane)| {
        let mut samples = vec![0.0; offset as usize];
        samples.extend_from_slice(plane.samples);
        restore(&mut samples[offset as usize..]);
        for sample in samples.iter_mut().filter(|s| s.abs() < FAINTEST_SAMPLE) {
            *sample = 0.0;
        }
        // The layouts have their channels in the same order on both sides.
        let index = usize::try_from(speaker.id - 1).expect("a channel of the array");
        (index, speaker.direction(), samples)
    });
    layout.layout().mixed_block(block, speakers)
}

/// Mixes objects to the virtual speakers for the pictures of an export. Those
/// have no room around them, and often no sound.
#[cfg(video_export)]
pub(super) struct StageMix<'a> {
    settings: &'a OutputSettings,
    mix: Option<(SceneSignature, native::SpeakerMix)>,
}
#[cfg(video_export)]
impl<'a> StageMix<'a> {
    pub fn new(settings: &'a OutputSettings) -> Self {
        Self {
            settings,
            mix: None,
        }
    }

    /// What the virtual speakers play of a block, or the block itself when it
    /// is not theirs.
    pub fn channels(
        &mut self,
        block: DecodedSceneBlock,
        signature: &SceneSignature,
    ) -> Result<DecodedSceneBlock, String> {
        let Some(layout) = self.settings.speakers_for(Some(signature)) else {
            self.mix = None;
            return Ok(block);
        };
        let array = layout.room_array();
        let renderer = self.settings.renderer_for(Some(signature));
        if self
            .mix
            .as_ref()
            .is_none_or(|(mixed, _)| mixed != signature)
        {
            let mix = native::SpeakerMix::new(
                array,
                block.sample_rate(),
                u64::from(signature.configuration_generation()),
                signature.object_element_ids(),
                &renderer_lfes(signature, &renderer)?,
            )?;
            self.mix = Some((signature.clone(), mix));
        }
        let (_, mix) = self.mix.as_mut().expect("made above");
        let policy = TripleBalanceMetadata::for_output(self.settings, &renderer);
        with_scene_frame(1, &block, 0, &renderer, false, policy, |frame| {
            mix.render(frame, |_| Ok(()))
        })?;
        Ok(channels_of(array, mix.speakers(), &block, 0, |_| {}))
    }
}

pub(super) fn submit_gap(
    session: &mut native::Session,
    epoch: u64,
    signature: &SceneSignature,
    start: i64,
    duration: u32,
    renderer: &native::RendererSettings,
) -> Result<bool, String> {
    let ids: Vec<_> = signature
        .object_element_ids()
        .iter()
        .copied()
        .chain(renderer_lfes(signature, renderer)?.iter().copied())
        .collect();
    let planes: Vec<_> = ids
        .iter()
        .map(|&element| native::Plane {
            element,
            samples: &[],
        })
        .collect();
    let initial: Vec<_> = ids
        .iter()
        .map(|&id| {
            (
                id,
                native::ObjectState {
                    active: false,
                    gain: 0.0,
                    position: signature
                        .object_element_ids()
                        .contains(&id)
                        .then_some([0.0, 1.0, 0.0]),
                    head_locked: false,
                    screen_reference: None,
                },
            )
        })
        .collect();
    session.submit(&native::Frame {
        epoch,
        generation: u64::from(signature.configuration_generation()),
        start,
        duration,
        complete: true,
        planes: &planes,
        initial: &initial,
        updates: &[],
    })
}

fn start_renderer_switch(
    shared: &Arc<Shared>,
    control: &native::Control,
    settings: native::RendererSettings,
) {
    let loader = control.clone();
    let reply = Arc::clone(shared);
    let spawned = thread::Builder::new()
        .name("hrtf-preparation".into())
        .spawn(move || reply.finish_switch(loader.switch_renderer(&session_renderer(&settings))));
    if let Err(error) = spawned {
        shared.finish_switch(Err(error.to_string()));
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "one producer owns generation, frame retries, and presented metadata history"
)]
fn run(
    shared: &Arc<Shared>,
    config: &OutputStreamConfig,
    native_config: &native::Config,
    reader: &SceneQueueReader,
    views: &Views,
    prepared: Option<PreparedSession>,
    metadata_policy: Option<TripleBalanceMetadata>,
) -> Result<(), String> {
    let mut config = config.clone();
    let mut reader = reader.clone();
    let mut epoch = 1_u64;
    let mut serial = 0;
    let mut holding = false;
    let screen_mapping = native_config
        .renderer
        .room
        .as_ref()
        .is_some_and(|room| room.screens.is_some());
    let render_state = if native_config.renderer.room.is_some() {
        unclamped_listener_render_state
    } else {
        listener_render_state
    };
    let mut session = if let Some(prepared) = prepared {
        prepared.take(native_config)?
    } else {
        create_session(native_config)?
    };
    if shared.stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    let mut room_spatial_lfe = false;
    if let Some(room) = session
        .initial_room_manifest()
        .and_then(|text| RoomGeometry::parse(text).ok())
    {
        room_spatial_lfe = room.spatial_lfe;
        *shared
            .initial_room
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::new(room));
    }
    let mut target =
        i64::try_from(config.start_frame).map_err(|_| "Scene target exceeds signed time")?;
    session.reset(epoch, target)?;
    let control = session.control();
    *shared
        .control
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(control.clone());
    let mut signature = config.scene_signature.clone();
    configure_generation(&mut session, epoch, &signature, &native_config.renderer)?;
    let mut pending = None::<DecodedSceneBlock>;
    let mut track_gain = super::track_gain::TrackGain::new(config.sample_rate);
    let mut history = VecDeque::<MetadataFrame>::new();
    let mut history_bytes = 0;
    let mut loudness = [KWeighting::new(config.sample_rate); METER_SLOTS];
    let mut mixed_loudness = loudness;
    let bin_frames = loudness_bin_frames(config.sample_rate);
    // Absolute frame through which energy has already been handed to the
    // mirror. This path publishes far more often than the bin grid, so without
    // a watermark two publications inside one bin would each report that bin's
    // whole energy and the meter would read high.
    let mut emitted_through = i64::MIN;
    let mut next_sample = target;
    let mut first = true;
    let mut ended = false;
    let mut next_layout = None;
    let mut playing = false;
    let mut gain = f32::NAN;
    let mut last_view_time = target;
    let mut iterations = 0;
    let mut room_switch: Option<RoomSwitch> = None;
    shared.consuming.store(true, Ordering::Release);
    while !shared.stop.load(Ordering::Relaxed) {
        let changed = {
            let mut source = shared
                .source
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if source.serial == serial {
                None
            } else {
                serial = source.serial;
                holding = source.holding;
                Some(source.pending.take())
            }
        };
        if let Some(request) = changed {
            control.play(false)?;
            playing = false;
            pending = None;
            next_layout = None;
            history.clear();
            history_bytes = 0;
            if let Some(request) = request {
                config = request.config;
                reader = request.reader;
                track_gain = super::track_gain::TrackGain::new(config.sample_rate);
                epoch = epoch
                    .checked_add(1)
                    .ok_or("Native playback epoch exhausted")?;
                target = i64::try_from(config.start_frame)
                    .map_err(|_| "Scene target exceeds signed time")?;
                signature = config.scene_signature.clone();
                let reset = session.reset(epoch, target).and_then(|()| {
                    configure_generation(&mut session, epoch, &signature, &native_config.renderer)
                });
                if let Err(error) = reset {
                    shared
                        .source
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .reset_failed = true;
                    return Err(error);
                }
                loudness = [KWeighting::new(config.sample_rate); METER_SLOTS];
                mixed_loudness = loudness;
                emitted_through = i64::MIN;
                next_sample = target;
                first = true;
                ended = false;
                last_view_time = target;
                iterations = 0;
            }
        }
        let wanted_playing = !holding && shared.playing.load(Ordering::Relaxed);
        if wanted_playing != playing {
            control.play(wanted_playing)?;
            playing = wanted_playing;
        }
        let wanted_gain = f32::from_bits(shared.volume.load(Ordering::Relaxed));
        if wanted_gain.to_bits() != gain.to_bits() {
            control.volume(wanted_gain)?;
            gain = wanted_gain;
        }
        if let Some(settings) = shared
            .switch
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            if let Some(room) = settings.room {
                match RoomSwitch::start(room, epoch) {
                    Ok(request) => room_switch = Some(request),
                    Err(error) => shared.finish_switch(Err(error)),
                }
            } else {
                start_renderer_switch(shared, &control, settings);
            }
        }
        if let Some(result) = room_switch
            .as_mut()
            .and_then(|request| request.poll(&control, epoch))
        {
            room_switch = None;
            shared.finish_switch(result.map(|spatial_lfe| room_spatial_lfe = spatial_lfe));
        }
        if !shared.hptf_busy.load(Ordering::Acquire)
            && let Some((request, revision)) = shared
                .hptf
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take()
        {
            shared.hptf_busy.store(true, Ordering::Release);
            let loader = control.clone();
            let reply = Arc::clone(shared);
            let spawned = thread::Builder::new()
                .name("hptf-preparation".into())
                .spawn(move || {
                    let result = request.apply(&loader, revision);
                    if matches!(result, Ok(true)) {
                        reply.hptf_requested.store(revision, Ordering::Relaxed);
                    }
                    *reply
                        .hptf_result
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) =
                        Some((revision, result));
                    reply.hptf_busy.store(false, Ordering::Release);
                });
            if let Err(error) = spawned {
                *shared
                    .hptf_result
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) =
                    Some((revision, Err(error.to_string())));
                shared.hptf_busy.store(false, Ordering::Release);
            }
        }
        // A swap blends over two windows before the callback owns it, so polling
        // stops as soon as the applied revision catches up with the requested one.
        if shared.hptf_applied.load(Ordering::Relaxed)
            != shared.hptf_requested.load(Ordering::Relaxed)
            && let Ok(hptf) = control.hptf_status()
        {
            shared
                .hptf_applied
                .store(hptf.applied_revision, Ordering::Relaxed);
            *shared
                .hptf_status
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = hptf;
        }
        // Settings preparation is independent of the source. It must keep
        // completing even if the replacement file fails to open.
        if holding {
            thread::sleep(Duration::from_millis(2));
            continue;
        }
        let status = control.status()?;
        if status.phase == native::Phase::Failed {
            return Err(control.failure_message());
        }
        if (first || status.phase == native::Phase::Ended)
            && let Some(next_config) = next_layout.take()
        {
            let mut source = shared
                .source
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if source.serial == serial {
                source.next_layout = Some(SourceRequest {
                    config: next_config,
                    reader: reader.clone(),
                });
                source.snapshot.phase = OutputPhase::Initializing;
                holding = true;
            }
            continue;
        }
        let media_offset = u64::try_from(
            u128::from(status.presented) * u128::from(config.sample_rate)
                / u128::from(session.output_rate()),
        )
        .unwrap_or(u64::MAX);
        let playhead = config.start_frame.saturating_add(media_offset);
        let playhead = if ended {
            playhead.min(u64::try_from(next_sample).unwrap_or(config.start_frame))
        } else {
            playhead
        };
        let view_time = i64::try_from(playhead).unwrap_or(i64::MAX);
        while history
            .front()
            .is_some_and(|frame| frame.end() <= view_time)
            && history.len() > 1
        {
            if let Some(old) = history.pop_front() {
                history_bytes -= old.bytes();
            }
        }
        if let Some(frame) = history.front().filter(|frame| frame.start <= view_time)
            && view_time != last_view_time
        {
            let offset = u32::try_from(view_time - frame.start)
                .unwrap_or(u32::MAX)
                .min(frame.duration.saturating_sub(1));
            let previous = u32::try_from(last_view_time.saturating_sub(frame.start).max(0))
                .unwrap_or(u32::MAX);
            // Whole bins only, from the first one this frame has not yet handed
            // over through the one the presentation position sits in. Emitting
            // the trailing partial bin whole lets the meter lead the sound by
            // under one bin, which is well inside the meter's own averaging
            // window and cheaper than carrying a partial-bin remainder.
            let first_bin = if emitted_through <= frame.start {
                0
            } else {
                usize::try_from((emitted_through - frame.start) / i64::from(bin_frames))
                    .unwrap_or(usize::MAX)
            };
            let last_bin = usize::try_from(offset / bin_frames).unwrap_or(usize::MAX);
            let emitting = first_bin <= last_bin;
            if emitting {
                emitted_through =
                    frame
                        .start
                        .saturating_add(i64::from(bin_frames).saturating_mul(
                            i64::try_from(last_bin.saturating_add(1)).unwrap_or(i64::MAX),
                        ));
            }
            let moment = Moment {
                key: reader.playback_key(),
                time: view_time,
                sample_rate: config.sample_rate,
                offset,
                previous,
                bins: emitting.then_some((first_bin, last_bin)),
                render_state,
                screen_mapping,
            };
            frame.show(&views.scene, &moment);
            if let Some(mixed) = &frame.mixed {
                mixed.show(&views.speakers, &moment);
            }
            last_view_time = view_time;
        }
        {
            let mut source = shared
                .source
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if source.serial != serial {
                continue;
            }
            let snapshot = &mut source.snapshot;
            snapshot.phase = if ended && next_sample <= target {
                OutputPhase::Ended
            } else {
                match status.phase {
                    native::Phase::Ended => OutputPhase::Ended,
                    native::Phase::Paused if first => OutputPhase::Ready,
                    native::Phase::Paused => OutputPhase::Paused,
                    _ if playing => OutputPhase::Playing,
                    _ => OutputPhase::Ready,
                }
            };
            snapshot.playhead_frames = playhead;
            snapshot.buffering = playing && status.phase == native::Phase::Buffering;
            snapshot.queued_output_frames = Some(status.queued);
            snapshot.clock = if status.media_clock {
                super::OutputClock::SystemMedia
            } else {
                super::OutputClock::Callback
            };
            snapshot.submitted_frames = status.consumed;
            snapshot.render_updates = iterations;
            if let Some(frame) = history.front().filter(|frame| frame.start <= view_time) {
                snapshot.reserved_dynamic_objects =
                    u32::try_from(frame.objects.len()).unwrap_or(u32::MAX);
                let offset = u32::try_from(view_time - frame.start)
                    .unwrap_or(u32::MAX)
                    .min(frame.duration.saturating_sub(1));
                snapshot.active_dynamic_objects = u32::try_from(
                    frame
                        .objects
                        .iter()
                        .filter(|(id, initial, _)| {
                            frame.complete
                                && listener_render_state(state_at_updates(
                                    &frame.updates,
                                    *id,
                                    *initial,
                                    offset,
                                ))
                                .0
                        })
                        .count(),
                )
                .unwrap_or(u32::MAX);
            }
            snapshot.underruns = status.underruns;
            snapshot.error = status
                .recovering
                .then(|| "System spatializer is reconnecting".into());
        }
        iterations += 1;
        if !ended && history_bytes < HISTORY_BYTES {
            if pending.is_none() {
                pending = reader.try_pop();
            }
            if let Some(block) = pending.as_ref() {
                let actual = SceneSignature::from_block(block);
                // The same track may change from a channel bed to objects that
                // reuse its IDs. Drain the old mapping before submitting any
                // of the new layout, just as for a same-rate track change.
                if (native_config.renderer.room.is_some() || !native_config.renderer.binaural)
                    && (actual.bed_speakers != signature.bed_speakers
                        || actual.apac_array != signature.apac_array)
                {
                    if !first && !session.flush_input()? {
                        thread::sleep(Duration::from_millis(2));
                        continue;
                    }
                    next_layout = Some(OutputStreamConfig::new(
                        config.request_id,
                        config.playback_epoch,
                        u64::try_from(next_sample.max(target))
                            .map_err(|_| "Invalid layout change timestamp")?,
                        block.sample_rate(),
                        actual,
                        config.output_device.clone(),
                    )?);
                    reader.return_front(pending.take().expect("the new layout has a block"));
                    if !first {
                        session.end(epoch, next_sample)?;
                    }
                    ended = true;
                    continue;
                }
                if actual.configuration_generation() != signature.configuration_generation() {
                    if block.sample_rate() != config.sample_rate {
                        return Err("Scene sample rate changed during playback".into());
                    }
                    if !session.flush_input()? {
                        thread::sleep(Duration::from_millis(2));
                        continue;
                    }
                    configure_generation(&mut session, epoch, &actual, &native_config.renderer)?;
                    // A new configuration generation can remap which element
                    // owns which slot, and a filter's memory belongs to the
                    // audio it has been fed. Start them clean, as the mirror
                    // does with the bins on the same event.
                    loudness = [KWeighting::new(config.sample_rate); METER_SLOTS];
                    mixed_loudness = loudness;
                    emitted_through = i64::MIN;
                    signature = actual;
                }
                validate_block(
                    block,
                    config.sample_rate,
                    u32::try_from(signature.object_element_ids().len()).unwrap_or(u32::MAX),
                    signature.lfe_element_id().is_some(),
                    &signature,
                )?;
                if first && block.start_frame() < target {
                    next_sample = block.start_frame();
                }
                if block.start_frame() > next_sample {
                    let limit = if native_config.renderer.room.is_some()
                        && session.output_rate() > config.sample_rate
                    {
                        1024
                    } else {
                        4096
                    };
                    let duration = u32::try_from((block.start_frame() - next_sample).min(limit))
                        .expect("bounded gap");
                    if submit_gap(
                        &mut session,
                        epoch,
                        &signature,
                        next_sample,
                        duration,
                        &native_config.renderer,
                    )? {
                        next_sample += i64::from(duration);
                        first = false;
                    }
                } else {
                    let offset = u32::try_from(next_sample.saturating_sub(block.start_frame()))
                        .unwrap_or(u32::MAX);
                    if offset >= block.duration_frames() {
                        pending = None;
                    } else if with_scene_frame(
                        epoch,
                        block,
                        offset,
                        &native_config.renderer,
                        room_spatial_lfe
                            || room_switch
                                .as_ref()
                                .is_some_and(|r| r.spatial_lfe_transition),
                        metadata_policy,
                        |frame| {
                            track_gain.submit(frame, reader.track_gain(), |adjusted| {
                                session.submit(adjusted)
                            })
                        },
                    )? {
                        let mut metadata =
                            MetadataFrame::new(block, offset, &mut loudness, bin_frames);
                        let mixed = mixed_block(
                            &session,
                            &native_config.renderer,
                            block,
                            offset,
                            |samples| track_gain.remove(samples),
                        );
                        metadata.mixed = mixed.map(|mixed| {
                            let loudness = &mut mixed_loudness;
                            Box::new(MetadataFrame::new(&mixed, offset, loudness, bin_frames))
                        });
                        history_bytes += metadata.bytes();
                        history.push_back(metadata);
                        next_sample = block
                            .start_frame()
                            .checked_add(i64::from(block.duration_frames()))
                            .ok_or("Scene time overflow")?;
                        pending = None;
                        first = false;
                    }
                }
            } else if reader.is_end_of_stream() && session.flush_input()? {
                session.end(epoch, next_sample)?;
                ended = true;
            }
        }
        thread::sleep(Duration::from_millis(2));
    }
    control.play(false)?;
    Ok(())
}

pub(super) struct DeviceCatalog {
    receive: std::sync::mpsc::Receiver<Result<Vec<OutputDeviceInfo>, String>>,
    stop: std::sync::mpsc::Sender<()>,
    join: Option<JoinHandle<()>>,
    triple_balance: Arc<std::sync::OnceLock<[Result<(), String>; super::SpeakerLayout::ALL.len()]>>,
}
impl DeviceCatalog {
    pub fn spawn() -> Self {
        let (send, receive) = std::sync::mpsc::channel();
        let (stop, wait) = std::sync::mpsc::channel();
        let triple_balance = Arc::new(std::sync::OnceLock::new());
        let probe = Arc::clone(&triple_balance);
        let join = thread::Builder::new()
            .name("pcm-device-catalog".into())
            .spawn(move || {
                let _ = probe.set(super::SpeakerLayout::ALL.map(|layout| {
                    native::probe_player_renderer(
                        &native::RendererSettings {
                            endpoint_geometry: None,
                            binaural: false,
                            speaker_renderer: native::SpeakerRenderer::TripleBalance,
                            layout: layout.core_id().into(),
                            sofa: String::new(),
                            split_lfe: false,
                            room: None,
                        },
                        48_000,
                    )
                }));
                loop {
                    let result = native::output_devices().map(|devices| {
                        devices
                            .into_iter()
                            .map(|(id, label, is_default)| OutputDeviceInfo {
                                id,
                                label,
                                is_default,
                                max_dynamic_objects: None,
                                #[cfg(windows_spatial_output)]
                                native_static_mask: None,
                                #[cfg(windows_spatial_output)]
                                active_format: None,
                                spatial_error: None,
                            })
                            .collect()
                    });
                    if send.send(result).is_err() {
                        break;
                    }
                    if !matches!(
                        wait.recv_timeout(Duration::from_secs(2)),
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                    ) {
                        break;
                    }
                }
            })
            .ok();
        if join.is_none() {
            let _ = triple_balance.set(std::array::from_fn(|_| {
                Err("Renderer capability worker is unavailable".into())
            }));
        }
        Self {
            receive,
            stop,
            join,
            triple_balance,
        }
    }
    pub fn poll(&self) -> Option<Result<Vec<OutputDeviceInfo>, String>> {
        self.receive.try_iter().last()
    }
    pub fn triple_balance_support(&self, layout: super::SpeakerLayout) -> Option<Result<(), &str>> {
        let index = super::SpeakerLayout::ALL
            .iter()
            .position(|candidate| *candidate == layout)?;
        Some(
            self.triple_balance.get()?[index]
                .as_ref()
                .copied()
                .map_err(String::as_str),
        )
    }
}
impl Drop for DeviceCatalog {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decoder::{PlaybackKey, SceneObjectPcm, SpatialPosition, scene_queue_pair};
    use std::time::Instant;

    fn block(start: i64, frames: u32) -> DecodedSceneBlock {
        DecodedSceneBlock::new(
            48_000,
            start,
            frames,
            1,
            0,
            None,
            true,
            vec![SceneObjectPcm::new(
                7,
                Some(SpatialObjectState::new(
                    true,
                    Some(SpatialPosition::new(0.0, 1.0, 0.0)),
                    Some(1.0),
                    true,
                )),
                vec![0.1; frames as usize],
            )],
            None,
            Vec::new(),
        )
    }

    fn await_end(runtime: &Runtime, end: u64) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let status = runtime.snapshot();
            assert_ne!(status.phase, OutputPhase::Failed, "{:?}", status.error);
            if status.phase == OutputPhase::Ended {
                assert_eq!(status.playhead_frames, end);
                return;
            }
            assert!(
                Instant::now() < deadline,
                "source did not drain: {status:?}"
            );
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn lfe_routing_survives_gaps_seeks_and_lfe_count_changes() {
        use crate::decoder::SceneLfePcm;
        for speaker_renderer in [
            super::super::SpeakerRenderer::SafVbap,
            super::super::SpeakerRenderer::TripleBalance,
        ] {
            for layout in super::super::SpeakerLayout::ALL {
                let settings = OutputSettings {
                    null_output: true,
                    mode: SpatialBackendKind::SystemSpatial,
                    speaker_renderer,
                    layout,
                    split_lfe: true,
                    ..Default::default()
                };
                let mirror = Arc::new(SceneViewMirror::new());
                let mut runtime: Option<Runtime> = None;
                for (epoch, target, gap, dual) in
                    [(1, 0, 0, false), (2, 513, 64, true), (3, 33, 0, false)]
                {
                    let key = PlaybackKey::new(71, epoch);
                    let (queue, reader) = scene_queue_pair(key);
                    // A seek can restore an A-JOC bed with a position on the LFE.
                    let position = (epoch == 3).then_some(SpatialPosition::new(0., 1., 0.));
                    let active = Some(SpatialObjectState::new(true, position, Some(1.0), true));
                    let mut lfes = vec![SceneLfePcm::new(8, active, vec![0.01; 1024])];
                    if dual {
                        lfes.push(SceneLfePcm::new(9, active, vec![0.02; 1024]));
                    }
                    let frame = block(i64::try_from(target + gap).unwrap(), 1024).with_lfes(lfes);
                    let config = OutputStreamConfig::new(
                        71,
                        epoch,
                        target,
                        48_000,
                        SceneSignature::from_block(&frame),
                        OutputDeviceSelection::SystemDefault,
                    )
                    .unwrap();
                    queue.try_push(key, frame).unwrap();
                    queue.mark_end_of_stream(key);
                    if let Some(runtime) = &mut runtime {
                        assert!(runtime.replace_source(&config, &settings, reader));
                        runtime.play(true);
                    } else {
                        runtime = Some(
                            Runtime::spawn(
                                config,
                                &settings,
                                reader,
                                Arc::clone(&mirror),
                                true,
                                1.0,
                            )
                            .unwrap(),
                        );
                    }
                    await_end(runtime.as_ref().unwrap(), target + gap + 1024);
                    let view = mirror.read(key).unwrap();
                    assert_eq!(
                        view.objects().len(),
                        1,
                        "silent bed lanes must not appear as source objects"
                    );
                    assert_eq!(view.lfes().count(), if dual { 2 } else { 1 });
                    assert!(view.sample_peak(LFE_METER_SLOT) > 0.0);
                }
            }
        }
    }

    #[test]
    fn triple_balance_folds_dual_lfes_in_22_2_regardless_of_the_saved_preference() {
        use crate::decoder::SceneLfePcm;
        for (a, b, expected) in [
            (0.25, 0., 0.25),
            (0., -0.5, -0.5),
            (0.25, -0.5, -0.25 * std::f32::consts::FRAC_1_SQRT_2),
        ] {
            let state = Some(SpatialObjectState::new(true, None, Some(1.), true));
            let frame = block(0, 32).with_lfes(vec![
                SceneLfePcm::new(8, state, vec![a; 32]),
                SceneLfePcm::new(9, state, vec![b; 32]),
            ]);
            let sig = SceneSignature::from_block(&frame);
            for split_lfe in [false, true] {
                let settings = OutputSettings {
                    mode: SpatialBackendKind::SystemSpatial,
                    speaker_renderer: super::super::SpeakerRenderer::TripleBalance,
                    layout: super::super::SpeakerLayout::TwentyTwoTwo,
                    split_lfe,
                    ..Default::default()
                };
                assert!(!settings.offers_lfe_routing());
                assert!(!settings.needs_rebuild_for(
                    &OutputSettings {
                        split_lfe: !split_lfe,
                        ..settings.clone()
                    },
                    Some(&sig)
                ));
                let renderer = settings.renderer_for(Some(&sig));
                assert!(!renderer.split_lfe);
                assert_eq!(renderer_lfes(&sig, &renderer).unwrap(), [8]);
                with_scene_frame(1, &frame, 7, &renderer, false, None, |submitted| {
                    assert_eq!(submitted.planes.len(), 2);
                    let lfe = &submitted.planes[1];
                    assert_eq!(lfe.element, 8);
                    assert_eq!(lfe.samples, [expected; 25]);
                    Ok(())
                })
                .unwrap();
            }
        }
    }

    #[test]
    fn discrete_system_output_uses_the_source_layout_and_preserves_pcm() {
        use super::super::{SpeakerLayout, SpeakerRenderer, SystemBed};
        use crate::apac::FixedLayout;
        for (source, expected) in [
            (FixedLayout::SevenOneFour, SpeakerLayout::SevenOneFour),
            (FixedLayout::NineOneSix, SpeakerLayout::NineOneSix),
            (FixedLayout::TwentyTwoTwo, SpeakerLayout::TwentyTwoTwo),
        ] {
            let layout = source.layout();
            let mut pcm: Vec<_> = (1..=u8::try_from(layout.channels.len()).unwrap())
                .map(|i| f32::from(i) / 64.)
                .collect();
            pcm[3] = 0.; // A silent first LFE must not receive a copy of the second.
            let block = layout.scene_block(48_000, 0, &pcm).unwrap();
            let sig = SceneSignature::from_block(&block);
            let config = OutputStreamConfig::new(
                1,
                1,
                0,
                48_000,
                sig.clone(),
                OutputDeviceSelection::SystemDefault,
            )
            .unwrap();
            for pref in SpeakerLayout::ALL {
                let settings = OutputSettings {
                    mode: SpatialBackendKind::SystemSpatial,
                    layout: pref,
                    speaker_renderer: SpeakerRenderer::TripleBalance,
                    split_lfe: true,
                    ..Default::default()
                };
                let other = OutputSettings {
                    layout: SpeakerLayout::SevenOneFour,
                    speaker_renderer: SpeakerRenderer::SafVbap,
                    split_lfe: false,
                    ..settings.clone()
                };
                assert!(!settings.needs_rebuild_for(&other, Some(&sig)));
                let renderer = settings.renderer_for(Some(&sig));
                validate_source(&settings, &config).unwrap();
                assert_eq!(renderer.layout, expected.core_id());
                assert_eq!(renderer.speaker_renderer, native::SpeakerRenderer::SafVbap);
                assert!(!renderer.split_lfe);
                assert_eq!(settings.renderer().layout, pref.core_id());
                let bed = SystemBed::from_scene(&sig).unwrap();
                for ch in &sig.bed_speakers {
                    assert_eq!(
                        bed.channel_label(ch).unwrap().to_bytes(),
                        ch.label.as_bytes()
                    );
                }
                with_scene_frame(1, &block, 0, &renderer, false, None, |frame| {
                    assert_eq!(frame.planes.len(), pcm.len());
                    for plane in frame.planes {
                        assert_eq!(
                            plane.samples,
                            [pcm[usize::try_from(plane.element - 1).unwrap()]]
                        );
                    }
                    Ok(())
                })
                .unwrap();
            }
        }
    }

    #[test]
    fn room_input_may_differ_from_the_package_rate() {
        use super::super::SpeakerLayout::{NineOneSix, SevenOneFour, TwentyTwoTwo};
        let config_of = |frame: &DecodedSceneBlock, rate| {
            OutputStreamConfig::new(
                1,
                1,
                0,
                rate,
                SceneSignature::from_block(frame),
                OutputDeviceSelection::SystemDefault,
            )
            .unwrap()
        };
        let config = |rate| config_of(&block(0, 32), rate);
        let mut settings = OutputSettings {
            mode: SpatialBackendKind::SafBinaural,
            binaural_renderer: super::super::BinauralRenderer::Room,
            ..Default::default()
        };
        for room in ["", crate::backend::TEST_ROOM] {
            settings.room = room.into();
            for rate in [32_000, 44_100, 48_000, 96_000] {
                assert!(validate_source(&settings, &config(rate)).is_ok());
            }
        }
        // SAF HRTF resamples, as before.
        settings.binaural_renderer = super::super::BinauralRenderer::SafHrtf;
        assert!(validate_source(&settings, &config(44_100)).is_ok());
        // Mixing objects to 22.2 asks for one rate. Its channels do not.
        for (layout, any_rate) in [
            (SevenOneFour, true),
            (NineOneSix, true),
            (TwentyTwoTwo, false),
        ] {
            let settings = on_speakers(layout);
            validate_source(&settings, &config(48_000)).unwrap();
            let refused = validate_source(&settings, &config(44_100)).is_err();
            assert_eq!(refused, !any_rate, "{layout:?}");
        }
        let bed = crate::apac::FixedLayout::TwentyTwoTwo.layout();
        let bed = bed.scene_block(44_100, 0, &[0.0; 24 * 32]).unwrap();
        validate_source(&on_speakers(TwentyTwoTwo), &config_of(&bed, 44_100)).unwrap();
    }

    /// The room view draws an object where `RoomView::place` puts it, which
    /// transcribes the renderer's own placement. This holds the transcription
    /// to the renderer: every source, at both kinds of scene unit, against
    /// where the renderer itself says it placed it.
    #[test]
    fn the_room_view_places_every_source_where_the_room_renderer_does() {
        use crate::room_package::RoomGeometry;
        use crate::scene3d::room::RoomView;

        let manifest = std::path::Path::new(env!("MACINRENDER_CORE_SOURCE"))
            .join("tests/fixtures/room/synthetic/room.json");
        let geometry = RoomGeometry::read(&manifest).unwrap();
        // ADM: x right, y front, z up. In front, beyond a corner, under the
        // floor, overhead, up to the left, at the ears, and head-locked.
        let sources: [([f32; 3], bool); 7] = [
            ([0.0, 1.0, 0.0], false),
            ([1.0, 1.0, 0.0], false),
            ([0.3, -1.0, -1.0], false),
            ([0.0, 0.0, 1.0], false),
            ([-1.0, 0.2, 1.0], false),
            ([0.0, 0.0, 0.0], false),
            ([0.5, 0.5, -0.5], true),
        ];
        for metres_per_unit in [None, Some(1.5), Some(4.0)] {
            let settings = OutputSettings {
                mode: SpatialBackendKind::SafBinaural,
                binaural_renderer: super::super::BinauralRenderer::Room,
                room: manifest.to_str().unwrap().to_owned(),
                room_scale: if metres_per_unit.is_some() {
                    super::super::RoomScale::Fixed
                } else {
                    super::super::RoomScale::Automatic
                },
                room_metres_per_unit: metres_per_unit.unwrap_or_default(),
                ..Default::default()
            };
            let mut session = native::Session::new(&native::Config {
                renderer: settings.renderer(),
                output: native::OutputKind::Null,
                device_id: String::new(),
                input_rate: 48_000,
            })
            .unwrap();
            let ids: Vec<u64> = (1..=7).collect();
            session.reset(1, 0).unwrap();
            session.configure(1, 1, &ids, None).unwrap();
            let control = session.control();
            control.play(true).unwrap();
            let initial: Vec<_> = sources
                .iter()
                .zip(&ids)
                .map(|(&(position, head_locked), &id)| {
                    (
                        id,
                        native::ObjectState {
                            active: true,
                            gain: 1.0,
                            position: Some(position),
                            head_locked,
                            screen_reference: None,
                        },
                    )
                })
                .collect();
            let samples = [0.01_f32; 1024];
            let planes: Vec<_> = ids
                .iter()
                .map(|&element| native::Plane {
                    element,
                    samples: &samples,
                })
                .collect();
            let frame = native::Frame {
                epoch: 1,
                generation: 1,
                start: 0,
                duration: 1024,
                complete: true,
                planes: &planes,
                initial: &initial,
                updates: &[],
            };
            assert!(session.submit(&frame).unwrap());
            session.end(1, 1024).unwrap();
            let deadline = Instant::now() + std::time::Duration::from_secs(10);
            while control.status().unwrap().phase != native::Phase::Ended {
                assert_ne!(control.status().unwrap().phase, native::Phase::Failed);
                assert!(Instant::now() < deadline, "the room never ended");
                std::thread::sleep(std::time::Duration::from_millis(2));
            }

            let view = RoomView::new(&geometry, metres_per_unit);
            for (&(position, head_locked), &id) in sources.iter().zip(&ids) {
                let heard = control
                    .room_source(id)
                    .unwrap()
                    .unwrap_or_else(|| panic!("source {id} was not placed"));
                let [x, y, z] = position;
                let drawn = view.place([x, z, -y], head_locked, false);
                let expected = view.world(heard.position);
                for axis in 0..3 {
                    assert!(
                        (drawn[axis] - expected[axis]).abs() < 1e-5,
                        "{metres_per_unit:?}, source {id} at {position:?}: \
                         drawn {drawn:?}, heard at {expected:?}"
                    );
                }
            }
        }
    }

    /// The small test room, with objects mixed to its speakers.
    fn on_speakers(layout: super::super::SpeakerLayout) -> OutputSettings {
        OutputSettings {
            null_output: true,
            mode: SpatialBackendKind::SafBinaural,
            binaural_renderer: super::super::BinauralRenderer::Room,
            room: crate::backend::TEST_ROOM.into(),
            room_objects: super::super::ObjectInput::Speakers,
            room_speakers: layout,
            ..Default::default()
        }
    }

    #[test]
    fn virtual_speakers_get_the_lfes_of_the_source_and_objects_within_their_reach() {
        use super::super::SpeakerLayout::{SevenOneFour, TwentyTwoTwo};
        use crate::decoder::{ContentHeadTracking, SceneLfePcm};
        const HALF: f32 = 0.5 * std::f32::consts::FRAC_1_SQRT_2;
        let state = Some(SpatialObjectState::new(true, None, Some(1.), true));
        let beyond = SpatialPosition::new(1.5, 0.5, -0.5);
        let object = SpatialObjectState::new(true, Some(beyond), Some(1.0), true)
            .with_tracking(ContentHeadTracking::HeadRelative);
        let check = |layout, spatial_lfe, levels: &[f32], ids: &[u64], expected: &[f32]| {
            let lfes = (8..).zip(levels);
            let frame = DecodedSceneBlock::new(
                48_000,
                0,
                32,
                1,
                0,
                None,
                true,
                vec![SceneObjectPcm::new(7, Some(object), vec![0.1; 32])],
                None,
                Vec::new(),
            )
            .with_lfes(
                lfes.map(|(id, &level)| SceneLfePcm::new(id, state, vec![level; 32]))
                    .collect(),
            );
            let signature = SceneSignature::from_block(&frame);
            let settings = on_speakers(layout);
            let renderer = settings.renderer_for(Some(&signature));
            let policy = TripleBalanceMetadata::for_output(&settings, &renderer);
            assert_eq!(renderer_lfes(&signature, &renderer).unwrap(), ids);
            with_scene_frame(1, &frame, 0, &renderer, spatial_lfe, policy, |submitted| {
                let (_, adapted) = submitted.initial[0];
                let floor = if layout == TwentyTwoTwo { -0.5 } else { 0.0 };
                assert_eq!(adapted.position, Some([1.0, 0.5, floor]));
                assert!(!adapted.head_locked);
                let lfes = &submitted.planes[1..];
                assert_eq!(lfes.len(), ids.len());
                assert_eq!(lfes.len(), expected.len());
                for ((plane, id), level) in lfes.iter().zip(ids).zip(expected) {
                    assert_eq!(plane.element, *id);
                    assert!(!plane.samples.is_empty() || *level == 0.);
                    assert!(plane.samples.iter().all(|s| (s - level).abs() < 1e-6));
                }
                Ok(())
            })
            .unwrap();
        };
        check(SevenOneFour, false, &[], &[], &[]);
        check(SevenOneFour, false, &[0.5], &[8], &[0.5]);
        check(SevenOneFour, false, &[0.5, 0.5], &[8], &[2.0 * HALF]);
        check(TwentyTwoTwo, true, &[0.5], &[8, u64::MAX], &[HALF, HALF]);
        check(TwentyTwoTwo, true, &[0.5, 0.25], &[8, 9], &[0.5, 0.25]);
        check(TwentyTwoTwo, false, &[0.5], &[8, u64::MAX], &[0.5, 0.]);
        check(
            TwentyTwoTwo,
            false,
            &[0.5, 0.25],
            &[8, 9],
            &[HALF, HALF / 2.],
        );
    }

    #[test]
    fn virtual_speakers_are_the_channels_of_a_programme_with_their_layout() {
        use super::super::SpeakerLayout;
        use crate::apac::FixedLayout::{NineOneSix, SevenOneFour, TwentyTwoTwo};
        let fixed = [SevenOneFour, NineOneSix, TwentyTwoTwo];
        for (layout, fixed) in SpeakerLayout::ROOM.into_iter().zip(fixed) {
            let channels = fixed.layout().channels.iter().zip(fixed.labels());
            let full_range = (1..)
                .zip(channels)
                .filter(|(_, (channel, _))| channel.destination.position().is_some())
                .map(|(id, (_, label))| (id, label.to_str().unwrap()));
            let speakers = layout.room_array().speakers();
            assert!(speakers.map(|s| (s.id, s.label)).eq(full_range));
        }
    }

    #[cfg(video_export)]
    #[test]
    fn export_stage_follows_discrete_and_object_sections_in_both_directions() {
        let settings = on_speakers(super::super::SpeakerLayout::SevenOneFour);
        let mut mix = StageMix::new(&settings);
        let bed = crate::apac::Layout::from_core(
            &apac_core::model::ChannelLayout::discrete(2).unwrap(),
            2,
        )
        .unwrap();
        for (start, channels) in [(0, 2), (32, 11), (64, 2), (96, 11)] {
            let block = if channels == 2 {
                bed.scene_block(48_000, start, &[0.; 64]).unwrap()
            } else {
                block(i64::try_from(start).unwrap(), 32)
            };
            let signature = SceneSignature::from_block(&block);
            let picture = mix.channels(block, &signature).unwrap();
            assert_eq!(picture.objects().len(), channels);
            assert!(picture.objects().iter().all(|o| o.channel_label.is_some()));
        }
    }

    #[test]
    fn one_room_session_plays_objects_on_its_speakers_and_channels_in_turn() {
        use super::super::{ObjectInput, RoomChannelOverride, SpeakerLayout};
        let mut settings = on_speakers(SpeakerLayout::SevenOneFour);
        // A level of its own is bound to a speaker's source, and that is the
        // same one for objects and for a programme with this layout.
        let mut side = RoomChannelOverride::default();
        side.late.muted = true;
        settings.room_levels.set_channel("M+090", side);
        let source = |request, frame: DecodedSceneBlock| {
            let key = PlaybackKey::new(request, 1);
            let (queue, reader) = scene_queue_pair(key);
            let config = OutputStreamConfig::new(
                request,
                1,
                0,
                48_000,
                SceneSignature::from_block(&frame),
                OutputDeviceSelection::SystemDefault,
            )
            .unwrap();
            queue.try_push(key, frame).unwrap();
            queue.mark_end_of_stream(key);
            (config, reader)
        };
        let views = Views {
            scene: Arc::default(),
            speakers: Arc::default(),
        };
        // The object is straight ahead, so the centre speaker has it alone, at
        // the level it has in the programme whatever the track's gain is.
        let centre_alone = |request| {
            let key = PlaybackKey::new(request, 1);
            let object = views.scene.read(key).unwrap();
            let speakers = views.speakers.read(key).unwrap();
            assert_eq!(speakers.objects().len(), 11);
            let energy = object.window_energy(0, 1024);
            assert!(energy.frames >= 1024 && energy.sum_squares > 0.0);
            for (slot, speaker) in speakers.objects().iter().enumerate() {
                let own = speakers.window_energy(slot, 1024);
                assert_eq!(own.frames, energy.frames);
                let expected = if speaker.channel_label == Some("C") {
                    energy.sum_squares
                } else {
                    0.0
                };
                assert!(
                    (own.sum_squares - expected).abs() <= 1e-5 * energy.sum_squares,
                    "{:?}: {own:?} for {energy:?}",
                    speaker.channel_label
                );
                assert_eq!(own.peak == 0.0, expected == 0.0);
            }
        };
        let (config, reader) = source(1, block(0, 1024));
        let mut runtime =
            Runtime::spawn_prepared(config, &settings, reader, views.clone(), true, 1.0, None)
                .unwrap();
        await_end(&runtime, 1024);
        centre_alone(1);
        let layout = crate::apac::FixedLayout::SevenOneFour.layout();
        let channels = layout.scene_block(48_000, 0, &vec![0.; 1024 * 12]).unwrap();
        for (request, frame) in [(2, channels), (3, block(0, 2048))] {
            let end = u64::from(frame.duration_frames());
            let (config, mut reader) = source(request, frame);
            reader.track_gain = Some(Arc::new(0.25_f32.to_bits().into()));
            assert!(runtime.replace_source(&config, &settings, reader));
            await_end(&runtime, end);
            if request == 2 {
                // Channels have no speakers but their own.
                let key = PlaybackKey::new(request, 1);
                assert!(views.scene.read(key).is_some());
                assert!(views.speakers.read(key).is_none());
            }
        }
        centre_alone(3);
        let (config, reader) = source(4, block(0, 1024));
        settings.room_objects = ObjectInput::Direct;
        assert!(!runtime.replace_source(&config, &settings, reader));
    }

    #[test]
    fn prepared_room_and_source_replacement_use_the_apac_bed_labels() {
        use crate::apac::FixedLayout::{NineOneSix, SevenOneFour};
        use crate::backend::{BinauralRenderer, RoomChannelOverride};
        let mut settings = OutputSettings {
            null_output: true,
            mode: SpatialBackendKind::SafBinaural,
            binaural_renderer: BinauralRenderer::Room,
            room: crate::backend::TEST_ROOM.into(),
            ..Default::default()
        };
        let mut wide = RoomChannelOverride::default();
        wide.late.muted = true;
        settings.room_levels.set_channel("M+070", wide);
        let source = |request, array: crate::apac::FixedLayout| {
            let layout = array.layout();
            let frame = layout
                .scene_block(48_000, 0, &vec![0.; 1024 * layout.channels.len()])
                .unwrap();
            let key = PlaybackKey::new(request, 1);
            let (queue, reader) = scene_queue_pair(key);
            let config = OutputStreamConfig::new(
                request,
                1,
                0,
                48_000,
                SceneSignature::from_block(&frame),
                OutputDeviceSelection::SystemDefault,
            )
            .unwrap();
            queue.try_push(key, frame).unwrap();
            queue.mark_end_of_stream(key);
            (config, reader)
        };
        let (config, reader) = source(1, NineOneSix);
        let prepared = PreparedSession::new(
            &settings,
            config.sample_rate,
            &config.output_device,
            Some(&config.scene_signature),
        )
        .unwrap();
        let json = prepared
            .config
            .renderer
            .room
            .as_ref()
            .unwrap()
            .source_levels_json
            .as_deref()
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(json).unwrap(),
            serde_json::json!([{"id":9, "early_gain":1.0, "late_send_gain":0.0}])
        );
        let mut runtime = Runtime::spawn_prepared(
            config,
            &settings,
            reader,
            Views {
                scene: Arc::default(),
                speakers: Arc::default(),
            },
            true,
            1.0,
            Some(prepared),
        )
        .unwrap();
        await_end(&runtime, 1024);
        let (config, reader) = source(2, NineOneSix);
        assert!(runtime.replace_source(&config, &settings, reader));
        await_end(&runtime, 1024);
        let (config, reader) = source(3, SevenOneFour);
        assert!(!runtime.replace_source(&config, &settings, reader));
        assert!(
            settings
                .room_levels
                .source_levels_json(&config.scene_signature.bed_speakers)
                .is_none()
        );
    }

    #[test]
    fn calibrated_room_view_places_each_speaker_at_its_rendered_position() {
        use crate::apac::FixedLayout;
        use crate::backend::SpeakerLayout;
        use crate::scene3d::{
            room::RoomView,
            scene::{SceneObject, object_position},
            switch::InRoom,
        };

        let geometry = RoomGeometry::parse(crate::room_package::BUILTIN_MANIFEST).unwrap();
        let settings = OutputSettings {
            mode: SpatialBackendKind::SafBinaural,
            binaural_renderer: super::super::BinauralRenderer::Room,
            room_hrir: super::super::TEST_SOFA.into(),
            null_output: true,
            ..Default::default()
        };
        let mut session = create_session(&native_config(
            &settings,
            48_000,
            &OutputDeviceSelection::SystemDefault,
            None,
        ))
        .unwrap();
        let control = session.control();
        let mut play = |epoch, block: &DecodedSceneBlock, settings: &OutputSettings| {
            let renderer = settings.renderer();
            let policy = TripleBalanceMetadata::for_output(settings, &renderer);
            let signature = SceneSignature::from_block(block);
            session.reset(epoch, 0).unwrap();
            configure_generation(&mut session, epoch, &signature, &renderer).unwrap();
            control.play(true).unwrap();
            let lfe = geometry.spatial_lfe;
            assert!(submit_block(&mut session, epoch, block, 0, &renderer, lfe, policy).unwrap());
            session.end(epoch, 1024).unwrap();
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                let phase = control.status().unwrap().phase;
                if phase == native::Phase::Ended {
                    break;
                }
                assert_ne!(phase, native::Phase::Failed);
                assert!(Instant::now() < deadline, "epoch {epoch} did not finish");
                thread::sleep(Duration::from_millis(5));
            }
            mixed_block(&session, &renderer, block, 0, |_| {})
        };
        // The picture of an element, and the source in the room that plays it.
        let same_place = |view: &RoomView, element: &SceneObjectPcm, source| {
            let (_, position, _) = unclamped_listener_render_state(element.initial_state());
            let object = SceneObject {
                element_id: element.element_id(),
                position,
                ..Default::default()
            };
            let drawn = object_position(&object, position, Some(InRoom::settled(view)), 0.0);
            let heard = view.world(control.room_source(source).unwrap().unwrap().position);
            assert!(
                drawn.iter().zip(heard).all(|(a, b)| (a - b).abs() < 1e-5),
                "{:?} at {source}: {drawn:?} vs {heard:?}",
                element.channel_label
            );
        };
        let arrays = [
            (FixedLayout::SevenOneFour, SpeakerLayout::SevenOneFour),
            (FixedLayout::NineOneSix, SpeakerLayout::NineOneSix),
            (FixedLayout::TwentyTwoTwo, SpeakerLayout::TwentyTwoTwo),
        ];
        for (epoch, (array, virtual_array)) in (1..).step_by(2).zip(arrays) {
            let layout = array.layout();
            let pcm = vec![0.001; layout.channels.len() * 1024];
            let channels = layout.scene_block(48_000, 0, &pcm).unwrap();
            assert!(play(epoch, &channels, &settings).is_none());
            let view = RoomView::new(&geometry, None);
            let bed = view.clone().with_apac_speakers(&geometry, array);
            for speaker in channels.objects() {
                same_place(&bed, speaker, speaker.element_id());
            }
            // Objects mixed to the same layout come from the same places.
            let on_speakers = OutputSettings {
                room_objects: super::super::ObjectInput::Speakers,
                room_speakers: virtual_array,
                ..settings.clone()
            };
            let mixed = play(epoch + 1, &block(0, 1024), &on_speakers).unwrap();
            let sources = virtual_array.room_array().speakers();
            assert_eq!(mixed.objects().len(), channels.objects().len());
            let view = view.played_by_speakers();
            for (speaker, source) in mixed.objects().iter().zip(sources) {
                same_place(&view, speaker, source.id);
            }
        }
    }

    #[test]
    fn room_preserves_both_spatial_subwoofers_and_normalizes_the_shared_bus() {
        use crate::apac::FixedLayout;
        use crate::backend::{BinauralRenderer, RoomScale};
        let pair = RoomGeometry::parse(crate::room_package::BUILTIN_MANIFEST)
            .unwrap()
            .spatial_lfe;
        assert!(pair);
        for (spatial_lfe, scale, renderer, right, gain) in [
            (pair, RoomScale::Automatic, BinauralRenderer::Room, 0., 1.),
            (pair, RoomScale::Automatic, BinauralRenderer::Room, 0.25, 1.),
            (
                false,
                RoomScale::Automatic,
                BinauralRenderer::Room,
                0.25,
                std::f32::consts::FRAC_1_SQRT_2,
            ),
            (
                pair,
                RoomScale::Fixed,
                BinauralRenderer::Room,
                0.25,
                std::f32::consts::FRAC_1_SQRT_2,
            ),
            (
                false,
                RoomScale::Automatic,
                BinauralRenderer::SafHrtf,
                0.25,
                std::f32::consts::FRAC_1_SQRT_2,
            ),
        ] {
            let mut pcm = [0.; 24];
            pcm[3] = 0.5;
            pcm[9] = right;
            let block = FixedLayout::TwentyTwoTwo
                .layout()
                .scene_block(48_000, 0, &pcm)
                .unwrap();
            let settings = OutputSettings {
                mode: SpatialBackendKind::SafBinaural,
                binaural_renderer: renderer,
                room_scale: scale,
                ..Default::default()
            };
            with_scene_frame(
                1,
                &block,
                0,
                &settings.renderer(),
                spatial_lfe,
                None,
                |frame| {
                    for (index, id) in [(3, 4), (9, 10)] {
                        let plane = frame
                            .planes
                            .iter()
                            .find(|plane| plane.element == id)
                            .unwrap();
                        assert_eq!(plane.samples, [pcm[index] * gain]);
                    }
                    Ok(())
                },
            )
            .unwrap();
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn equal_power_scene_submission_preserves_two_audible_lfes() {
        use crate::decoder::{FIELD_GAIN, SceneLfePcm};
        let active = SpatialObjectState::new(true, None, Some(1.0), true);
        let frame = DecodedSceneBlock::new(
            48_000,
            0,
            8,
            1,
            0,
            None,
            true,
            vec![],
            None,
            vec![SceneMetadataUpdate::new(
                9,
                2,
                2,
                FIELD_GAIN,
                SpatialObjectState::new(true, None, Some(0.0), true),
            )],
        )
        .with_lfes(vec![
            SceneLfePcm::new(8, Some(active), vec![0.125; 8]),
            SceneLfePcm::new(9, Some(active), vec![-0.25; 8]),
        ]);
        let renderer = OutputSettings {
            mode: SpatialBackendKind::SystemSpatial,
            layout: super::super::SpeakerLayout::TwentyTwoTwo,
            split_lfe: true,
            ..Default::default()
        }
        .renderer();
        assert!(
            !session_renderer(&renderer).split_lfe,
            "native routing must not sum the two outputs again"
        );
        with_scene_frame(1, &frame, 0, &renderer, false, None, |submitted| {
            assert_eq!(submitted.planes.len(), 2);
            assert_eq!(submitted.planes[0].element, 8);
            assert_eq!(submitted.planes[1].element, 9);
            assert_eq!(submitted.planes[0].samples, [0.125; 8]);
            assert_eq!(
                submitted.planes[1].samples,
                [-0.25, -0.25, -0.25, -0.125, 0.0, 0.0, 0.0, 0.0]
            );
            assert!(
                submitted
                    .initial
                    .iter()
                    .all(|(_, state)| state.active && (state.gain - 1.0).abs() < f32::EPSILON)
            );
            assert!(
                submitted.updates.is_empty(),
                "resolved gain must not be applied twice"
            );
            Ok(())
        })
        .unwrap();
        with_scene_frame(1, &frame, 4, &renderer, false, None, |submitted| {
            let expected = [0.125 * std::f32::consts::FRAC_1_SQRT_2; 4];
            assert_eq!(submitted.planes[0].samples, expected);
            assert_eq!(submitted.planes[1].samples, expected);
            assert!(submitted.updates.is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn single_lfe_copy_uses_a_distinct_output_id_without_changing_source_topology() {
        use crate::decoder::{SceneLfePcm, SceneObjectPcm};
        let active = Some(SpatialObjectState::new(true, None, Some(0.5), true));
        let frame = DecodedSceneBlock::new(
            48_000,
            0,
            8,
            1,
            0,
            None,
            true,
            vec![SceneObjectPcm::new(u64::MAX, active, vec![0.0; 8])],
            Some(SceneLfePcm::new(u64::MAX - 1, active, vec![0.5; 8])),
            vec![],
        );
        let renderer = OutputSettings {
            mode: SpatialBackendKind::SystemSpatial,
            layout: super::super::SpeakerLayout::TwentyTwoTwo,
            split_lfe: true,
            ..Default::default()
        }
        .renderer();
        let signature = SceneSignature::from_block(&frame);
        assert_eq!(
            renderer_lfes(&signature, &renderer).unwrap(),
            [u64::MAX - 1, u64::MAX - 2]
        );
        with_scene_frame(1, &frame, 0, &renderer, false, None, |submitted| {
            assert_eq!(submitted.planes.len(), 3);
            for plane in &submitted.planes[1..] {
                assert_eq!(plane.samples, [0.25 * std::f32::consts::FRAC_1_SQRT_2; 8]);
            }
            assert_eq!(submitted.planes[2].element, u64::MAX - 2);
            Ok(())
        })
        .unwrap();
        assert_eq!(signature.lfe_element_ids(), [u64::MAX - 1]);
        assert_eq!(frame.lfes()[0].samples(), [0.5; 8]);
    }

    fn ended_source(
        request: u64,
        epoch: u64,
        start: i64,
        id: u64,
    ) -> (OutputStreamConfig, SceneQueueReader, PlaybackKey) {
        let key = crate::decoder::PlaybackKey::new(request, epoch);
        let (queue, reader) = scene_queue_pair(key);
        let mut frame = block(start, 2048);
        // A new track can carry different object identities and topology.
        if id != 7 {
            frame = DecodedSceneBlock::new(
                48_000,
                start,
                2048,
                1,
                0,
                None,
                true,
                vec![
                    SceneObjectPcm::new(id, None, vec![0.0; 2048]),
                    SceneObjectPcm::new(id + 1, None, vec![0.0; 2048]),
                ],
                id.is_multiple_of(2)
                    .then(|| crate::decoder::SceneLfePcm::new(id + 2, None, vec![0.0; 2048])),
                Vec::new(),
            );
        }
        let config = OutputStreamConfig::new(
            request,
            epoch,
            u64::try_from(start).unwrap(),
            48_000,
            SceneSignature::from_block(&frame),
            OutputDeviceSelection::SystemDefault,
        )
        .unwrap();
        queue.try_push(key, frame).unwrap();
        queue.mark_end_of_stream(key);
        (config, reader, key)
    }

    #[test]
    fn seeks_replays_and_new_tracks_reuse_the_same_native_session() {
        let settings = OutputSettings {
            null_output: true,
            mode: SpatialBackendKind::SafBinaural,
            sofa: crate::backend::TEST_SOFA.into(),
            head_source: crate::head_tracking::HeadSource::Manual,
            ..Default::default()
        };
        let mirror = Arc::new(SceneViewMirror::new());
        let (config, reader, _) = ended_source(1, 1, 0, 7);
        let mut runtime =
            Runtime::spawn(config, &settings, reader, mirror.clone(), true, 0.0).unwrap();
        await_end(&runtime, 2048);
        let original = runtime.control_slot().lock().unwrap().clone().unwrap();
        let mut epoch = original.status().unwrap().epoch;
        for i in 0_u64..32 {
            let start = if i % 2 == 0 { 48_000 } else { 0 };
            let request = if i < 16 { 1 } else { i + 1 };
            let id = if i < 16 { 7 } else { 100 + i };
            let (config, reader, key) = ended_source(request, i + 2, start, id);
            if i >= 16 {
                runtime.hold_source();
            }
            assert!(runtime.replace_source(&config, &settings, reader));
            let accepted = runtime.snapshot();
            assert_eq!(accepted.phase, OutputPhase::Initializing);
            assert_eq!(accepted.playhead_frames, u64::try_from(start).unwrap());
            runtime.play(true);
            await_end(&runtime, u64::try_from(start).unwrap() + 2048);
            let next = original.status().unwrap().epoch;
            assert!(
                next > epoch,
                "the retained control must observe the new epoch"
            );
            epoch = next;
            assert_eq!(runtime.snapshot().submitted_frames, 2048);
            assert_eq!(mirror.read(key).unwrap().objects()[0].element_id, id);
        }
        runtime.hold_source();
        runtime.switch(settings.renderer());
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(result) = runtime.take_switch_result() {
                result.unwrap();
                break;
            }
            assert!(
                Instant::now() < deadline,
                "held source blocked settings completion"
            );
            thread::sleep(Duration::from_millis(2));
        }
        // Pause intent survives a source replacement, even after EOS.
        runtime.play(false);
        let (config, reader, _) = ended_source(90, 1, 0, 7);
        assert!(runtime.replace_source(&config, &settings, reader));
        let deadline = Instant::now() + Duration::from_secs(5);
        while original.status().unwrap().epoch == epoch {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(original.status().unwrap().presented, 0);
        runtime.play(true);
        await_end(&runtime, 2048);
        // Superseded requests cannot publish an old end/position into the last one.
        for request in 100..120 {
            let (config, reader, _) = ended_source(request, 1, 96_000, 7);
            assert!(runtime.replace_source(&config, &settings, reader));
        }
        await_end(&runtime, 98_048);
        let (mut incompatible, reader, _) = ended_source(121, 1, 0, 7);
        incompatible.sample_rate = 44_100;
        assert!(!runtime.replace_source(&incompatible, &settings, reader));
    }

    #[test]
    fn virtual_speaker_screen_motion_survives_seeks_and_reference_changes() {
        use super::super::SpeakerLayout::SevenOneFour;
        use crate::decoder::{FIELD_GAIN, FIELD_POSITION, FIELD_SCREEN_FACTOR};

        let mut settings = on_speakers(SevenOneFour);
        settings.room_screen.reproduction_enabled = true;
        settings.room_screen.reproduction.width = 90.;
        let renderer = settings.renderer();
        let policy = TripleBalanceMetadata::for_output(&settings, &renderer);
        let state = |x, gain, screen| {
            SpatialObjectState::new(
                true,
                Some(SpatialPosition::new(x, 0.85, 0.)),
                Some(gain),
                true,
            )
            .with_screen_reference(screen)
        };
        for referenced in [true, false] {
            let mut events = vec![SceneMetadataUpdate::new(
                7,
                0,
                100,
                FIELD_POSITION | FIELD_GAIN,
                state(0.6, 0.5, referenced),
            )];
            if !referenced {
                // The unchanged position in these snapshots is the destination
                // of the running ramp, not its position at the event.
                for (at, on) in [(40, true), (65, false)] {
                    events.push(SceneMetadataUpdate::new(
                        7,
                        at,
                        0,
                        FIELD_SCREEN_FACTOR,
                        state(0.6, 0.5, on),
                    ));
                }
            }
            let object = SceneObjectPcm::new(7, Some(state(-0.6, 1., referenced)), vec![1.; 112]);
            let block = DecodedSceneBlock::new(
                48_000,
                0,
                112,
                1,
                0,
                None,
                true,
                vec![object],
                None,
                events,
            );
            let mix_from = |offset| {
                let mut mix =
                    native::SpeakerMix::new(SevenOneFour.room_array(), 48_000, 1, &[7], &[])
                        .unwrap();
                with_scene_frame(1, &block, offset, &renderer, false, policy, |frame| {
                    mix.render(frame, |_| Ok(()))
                })
                .unwrap();
                mix.speakers()
                    .map(|s| s.samples.to_vec())
                    .collect::<Vec<_>>()
            };
            let all = mix_from(0);
            for offset in [20, 40, 50, 65, 84, 100] {
                for (slot, (full, tail)) in all.iter().zip(mix_from(offset)).enumerate() {
                    assert_eq!(full.len(), offset as usize + tail.len());
                    for (frame, actual) in (offset as usize..).zip(tail) {
                        let expected = full[frame];
                        assert!(
                            (actual - expected).abs() < 1e-5,
                            "screen {referenced} trim {offset} frame {frame} slot {slot}: {actual} vs {expected}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn screen_reference_survives_a_trimmed_prefix_and_can_be_cleared() {
        use crate::decoder::{FIELD_SCREEN_FACTOR, SceneObjectPcm, SpatialPosition};

        let state = |screen| {
            SpatialObjectState::new(
                true,
                Some(SpatialPosition::new(0.3, 0.8, 0.0)),
                Some(1.0),
                true,
            )
            .with_screen_reference(screen)
        };
        let block = DecodedSceneBlock::new(
            48_000,
            0,
            32,
            1,
            0,
            None,
            true,
            vec![SceneObjectPcm::new(1, Some(state(false)), vec![0.0; 32])],
            None,
            vec![
                SceneMetadataUpdate::new(1, 4, 0, FIELD_SCREEN_FACTOR, state(true)),
                SceneMetadataUpdate::new(1, 12, 0, FIELD_SCREEN_FACTOR, state(false)),
            ],
        );
        let settings = OutputSettings {
            mode: SpatialBackendKind::SafBinaural,
            binaural_renderer: super::super::BinauralRenderer::Room,
            room: "room.json".into(),
            room_screen: super::super::ScreenSettings {
                reproduction_enabled: true,
                reproduction: super::super::ScreenGeometry {
                    width: 90.0,
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        };
        let mut renderer = settings.renderer();
        with_scene_frame(1, &block, 8, &renderer, false, None, |frame| {
            assert_eq!(frame.initial[0].1.screen_reference, Some(true));
            assert_eq!(frame.updates.len(), 1);
            assert_eq!(frame.updates[0].changed, native::FIELD_SCREEN_REFERENCE);
            assert_eq!(frame.updates[0].state.screen_reference, Some(false));
            assert_eq!(frame.updates[0].offset, 4);
            Ok(())
        })
        .unwrap();

        renderer.room = None;
        with_scene_frame(1, &block, 8, &renderer, false, None, |frame| {
            assert_eq!(frame.initial[0].1.screen_reference, None);
            assert!(frame.updates.is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn unchanged_tracking_policies_do_not_split_native_render_segments() {
        let initial = native::ObjectState {
            active: true,
            gain: 1.0,
            position: Some([0.0, 1.0, 0.0]),
            head_locked: false,
            screen_reference: None,
        };
        let update = |offset, head_locked, changed| native::Update {
            element: 7,
            offset,
            ramp: 0,
            changed,
            state: native::ObjectState {
                head_locked,
                screen_reference: None,
                ..initial
            },
        };
        let mut updates = vec![
            update(1, false, 256), // e.g. Near -> Far, still scene-relative.
            update(2, true, 256),
            update(3, true, 256),
            update(4, true, 256 | 2), // Keep an accompanying gain update.
            update(5, false, 256),
        ];
        filter_updates(&[(7, initial)], &mut updates, 6);
        assert_eq!(
            updates
                .iter()
                .map(|update| (update.offset, update.changed))
                .collect::<Vec<_>>(),
            vec![(2, 256), (4, 2), (5, 256)]
        );
    }
    #[test]
    fn native_output_preserves_preroll_overlap_gap_and_short_tail() {
        let key = PlaybackKey::new(1, 1);
        let (queue, reader) = scene_queue_pair(key);
        let first = block(-8, 28);
        let signature = SceneSignature::from_block(&first);
        for block in [first, block(16, 20), block(48, 33)] {
            queue.try_push(key, block).unwrap();
        }
        queue.mark_end_of_stream(key);
        let config = OutputStreamConfig::new(
            1,
            1,
            0,
            48_000,
            signature,
            OutputDeviceSelection::SystemDefault,
        )
        .unwrap();
        let settings = OutputSettings {
            null_output: true,
            mode: SpatialBackendKind::SystemSpatial,
            ..Default::default()
        };
        let mirror = Arc::new(SceneViewMirror::new());
        let runtime =
            Runtime::spawn(config, &settings, reader, Arc::clone(&mirror), true, 1.0).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let status = runtime.snapshot();
            assert_ne!(status.phase, OutputPhase::Failed, "{:?}", status.error);
            if status.phase == OutputPhase::Ended {
                assert_eq!(status.playhead_frames, 81);
                assert_eq!(status.submitted_frames, 81);
                assert_eq!(mirror.read(key).unwrap().objects()[0].element_id, 7);
                break;
            }
            assert!(Instant::now() < deadline, "timed out: {status:?}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn triple_balance_handles_an_incompatible_update_after_playback_starts() {
        for correct in [false, true] {
            let settings = OutputSettings {
                null_output: true,
                mode: SpatialBackendKind::SystemSpatial,
                speaker_renderer: super::super::SpeakerRenderer::TripleBalance,
                triple_balance_metadata_compatibility: correct,
                ..Default::default()
            };
            let key = PlaybackKey::new(1, 1);
            let (queue, reader) = scene_queue_pair(key);
            let config = OutputStreamConfig::new(
                1,
                1,
                0,
                48_000,
                SceneSignature::from_block(&block(0, 1024)),
                OutputDeviceSelection::SystemDefault,
            )
            .unwrap();
            for i in 0..32 {
                queue.try_push(key, block(i * 1024, 1024)).unwrap();
            }
            let runtime = Runtime::spawn(
                config,
                &settings,
                reader,
                Arc::new(SceneViewMirror::new()),
                true,
                0.,
            )
            .unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            while runtime.snapshot().playhead_frames == 0 {
                assert_ne!(
                    runtime.snapshot().phase,
                    OutputPhase::Failed,
                    "{:?}",
                    runtime.snapshot()
                );
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(2));
            }
            let source = |z| {
                SpatialObjectState::new(true, Some(SpatialPosition::new(0., 1., z)), Some(1.), true)
            };
            let next = DecodedSceneBlock::new(
                48_000,
                32768,
                1024,
                1,
                0,
                None,
                true,
                vec![SceneObjectPcm::new(7, Some(source(0.)), vec![0.1; 1024])],
                None,
                vec![SceneMetadataUpdate::new(
                    7,
                    17,
                    64,
                    crate::decoder::FIELD_POSITION,
                    source(-0.25),
                )],
            );
            queue.try_push(key, next).unwrap();
            queue.mark_end_of_stream(key);
            if correct {
                await_end(&runtime, 33792);
            } else {
                loop {
                    let status = runtime.snapshot();
                    if status.phase == OutputPhase::Failed {
                        assert!(
                            status
                                .error
                                .unwrap()
                                .contains("object 7 at frame 32785 has z=-0.25")
                        );
                        break;
                    }
                    assert!(Instant::now() < deadline, "{status:?}");
                    thread::sleep(Duration::from_millis(2));
                }
            }
        }
    }

    #[test]
    fn native_demo_publishes_lfe_energy_even_with_master_volume_muted() {
        let key = PlaybackKey::new(1, 0);
        let (queue, reader) = scene_queue_pair(key);
        let block = crate::decoder::demo::DemoProgram::new(48_000).block_at(0);
        let signature = SceneSignature::from_block(&block);
        queue.try_push(key, block).unwrap();
        queue.mark_end_of_stream(key);
        let config = OutputStreamConfig::new(
            1,
            0,
            0,
            48_000,
            signature,
            OutputDeviceSelection::SystemDefault,
        )
        .unwrap();
        let settings = OutputSettings {
            null_output: true,
            mode: SpatialBackendKind::SafBinaural,
            sofa: crate::backend::TEST_SOFA.into(),
            ..Default::default()
        };
        let mirror = Arc::new(SceneViewMirror::new());
        let runtime =
            Runtime::spawn(config, &settings, reader, Arc::clone(&mirror), true, 0.0).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let status = runtime.snapshot();
            assert_ne!(status.phase, OutputPhase::Failed, "{:?}", status.error);
            if let Some(frame) = mirror.read(key)
                && frame
                    .mean_square(crate::scene_view::LFE_METER_SLOT, 48_000)
                    .0
                    > 0.0
            {
                assert!(frame.lfe().unwrap().active);
                assert_eq!(frame.objects().len(), 16);
                assert!(frame.sample_peak(crate::scene_view::LFE_METER_SLOT) > 0.0);
                break;
            }
            assert!(Instant::now() < deadline, "no LFE measurement: {status:?}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn dual_lfe_source_publishes_both_source_meters() {
        use crate::decoder::SceneLfePcm;
        let key = PlaybackKey::new(54, 0);
        let (queue, reader) = scene_queue_pair(key);
        let active = SpatialObjectState::new(true, None, Some(1.0), true);
        let block = DecodedSceneBlock::new(48_000, 0, 4096, 0, 0, None, true, vec![], None, vec![])
            .with_lfes(vec![
                SceneLfePcm::new(4, Some(active), vec![0.125; 4096]),
                SceneLfePcm::new(10, Some(active), vec![0.25; 4096]),
            ]);
        let signature = SceneSignature::from_block(&block);
        queue.try_push(key, block).unwrap();
        queue.mark_end_of_stream(key);
        let config = OutputStreamConfig::new(
            54,
            0,
            0,
            48_000,
            signature,
            OutputDeviceSelection::SystemDefault,
        )
        .unwrap();
        let settings = OutputSettings {
            null_output: true,
            mode: SpatialBackendKind::SystemSpatial,
            layout: super::super::SpeakerLayout::TwentyTwoTwo,
            // Source meters remain independent of the endpoint routing policy.
            split_lfe: true,
            ..Default::default()
        };
        let mirror = Arc::new(SceneViewMirror::new());
        let runtime =
            Runtime::spawn(config, &settings, reader, Arc::clone(&mirror), true, 1.0).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let status = runtime.snapshot();
            assert_ne!(status.phase, OutputPhase::Failed, "{:?}", status.error);
            if let Some(frame) = mirror.read(key)
                && frame.lfes().count() == 2
                && frame.sample_peak(LFE_METER_SLOT + 1) > 0.0
            {
                assert_eq!(
                    frame.lfes().map(|lfe| lfe.element_id).collect::<Vec<_>>(),
                    [4, 10]
                );
                assert!(frame.sample_peak(LFE_METER_SLOT + 1) > frame.sample_peak(LFE_METER_SLOT));
                break;
            }
            assert!(
                Instant::now() < deadline,
                "dual-LFE output stalled: {status:?}"
            );
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn reconfiguration_at_eos_remains_ended_even_when_paused() {
        let key = PlaybackKey::new(4, 2);
        let (queue, reader) = scene_queue_pair(key);
        queue.mark_end_of_stream(key);
        let signature = SceneSignature::new(1, 0, None, vec![7], None);
        let config = OutputStreamConfig::new(
            4,
            2,
            100,
            48_000,
            signature,
            OutputDeviceSelection::SystemDefault,
        )
        .unwrap();
        let settings = OutputSettings {
            null_output: true,
            mode: SpatialBackendKind::SystemSpatial,
            ..Default::default()
        };
        let runtime = Runtime::spawn(
            config,
            &settings,
            reader,
            Arc::new(SceneViewMirror::new()),
            false,
            0.0,
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let status = runtime.snapshot();
            assert_ne!(status.phase, OutputPhase::Failed, "{:?}", status.error);
            if status.phase == OutputPhase::Ended {
                assert_eq!(status.playhead_frames, 100);
                break;
            }
            assert!(Instant::now() < deadline, "empty epoch did not end");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    #[ignore = "requires a 9.1.6 APAC file, a calibrated room and an HRIR; uses the timed null device"]
    fn native_apac_room_monitor_uses_the_measured_wide_speaker() {
        use crate::decoder::{DecodePhase, DecoderController};
        let source = std::env::var_os("MACINDECODE_APAC_TEST_MEDIA").unwrap();
        let room = std::env::var("MACINDECODE_TEST_CALIBRATED_ROOM").unwrap();
        let hrir = std::env::var("MACINDECODE_TEST_ROOM_HRIR").unwrap();
        let mut decoder = DecoderController::new();
        decoder.ensure_open(std::path::Path::new(&source));
        let seconds = std::env::var("MACINDECODE_AC4_TEST_SECONDS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(1)
            .clamp(1, 60);
        let deadline = Instant::now() + Duration::from_secs(120 + seconds);
        loop {
            decoder.poll();
            let status = decoder.snapshot();
            assert_ne!(status.phase(), DecodePhase::Failed, "{status:?}");
            if matches!(
                status.phase(),
                DecodePhase::Ready | DecodePhase::EndOfStream
            ) {
                break;
            }
            assert!(Instant::now() < deadline, "decoder did not become ready");
            thread::sleep(Duration::from_millis(5));
        }
        let metrics = decoder.snapshot().metrics().unwrap();
        let signature = metrics.scene_signature().unwrap().clone();
        assert_eq!(
            signature.apac_array,
            Some(crate::apac::FixedLayout::NineOneSix)
        );
        let rate = metrics.sample_rate();
        let config = OutputStreamConfig::new(
            decoder.request_id(),
            decoder.playback_epoch(),
            metrics.target_frame(),
            rate,
            signature,
            OutputDeviceSelection::SystemDefault,
        )
        .unwrap();
        let geometry = RoomGeometry::read(std::path::Path::new(&room)).unwrap();
        let settings = OutputSettings {
            mode: SpatialBackendKind::SafBinaural,
            binaural_renderer: super::super::BinauralRenderer::Room,
            null_output: true,
            room,
            room_hrir: hrir,
            ..Default::default()
        };
        assert!(settings.renderer().room.unwrap().metres_per_unit.is_none());
        let runtime = Runtime::spawn(
            config,
            &settings,
            decoder.scene_reader(),
            Arc::new(SceneViewMirror::new()),
            true,
            0.,
        )
        .unwrap();
        loop {
            decoder.poll();
            let status = runtime.snapshot();
            assert_ne!(status.phase, OutputPhase::Failed, "{:?}", status.error);
            if status.playhead_frames >= u64::from(rate) * seconds {
                let control = runtime.shared.control.lock().unwrap();
                let wide = control.as_ref().unwrap().room_source(9).unwrap().unwrap();
                let az = 70_f64.to_radians();
                let front =
                    geometry.dimensions[0] - geometry.boundary_clearance - geometry.listener[0];
                let left =
                    geometry.dimensions[1] - geometry.boundary_clearance - geometry.listener[1];
                let expected = [
                    geometry.listener[0] + front * az.cos(),
                    geometry.listener[1] + left * az.sin(),
                    geometry.listener[2],
                ];
                for (actual, want) in wide.position.into_iter().zip(expected) {
                    assert!((actual - want).abs() < 1e-5, "{wide:?}");
                }
                println!(
                    "Presented {} media frames; calibrated Lw at {:?}",
                    status.playhead_frames, wide.position
                );
                break;
            }
            assert!(
                Instant::now() < deadline,
                "native output stalled: {status:?}"
            );
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    #[ignore = "requires MACINDECODE_AC4_TEST_MEDIA; renders to a silent timed device"]
    fn decodes_real_media_through_all_render_modes() {
        use super::super::SpeakerLayout::{NineOneSix, SevenOneFour, TwentyTwoTwo};
        use super::super::SpeakerRenderer::{SafVbap, TripleBalance};
        use crate::decoder::{DecodePhase, DecoderController};
        let path = std::env::var_os("MACINDECODE_AC4_TEST_MEDIA").expect("set media path");
        let seconds = std::env::var("MACINDECODE_AC4_TEST_SECONDS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|value| (1..=600).contains(value))
            .unwrap_or(1);
        for (mode, layout, speaker_renderer) in [
            (SpatialBackendKind::SystemSpatial, NineOneSix, TripleBalance),
            (SpatialBackendKind::SystemSpatial, SevenOneFour, SafVbap),
            (SpatialBackendKind::SystemSpatial, NineOneSix, SafVbap),
            (SpatialBackendKind::SystemSpatial, TwentyTwoTwo, SafVbap),
            (SpatialBackendKind::SafBinaural, SevenOneFour, SafVbap),
        ] {
            let mut decoder = DecoderController::new();
            decoder.ensure_open(std::path::Path::new(&path));
            let deadline = Instant::now() + Duration::from_secs(seconds + 60);
            while !matches!(
                decoder.snapshot().phase(),
                DecodePhase::Ready | DecodePhase::EndOfStream
            ) {
                decoder.poll();
                assert_ne!(
                    decoder.snapshot().phase(),
                    DecodePhase::Failed,
                    "{:?}",
                    decoder.snapshot()
                );
                assert!(Instant::now() < deadline, "decode readiness timed out");
                thread::sleep(Duration::from_millis(10));
            }
            let metrics = decoder.snapshot().metrics().unwrap();
            let config = OutputStreamConfig::new(
                decoder.request_id(),
                decoder.playback_epoch(),
                metrics.target_frame(),
                metrics.sample_rate(),
                metrics.scene_signature().unwrap().clone(),
                OutputDeviceSelection::SystemDefault,
            )
            .unwrap();
            let settings = OutputSettings {
                null_output: std::env::var_os("MACINDECODE_AC4_TEST_SYSTEM_OUTPUT").is_none(),
                sofa: std::env::var("MACINDECODE_AC4_TEST_SOFA").unwrap_or_default(),
                mode,
                layout,
                speaker_renderer,
                triple_balance_metadata_compatibility: speaker_renderer == TripleBalance,
                ..Default::default()
            };
            let runtime = Runtime::spawn(
                config,
                &settings,
                decoder.scene_reader(),
                Arc::new(SceneViewMirror::new()),
                true,
                0.0,
            )
            .unwrap();
            loop {
                decoder.poll();
                let status = runtime.snapshot();
                assert_ne!(status.phase, OutputPhase::Failed, "{:?}", status.error);
                if status.playhead_frames >= seconds * 48_000 || status.phase == OutputPhase::Ended
                {
                    println!(
                        "{} {}: {} media frames; {} underruns",
                        if mode == SpatialBackendKind::SystemSpatial {
                            speaker_renderer.label()
                        } else {
                            mode.label()
                        },
                        layout.label(),
                        status.playhead_frames,
                        status.underruns
                    );
                    break;
                }
                assert!(Instant::now() < deadline, "render timed out: {status:?}");
                thread::sleep(Duration::from_millis(10));
            }
        }
    }

    #[test]
    #[ignore = "requires MACINDECODE_AC4_TEST_MEDIA; checks MP4 padding and end-position reconfiguration"]
    fn real_media_ends_at_the_container_boundary_and_can_seek_there() {
        use crate::decoder::{DecodePhase, DecoderController};
        let path = std::env::var_os("MACINDECODE_AC4_TEST_MEDIA").expect("set media path");
        let mut decoder = DecoderController::new();
        decoder.ensure_open(std::path::Path::new(&path));
        let deadline = Instant::now() + Duration::from_secs(90);
        loop {
            decoder.poll();
            assert_ne!(
                decoder.snapshot().phase(),
                DecodePhase::Failed,
                "{:?}",
                decoder.snapshot()
            );
            if decoder.snapshot().metrics().is_some_and(|metrics| {
                !metrics.is_indexing() && metrics.scene_signature().is_some()
            }) {
                break;
            }
            assert!(Instant::now() < deadline, "index timed out");
            thread::sleep(Duration::from_millis(10));
        }
        let duration = decoder
            .snapshot()
            .metrics()
            .unwrap()
            .duration_frames()
            .unwrap();
        let target = duration.saturating_sub(48_000);
        decoder.seek(target).unwrap();
        while !matches!(
            decoder.snapshot().phase(),
            DecodePhase::Ready | DecodePhase::EndOfStream
        ) {
            decoder.poll();
            assert_ne!(
                decoder.snapshot().phase(),
                DecodePhase::Failed,
                "{:?}",
                decoder.snapshot()
            );
            assert!(Instant::now() < deadline, "seek timed out");
            thread::sleep(Duration::from_millis(10));
        }
        let metrics = decoder.snapshot().metrics().unwrap();
        let config = OutputStreamConfig::new(
            decoder.request_id(),
            decoder.playback_epoch(),
            target,
            metrics.sample_rate(),
            metrics.scene_signature().unwrap().clone(),
            OutputDeviceSelection::SystemDefault,
        )
        .unwrap();
        let runtime = Runtime::spawn(
            config,
            &OutputSettings {
                null_output: true,
                mode: SpatialBackendKind::SystemSpatial,
                ..Default::default()
            },
            decoder.scene_reader(),
            Arc::new(SceneViewMirror::new()),
            true,
            0.0,
        )
        .unwrap();
        loop {
            decoder.poll();
            let status = runtime.snapshot();
            assert_ne!(status.phase, OutputPhase::Failed, "{:?}", status.error);
            if status.phase == OutputPhase::Ended {
                assert_eq!(status.playhead_frames, duration);
                decoder.seek(status.playhead_frames).unwrap();
                println!("container and output end agree at {duration}; EOS seek accepted");
                break;
            }
            assert!(
                Instant::now() < deadline,
                "tail playback timed out: {status:?}"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }
    #[test]
    fn metadata_bits_are_translated_instead_of_copied() {
        assert_eq!(renderer_fields(8), 4);
        assert_eq!(renderer_fields(1 | 2 | 8), 7);
        assert_eq!(renderer_fields(4), 0);
    }

    #[test]
    fn lfe_history_measures_trimmed_pcm_and_gain_with_k_weighting() {
        use crate::decoder::SceneLfePcm;
        let active = SpatialObjectState::new(true, None, Some(0.5), true);
        let inactive = SpatialObjectState::new(false, None, Some(0.5), true);
        let block = DecodedSceneBlock::new(
            48_000,
            0,
            960,
            0,
            0,
            None,
            true,
            Vec::new(),
            Some(SceneLfePcm::new(99, Some(active), vec![1.0; 960])),
            vec![SceneMetadataUpdate::new(
                99,
                480,
                0,
                crate::decoder::FIELD_ACTIVE,
                inactive,
            )],
        );
        let mut filters = [KWeighting::new(48_000); METER_SLOTS];
        let history = MetadataFrame::new(&block, 240, &mut filters, 480);
        assert!(history.objects.is_empty());
        assert_eq!(history.lfes[0].0, 99);
        let first = history.energy_over(0, 0, 0);
        assert_eq!(first.frames, 240);
        let expected = KWeighting::new(48_000).measure(&[1.0; 240], 0.5);
        assert!((first.sum_squares - expected.sum_squares).abs() < 1e-9);
        assert!((first.peak - 0.5).abs() < f32::EPSILON);
        let muted = history.energy_over(0, 1, 1);
        assert_eq!(muted.frames, 480);
        assert!(muted.sum_squares.abs() < f64::EPSILON);
        assert!(muted.peak.abs() < f32::EPSILON);
    }

    #[test]
    fn importance_only_and_positionless_lfe_updates_are_accepted() {
        use crate::decoder::SceneLfePcm;
        let key = PlaybackKey::new(2, 1);
        let (queue, reader) = scene_queue_pair(key);
        let object = SpatialObjectState::new(
            true,
            Some(SpatialPosition::new(0.0, 1.0, 0.0)),
            Some(1.0),
            true,
        );
        let lfe = SpatialObjectState::new(true, None, Some(1.0), true);
        let block = DecodedSceneBlock::new(
            48_000,
            0,
            33,
            1,
            0,
            None,
            true,
            vec![SceneObjectPcm::new(7, Some(object), vec![0.1; 33])],
            Some(SceneLfePcm::new(9, Some(lfe), vec![0.1; 33])),
            vec![
                SceneMetadataUpdate::new(7, 3, 0, 4, object),
                SceneMetadataUpdate::new(9, 5, 0, 1 | 2 | 8, lfe),
                SceneMetadataUpdate::new(7, 33, 0, 8, object),
            ],
        );
        let signature = SceneSignature::from_block(&block);
        queue.try_push(key, block).unwrap();
        queue.mark_end_of_stream(key);
        let config = OutputStreamConfig::new(
            2,
            1,
            0,
            48_000,
            signature,
            OutputDeviceSelection::SystemDefault,
        )
        .unwrap();
        let settings = OutputSettings {
            null_output: true,
            mode: SpatialBackendKind::SystemSpatial,
            ..Default::default()
        };
        let runtime = Runtime::spawn(
            config,
            &settings,
            reader,
            Arc::new(SceneViewMirror::new()),
            true,
            0.0,
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let status = runtime.snapshot();
            assert_ne!(status.phase, OutputPhase::Failed, "{:?}", status.error);
            if status.phase == OutputPhase::Ended {
                assert_eq!(status.playhead_frames, 33);
                break;
            }
            assert!(Instant::now() < deadline, "metadata update test timed out");
            thread::sleep(Duration::from_millis(5));
        }
    }
}
