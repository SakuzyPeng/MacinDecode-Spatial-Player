#[cfg(macinrender_output)]
use std::sync::Arc;
use std::time::Instant;

#[cfg(macinrender_output)]
use super::OutputPhase;
use super::{
    HptfReadout, NativeOutputController, OutputDeviceInfo, OutputDeviceSelection, OutputSettings,
    OutputSnapshot, OutputStreamConfig, SpatialBackendKind,
};
use crate::decoder::{SceneQueueReader, SceneSignature};
use crate::head_tracking::{HeadSnapshot, HeadTracker};
use crate::scene_view::SceneViewMirror;
#[cfg(macinrender_output)]
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[cfg(macinrender_output)]
pub struct PreparedSettings {
    settings: OutputSettings,
    session: super::macinrender::PreparedSession,
}
#[cfg(macinrender_output)]
struct Preparation {
    key: (u64, u64),
    result: Receiver<Result<PreparedSettings, String>>,
}

#[cfg(macinrender_output)]
struct HptfRevision {
    request: super::HptfRequest,
    selection: super::headphones::HeadphoneCompensation,
    revision: u64,
}

pub struct SpatialOutputController {
    #[cfg(all(target_os = "macos", macinrender_output))]
    atmos: super::atmos::AtmosController,
    legacy: NativeOutputController,
    settings: OutputSettings,
    snapshot: OutputSnapshot,
    revision: u64,
    head: HeadTracker,
    #[cfg(macinrender_output)]
    runtime: Option<super::macinrender::Runtime>,
    #[cfg(macinrender_output)]
    config: Option<OutputStreamConfig>,
    #[cfg(macinrender_output)]
    catalog: super::macinrender::DeviceCatalog,
    #[cfg(macinrender_output)]
    pcm_devices: Vec<OutputDeviceInfo>,
    #[cfg(macinrender_output)]
    pcm_ready: bool,
    #[cfg(macinrender_output)]
    pcm_error: Option<String>,
    #[cfg(macinrender_output)]
    pending_hot: Option<OutputSettings>,
    #[cfg(macinrender_output)]
    preparation: Option<Preparation>,
    #[cfg(macinrender_output)]
    prepared_session: Option<super::macinrender::PreparedSession>,
    /// The picture of the virtual speakers, beside that of the objects.
    #[cfg(macinrender_output)]
    speaker_view: Arc<SceneViewMirror>,
    /// Separate the last accepted profile from the request still being prepared.
    /// Both belong to the current native output and reset with it.
    #[cfg(macinrender_output)]
    hptf_accepted: Option<HptfRevision>,
    #[cfg(macinrender_output)]
    hptf_pending: Option<HptfRevision>,
    #[cfg(macinrender_output)]
    hptf_revision: u64,
    hptf_error: Option<String>,
    update_result: Option<Result<(), String>>,
    playing: bool,
    gain: f32,
    default_device: OutputDeviceSelection,
}
impl SpatialOutputController {
    /// Report a running output where none is, for the pages that show one.
    #[cfg(test)]
    pub fn pretend_to_play(&mut self) {
        self.snapshot.phase = super::OutputPhase::Playing;
    }

