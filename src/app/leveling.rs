//! Track normalization is a playback control. Analysis uses a separate decoder
//! and a device-free render, so it cannot consume live PCM or change exports.
use super::{
    DecodePhase, OutputDeviceSelection, OutputSettings, PlaybackMode, PlaybackSource, PlayerApp,
    SpatialBackendKind, StatusLine, egui,
};
use crate::preferences::LevelingMode;
use crate::{
    backend::offline, decoder::SceneQueueReader, library::LoudnessCache, playlist::encode_path,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::{
    io::{Read as _, Seek as _, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

const FAST_AC4: &str = "ac4-fast-v1/";
const TARGET: f64 = -18.0;
const CEILING: f64 = -1.0;
const MAX_BOOST: f64 = 12.0;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Measurement {
    // A silent or sub-gate programme has no finite integrated loudness.
    lufs: Option<f64>,
    peak: f64,
}

impl Measurement {
    fn lookup(cache: &LoudnessCache, key: &str) -> Result<Option<Self>, String> {
        // Existing strict AC-4 results remain valid. Older builds must never
        // mistake a new Fast result for their own bit-exact measurement.
        for candidate in std::iter::once(key).chain(key.strip_prefix(FAST_AC4)) {
            if let Some(m) = cache
                .lookup(candidate)?
                .and_then(|value| serde_json::from_str::<Self>(&value).ok())
                .filter(|m| m.valid())
            {
                return Ok(Some(m));
            }
        }
        Ok(None)
    }

    fn summary(self) -> String {
        let level = self
            .lufs
            .map_or_else(|| "Below gate".to_string(), |l| format!("{l:.1} LUFS"));
        let peak = if self.peak > 0. {
            format!("{:.1} dBTP", 20. * self.peak.log10())
        } else {
            "Silent".into()
        };
        format!("{level} · {peak}")
    }

    fn valid(self) -> bool {
        self.peak.is_finite()
            && self.peak >= 0.0
            && self.lufs.is_none_or(|l| l.is_finite() && self.peak > 0.0)
    }
    fn gain_db(self) -> f64 {
        let requested = self.lufs.map_or(0., |l| TARGET - l);
        requested
            .min(MAX_BOOST)
            .min(CEILING - 20. * self.peak.log10())
    }
    #[allow(
        clippy::cast_possible_truncation,
        reason = "bounded linear gain for f32 PCM"
    )]
    fn gain(self) -> f32 {
        10f64.powf(self.gain_db() / 20.) as f32
    }
}

// Only playback options which change the reference signal belong in its key.
// System output is measured before the OS. Passthrough has no local speaker
// mix, so it uses a separate, repeatable reference without touching routing.
#[derive(Clone, PartialEq)]
struct Profile {
    settings: OutputSettings,
    device: OutputDeviceSelection,
    passthrough: bool,
}
impl Profile {
    fn new(settings: &OutputSettings, device: &OutputDeviceSelection) -> Self {
        let mode = settings.mode.resolved();
        let mut render = OutputSettings {
            mode,
            ..Default::default()
        };
        let mut endpoint = OutputDeviceSelection::SystemDefault;
        match mode {
            SpatialBackendKind::SafBinaural => {
                render.binaural_renderer = settings.binaural_renderer;
                if settings.room_selected() {
                    render.room.clone_from(&settings.room);
                    render.room_hrir.clone_from(&settings.room_hrir);
                    render.room_quality = settings.room_quality;
                    render.room_scale = settings.room_scale;
                    render.room_metres_per_unit = settings.room_metres_per_unit;
                    render.room_screen.clone_from(&settings.room_screen);
                    render.room_levels.clone_from(&settings.room_levels);
                } else {
                    render.sofa.clone_from(&settings.sofa);
                }
                if !settings.headphones.bypassed && settings.headphones.ready() {
                    render.headphones.separate_ears = settings.headphones.separate_ears;
                    if settings.headphones.separate_ears {
                        render.headphones.pair.clone_from(&settings.headphones.pair);
                    } else {
                        render
                            .headphones
                            .shared
                            .clone_from(&settings.headphones.shared);
                    }
                }
            }
            SpatialBackendKind::SystemSpatial => {
                render.speaker_renderer = settings.speaker_renderer;
                render.layout = settings.layout;
                render.split_lfe = settings.split_lfe;
                render.triple_balance_metadata_compatibility =
                    settings.triple_balance_metadata_compatibility;
                endpoint.clone_from(device);
            }
            SpatialBackendKind::WindowsSpatialAudio => {
                render.mode = SpatialBackendKind::SystemSpatial;
            }
            SpatialBackendKind::Automatic => unreachable!("resolved native output"),
        }
        Self {
            settings: render,
            device: endpoint,
            passthrough: mode == SpatialBackendKind::WindowsSpatialAudio,
        }
    }

    // Called on the worker, including all filesystem access. Bump the version
    // for changes to decode, rendering, or metering semantics. Targets can
    // change without rescanning because only the raw measurements are stored.
    fn key(&self, source: &PlaybackSource) -> Result<String, String> {
        let mut hash = Sha256::new();
        hash.update(b"programme-v1");
        hash.update(std::env::consts::OS);
        if let PlaybackSource::Media(media) = source {
            let opened = media.open()?;
            hash.update(encode_path(media.path()));
            hash.update(
                serde_json::to_vec(&media.cached_stamp().ok_or("Missing file stamp")?)
                    .map_err(|e| e.to_string())?,
            );
            // Read a small identity sample through the same open handle. This
            // also checks for changes since playback captured the file stamp.
            let mut cursor = opened.cursor();
            let mut bytes = [0; 4096];
            let n = usize::try_from(opened.file_len().min(4096)).expect("bounded prefix");
            cursor
                .read_exact(&mut bytes[..n])
                .map_err(|e| e.to_string())?;
            hash.update(&bytes[..n]);
            if opened.file_len() > 4096 {
                cursor
                    .seek(SeekFrom::End(-4096))
                    .and_then(|_| cursor.read_exact(&mut bytes))
                    .map_err(|e| e.to_string())?;
                hash.update(bytes);
            }
        } else {
            hash.update(b"built-in-demo");
        }
        hash.update([u8::from(self.passthrough)]);
        hash.update(serde_json::to_vec(&self.settings).map_err(|e| e.to_string())?);
        #[cfg(windows_spatial_output)]
        if let OutputDeviceSelection::WindowsSystemDefault { geometry, .. } = &self.device {
            hash.update(geometry.label());
        }
        let s = &self.settings;
        for path in [s.sofa.as_str(), &s.room, &s.room_hrir]
            .into_iter()
            .chain(s.headphones.ears())
        {
            if !path.is_empty() {
                let metadata = std::fs::metadata(path).map_err(|e| format!("{path}: {e}"))?;
                let stamp = (
                    metadata.len(),
                    metadata.modified().map_err(|e| e.to_string())?,
                );
                hash.update(serde_json::to_vec(&stamp).map_err(|e| e.to_string())?);
            }
        }
        let prefix = match source {
            PlaybackSource::Media(media)
                if matches!(media.open()?.codec(), Ok(crate::media::MediaCodec::Ac4)) =>
            {
                FAST_AC4
            }
            _ => "",
        };
        Ok(format!("{prefix}{:x}", hash.finalize()))
    }
}

struct Report {
    measurement: Measurement,
    cached: bool,
    warning: Option<String>,
}

#[derive(Default)]
struct Progress {
    stop: AtomicBool,
    frames: AtomicU64,
    cache_miss: AtomicBool,
}
impl Progress {
    fn run(
        &self,
        source: &PlaybackSource,
        profile: &Profile,
        cache: &LoudnessCache,
    ) -> Result<Report, String> {
        offline::check_cancel(&self.stop)?;
        let key = profile.key(source)?;
        if let Ok(Some(measurement)) = Measurement::lookup(cache, &key) {
            return Ok(Report {
                measurement,
                cached: true,
                warning: None,
            });
        }
        offline::check_cancel(&self.stop)?;
        self.cache_miss.store(true, Ordering::Release);
        let (loudness, peak) = offline::measure_with(
            crate::decoder::DecoderController::for_loudness(),
            source,
            &profile.settings,
            &profile.device,
            &self.stop,
            &self.frames,
        )?;
        offline::check_cancel(&self.stop)?;
        if profile.key(source)? != key {
            return Err("Audio configuration files changed during analysis".into());
        }
        let measurement = Measurement {
            lufs: (loudness != f64::NEG_INFINITY).then_some(loudness),
            peak,
        };
        if !measurement.valid() {
            return Err("Invalid loudness measurement".into());
        }
        let value = serde_json::to_string(&measurement).map_err(|e| e.to_string())?;
        let warning = cache.store(&key, value).err();
        Ok(Report {
            measurement,
            cached: false,
            warning,
        })
    }
}

struct Scan {
    progress: Arc<Progress>,
    result: mpsc::Receiver<Result<Report, String>>,
}
impl Drop for Scan {
    fn drop(&mut self) {
        self.progress.stop.store(true, Ordering::Relaxed);
    }
}

enum State {
    Scanning(Scan),
    Ready(Report),
    Failed(String),
}

impl State {
    fn poll(&mut self) {
        if let Self::Scanning(scan) = self {
            *self = match scan.result.try_recv() {
                Ok(Ok(report)) => Self::Ready(report),
                Ok(Err(message)) => Self::Failed(message),
                Err(mpsc::TryRecvError::Disconnected) => Self::Failed("Analysis stopped".into()),
                Err(mpsc::TryRecvError::Empty) => return,
            };
        }
    }

    fn summary(&self) -> String {
        match self {
            Self::Ready(report) => report.measurement.summary(),
            Self::Scanning(_) => "Measuring…".into(),
            Self::Failed(_) => "Measurement failed".into(),
        }
    }
}

// Browsing only reads saved results. Each selection owns its result slot so
// a late reply cannot overwrite another track or render profile.
struct Preview {
    path: PathBuf,
    profile: Profile,
    result: Arc<OnceLock<String>>,
}

impl Preview {
    fn lookup(path: &Path, profile: Profile, cache: LoudnessCache, ctx: &egui::Context) -> Self {
        let result = Arc::new(OnceLock::new());
        let slot = result.clone();
        let source = PlaybackSource::Media(crate::media::MediaSource::new(path));
        let worker_profile = profile.clone();
        let ctx = ctx.clone();
        let worker = thread::Builder::new()
            .name("loudness-lookup".into())
            .spawn(move || {
                let measurement = worker_profile
                    .key(&source)
                    .and_then(|key| Measurement::lookup(&cache, &key));
                let _ = slot.set(match measurement {
                    Ok(Some(m)) => m.summary(),
                    Ok(None) => "Not measured".into(),
                    Err(_) => "Unavailable".into(),
                });
                ctx.request_repaint();
            });
        if worker.is_err() {
            let _ = result.set("Unavailable".into());
        }
        Self {
            path: path.to_owned(),
            profile,
            result,
        }
    }
}

pub(super) struct Leveling {
    request: u64,
    gain: Arc<AtomicU32>,
    // Cancellation is cooperative. Never run two heavyweight renders together.
    gate: Arc<Mutex<()>>,
    current: Option<(Profile, State)>,
    // One predictable successor can be measured while this track plays.
    // Its worker only populates the database and never owns the live gain.
    upcoming: Option<(PathBuf, State)>,
    preview: Option<Preview>,
    pub(super) waiting: bool,
}

impl Default for Leveling {
    fn default() -> Self {
        Self {
            request: 0,
            gain: Arc::new(AtomicU32::new(1f32.to_bits())),
            gate: Arc::default(),
            current: None,
            upcoming: None,
            preview: None,
            waiting: false,
        }
    }
}

impl Leveling {
    pub(super) fn needs_reset(&self, request: u64, enabled: bool, phase: DecodePhase) -> bool {
        self.request != request
            || (self.current.is_some()
                && (!enabled
                    || matches!(
                        phase,
                        DecodePhase::Failed | DecodePhase::Idle | DecodePhase::Unavailable
                    )))
    }

    pub(super) fn reset(&mut self, request: u64) {
        if self.request == request {
            self.gain.store(1f32.to_bits(), Ordering::Relaxed);
        } else {
            self.request = request;
            self.gain = Arc::new(AtomicU32::new(1f32.to_bits()));
        }
        self.waiting = false;
        self.current = None;
        self.upcoming = None;
        self.preview = None;
    }

    pub(super) fn reader(&self, mut reader: SceneQueueReader) -> SceneQueueReader {
        reader.track_gain = Some(self.gain.clone());
        reader
    }

    fn start(&self, source: PlaybackSource, profile: Profile, cache: LoudnessCache) -> State {
        let (send, result) = mpsc::channel();
        let progress = Arc::new(Progress::default());
        let task = progress.clone();
        let gate = self.gate.clone();
        match thread::Builder::new()
            .name("track-loudness".into())
            .spawn(move || {
                let _worker = gate
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let _ = send.send(task.run(&source, &profile, &cache));
            }) {
            Ok(_) => State::Scanning(Scan { progress, result }),
            Err(e) => State::Failed(e.to_string()),
        }
    }

    fn poll(&mut self) -> bool {
        let Some((_, state)) = &mut self.current else {
            return false;
        };
        if matches!(state, State::Scanning(_)) {
            state.poll();
            let gain = match state {
                State::Ready(report) => report.measurement.gain(),
                State::Failed(_) => 1.0,
                State::Scanning(_) => return true,
            };
            self.gain.store(gain.to_bits(), Ordering::Relaxed);
        }
        false
    }

    pub(super) fn status(&self, duration: Option<u64>) -> String {
        match self.current.as_ref().map(|(_, state)| state) {
            None => "Ready to measure the next track".into(),
            Some(State::Scanning(scan)) => {
                let frames = scan.progress.frames.load(Ordering::Relaxed);
                let percent = duration
                    .filter(|&n| n > 0)
                    .map(|n| format!(" · {}%", (frames.saturating_mul(100) / n).min(99)))
                    .unwrap_or_default();
                format!("Measuring track loudness{percent}…")
            }
            Some(State::Ready(report)) => {
                let m = report.measurement;
                let cache = if let Some(error) = &report.warning {
                    format!(" · Not saved ({error})")
                } else if report.cached {
                    " · Saved result".to_string()
                } else {
                    String::new()
                };
                format!("{} · Gain {:+.1} dB{cache}", m.summary(), m.gain_db())
            }
            Some(State::Failed(message)) => format!("Original level · {message}"),
        }
    }

    fn sidebar_summary(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        profile: Profile,
        playing: bool,
        cache: LoudnessCache,
    ) -> String {
        if let Some((active, state)) = &self.current
            && *active == profile
        {
            if playing {
                self.preview = None;
                return state.summary();
            }
            if let Some((next, state)) = &mut self.upcoming
                && next == path
            {
                self.preview = None;
                state.poll();
                if matches!(state, State::Scanning(_)) {
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
                return state.summary();
            }
        }
        if self
            .preview
            .as_ref()
            .is_some_and(|p| p.path != path || p.profile != profile)
        {
            self.preview = None;
        }
        let preview = self
            .preview
            .get_or_insert_with(|| Preview::lookup(path, profile, cache, ctx));
        preview
            .result
            .get()
            .cloned()
            .unwrap_or_else(|| "Checking…".into())
    }
}

impl PlayerApp {
    pub(super) fn apac_loudness(&mut self, ctx: &egui::Context) -> Option<String> {
        use crate::inspection::{InspectionReport, InspectionState};
        let Some(path) = self
            .selected_path()
            .filter(|path| {
                matches!(self.inspection.state(path), Some(InspectionState::Ready(snapshot))
                if matches!(snapshot.report, InspectionReport::Apac(_)))
            })
            .map(Path::to_owned)
        else {
            self.leveling.preview = None;
            return None;
        };
        let playing = self.leveling.request == self.decoder.request_id()
            && self.decoder.active_path() == Some(path.as_path());
        let profile = Profile::new(self.output.settings(), self.output.system_default());
        Some(self.leveling.sidebar_summary(
            ctx,
            &path,
            profile,
            playing,
            self.library.loudness_cache(),
        ))
    }

    pub(super) fn sync_leveling(
        &mut self,
        context: &egui::Context,
        device: Option<&OutputDeviceSelection>,
    ) -> bool {
        let request = self.decoder.request_id();
        let mode = self.preferences.volume_leveling;
        self.leveling.waiting = false;
        let Some(device) = device.filter(|_| mode != LevelingMode::Off) else {
            return false;
        };
        let profile = Profile::new(self.output.settings(), device);
        if self
            .leveling
            .current
            .as_ref()
            .is_none_or(|(previous, _)| *previous != profile)
        {
            self.leveling.reset(request);
            let Some(source) = self.playback_source() else {
                return false;
            };
            let state = self
                .leveling
                .start(source, profile.clone(), self.library.loudness_cache());
            self.leveling.current = Some((profile, state));
        }
        if self.leveling.poll() {
            let probing = matches!(&self.leveling.current, Some((_, State::Scanning(scan))) if !scan.progress.cache_miss.load(Ordering::Acquire));
            context.request_repaint_after(Duration::from_millis(if probing { 5 } else { 60 }));
            // Even Fast starts with the saved gain on a cache hit.
            if (mode == LevelingMode::Wait || probing)
                && !self
                    .output
                    .is_configured_for_playback(request, self.decoder.playback_epoch())
            {
                self.leveling.waiting = true;
                self.status = StatusLine::idle(self.leveling_status());
            }
        } else if self.output.snapshot().is_playing() {
            self.prepare_next_level();
        }
        self.leveling.waiting
    }

    fn prepare_next_level(&mut self) {
        let Some((profile, State::Ready(_))) = &self.leveling.current else {
            return;
        };
        let mode = self.effective_playback_mode();
        let next = self.cursor.as_ref().and_then(|cursor| {
            let list = self.library.playing.as_ref()?;
            let wrap = match mode {
                PlaybackMode::Sequential => false,
                PlaybackMode::RepeatAll => true,
                _ => return None,
            };
            let entry = list.entry(cursor.neighbor(list, true, wrap)?)?;
            entry.error.is_none().then(|| entry.source.path())
        });
        if self
            .leveling
            .upcoming
            .as_ref()
            .map(|(path, _)| path.as_path())
            != next
        {
            self.leveling.upcoming = None;
            if let Some(path) = next {
                let source = PlaybackSource::Media(crate::media::MediaSource::new(path));
                let task =
                    self.leveling
                        .start(source, profile.clone(), self.library.loudness_cache());
                self.leveling.upcoming = Some((path.to_owned(), task));
            }
        }
    }
}

const LABEL: &str = "Volume leveling";
const MODES: [(LevelingMode, &str); 3] = [
    (LevelingMode::Off, "Off"),
    (LevelingMode::Wait, "Wait"),
    (LevelingMode::Fast, "Fast"),
];
const DESCRIPTION: &str = "Wait measures before playback. Fast starts at the original level and fades in the measured gain over one second. Peak protection starts once the gain is applied. Both use saved results from the first frame.";
const TARGET_TEXT: &str = "Target −18 LUFS · 1 dB true-peak headroom · maximum boost 12 dB";

impl PlayerApp {
    fn leveling_status(&self) -> String {
        let duration = self
            .decoder
            .snapshot()
            .metrics()
            .and_then(crate::decoder::DecodeMetrics::duration_frames);
        self.leveling.status(duration)
    }

    fn leveling_route(&self) -> &'static str {
        match self.output.settings().mode.resolved() {
            SpatialBackendKind::WindowsSpatialAudio => {
                "Reference speaker render (7.1.4 for objects)"
            }
            SpatialBackendKind::SystemSpatial => "Speaker signal before system spatialization",
            _ => "Binaural · current HpTF · facing forward",
        }
    }

    pub(super) fn draw_leveling_switch(&mut self, ui: &mut egui::Ui, volume: egui::Rect, y: f32) {
        let rect = egui::Rect::from_center_size(
            egui::pos2(volume.center().x, y),
            egui::vec2(volume.width(), 36.),
        );
        let response = ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                ui.spacing_mut().button_padding = egui::vec2(2., 0.);
                ui.spacing_mut().interact_size.y = 15.;
                ui.label(
                    egui::RichText::new(LABEL)
                        .size(10.5)
                        .color(crate::theme::MUTED),
                );
                crate::ui_kit::segmented_sized(
                    ui,
                    &mut self.preferences.volume_leveling,
                    &MODES,
                    egui::vec2((volume.width() - 12.) / 3., 16.),
                )
            },
        );
        if response.inner {
            ui.ctx().request_repaint();
        }
        response.response.on_hover_ui(|ui| {
            ui.label(TARGET_TEXT);
            ui.label(DESCRIPTION);
            if self.preferences.volume_leveling != LevelingMode::Off {
                ui.label(self.leveling_status());
                ui.label(self.leveling_route());
            }
        });
    }

    pub(super) fn draw_leveling_settings(&mut self, ui: &mut egui::Ui) {
        ui.add_space(14.);
        crate::ui_kit::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(LABEL);
                if crate::ui_kit::segmented(ui, &mut self.preferences.volume_leveling, &MODES) {
                    ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                }
            });
            ui.label(egui::RichText::new(TARGET_TEXT).size(11.5));
            ui.label(
                egui::RichText::new(DESCRIPTION)
                    .size(11.5)
                    .color(crate::theme::MUTED),
            );
            if self.preferences.volume_leveling != LevelingMode::Off {
                ui.add_space(6.);
                ui.label(
                    egui::RichText::new(self.leveling_status())
                        .size(11.5)
                        .color(crate::theme::TEXT),
                );
                crate::ui_kit::key_value(ui, "Measurement", self.leveling_route());
            }
        });
    }
}

#[cfg(test)]
mod tests;