    pub fn new() -> Self {
        let head = HeadTracker::new();
        let mut legacy = NativeOutputController::new();
        legacy.pose = head.mirror();
        let snapshot = if cfg!(macinrender_output) {
            OutputSnapshot::idle()
        } else {
            legacy.snapshot().clone()
        };
        Self {
            #[cfg(all(target_os = "macos", macinrender_output))]
            atmos: super::atmos::AtmosController::default(),
            legacy,
            settings: OutputSettings::default(),
            snapshot,
            revision: 0,
            head,
            #[cfg(macinrender_output)]
            runtime: None,
            #[cfg(macinrender_output)]
            config: None,
            #[cfg(macinrender_output)]
            catalog: super::macinrender::DeviceCatalog::spawn(),
            #[cfg(macinrender_output)]
            pcm_devices: Vec::new(),
            #[cfg(macinrender_output)]
            pcm_ready: false,
            #[cfg(macinrender_output)]
            pcm_error: None,
            #[cfg(macinrender_output)]
            pending_hot: None,
            #[cfg(macinrender_output)]
            preparation: None,
            #[cfg(macinrender_output)]
            prepared_session: None,
            #[cfg(macinrender_output)]
            speaker_view: Arc::default(),
            #[cfg(macinrender_output)]
            hptf_accepted: None,
            #[cfg(macinrender_output)]
            hptf_pending: None,
            #[cfg(macinrender_output)]
            hptf_revision: 0,
            hptf_error: None,
            update_result: None,
            playing: false,
            gain: 1.0,
            default_device: OutputDeviceSelection::SystemDefault,
        }
    }
    fn uses_macinrender(&self) -> bool {
        cfg!(macinrender_output)
            && matches!(
                self.settings.mode.resolved(),
                SpatialBackendKind::SystemSpatial | SpatialBackendKind::SafBinaural
            )
    }
    pub fn settings(&self) -> &OutputSettings {
        &self.settings
    }
    #[cfg_attr(
        not(macinrender_output),
        allow(clippy::unused_self, clippy::unnecessary_wraps)
    )]
    pub fn triple_balance_support(&self, layout: super::SpeakerLayout) -> Option<Result<(), &str>> {
        #[cfg(macinrender_output)]
        {
            self.catalog.triple_balance_support(layout)
        }
        #[cfg(not(macinrender_output))]
        {
            let _ = layout;
            Some(Err("Native spatial output is unavailable in this build"))
        }
    }
    /// The SOFA accepted by the current native binaural output. Preferences
    /// alone are not evidence: they can be selected before any output exists.
    #[cfg_attr(
        not(macinrender_output),
        allow(
            clippy::unused_self,
            reason = "no native HRTF can be active in inspection builds"
        )
    )]
    pub fn active_sofa(&self) -> Option<&str> {
        #[cfg(macinrender_output)]
        if self.runtime.is_some()
            && self.settings.mode.resolved() == SpatialBackendKind::SafBinaural
            && !self.settings.room_selected()
            && !self.settings.sofa.is_empty()
            && matches!(
                self.snapshot.phase,
                OutputPhase::Ready
                    | OutputPhase::Playing
                    | OutputPhase::Paused
                    | OutputPhase::Ended
            )
        {
            // Hot switches replace settings only after native acknowledgement;
            // on failure the previous SOFA remains the active one.
            return Some(&self.settings.sofa);
        }
        None
    }
    /// Hand the current output the compensation the settings ask for, once.
    ///
    /// Called wherever settings or the output itself change, because a freshly
    /// built output starts with none: the renderer carries a profile across its
    /// own backend and device switches, but not across an output we replaced.
    #[cfg(macinrender_output)]
    fn sync_hptf(&mut self) {
        let Some(runtime) = &self.runtime else {
            return;
        };
        if self.hptf_pending.is_some() {
            return;
        }
        let wanted = self.settings.hptf_request();
        if let Some(accepted) = &mut self.hptf_accepted {
            if accepted.request == wanted {
                // Edits made while bypassed also belong to the saved setup.
                accepted.selection.clone_from(&self.settings.headphones);
                return;
            }
        } else if wanted.settings.is_off() {
            self.hptf_accepted = Some(HptfRevision {
                request: wanted,
                selection: self.settings.headphones.clone(),
                revision: 0,
            });
            return;
        }
        self.hptf_revision += 1;
        runtime.set_hptf(wanted.clone(), self.hptf_revision);
        self.hptf_pending = Some(HptfRevision {
            request: wanted,
            selection: self.settings.headphones.clone(),
            revision: self.hptf_revision,
        });
    }

    /// The profiles the current output is actually running, left ear then
    /// right — the same one twice while the ears share it — on the same terms
    /// as [`Self::active_sofa`]: selected is not applied, and a swap only
    /// counts once the audio callback has taken up that revision.
    #[cfg_attr(
        not(macinrender_output),
        allow(
            clippy::unused_self,
            reason = "no native headphone feed exists in inspection builds"
        )
    )]
    pub fn active_hptf(&self) -> Option<[&str; 2]> {
        #[cfg(macinrender_output)]
        if let Some(runtime) = &self.runtime
            && self.settings.hptf_applicable()
            && let Some(accepted) = &self.hptf_accepted
        {
            let status = runtime.hptf_status();
            if status.enabled() && status.applied_revision == accepted.revision {
                let left = accepted.request.settings.profile.as_str();
                return Some([
                    left,
                    accepted.request.settings.right.as_deref().unwrap_or(left),
                ]);
            }
        }
        None
    }
    /// Match the selected profiles, tuning and trim to the acknowledged revision.
    #[cfg_attr(not(macinrender_output), allow(clippy::unused_self))]
    pub fn hptf_is_applied(&self, settings: &OutputSettings) -> bool {
        #[cfg(macinrender_output)]
        if let Some(accepted) = &self.hptf_accepted {
            return !settings.headphones.bypassed
                && settings.headphones.ready()
                && self.active_hptf() == Some(settings.headphones.ears())
                && accepted.request.adjustment == settings.hptf_adjustment()
                && accepted.request.settings.auto_trim == settings.headphones.tuning().auto_trim;
        }
        #[cfg(not(macinrender_output))]
        let _ = settings;
        false
    }
    #[cfg_attr(
        not(macinrender_output),
        allow(
            clippy::unused_self,
            reason = "no native headphone feed exists in inspection builds"
        )
    )]
    /// What the renderer reports for each ear, left then right.
    pub fn hptf_readout(&self) -> [HptfReadout; 2] {
        #[cfg(macinrender_output)]
        if let Some(runtime) = &self.runtime {
            let status = runtime.hptf_status();
            return [status.left, status.right].map(|ear| HptfReadout {
                enabled: ear.enabled,
                bands: ear.bands,
                rate: ear.rate,
                preamp_db: ear.preamp_db,
                auto_trim_db: ear.auto_trim_db,
                max_response_db: ear.max_response_db,
            });
        }
        [HptfReadout::default(); 2]
    }
    pub fn take_hptf_error(&mut self) -> Option<String> {
        self.hptf_error.take()
    }
    pub fn install_settings(&mut self, settings: OutputSettings) {
        self.settings = settings.validated();
        self.legacy
            .set_preferred_device(self.settings.native_device.clone());
        #[cfg(macinrender_output)]
        self.sync_hptf();
        self.configure_head();
        #[cfg(all(target_os = "macos", macinrender_output))]
        self.poll_atmos();
    }
    /// Validation and session creation leave the decoder FIFO untouched. Once the output
    /// configuration changes, the same playback epoch can start from that FIFO.
    #[cfg(macinrender_output)]
    pub fn clear_failed_start_for(&mut self, settings: &OutputSettings) -> bool {
        let Some(config) = &self.config else {
            return false;
        };
        if self.snapshot.phase != OutputPhase::Failed
            || self
                .runtime
                .as_ref()
                .is_some_and(super::macinrender::Runtime::started_consuming)
        {
            return false;
        }
        let scene = Some(&config.scene_signature);
        if !self.settings.needs_rebuild_for(settings, scene)
            && self.settings.renderer_for(scene) == settings.renderer_for(scene)
        {
            return false;
        }
        self.reset();
        true
    }

    /// A same-format renderer change is committed only after native preparation succeeds.
    pub fn hot_settings(&mut self, settings: OutputSettings) {
        if self.settings_pending() {
            // A pending filter request can finish while the user toggles bypass
            // again or a profile import completes. Keep the newest selection;
            // sync_hptf submits it when the pending revision returns.
            let mut headphone_edit = self.settings.clone();
            headphone_edit.headphones.clone_from(&settings.headphones);
            if self.renderer_change_pending() || headphone_edit != settings {
                self.update_result =
                    Some(Err("A renderer update is already being prepared".into()));
                return;
            }
        }
        #[cfg(macinrender_output)]
        if self.uses_macinrender()
            && self.config.is_none()
            && (self.settings.needs_rebuild(&settings)
                || (self.settings.room_selected() && self.settings.room != settings.room))
        {
            // A retained, paused session is not a same-format target once its
            // output mode/layout/device changes between tracks.
            self.reset();
        }
        #[cfg(macinrender_output)]
        if self.uses_macinrender()
            && let Some(runtime) = &self.runtime
            && self.settings.renderer_for(Some(&runtime.signature))
                != settings.renderer_for(Some(&runtime.signature))
        {
            let device = self.configured_device().unwrap_or(&self.default_device);
            runtime.switch(device.renderer_for(&settings, Some(&runtime.signature)));
            self.pending_hot = Some(settings);
            return;
        }
        self.install_settings(settings);
        self.update_result = Some(Ok(()));
    }
    pub fn take_settings_result(&mut self) -> Option<Result<(), String>> {
        self.update_result.take()
    }
    /// Prepare a paused output without borrowing or consuming the Scene FIFO.
    #[cfg(macinrender_output)]
    pub fn prepare_settings(
        &mut self,
        settings: OutputSettings,
        sample_rate: u32,
        request: u64,
        epoch: u64,
    ) -> Result<(), String> {
        if self.settings_pending() {
            return Err("An audio settings change is already being prepared".into());
        }
        let active_config = self.config.as_ref().or(self.legacy.config.as_ref());
        if let Some(config) = active_config {
            super::macinrender::validate_source(&settings, config)?;
        }
        let device = match settings.mode.resolved() {
            SpatialBackendKind::SafBinaural => match &settings.stereo_device {
                OutputDeviceSelection::EndpointId(id)
                    if self.pcm_devices.iter().any(|device| &device.id == id) =>
                {
                    settings.stereo_device.clone()
                }
                _ => OutputDeviceSelection::SystemDefault,
            },
            SpatialBackendKind::SystemSpatial => {
                if !self
                    .system_device_available(&settings, active_config.map(|c| &c.scene_signature))
                {
                    return Err(
                        "The default endpoint cannot host the selected speaker layout".into(),
                    );
                }
                self.system_default().clone()
            }
            _ => return Err("This output mode does not support renderer preparation".into()),
        };
        let scene = active_config.map(|config| config.scene_signature.clone());
        let (send, result) = mpsc::channel();
        std::thread::Builder::new()
            .name("prepare-audio-output".into())
            .spawn(move || {
                let prepared = super::macinrender::PreparedSession::new(
                    &settings,
                    sample_rate,
                    &device,
                    scene.as_ref(),
                )
                .map(|session| PreparedSettings { settings, session });
                let _ = send.send(prepared);
            })
            .map_err(|error| error.to_string())?;
        self.preparation = Some(Preparation {
            key: (request, epoch),
            result,
        });
        Ok(())
    }
    #[cfg(macinrender_output)]
    pub fn take_prepared_settings(
        &mut self,
        request: u64,
        epoch: u64,
    ) -> Option<Result<PreparedSettings, String>> {
        let preparation = self.preparation.as_ref()?;
        if preparation.key != (request, epoch) {
            self.preparation = None;
            return None;
        }
        let result = match preparation.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                Err("Audio output preparation stopped unexpectedly".into())
            }
        };
        self.preparation = None;
        Some(result)
    }
    #[cfg(macinrender_output)]
    pub fn install_prepared_settings(&mut self, prepared: PreparedSettings) {
        self.reset();
        self.install_settings(prepared.settings);
        self.prepared_session = Some(prepared.session);
    }
    #[cfg_attr(
        not(macinrender_output),
        allow(
            clippy::unused_self,
            reason = "same controller API with the optional renderer disabled"
        )
    )]
    pub fn settings_pending(&self) -> bool {
        #[cfg(macinrender_output)]
        if self.hptf_pending.is_some() {
            return true;
        }
        self.renderer_change_pending()
    }

    #[cfg_attr(not(macinrender_output), allow(clippy::unused_self))]
    pub fn renderer_change_pending(&self) -> bool {
        #[cfg(macinrender_output)]
        {
            self.pending_hot.is_some() || self.preparation.is_some()
        }
        #[cfg(not(macinrender_output))]
        {
            false
        }
    }
    #[cfg_attr(not(macinrender_output), allow(clippy::unused_self))]
    pub fn initial_room(&self) -> Option<std::sync::Arc<crate::room_package::RoomGeometry>> {
        #[cfg(macinrender_output)]
        if let Some(runtime) = &self.runtime {
            return runtime.initial_room();
        }
        None
    }

    #[cfg_attr(not(macinrender_output), allow(clippy::unused_self))]
    pub fn room_switch_pending(&self) -> bool {
        #[cfg(macinrender_output)]
        if let Some(settings) = &self.pending_hot {
            return settings.room_selected() && self.settings.room_sound_changed(settings);
        }
        false
    }

    #[cfg(macinrender_output)]
    fn cancel_pending_switch(&mut self) {
        if self.pending_hot.take().is_some() {
            self.update_result = Some(Err(
                "The output changed before applying the renderer settings".into(),
            ));
        }
    }

    fn configure_head(&self) {
        #[cfg(posebridge_input)]
        self.head.configure_bridge(&self.settings.posebridge);
        let mode = self.settings.mode.resolved();
        self.head.configure(
            self.settings.head_source,
            mode.carries_head_orientation() && !self.fixed_discrete_bed(),
            mode == SpatialBackendKind::SystemSpatial,
            self.settings.osc,
        );
    }
    #[cfg(posebridge_input)]
    pub fn posebridge(&self) -> &crate::posebridge::service::Service {
        &self.head.bridge
    }
    pub fn head_snapshot(&self) -> HeadSnapshot {
        self.head.snapshot()
    }
    /// Manual input is immediate, even when the renderer is still catching up.
    pub fn manual_heading(&self) -> Option<[f32; 3]> {
        (self.settings.head_source == crate::head_tracking::HeadSource::Manual)
            .then(|| self.head.manual_target().euler())
    }
    pub fn manual_head(&mut self, pose: [f32; 3]) {
        self.settings.head_source = crate::head_tracking::HeadSource::Manual;
        self.head.manual(pose);
        self.configure_head();
    }
    pub fn recenter_head(&self) {
        self.head.recenter();
    }
    pub fn toggle_head_hold(&self) {
        self.head.toggle_hold();
    }
    pub fn ensure_configured(&mut self, config: &OutputStreamConfig, reader: SceneQueueReader) {
        #[cfg(macinrender_output)]
        if self.uses_macinrender() {
            if self.config.as_ref() == Some(config) {
                return;
            }
            // An in-file transition can require a different bed before decoder
            // metrics catch up. Park at its first frame for the normal device wait.
            if self.settings.mode.resolved() == SpatialBackendKind::SystemSpatial
                && self.settings.system_layout(Some(&config.scene_signature))
                    == super::SystemBed::Immersive(super::SpeakerLayout::EightOneFourFour)
                && !self.system_device_available(&self.settings, Some(&config.scene_signature))
            {
                self.reset();
                self.snapshot.phase = OutputPhase::Unavailable;
                self.snapshot.playhead_frames = config.start_frame;
                self.config = Some(config.clone());
                return;
            }
            if self.prepared_session.is_none()
                && let Some(runtime) = &mut self.runtime
                && self.pending_hot.as_ref().is_none_or(|pending| {
                    !pending.room_selected()
                        || pending.same_room_channels(&runtime.signature, &config.scene_signature)
                })
                && runtime.replace_source(config, &self.settings, reader.clone())
            {
                self.config = Some(config.clone());
                self.snapshot = runtime.snapshot();
                self.revision += 1;
                return;
            }
            #[cfg(target_os = "macos")]
            self.atmos.reset();
            self.legacy.reset();
            self.cancel_pending_switch();
            self.runtime = None;
            self.hptf_accepted = None;
            self.hptf_pending = None;
            self.hptf_error = None;
            self.head.set_target(None);
            match super::macinrender::Runtime::spawn_prepared(
                config.clone(),
                &self.settings,
                reader,
                super::macinrender::Views {
                    scene: Arc::clone(&self.legacy.scene_view),
                    speakers: Arc::clone(&self.speaker_view),
                },
                self.playing,
                self.gain,
                self.prepared_session.take(),
            ) {
                Ok(runtime) => {
                    if self.settings.mode.resolved() == SpatialBackendKind::SafBinaural {
                        self.head.set_target(Some(runtime.control_slot()));
                    }
                    self.config = Some(config.clone());
                    self.snapshot = runtime.snapshot();
                    self.runtime = Some(runtime);
                }
                Err(error) => {
                    // Latch even a synchronous validation/spawn failure to this
                    // playback key; decoder progress must not retry it each tick.
                    self.config = Some(config.clone());
                    self.snapshot = OutputSnapshot::idle();
                    self.snapshot.phase = OutputPhase::Failed;
                    self.snapshot.playhead_frames = config.start_frame;
                    self.snapshot.error = Some(error);
                }
            }
            self.sync_hptf();
            self.revision += 1;
            self.configure_head();
            return;
        }
        self.legacy.ensure_configured(config, reader);
        self.configure_head();
    }
    /// Pause an outgoing track without discarding an expensive prepared HRTF.
    /// Ready metadata will decide whether the next source can reuse the device.
    pub fn suspend_for_source_change(&mut self) {
        self.pause();
        #[cfg(macinrender_output)]
        if self.uses_macinrender() {
            self.preparation = None;
            self.prepared_session = None;
            if let Some(runtime) = &self.runtime {
                runtime.hold_source();
            }
            self.config = None;
            self.snapshot = OutputSnapshot::idle();
            self.revision += 1;
            return;
        }
        self.reset();
    }

    pub fn reset(&mut self) {
        let restore_tracking = self.fixed_discrete_bed();
        #[cfg(all(target_os = "macos", macinrender_output))]
        self.atmos.reset();
        #[cfg(macinrender_output)]
        {
            self.head.set_target(None);
            self.runtime = None;
            self.hptf_accepted = None;
            self.hptf_pending = None;
            self.hptf_error = None;
            self.config = None;
            self.pending_hot = None;
            self.preparation = None;
            self.prepared_session = None;
        }
        self.legacy.reset();
        if restore_tracking {
            self.configure_head();
        }
        self.snapshot = OutputSnapshot::idle();
        self.revision += 1;
    }
    #[cfg(macinrender_output)]
    fn recover_source_reset(&mut self) {
        // A native reset failure gets one fresh session. Failure while
        // creating that session follows the ordinary error path, so this
        // cannot turn an unsupported source into a rebuild loop.
        if let Some((config, reader)) = self
            .runtime
            .as_ref()
            .and_then(super::macinrender::Runtime::take_reset_failure)
            && self.config.as_ref() == Some(&config)
        {
            self.cancel_pending_switch();
            self.runtime = None;
            self.config = None;
            self.ensure_configured(&config, reader);
        }
    }

    pub fn poll(&mut self) {
        self.legacy.poll();
        #[cfg(macinrender_output)]
        {
            self.recover_source_reset();
            if let Some((config, reader)) = self
                .runtime
                .as_ref()
                .and_then(super::macinrender::Runtime::take_layout_change)
            {
                self.ensure_configured(&config, reader);
            }
            if let Some(result) = self.catalog.poll() {
                self.pcm_ready = true;
                match result {
                    Ok(devices) => {
                        self.pcm_devices = devices;
                        self.pcm_error = None;
                    }
                    Err(error) => self.pcm_error = Some(error),
                }
            }
            if self.pending_hot.is_some()
                && let Some(result) = self
                    .runtime
                    .as_ref()
                    .and_then(super::macinrender::Runtime::take_switch_result)
                && let Some(settings) = self.pending_hot.take()
            {
                if result.is_ok() {
                    self.install_settings(settings);
                }
                self.update_result = Some(result);
            }
            if let Some((revision, result)) = self
                .runtime
                .as_ref()
                .and_then(super::macinrender::Runtime::take_hptf_result)
                && self
                    .hptf_pending
                    .as_ref()
                    .is_some_and(|pending| pending.revision == revision)
            {
                let pending = self.hptf_pending.take().expect("matched request");
                match result {
                    Ok(true) => self.hptf_accepted = Some(pending),
                    rejected if self.settings.hptf_request() == pending.request => {
                        self.hptf_error = Some(rejected.err().unwrap_or_else(|| {
                            "This output has no headphone feed for a profile to apply to".to_owned()
                        }));
                        if let Some(accepted) = &self.hptf_accepted {
                            self.settings.headphones.clone_from(&accepted.selection);
                        } else {
                            // A new output starts dry. Keep the files available to repair.
                            self.settings.headphones.bypassed = true;
                        }
                    }
                    _ => {} // The rejected request has already been superseded.
                }
                // A newer desired setting may have arrived while this request ran.
                self.sync_hptf();
                self.revision += 1;
            }
        }
        let snapshot = if self.uses_macinrender() {
            #[cfg(macinrender_output)]
            {
                self.runtime.as_ref().map_or_else(
                    || self.snapshot.clone(),
                    super::macinrender::Runtime::snapshot,
                )
            }
            #[cfg(not(macinrender_output))]
            {
                self.snapshot.clone()
            }
        } else {
            self.legacy.snapshot().clone()
        };
        #[cfg(all(target_os = "macos", macinrender_output))]
        let snapshot = {
            let mut snapshot = snapshot;
            snapshot
                .atmos_assist
                .clone_from(&self.snapshot.atmos_assist);
            snapshot
        };
        if snapshot != self.snapshot {
            self.snapshot = snapshot;
            self.revision += 1;
        }
        #[cfg(all(target_os = "macos", macinrender_output))]
        self.poll_atmos();
    }
    #[cfg(all(target_os = "macos", macinrender_output))]
    fn poll_atmos(&mut self) {
        let eligible = self.settings.atmos_label_assist
            && self
                .settings
                .atmos_label_applicable(self.config.as_ref().map(|c| &c.scene_signature))
            && !self.snapshot.preview;
        let status = self.atmos.update(
            eligible,
            self.playing,
            self.snapshot.phase,
            self.snapshot.playhead_frames,
        );
        if self.snapshot.atmos_assist.as_ref() != Some(&status) {
            self.snapshot.atmos_assist = Some(status);
            self.revision += 1;
        }
    }
    pub fn advance_preview(&mut self, playing: bool, now: Instant) {
        if !self.uses_macinrender() {
            self.legacy.advance_preview(playing, now);
            self.poll();
        }
    }
    pub fn play(&mut self) {
        self.playing = true;
        #[cfg(macinrender_output)]
        if let Some(runtime) = &self.runtime {
            runtime.play(true);
            return;
        }
        self.legacy.play();
    }
    pub fn pause(&mut self) {
        self.playing = false;
        #[cfg(all(target_os = "macos", macinrender_output))]
        self.atmos.pause();
        #[cfg(macinrender_output)]
        if let Some(runtime) = &self.runtime {
            runtime.play(false);
            return;
        }
        self.legacy.pause();
    }
    pub fn set_master_gain(&mut self, gain: f32) {
        self.gain = if gain.is_finite() {
            gain.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.legacy.set_master_gain(self.gain);
        #[cfg(macinrender_output)]
        if let Some(runtime) = &self.runtime {
            runtime.volume(self.gain);
        }
    }
    pub const fn snapshot(&self) -> &OutputSnapshot {
        &self.snapshot
    }
    pub const fn revision(&self) -> u64 {
        self.revision
    }
    pub fn scene_view(&self) -> &SceneViewMirror {
        self.legacy.scene_view()
    }
    /// The virtual speakers of the room as channels, while they are what plays
    /// the objects of the programme.
    #[cfg_attr(not(macinrender_output), allow(clippy::unused_self))]
    pub fn speaker_view(&self) -> Option<&SceneViewMirror> {
        #[cfg(macinrender_output)]
        if self.settings.virtual_speakers().is_some() {
            return Some(&self.speaker_view);
        }
        None
    }
    #[cfg_attr(
        not(macinrender_output),
        allow(
            clippy::unused_self,
            reason = "only MacinRender keeps a negotiated scene on the output controller"
        )
    )]
    pub fn playback_scene(&self, request: u64, epoch: u64) -> Option<&SceneSignature> {
        #[cfg(macinrender_output)]
        if self.uses_macinrender() {
            return self
                .config
                .as_ref()
                .filter(|c| c.request_id == request && c.playback_epoch == epoch)
                .map(|c| &c.scene_signature);
        }
        let _ = (request, epoch);
        None
    }
    pub fn is_configured_for_playback(&self, request: u64, epoch: u64) -> bool {
        #[cfg(macinrender_output)]
        if self.uses_macinrender() {
            return self
                .config
                .as_ref()
                .is_some_and(|c| c.request_id == request && c.playback_epoch == epoch);
        }
        self.legacy.is_configured_for_playback(request, epoch)
    }
    #[cfg_attr(
        not(all(windows_spatial_output, macinrender_output)),
        allow(
            clippy::unused_self,
            reason = "Windows labels depend on the active endpoint"
        )
    )]
    pub fn speaker_geometry_label(&self, renderer: super::SpeakerRenderer) -> &'static str {
        #[cfg(all(windows_spatial_output, macinrender_output))]
        {
            use macindecode_windows_spatial_audio::ActiveSpatialFormat;
            let _ = renderer;
            let device = self.legacy.devices().iter().find(|d| d.is_default());
            let format = device.and_then(|d| d.active_format.as_ref());
            match (self.system_default(), format) {
                (_, Some(Ok(ActiveSpatialFormat::Other(_)))) => {
                    "Standard geometry · no preset for the active format"
                }
                (OutputDeviceSelection::WindowsSystemDefault { geometry, .. }, Some(Ok(_))) => {
                    geometry.label()
                }
                (OutputDeviceSelection::WindowsSystemDefault { geometry, .. }, _)
                    if *geometry != macindecode_macinrender::SpeakerGeometry::Standard =>
                {
                    "Last known geometry · active format unavailable"
                }
                _ => "Standard geometry · active format unavailable",
            }
        }
        #[cfg(not(all(windows_spatial_output, macinrender_output)))]
        match renderer {
            super::SpeakerRenderer::SafVbap => "Apple speaker geometry",
            super::SpeakerRenderer::TripleBalance => "Standard speaker geometry",
        }
    }

    pub fn preferred_device(&self) -> &OutputDeviceSelection {
        match self.settings.mode.resolved() {
            SpatialBackendKind::SafBinaural => &self.settings.stereo_device,
            SpatialBackendKind::SystemSpatial => &self.default_device,
            _ => &self.settings.native_device,
        }
    }
    /// Always the Windows Spatial Audio inventory, even while software binaural uses a PCM device.
    #[cfg(windows_spatial_output)]
    pub fn spatial_endpoint_catalog(&self) -> Result<Option<&[OutputDeviceInfo]>, &str> {
        if let Some(error) = self.legacy.device_catalog_error() {
            return Err(error);
        }
        Ok(self
            .legacy
            .device_catalog_ready()
            .then(|| self.legacy.devices()))
    }
    pub(crate) fn system_default(&self) -> &OutputDeviceSelection {
        #[cfg(all(windows_spatial_output, macinrender_output))]
        {
            &self.legacy.system_endpoint.selection
        }
        #[cfg(not(all(windows_spatial_output, macinrender_output)))]
        {
            &self.default_device
        }
    }
    pub fn devices(&self) -> &[OutputDeviceInfo] {
        #[cfg(macinrender_output)]
        if self.settings.mode.resolved() == SpatialBackendKind::SafBinaural {
            return &self.pcm_devices;
        }
        self.legacy.devices()
    }
    pub fn device_catalog_error(&self) -> Option<&str> {
        #[cfg(macinrender_output)]
        if self.settings.mode.resolved() == SpatialBackendKind::SafBinaural {
            return self.pcm_error.as_deref();
        }
        self.legacy.device_catalog_error()
    }
    pub fn device_catalog_ready(&self) -> bool {
        #[cfg(macinrender_output)]
        if self.settings.mode.resolved() == SpatialBackendKind::SafBinaural {
            return self.pcm_ready;
        }
        self.legacy.device_catalog_ready()
    }
    pub fn fixed_discrete_bed(&self) -> bool {
        self.configured_device()
            .and_then(OutputDeviceSelection::static_channels)
            .is_some()
    }

    pub fn required_dynamic_objects(
        &self,
        source_count: usize,
        scene: Option<&SceneSignature>,
        device: Option<&OutputDeviceInfo>,
    ) -> Option<u32> {
        match self.settings.mode.resolved() {
            SpatialBackendKind::SafBinaural => None,
            SpatialBackendKind::SystemSpatial => cfg!(target_os = "windows")
                .then(|| self.settings.system_layout(scene).dynamic_budget()),
            _ => Some(device.map_or_else(
                || u32::try_from(source_count).unwrap_or(u32::MAX),
                |d| d.passthrough_plan(source_count, scene).required,
            )),
        }
    }
    #[cfg_attr(
        not(all(windows_spatial_output, macinrender_output)),
        allow(
            clippy::unused_self,
            reason = "only Windows exposes a static speaker mask"
        )
    )]
    pub fn offers_static_8144(&self) -> bool {
        #[cfg(all(windows_spatial_output, macinrender_output))]
        {
            self.default_static_8144() == Some(true)
        }
        #[cfg(not(all(windows_spatial_output, macinrender_output)))]
        {
            false
        }
    }

    /// None means the latest scan could not establish the default endpoint's capability.
    #[cfg(all(windows_spatial_output, macinrender_output))]
    fn default_static_8144(&self) -> Option<bool> {
        let devices = self.spatial_endpoint_catalog().ok()??;
        let Some(device) = devices.iter().find(|d| d.is_default()) else {
            return Some(false);
        };
        Some(
            device
                .native_static_mask
                .as_ref()?
                .as_ref()
                .ok()?
                .supports_8_1_4_4(),
        )
    }

    /// A running stream already demonstrated the static bed can be opened. A
    /// failed probe alone does not invalidate it or authorize opening a new one.
    pub fn playback_device(
        &self,
        request: u64,
        epoch: u64,
        source_count: usize,
        scene: Option<&SceneSignature>,
    ) -> Option<OutputDeviceSelection> {
        #[cfg(all(windows_spatial_output, macinrender_output))]
        if self.settings.mode.resolved() == SpatialBackendKind::SystemSpatial
            && self.settings.system_layout(scene)
                == super::SystemBed::Immersive(super::SpeakerLayout::EightOneFourFour)
            && let Some(config) = &self.config
            && (config.request_id, config.playback_epoch) == (request, epoch)
            && self.settings.system_layout(Some(&config.scene_signature))
                == self.settings.system_layout(scene)
            && matches!(
                self.snapshot.phase,
                OutputPhase::Ready
                    | OutputPhase::Playing
                    | OutputPhase::Paused
                    | OutputPhase::Ended
            )
            && self.default_static_8144().is_none()
            && let (
                OutputDeviceSelection::WindowsSystemDefault { id: active, .. },
                OutputDeviceSelection::WindowsSystemDefault { id: observed, .. },
            ) = (&config.output_device, self.system_default())
            && active == observed
        {
            return Some(config.output_device.clone());
        }
        #[cfg(not(all(windows_spatial_output, macinrender_output)))]
        let _ = (request, epoch);
        self.resolved_device(source_count, scene)
    }

    pub fn device_wait_message(&self, scene: Option<&SceneSignature>) -> &'static str {
        if self.settings.mode.resolved() == SpatialBackendKind::SystemSpatial
            && self.settings.system_layout(scene)
                == super::SystemBed::Immersive(super::SpeakerLayout::EightOneFourFour)
        {
            "Waiting for a default endpoint with all 17 static speakers for 8.1.4.4. You can select 7.1.4 in Speakers / System."
        } else {
            "No active audio endpoint can host this Scene; waiting without closing the file"
        }
    }

    fn system_device_available(
        &self,
        settings: &OutputSettings,
        scene: Option<&SceneSignature>,
    ) -> bool {
        #[cfg(test)]
        if settings.null_output {
            return true;
        }
        if settings.system_layout(scene)
            == super::SystemBed::Immersive(super::SpeakerLayout::EightOneFourFour)
        {
            // A static-only bed needs no dynamic budget, even if that query failed.
            return self.offers_static_8144();
        }
        !cfg!(target_os = "windows")
            || !self.legacy.device_catalog_ready
            || self.legacy.devices.iter().any(|device| {
                device.is_default
                    && device.max_dynamic_objects.is_some_and(|count| {
                        count >= settings.system_layout(scene).dynamic_budget()
                    })
            })
    }

    pub fn resolved_device(
        &self,
        source_count: usize,
        scene: Option<&SceneSignature>,
    ) -> Option<OutputDeviceSelection> {
        match self.settings.mode.resolved() {
            SpatialBackendKind::SystemSpatial if cfg!(macinrender_output) => self
                .system_device_available(&self.settings, scene)
                .then(|| self.system_default().clone()),
            SpatialBackendKind::SafBinaural if cfg!(macinrender_output) => {
                if let OutputDeviceSelection::EndpointId(id) = &self.settings.stereo_device
                    && self.devices().iter().any(|d| &d.id == id)
                {
                    Some(self.settings.stereo_device.clone())
                } else {
                    Some(OutputDeviceSelection::SystemDefault)
                }
            }
            _ => self.legacy.resolved_device(source_count, scene),
        }
    }
    pub fn configured_device(&self) -> Option<&OutputDeviceSelection> {
        #[cfg(macinrender_output)]
        if self.uses_macinrender() {
            return self.config.as_ref().map(|c| &c.output_device);
        }
        self.legacy.configured_device()
    }
}
impl Default for SpatialOutputController {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(all(test, macinrender_output))]
mod tests {
    use super::*;
    #[test]
    fn failed_hptf_switch_preserves_the_active_profile_and_allows_retry() {
        let directory = tempfile::tempdir().unwrap();
        let good = directory.path().join("good.txt");
        let bad = directory.path().join("bad.txt");
        std::fs::write(&good, b"Preamp: -3 dB\n").unwrap();
        std::fs::write(&bad, b"not a profile\n").unwrap();
        let key = PlaybackKey::new(41, 1);
        let (queue, reader) = scene_queue_pair(key);
        let signature = SceneSignature::from_block(&tone(0));
        for i in 0..90 {
            queue.try_push(key, tone(i * 1024)).unwrap();
        }
        queue.mark_end_of_stream(key);
        let mut output = SpatialOutputController::new();
        output.install_settings(OutputSettings {
            null_output: true,
            mode: SpatialBackendKind::SafBinaural,
            sofa: crate::backend::TEST_SOFA.into(),
            ..Default::default()
        });
        output.playing = true;
        output.ensure_configured(&output_config(signature), reader);
        let mut settings = output.settings().clone();
        settings.headphones.shared.profile = good.to_str().unwrap().to_owned();
        output.hot_settings(settings.clone());
        let deadline = Instant::now() + Duration::from_secs(10);
        while output.active_hptf().is_none() {
            output.poll();
            assert!(
                Instant::now() < deadline,
                "good profile did not activate: {:?}",
                output.take_hptf_error()
            );
            thread::sleep(Duration::from_millis(5));
        }
        let good_path = good.to_str().unwrap();
        assert_eq!(output.active_hptf(), Some([good_path; 2]));
        settings.headphones.shared.profile = bad.to_str().unwrap().to_owned();
        output.hot_settings(settings);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            output.poll();
            if let Some(error) = output.take_hptf_error() {
                assert!(error.contains("HpTF"));
                break;
            }
            assert!(Instant::now() < deadline, "bad profile did not fail");
            thread::sleep(Duration::from_millis(5));
        }
        let [readout, _] = output.hptf_readout();
        assert!(readout.enabled);
        assert!((readout.preamp_db + 3.0).abs() < f32::EPSILON);
        assert_eq!(
            output.active_hptf(),
            Some([good_path; 2]),
            "old EQ is still audible but has lost its active identity"
        );
        assert_eq!(
            output.settings().headphones.shared.profile,
            good.to_str().unwrap()
        );
        assert!(!output.settings_pending());
        // Correct the rejected file and choose it again: failure must not
        // suppress a retry through the idempotence guard.
        std::fs::write(&bad, b"Preamp: -6 dB\n").unwrap();
        let mut settings = output.settings().clone();
        settings.headphones.shared.profile = bad.to_str().unwrap().to_owned();
        output.hot_settings(settings);
        let deadline = Instant::now() + Duration::from_secs(5);
        let bad_path = bad.to_str().unwrap();
        while output.active_hptf() != Some([bad_path; 2]) {
            output.poll();
            assert!(
                Instant::now() < deadline,
                "corrected profile did not activate"
            );
            thread::sleep(Duration::from_millis(5));
        }
        assert!((output.hptf_readout()[0].preamp_db + 6.0).abs() < f32::EPSILON);
    }

    fn set_bypass(output: &mut SpatialOutputController, bypassed: bool) {
        let mut settings = output.settings().clone();
        settings.headphones.bypassed = bypassed;
        output.hot_settings(settings);
    }

    fn wait_for_hptf(output: &mut SpatialOutputController, ears: Option<[&str; 2]>) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            output.poll();
            if !output.settings_pending()
                && output.active_hptf() == ears
                && (ears.is_some() || output.hptf_readout().iter().all(|ear| !ear.enabled))
            {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "expected {ears:?}: {:?}",
                output.take_hptf_error()
            );
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn separate_ears_run_as_a_pair_and_a_refused_pair_restores_the_shared_profile() {
        let directory = tempfile::tempdir().unwrap();
        let shared = directory.path().join("shared.txt");
        let right = directory.path().join("right.txt");
        let broken = directory.path().join("broken.txt");
        std::fs::write(&shared, b"Preamp: -3 dB\n").unwrap();
        std::fs::write(
            &right,
            b"Preamp: -5 dB\nFilter 1: ON PK Fc 1000 Hz Gain -2 dB Q 1\n",
        )
        .unwrap();
        std::fs::write(&broken, b"not a profile\n").unwrap();
        let key = PlaybackKey::new(42, 1);
        let (queue, reader) = scene_queue_pair(key);
        let signature = SceneSignature::from_block(&tone(0));
        for i in 0..90 {
            queue.try_push(key, tone(i * 1024)).unwrap();
        }
        queue.mark_end_of_stream(key);
        let mut output = SpatialOutputController::new();
        output.install_settings(OutputSettings {
            null_output: true,
            mode: SpatialBackendKind::SafBinaural,
            sofa: crate::backend::TEST_SOFA.into(),
            ..Default::default()
        });
        output.playing = true;
        output.ensure_configured(&output_config(signature), reader);
        let (shared, right, broken) = (
            shared.to_str().unwrap(),
            right.to_str().unwrap(),
            broken.to_str().unwrap(),
        );
        let mut settings = output.settings().clone();
        settings.headphones.shared.profile = shared.to_owned();
        settings.headphones.pair.left = shared.into();
        settings.headphones.pair.right = broken.into();
        output.hot_settings(settings.clone());
        wait_for_hptf(&mut output, Some([shared; 2]));

        // The remembered file disappears while both ears use the shared profile.
        std::fs::remove_file(broken).unwrap();
        settings.headphones.separate_ears = true;
        output.hot_settings(settings);
        let deadline = Instant::now() + Duration::from_secs(5);
        while output.take_hptf_error().is_none() {
            output.poll();
            assert!(Instant::now() < deadline, "the broken pair did not fail");
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!output.settings().headphones.separate_ears);
        assert_eq!(output.settings().headphones.shared.profile, shared);
        assert_eq!(output.active_hptf(), Some([shared; 2]));

        // Edit the independent pair while the whole feed is bypassed.
        set_bypass(&mut output, true);
        wait_for_hptf(&mut output, None);
        let mut settings = output.settings().clone();
        assert_eq!(settings.headphones.pair.right, broken);
        settings.headphones.separate_ears = true;
        output.hot_settings(settings);
        // A refused re-enable restores bypass and both stored setups.
        set_bypass(&mut output, false);
        let deadline = Instant::now() + Duration::from_secs(5);
        while output.take_hptf_error().is_none() {
            output.poll();
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
        assert!(output.settings().headphones.bypassed);
        assert_eq!(output.settings().headphones.ears(), [shared, broken]);
        let mut settings = output.settings().clone();
        settings.headphones.pair.right = right.into();
        output.hot_settings(settings);
        set_bypass(&mut output, false);
        wait_for_hptf(&mut output, Some([shared, right]));

        // Back-to-back A/B clicks retain the latest intent on the same output.
        let slot = output.runtime.as_ref().unwrap().control_slot();
        set_bypass(&mut output, true);
        set_bypass(&mut output, false);
        wait_for_hptf(&mut output, Some([shared, right]));
        set_bypass(&mut output, true);
        wait_for_hptf(&mut output, None);
        assert_eq!(output.settings().headphones.ears(), [shared, right]);
        set_bypass(&mut output, false);
        wait_for_hptf(&mut output, Some([shared, right]));
        assert!(Arc::ptr_eq(
            &slot,
            &output.runtime.as_ref().unwrap().control_slot()
        ));
        let [left_ear, right_ear] = output.hptf_readout();
        assert_eq!((left_ear.bands, right_ear.bands), (0, 1));
        assert!((left_ear.preamp_db + 3.0).abs() < 1e-4);
        assert!((right_ear.preamp_db + 5.0).abs() < 1e-4);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn auxiliary_failure_does_not_fail_or_rewind_primary_playback() {
        let mut output = SpatialOutputController::new();
        output.settings.mode = SpatialBackendKind::SystemSpatial;
        output.playing = true;
        output.snapshot.phase = OutputPhase::Playing;
        output.snapshot.playhead_frames = 48_000;
        output.atmos =
            super::super::atmos::AtmosController::failed_for_test("injected tap failure");
        output.poll_atmos();
        assert_eq!(output.snapshot.phase, OutputPhase::Playing);
        assert_eq!(output.snapshot.playhead_frames, 48_000);
        assert!(output.snapshot.error.is_none());
        assert!(
            output
                .snapshot
                .atmos_assist_status()
                .unwrap()
                .contains("injected tap failure")
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn leaving_714_disables_assist_and_returning_waits_for_fresh_pcm() {
        use super::super::SpeakerLayout;

        for mode in [
            SpatialBackendKind::Automatic,
            SpatialBackendKind::SystemSpatial,
        ] {
            for layout in [SpeakerLayout::NineOneSix, SpeakerLayout::TwentyTwoTwo] {
                let mut output = SpatialOutputController::new();
                output.settings.mode = mode;
                output.playing = true;
                output.snapshot.phase = OutputPhase::Playing;
                output.snapshot.playhead_frames = 48_000;
                output.atmos =
                    super::super::atmos::AtmosController::failed_for_test("injected tap failure");
                output.poll_atmos();
                assert!(
                    output
                        .snapshot
                        .atmos_assist_status()
                        .unwrap()
                        .contains("injected tap failure")
                );

                let mut settings = output.settings().clone();
                settings.layout = layout;
                output.install_settings(settings.clone());
                assert_eq!(
                    output.snapshot.atmos_assist_status(),
                    Some("Inactive for current settings")
                );
                assert!(output.settings().atmos_label_assist);

                settings.layout = SpeakerLayout::SevenOneFour;
                output.install_settings(settings);
                assert_eq!(
                    output.snapshot.atmos_assist_status(),
                    Some("Waiting for PCM presentation")
                );
                assert!(output.settings().atmos_label_assist);
                assert_eq!(output.snapshot.phase, OutputPhase::Playing);
                assert_eq!(output.snapshot.playhead_frames, 48_000);
                assert!(output.snapshot.error.is_none());
            }
        }
    }
    use crate::decoder::{
        DecodedSceneBlock, PlaybackKey, SceneObjectPcm, SceneSignature, SpatialObjectState,
        SpatialPosition, scene_queue_pair,
    };
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;

    struct Feeder {
        stop: Arc<AtomicBool>,
        join: Option<thread::JoinHandle<()>>,
    }
    impl Drop for Feeder {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(join) = self.join.take() {
                join.join().unwrap();
            }
        }
    }

    fn tone(start: i64) -> DecodedSceneBlock {
        DecodedSceneBlock::new(
            48_000,
            start,
            1024,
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
                vec![0.01; 1024],
            )],
            None,
            Vec::new(),
        )
    }

    fn output_config(signature: SceneSignature) -> OutputStreamConfig {
        OutputStreamConfig::new(
            41,
            1,
            0,
            48_000,
            signature,
            OutputDeviceSelection::SystemDefault,
        )
        .unwrap()
    }

    #[cfg(windows_spatial_output)]
    #[test]
    fn static_8144_waits_for_the_default_mask_and_never_blocks_an_unrelated_source_bed() {
        use super::super::SpeakerLayout;
        use macindecode_windows_spatial_audio::NativeStaticMask as Mask;
        let mut output = SpatialOutputController::new();
        let settings = OutputSettings {
            mode: SpatialBackendKind::SystemSpatial,
            layout: SpeakerLayout::EightOneFourFour,
            ..Default::default()
        };
        output.install_settings(settings);
        let endpoint = |is_default, mask| OutputDeviceInfo {
            id: format!("device-{is_default}"),
            label: "Test".into(),
            is_default,
            max_dynamic_objects: None,
            native_static_mask: Some(Ok(Mask(mask))),
            active_format: None,
            spatial_error: None,
        };
        output.legacy.devices = vec![endpoint(false, 0x3fffe), endpoint(true, 0x1ffe)];
        output.legacy.device_catalog_ready = true;
        let ready = |out: &SpatialOutputController| out.resolved_device(64, None).is_some();
        assert!(!ready(&output));
        output.legacy.devices[1].native_static_mask = Some(Ok(Mask(0xffffe)));
        assert!(ready(&output)); // A failed dynamic query is immaterial.
        output.legacy.devices[1].max_dynamic_objects = Some(0);
        assert!(ready(&output));
        output.legacy.devices[1].native_static_mask = Some(Err("query failed".into()));
        assert!(!ready(&output));
        output.legacy.devices[1].native_static_mask = Some(Ok(Mask(0x3fffe)));
        assert!(ready(&output));
        output.legacy.devices[1].native_static_mask = Some(Ok(Mask(0x1ffe)));
        output.legacy.devices[1].max_dynamic_objects = Some(11);
        let bed = crate::apac::FixedLayout::TwentyTwoTwo
            .layout()
            .scene_block(48_000, 0, &[])
            .unwrap();
        assert!(
            output
                .resolved_device(22, Some(&SceneSignature::from_block(&bed)))
                .is_some()
        );
        assert_eq!(output.settings.layout, SpeakerLayout::EightOneFourFour);
        output.settings.layout = SpeakerLayout::SevenOneFour;
        assert!(ready(&output));
    }

    #[cfg(windows_spatial_output)]
    #[test]
    fn a_probe_error_preserves_only_the_running_static_bed_on_the_same_endpoint() {
        use super::super::SpeakerLayout;
        use macindecode_windows_spatial_audio::{ActiveSpatialFormat, NativeStaticMask};
        let mut output = SpatialOutputController::new();
        output.install_settings(OutputSettings {
            mode: SpatialBackendKind::SystemSpatial,
            layout: SpeakerLayout::EightOneFourFour,
            ..Default::default()
        });
        let mut device = OutputDeviceInfo {
            id: "first".into(),
            label: "Test".into(),
            is_default: true,
            max_dynamic_objects: None,
            native_static_mask: Some(Ok(NativeStaticMask(0x3fffe))),
            active_format: Some(Ok(ActiveSpatialFormat::WindowsSonic)),
            spatial_error: None,
        };
        let publish = |out: &mut SpatialOutputController, d: &OutputDeviceInfo| {
            out.legacy.devices = vec![d.clone()];
            out.legacy.system_endpoint.update(&out.legacy.devices);
            out.legacy.device_catalog_ready = true;
            out.legacy.device_catalog_error = None;
        };
        publish(&mut output, &device);
        let scene = SceneSignature::from_block(&tone(0));
        let active = output.resolved_device(1, Some(&scene)).unwrap();
        let mut config = output_config(scene.clone());
        config.output_device = active.clone();
        output.config = Some(config);
        output.snapshot.phase = OutputPhase::Playing;
        let playback = |out: &SpatialOutputController| out.playback_device(41, 1, 1, Some(&scene));

        output.legacy.device_catalog_error = Some("scan failed".into());
        assert_eq!(playback(&output).as_ref(), Some(&active));
        assert!(!output.offers_static_8144());
        assert!(output.resolved_device(1, Some(&scene)).is_none());
        assert!(output.playback_device(41, 2, 1, Some(&scene)).is_none());
        device.native_static_mask = Some(Err("mask unavailable".into()));
        // The changed geometry will need a new stream and a fresh positive mask.
        device.active_format = Some(Ok(ActiveSpatialFormat::Off));
        publish(&mut output, &device);
        assert_eq!(playback(&output).as_ref(), Some(&active));
        output.snapshot.phase = OutputPhase::Failed;
        assert!(playback(&output).is_none());
        output.snapshot.phase = OutputPhase::Paused;
        device.native_static_mask = Some(Ok(NativeStaticMask(0x1ffe)));
        publish(&mut output, &device);
        assert!(playback(&output).is_none());
        device.id = "other".into();
        device.native_static_mask = None;
        publish(&mut output, &device);
        assert!(playback(&output).is_none());
        device.native_static_mask = Some(Ok(NativeStaticMask(0x3fffe)));
        publish(&mut output, &device);
        let restored = playback(&output).unwrap();
        assert_ne!(restored, active);
        assert_eq!(&restored, output.system_default());
        device.is_default = false;
        publish(&mut output, &device);
        assert!(playback(&output).is_none());
    }

    #[cfg(windows_spatial_output)]
    #[test]
    #[ignore = "opens the default Windows endpoint and presents silence on a 17-channel static bed"]
    fn windows_default_8144_presents_silence_with_both_speaker_renderers() {
        use super::super::{SpeakerLayout, SpeakerRenderer};
        use crate::decoder::SceneLfePcm;
        for renderer in [SpeakerRenderer::SafVbap, SpeakerRenderer::TripleBalance] {
            let mut output = SpatialOutputController::new();
            output.install_settings(OutputSettings {
                mode: SpatialBackendKind::SystemSpatial,
                layout: SpeakerLayout::EightOneFourFour,
                speaker_renderer: renderer,
                ..Default::default()
            });
            let deadline = Instant::now() + Duration::from_secs(10);
            while !output.device_catalog_ready() {
                output.poll();
                assert!(
                    Instant::now() < deadline,
                    "{:?}",
                    output.device_catalog_error()
                );
                thread::sleep(Duration::from_millis(10));
            }
            assert!(
                output.offers_static_8144(),
                "the default endpoint needs all 17 static roles"
            );
            let state = |p| Some(SpatialObjectState::new(true, Some(p), Some(1.), true));
            let block = |start| {
                DecodedSceneBlock::new(
                    48_000,
                    start,
                    1024,
                    1,
                    0,
                    None,
                    true,
                    vec![
                        SceneObjectPcm::new(
                            7,
                            state(SpatialPosition::new(-0.25, 0.25, -1.)),
                            vec![0.; 1024],
                        ),
                        SceneObjectPcm::new(
                            8,
                            state(SpatialPosition::new(0., -1., 0.)),
                            vec![0.; 1024],
                        ),
                    ],
                    Some(SceneLfePcm::new(
                        9,
                        Some(SpatialObjectState::new(true, None, Some(1.), true)),
                        vec![0.; 1024],
                    )),
                    Vec::new(),
                )
            };
            let sig = SceneSignature::from_block(&block(0));
            let device = output.resolved_device(2, Some(&sig)).unwrap();
            let key = PlaybackKey::new(41, 1);
            let (queue, reader) = scene_queue_pair(key);
            for i in 0..24 {
                queue.try_push(key, block(i * 1024)).unwrap();
            }
            queue.mark_end_of_stream(key);
            let config = OutputStreamConfig::new(41, 1, 0, 48_000, sig, device.clone()).unwrap();
            output.set_master_gain(0.);
            output.ensure_configured(&config, reader);
            output.play();
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                output.poll();
                let snap = output.snapshot();
                assert_ne!(snap.phase(), OutputPhase::Failed, "{renderer:?}: {snap:?}");
                if snap.phase() == OutputPhase::Ended {
                    assert_eq!(snap.playhead_frames(), 24 * 1024);
                    eprintln!(
                        "{renderer:?} · {device:?} · {} frames presented",
                        snap.playhead_frames()
                    );
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "{renderer:?} timed out: {snap:?}"
                );
                thread::sleep(Duration::from_millis(5));
            }
        }
    }

    #[test]
    fn correcting_a_room_after_a_failed_start_retries_the_same_epoch() {
        let fixture = std::path::Path::new(env!("MACINRENDER_CORE_SOURCE"))
            .join("tests/fixtures/room/synthetic-96k");
        let mut output = SpatialOutputController::new();
        let mut settings = OutputSettings {
            null_output: true,
            mode: SpatialBackendKind::SafBinaural,
            binaural_renderer: super::super::BinauralRenderer::Room,
            room_hrir: fixture.join("hrir.json").to_str().unwrap().into(),
            ..Default::default()
        };
        output.install_settings(settings.clone());
        let (_queue, reader) = scene_queue_pair(PlaybackKey::new(41, 1));
        let mut config = output_config(SceneSignature::from_block(&tone(0)));
        config.sample_rate = 96_000;
        output.ensure_configured(&config, reader.clone());
        // A 96 kHz HRIR package cannot bind to the built-in 48 kHz room.
        // The input itself is now convertible, so validation is on the worker.
        let deadline = Instant::now() + Duration::from_secs(15);
        while output.snapshot().phase() != OutputPhase::Failed {
            output.poll();
            assert!(Instant::now() < deadline, "{:?}", output.snapshot());
            thread::sleep(Duration::from_millis(2));
        }
        assert!(!output.clear_failed_start_for(&settings));

        settings.room = fixture.join("room.json").to_str().unwrap().into();
        assert!(!output.settings().needs_rebuild(&settings));
        assert!(output.clear_failed_start_for(&settings));
        assert!(!output.is_configured_for_playback(41, 1));
        output.hot_settings(settings);
        output.ensure_configured(&config, reader);
        assert!(output.is_configured_for_playback(41, 1));
        let deadline = Instant::now() + Duration::from_secs(15);
        while output.snapshot().phase() != OutputPhase::Ready {
            output.poll();
            assert_ne!(
                output.snapshot().phase(),
                OutputPhase::Failed,
                "{:?}",
                output.snapshot()
            );
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn null_speaker_output_can_start_with_an_empty_endpoint_catalog() {
        let mut output = SpatialOutputController::new();
        output.legacy.devices.clear();
        output.legacy.device_catalog_ready = true;
        let settings = OutputSettings {
            null_output: true,
            mode: SpatialBackendKind::SystemSpatial,
            ..Default::default()
        };
        output.install_settings(settings.clone());
        assert_eq!(
            output.resolved_device(1, None),
            Some(OutputDeviceSelection::SystemDefault)
        );
        output.prepare_settings(settings, 48_000, 1, 1).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(result) = output.take_prepared_settings(1, 1) {
                result.unwrap();
                break;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn selected_sofa_is_not_active_without_a_native_runtime() {
        let mut output = SpatialOutputController::new();
        output.hot_settings(OutputSettings {
            mode: SpatialBackendKind::SafBinaural,
            sofa: "selected-before-playback.sofa".into(),
            ..Default::default()
        });
        assert_eq!(output.take_settings_result(), Some(Ok(())));
        assert!(output.active_sofa().is_none());
        // A ready legacy/preview snapshot cannot prove a native HRTF was loaded.
        output.snapshot.phase = OutputPhase::Ready;
        assert!(output.active_sofa().is_none());
    }

    #[test]
    #[ignore = "requires MACINDECODE_AC4_TEST_SOFA; checks real native HRTF activation"]
    fn active_sofa_follows_successful_native_loading_and_preserves_failed_switches() {
        let path = std::env::var("MACINDECODE_AC4_TEST_SOFA").expect("set SOFA path");
        let key = PlaybackKey::new(41, 1);
        let (queue, reader) = scene_queue_pair(key);
        let signature = SceneSignature::from_block(&tone(0));
        queue.try_push(key, tone(0)).unwrap();
        queue.mark_end_of_stream(key);
        let settings = OutputSettings {
            null_output: true,
            mode: SpatialBackendKind::SafBinaural,
            sofa: path.clone(),
            ..Default::default()
        };
        let mut output = SpatialOutputController::new();
        output.hot_settings(settings.clone());
        assert_eq!(output.take_settings_result(), Some(Ok(())));
        assert!(output.active_sofa().is_none());
        output.ensure_configured(&output_config(signature), reader);
        let deadline = Instant::now() + Duration::from_secs(30);
        while output.active_sofa().is_none() {
            output.poll();
            assert_ne!(
                output.snapshot().phase(),
                OutputPhase::Failed,
                "{:?}",
                output.snapshot().error()
            );
            assert!(
                Instant::now() < deadline,
                "native HRTF did not become active"
            );
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(output.active_sofa(), Some(path.as_str()));

        let wait_for_switch = |output: &mut SpatialOutputController| {
            let deadline = Instant::now() + Duration::from_secs(30);
            loop {
                output.poll();
                if let Some(result) = output.take_settings_result() {
                    break result;
                }
                assert!(Instant::now() < deadline, "native HRTF switch timed out");
                thread::sleep(Duration::from_millis(5));
            }
        };
        let directory = tempfile::tempdir().unwrap();
        let invalid = directory.path().join("invalid.sofa");
        std::fs::write(&invalid, b"not a SOFA file").unwrap();
        output.hot_settings(OutputSettings {
            sofa: invalid.to_str().unwrap().into(),
            ..settings.clone()
        });
        assert!(output.settings_pending());
        assert_eq!(output.active_sofa(), Some(path.as_str()));
        assert!(wait_for_switch(&mut output).is_err());
        assert_eq!(output.active_sofa(), Some(path.as_str()));
        assert_eq!(output.settings(), &settings);

        // Switching to the built-in HRTF must remove the file's active status.
        output.hot_settings(OutputSettings {
            sofa: String::new(),
            ..settings.clone()
        });
        wait_for_switch(&mut output).unwrap();
        assert!(output.active_sofa().is_none());
        output.hot_settings(settings);
        wait_for_switch(&mut output).unwrap();
        assert_eq!(output.active_sofa(), Some(path.as_str()));
        output.reset();
        assert!(output.active_sofa().is_none());
    }

    fn advance_real_media(
        decoder: &mut crate::decoder::DecoderController,
        output: &mut SpatialOutputController,
    ) -> Duration {
        use crate::decoder::DecodePhase;

        let start = Instant::now();
        loop {
            decoder.poll();
            assert_ne!(
                decoder.snapshot().phase(),
                DecodePhase::Failed,
                "{:?}",
                decoder.snapshot()
            );
            if matches!(
                decoder.snapshot().phase(),
                DecodePhase::Ready | DecodePhase::EndOfStream
            ) {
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
                output.ensure_configured(&config, decoder.scene_reader());
                output.play();
                output.poll();
                assert_ne!(
                    output.snapshot().phase(),
                    OutputPhase::Failed,
                    "{:?}",
                    output.snapshot().error()
                );
                if output.snapshot().playhead_frames() > metrics.target_frame() {
                    return start.elapsed();
                }
            }
            assert!(
                start.elapsed() < Duration::from_secs(90),
                "real media startup timed out"
            );
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    #[ignore = "requires MACINDECODE_AC4_TEST_MEDIA and MACINDECODE_AC4_TEST_SOFA; silent real-media latency check"]
    fn real_media_seek_replay_and_track_change_keep_the_prepared_hrtf() {
        use crate::decoder::DecoderController;
        let media = std::env::var("MACINDECODE_AC4_TEST_MEDIA").unwrap();
        let sofa = std::env::var("MACINDECODE_AC4_TEST_SOFA").unwrap();
        for profile in [String::new(), sofa] {
            let mut decoder = DecoderController::new();
            let mut output = SpatialOutputController::new();
            output.install_settings(OutputSettings {
                null_output: true,
                mode: SpatialBackendKind::SafBinaural,
                sofa: profile.clone(),
                head_source: crate::head_tracking::HeadSource::Manual,
                ..Default::default()
            });
            decoder.ensure_open(std::path::Path::new(&media));
            let first = advance_real_media(&mut decoder, &mut output);
            let control = output
                .runtime
                .as_ref()
                .unwrap()
                .control_slot()
                .lock()
                .unwrap()
                .clone()
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(90);
            while decoder.snapshot().metrics().unwrap().is_indexing() {
                decoder.poll();
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(2));
            }
            let duration = decoder
                .snapshot()
                .metrics()
                .unwrap()
                .duration_frames()
                .unwrap();
            let mut times = Vec::new();
            for target in [duration / 4, 0, duration / 2, 0] {
                let epoch = control.status().unwrap().epoch;
                output.pause();
                decoder.seek(target).unwrap();
                times.push(advance_real_media(&mut decoder, &mut output));
                assert!(
                    control.status().unwrap().epoch > epoch,
                    "seek replaced native output"
                );
            }
            let epoch = control.status().unwrap().epoch;
            output.suspend_for_source_change();
            decoder.close();
            decoder.ensure_open(std::path::Path::new(&media));
            let track = advance_real_media(&mut decoder, &mut output);
            assert!(
                control.status().unwrap().epoch > epoch,
                "track change replaced native output"
            );
            eprintln!(
                "{}: first {first:?}; seeks/replays {times:?}; track change {track:?}",
                if profile.is_empty() {
                    "SADIE II D1"
                } else {
                    "SOFA"
                }
            );
        }
    }

    #[cfg(macinrender_output)]
    #[test]
    fn room_layout_change_drains_the_old_bed_and_keeps_the_first_object_block() {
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
        check_bed_transition(settings, crate::apac::FixedLayout::NineOneSix);
    }

    #[test]
    fn system_22_2_drains_before_restoring_the_object_layout() {
        check_bed_transition(
            OutputSettings {
                null_output: true,
                mode: SpatialBackendKind::SystemSpatial,
                layout: super::super::SpeakerLayout::SevenOneFour,
                speaker_renderer: super::super::SpeakerRenderer::TripleBalance,
                ..Default::default()
            },
            crate::apac::FixedLayout::TwentyTwoTwo,
        );
    }

    fn check_bed_transition(settings: OutputSettings, array: crate::apac::FixedLayout) {
        let mut output = SpatialOutputController::new();
        output.install_settings(settings);

        let key = PlaybackKey::new(41, 1);
        let (queue, reader) = scene_queue_pair(key);
        let bed = array
            .layout()
            .scene_block(48_000, 0, &vec![0.; array.layout().channels.len() * 1024])
            .unwrap();
        let config = output_config(SceneSignature::from_block(&bed));
        queue.try_push(key, bed).unwrap();
        queue.try_push(key, tone(1024)).unwrap();
        queue.mark_end_of_stream(key);
        output.ensure_configured(&config, reader);
        output.play();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            output.poll();
            let status = output.snapshot();
            assert_ne!(status.phase(), OutputPhase::Failed, "{status:?}");
            if status.phase() == OutputPhase::Ended {
                assert_eq!(status.playhead_frames(), 2048);
                assert_eq!(output.config.as_ref().unwrap().start_frame, 1024);
                assert!(
                    output
                        .runtime
                        .as_ref()
                        .unwrap()
                        .signature
                        .bed_speakers
                        .is_empty()
                );
                break;
            }
            assert!(Instant::now() < deadline, "{status:?}");
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// The room renderer through the controller, as the room page drives it:
    /// a room session plays, and choosing another package switches it under
    /// the same output instead of building a new one.
    #[cfg(macinrender_output)]
    #[test]
    fn a_room_session_plays_and_takes_another_room_under_the_same_output() {
        let fixture = std::path::Path::new(env!("MACINRENDER_CORE_SOURCE"))
            .join("tests/fixtures/room/synthetic");
        let copy = tempfile::tempdir().unwrap();
        for entry in std::fs::read_dir(&fixture).unwrap() {
            let entry = entry.unwrap();
            std::fs::copy(entry.path(), copy.path().join(entry.file_name())).unwrap();
        }
        let room =
            |directory: &std::path::Path| directory.join("room.json").to_str().unwrap().to_owned();
        let mut output = SpatialOutputController::new();
        output.install_settings(OutputSettings {
            null_output: true,
            mode: SpatialBackendKind::SafBinaural,
            binaural_renderer: super::super::BinauralRenderer::Room,
            room: room(&fixture),
            ..Default::default()
        });
        let key = PlaybackKey::new(41, 1);
        let (queue, reader) = scene_queue_pair(key);
        let config = output_config(SceneSignature::from_block(&tone(0)));
        // A second and a half of programme: long enough to switch inside it.
        for block in 0..70 {
            queue.try_push(key, tone(block * 1024)).unwrap();
        }
        queue.mark_end_of_stream(key);
        output.ensure_configured(&config, reader);
        output.play();
        let deadline = Instant::now() + Duration::from_secs(10);
        while output.snapshot().phase() != OutputPhase::Playing {
            output.poll();
            assert_ne!(
                output.snapshot().phase(),
                OutputPhase::Failed,
                "{:?}",
                output.snapshot()
            );
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
        let slot = output.runtime.as_ref().unwrap().control_slot();
        let desired = OutputSettings {
            room: room(copy.path()),
            ..output.settings().clone()
        };
        assert!(!output.settings().needs_rebuild(&desired));
        output.hot_settings(desired.clone());
        let result = loop {
            output.poll();
            if let Some(result) = output.take_settings_result() {
                break result;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        };
        assert_eq!(result, Ok(()));
        assert_eq!(output.settings(), &desired);
        assert!(Arc::ptr_eq(
            &slot,
            &output.runtime.as_ref().unwrap().control_slot()
        ));
        while output.snapshot().phase() != OutputPhase::Ended {
            output.poll();
            assert_ne!(
                output.snapshot().phase(),
                OutputPhase::Failed,
                "{:?}",
                output.snapshot()
            );
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[cfg(macinrender_output)]
    #[test]
    fn a_paused_room_stays_selected_after_a_failed_or_cancelled_switch() {
        let fixtures =
            std::path::Path::new(env!("MACINRENDER_CORE_SOURCE")).join("tests/fixtures/room");
        let room =
            |directory: &std::path::Path| directory.join("room.json").to_str().unwrap().to_owned();
        let initial = OutputSettings {
            null_output: true,
            mode: SpatialBackendKind::SafBinaural,
            binaural_renderer: super::super::BinauralRenderer::Room,
            room: room(&fixtures.join("synthetic")),
            ..Default::default()
        };
        let copy = tempfile::tempdir().unwrap();
        for entry in std::fs::read_dir(fixtures.join("synthetic")).unwrap() {
            let entry = entry.unwrap();
            std::fs::copy(entry.path(), copy.path().join(entry.file_name())).unwrap();
        }
        let key = PlaybackKey::new(41, 1);
        let (_queue, reader) = scene_queue_pair(key);
        let config = output_config(SceneSignature::from_block(&tone(0)));
        let mut output = SpatialOutputController::new();
        output.install_settings(initial.clone());
        output.ensure_configured(&config, reader);

        let deadline = Instant::now() + Duration::from_secs(15);
        let wait = |output: &mut SpatialOutputController| {
            output.poll();
            assert_ne!(
                output.snapshot().phase(),
                OutputPhase::Failed,
                "{:?}",
                output.snapshot()
            );
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        };
        while output.snapshot().phase() != OutputPhase::Ready {
            wait(&mut output);
        }
        output.hot_settings(OutputSettings {
            room: room(&fixtures.join("synthetic-96k")),
            ..initial.clone()
        });
        loop {
            wait(&mut output);
            assert_eq!(output.settings(), &initial);
            if let Some(result) = output.take_settings_result() {
                assert!(result.unwrap_err().contains("采样率"));
                break;
            }
        }

        output.hot_settings(OutputSettings {
            room: room(copy.path()),
            ..initial.clone()
        });
        let slot = output.runtime.as_ref().unwrap().control_slot();
        loop {
            wait(&mut output);
            let status = slot
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .try_room_status()
                .unwrap()
                .unwrap();
            if status.requested_revision >= 2 {
                assert_eq!(status.applied_revision, 0);
                break;
            }
        }
        assert!(output.room_switch_pending());
        assert_eq!(output.take_settings_result(), None);
        assert_eq!(output.settings(), &initial);

        let other_key = PlaybackKey::new(41, 2);
        let (_other_queue, reader) = scene_queue_pair(other_key);
        let next = OutputStreamConfig::new(
            41,
            2,
            48_000,
            48_000,
            SceneSignature::from_block(&tone(0)),
            OutputDeviceSelection::SystemDefault,
        )
        .unwrap();
        output.ensure_configured(&next, reader);
        loop {
            wait(&mut output);
            assert_eq!(output.settings(), &initial);
            if let Some(result) = output.take_settings_result() {
                assert!(result.unwrap_err().contains("Playback changed"));
                break;
            }
        }
        assert!(!output.settings_pending());
    }

    #[test]
    fn a_new_track_keeps_the_output_while_its_decoder_opens() {
        let mut output = SpatialOutputController::new();
        output.install_settings(OutputSettings {
            null_output: true,
            mode: SpatialBackendKind::SafBinaural,
            sofa: crate::backend::TEST_SOFA.into(),
            ..Default::default()
        });
        let key = PlaybackKey::new(41, 1);
        let (queue, reader) = scene_queue_pair(key);
        let frame = tone(0);
        let mut config = output_config(SceneSignature::from_block(&frame));
        queue.try_push(key, frame).unwrap();
        queue.mark_end_of_stream(key);
        output.ensure_configured(&config, reader);
        output.play();
        let deadline = Instant::now() + Duration::from_secs(5);
        while output.snapshot().phase() != OutputPhase::Ended {
            output.poll();
            assert_ne!(output.snapshot().phase(), OutputPhase::Failed);
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
        let slot = output.runtime.as_ref().unwrap().control_slot();
        let control = slot.lock().unwrap().clone().unwrap();
        let old_epoch = control.status().unwrap().epoch;
        // Both activate_entry and the Opening ticks suspend the same output.
        for _ in 0..3 {
            output.suspend_for_source_change();
        }
        assert!(!output.is_configured_for_playback(41, 1));
        assert!(Arc::ptr_eq(
            &slot,
            &output.runtime.as_ref().unwrap().control_slot()
        ));
        let next = PlaybackKey::new(42, 1);
        let (queue, reader) = scene_queue_pair(next);
        queue.try_push(next, tone(0)).unwrap();
        queue.mark_end_of_stream(next);
        config.request_id = 42;
        output.ensure_configured(&config, reader);
        output.play();
        while output.snapshot().phase() != OutputPhase::Ended {
            output.poll();
            assert_ne!(output.snapshot().phase(), OutputPhase::Failed);
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
        assert!(control.status().unwrap().epoch > old_epoch);
        assert!(output.is_configured_for_playback(42, 1));
        // Changing format while the next decoder opens must release the held
        // output, rather than requesting an incompatible same-format hot swap.
        output.suspend_for_source_change();
        let desired = OutputSettings {
            mode: SpatialBackendKind::SystemSpatial,
            ..output.settings().clone()
        };
        output.hot_settings(desired.clone());
        assert_eq!(output.take_settings_result(), Some(Ok(())));
        assert_eq!(output.settings(), &desired);
        assert!(output.runtime.is_none());
    }

    #[test]
    fn output_preparation_preserves_old_playback_and_hands_off_a_ready_session() {
        let key = PlaybackKey::new(41, 1);
        let (queue, reader) = scene_queue_pair(key);
        let signature = SceneSignature::from_block(&tone(0));
        let stop = Arc::new(AtomicBool::new(false));
        let done = Arc::clone(&stop);
        let feed = thread::spawn(move || {
            let mut start = 0;
            while !done.load(Ordering::Relaxed) {
                if queue.try_push(key, tone(start)).is_ok() {
                    start += 1024;
                } else {
                    thread::sleep(Duration::from_millis(1));
                }
            }
        });
        let feeder = Feeder {
            stop,
            join: Some(feed),
        };
        let mut output = SpatialOutputController::new();
        let original = OutputSettings {
            null_output: true,
            mode: SpatialBackendKind::SystemSpatial,
            ..Default::default()
        };
        output.install_settings(original.clone());
        let mut config = output_config(signature);
        output.ensure_configured(&config, reader);
        output.play();
        let deadline = Instant::now() + Duration::from_secs(15);
        while output.snapshot().playhead_frames() < 4800 {
            output.poll();
            assert_ne!(output.snapshot().phase(), OutputPhase::Failed);
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
        let before = output.snapshot().playhead_frames();
        let desired = OutputSettings {
            mode: SpatialBackendKind::SafBinaural,
            sofa: crate::backend::TEST_SOFA.into(),
            ..original.clone()
        };
        let call = Instant::now();
        output
            .prepare_settings(desired.clone(), 48_000, 41, 1)
            .unwrap();
        assert!(call.elapsed() < Duration::from_millis(100));
        let prepared = loop {
            output.poll();
            assert_eq!(output.settings(), &original);
            assert!(output.is_configured_for_playback(41, 1));
            assert_ne!(output.snapshot().phase(), OutputPhase::Failed);
            // Keep the old output active until it has played another 100 ms of audio.
            if output.snapshot().playhead_frames() >= before + 4800
                && let Some(result) = output.take_prepared_settings(41, 1)
            {
                break result.unwrap();
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for playback and prepared output (started at {before}): {:?}",
                output.snapshot()
            );
            thread::sleep(Duration::from_millis(5));
        };
        let target = output.snapshot().playhead_frames();
        drop(feeder);
        output.pause();
        output.install_prepared_settings(prepared);
        assert_eq!(output.settings(), &desired);
        let key = PlaybackKey::new(41, 2);
        let (queue, reader) = scene_queue_pair(key);
        for offset in (0..16_384).step_by(1024) {
            queue
                .try_push(key, tone(i64::try_from(target).unwrap() + offset))
                .unwrap();
        }
        queue.mark_end_of_stream(key);
        config.playback_epoch = 2;
        config.start_frame = target;
        let handoff = Instant::now();
        output.ensure_configured(&config, reader);
        output.play();
        while output.snapshot().playhead_frames() <= target {
            output.poll();
            assert_ne!(
                output.snapshot().phase(),
                OutputPhase::Failed,
                "{:?}",
                output.snapshot().error()
            );
            assert!(
                handoff.elapsed() < Duration::from_secs(1),
                "prepared output repeated HRTF initialization"
            );
            thread::sleep(Duration::from_millis(5));
        }
        assert!(output.is_configured_for_playback(41, 2));
    }

    #[test]
    fn failed_or_stale_preparation_cannot_replace_current_settings() {
        let mut output = SpatialOutputController::new();
        let original = output.settings().clone();
        let invalid = OutputSettings {
            null_output: true,
            mode: SpatialBackendKind::SafBinaural,
            sofa: "/missing/test-listener.sofa".into(),
            ..original.clone()
        };
        output
            .prepare_settings(invalid.clone(), 48_000, 9, 1)
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(result) = output.take_prepared_settings(9, 1) {
                assert!(result.is_err());
                break;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(output.settings(), &original);
        output.prepare_settings(invalid, 48_000, 9, 1).unwrap();
        assert!(output.take_prepared_settings(9, 2).is_none());
        assert!(!output.settings_pending());
        assert_eq!(output.settings(), &original);
    }
}
