//! Track normalization is a playback control. Analysis uses a separate decoder
//! and a device-free render, so it cannot consume live PCM or change exports.
use super::{
    DecodePhase, OutputDeviceSelection, OutputSettings, PlaybackMode, PlaybackSource, PlayerApp,
    SpatialBackendKind, StatusLine, egui,
};
use crate::i18n::tr;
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
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

mod batch;
mod scheduler;
use crate::playlist::{EntryId, PlaylistSnapshot};
use scheduler::{Priority, Scheduler};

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

    fn integrated(self) -> String {
        self.lufs
            .map_or_else(tr::bitstream_below_gate, |l| format!("{l:.1} LUFS"))
    }

    fn true_peak(self) -> String {
        if self.peak > 0. {
            format!("{:.1} dBTP", 20. * self.peak.log10())
        } else {
            tr::bitstream_silent()
        }
    }

    fn summary(self) -> String {
        format!("{} · {}", self.integrated(), self.true_peak())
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

/// The tables have room for one reading. Keep peak and gain in the tooltip.
pub(super) struct LoudnessCell {
    pub label: String,
    pub hint: String,
}

impl LoudnessCell {
    fn measured(m: Measurement) -> Self {
        Self {
            label: m.integrated(),
            hint: m.summary(),
        }
    }

    fn message(label: String) -> Self {
        Self {
            hint: label.clone(),
            label,
        }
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

#[derive(Clone)]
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
    running: AtomicBool,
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

    fn probing(&self) -> bool {
        matches!(self, Self::Scanning(scan) if !scan.progress.cache_miss.load(Ordering::Relaxed))
    }

    fn summary(&self) -> LoudnessCell {
        match self {
            Self::Ready(report) => LoudnessCell::measured(report.measurement),
            Self::Scanning(_) => LoudnessCell::message(tr::bitstream_loudness_measuring()),
            Self::Failed(_) => LoudnessCell::message(tr::bitstream_loudness_failed()),
        }
    }
}

// The lookup runs off the UI thread. Keep the result independent of language
// so changing languages never requires a second lookup.
enum PreviewResult {
    Measured(Measurement),
    NotMeasured,
    Unavailable,
}

// Browsing only reads saved results. Each selection owns its result slot so
// a late reply cannot overwrite another track or render profile.
struct Preview {
    path: PathBuf,
    profile: Profile,
    result: Arc<OnceLock<PreviewResult>>,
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
                    Ok(Some(m)) => PreviewResult::Measured(m),
                    Ok(None) => PreviewResult::NotMeasured,
                    Err(_) => PreviewResult::Unavailable,
                });
                ctx.request_repaint();
            });
        if worker.is_err() {
            let _ = result.set(PreviewResult::Unavailable);
        }
        Self {
            path: path.to_owned(),
            profile,
            result,
        }
    }

    fn summary(&self) -> LoudnessCell {
        match self.result.get() {
            None => LoudnessCell::message(tr::bitstream_loudness_checking()),
            Some(PreviewResult::Measured(m)) => LoudnessCell::measured(*m),
            Some(PreviewResult::NotMeasured) => LoudnessCell::message(tr::bitstream_not_measured()),
            Some(PreviewResult::Unavailable) => {
                LoudnessCell::message(tr::bitstream_loudness_unavailable())
            }
        }
    }
}

pub(super) struct Leveling {
    request: u64,
    gain: Arc<AtomicU32>,
    scheduler: Scheduler,
    batches: batch::Batches,
    automatic: Option<Automatic>,
    current: Option<(Profile, State)>,
    // Keep this subscription across request changes until the new track's
    // independent identity probe has had a chance to join the existing job.
    upcoming: Option<(PathBuf, State)>,
    preview: Option<Preview>,
    pub(super) waiting: bool,
}

impl Default for Leveling {
    fn default() -> Self {
        Self {
            request: 0,
            gain: Arc::new(AtomicU32::new(1f32.to_bits())),
            scheduler: Scheduler::default(),
            batches: batch::Batches::default(),
            automatic: None,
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
        self.preview = None;
    }

    pub(super) fn reader(&self, mut reader: SceneQueueReader) -> SceneQueueReader {
        reader.track_gain = Some(self.gain.clone());
        reader
    }

    pub(super) fn shutdown(&mut self) {
        self.scheduler.shutdown();
    }

    fn start(
        &mut self,
        source: PlaybackSource,
        profile: &Profile,
        priority: Priority,
        cache: LoudnessCache,
    ) -> State {
        self.scheduler
            .submit(source, std::slice::from_ref(profile), priority, cache)
            .pop()
            .expect("one profile")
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
            None => tr::leveling_ready_next(),
            Some(State::Scanning(scan)) => {
                let frames = scan.progress.frames.load(Ordering::Relaxed);
                duration
                    .filter(|&n| n > 0)
                    .map_or_else(tr::leveling_measuring, |n| {
                        tr::leveling_measuring_percent((frames.saturating_mul(100) / n).min(99))
                    })
            }
            Some(State::Ready(report)) => {
                let m = report.measurement;
                let result = tr::leveling_result(format!("{:+.1}", m.gain_db()), m.summary());
                if let Some(error) = &report.warning {
                    format!("{result} · {}", tr::leveling_not_saved(error.as_str()))
                } else if report.cached {
                    format!("{result} · {}", tr::leveling_saved())
                } else {
                    result
                }
            }
            Some(State::Failed(message)) => tr::leveling_failed(message.as_str()),
        }
    }

    fn sidebar_summary(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        profile: Profile,
        playing: bool,
        cache: LoudnessCache,
    ) -> LoudnessCell {
        if let Some((active, state)) = &self.current
            && *active == profile
        {
            if playing {
                self.preview = None;
                return state.summary();
            }
            if let Some((next, state)) = &mut self.upcoming
                && next == path
                && self
                    .automatic
                    .as_ref()
                    .is_none_or(|plan| plan.profile == profile)
            {
                self.preview = None;
                state.poll();
                if matches!(state, State::Scanning(_)) {
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
                return state.summary();
            }
        }
        if self.scheduler.measuring(path, &profile) {
            self.preview = None;
            return LoudnessCell::message(tr::bitstream_loudness_measuring());
        }
        if self
            .preview
            .as_ref()
            .is_some_and(|p| p.path != path || p.profile != profile)
        {
            self.preview = None;
        }
        self.preview
            .get_or_insert_with(|| Preview::lookup(path, profile, cache, ctx))
            .summary()
    }
}

impl PlayerApp {
    pub(super) fn library_gain(&self) -> Option<String> {
        if self.preferences.volume_leveling == LevelingMode::Off {
            return None;
        }
        let (_, State::Ready(report)) = self.leveling.current.as_ref()? else {
            return None;
        };
        Some(tr::leveling_gain(format!(
            "{:+.1}",
            report.measurement.gain_db()
        )))
    }

    pub(super) fn loudness_cell(&mut self, ctx: &egui::Context) -> LoudnessCell {
        if self.shell.page == super::shell::Page::Stage
            && let Some(result) = self.apac_loudness(ctx)
        {
            return result;
        }
        if self.preferences.volume_leveling == LevelingMode::Off {
            return LoudnessCell::message("—".to_owned());
        }
        let label = match self.leveling.current.as_ref().map(|(_, state)| state) {
            Some(State::Ready(report)) => report.measurement.integrated(),
            Some(State::Scanning(_)) => tr::bitstream_loudness_measuring(),
            Some(State::Failed(_)) => tr::bitstream_loudness_failed(),
            None => "—".to_owned(),
        };
        LoudnessCell {
            label,
            hint: self.leveling_status(),
        }
    }

    fn apac_loudness(&mut self, ctx: &egui::Context) -> Option<LoudnessCell> {
        use crate::inspection::{InspectionReport, InspectionState};
        let Some(path) = self
            .inspected_path()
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
            let state = self.leveling.start(
                source,
                &profile,
                Priority::Current,
                self.library.loudness_cache(),
            );
            self.leveling.current = Some((profile, state));
        }
        if self.leveling.poll() {
            let probing = self
                .leveling
                .current
                .as_ref()
                .is_some_and(|(_, state)| state.probing());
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
        }
        self.leveling.waiting
    }

    /// Keep batch work and cancellation alive without an output device, even
    /// while the window is minimized or the live decoder is opening a file.
    pub(super) fn tick_leveling(&mut self, ctx: &egui::Context) {
        let playing = self.output.snapshot().is_playing();
        if self.preferences.volume_leveling == LevelingMode::Off
            || self.demo
            || self.cursor.as_ref().is_none_or(|c| c.playlist.is_none())
        {
            self.leveling.automatic = None;
            self.leveling.upcoming = None;
        } else if playing && self.leveling.request == self.decoder.request_id() {
            self.prepare_next_level();
        }
        self.tick_batches(ctx);
        if self.leveling.preview.as_ref().is_some_and(|preview| {
            self.leveling
                .scheduler
                .measuring(&preview.path, &preview.profile)
        }) {
            self.leveling.preview = None;
        }
        if self.leveling.scheduler.tick(
            playing,
            self.decoder.request_id(),
            self.output.snapshot().underruns(),
            &self.library.loudness_cache(),
        ) {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
    }

    fn prepare_next_level(&mut self) {
        let Some((profile, state)) = &self.leveling.current else {
            return;
        };
        if state.probing() {
            return;
        }
        let Some(list) = self.library.playing.as_ref() else {
            return;
        };
        let Some(cursor) = self
            .cursor
            .as_ref()
            .filter(|c| c.playlist == Some(list.summary.id))
        else {
            return;
        };
        let mode = self.effective_playback_mode();
        if self.leveling.automatic.as_ref().is_none_or(|plan| {
            !Arc::ptr_eq(&plan.list, list)
                || plan.request != self.leveling.request
                || plan.profile != *profile
                || plan.mode != mode
        }) {
            let next = match mode {
                PlaybackMode::Shuffle => self.shuffle_choice().map(|(id, _)| id),
                PlaybackMode::RepeatOne => None,
                _ => cursor.neighbor(list, true, mode == PlaybackMode::RepeatAll),
            };
            let anchor = cursor
                .neighbor(list, true, true)
                .and_then(|id| list.positions.get(&id).copied())
                .unwrap_or(0);
            let order = next
                .into_iter()
                .chain(
                    list.entries[anchor..]
                        .iter()
                        .chain(&list.entries[..anchor])
                        .map(|e| e.id)
                        .filter(|id| *id != cursor.entry.id && Some(*id) != next),
                )
                .collect();
            self.leveling.automatic = Some(Automatic {
                list: list.clone(),
                request: self.leveling.request,
                profile: profile.clone(),
                mode,
                next,
                order,
            });
            self.leveling.upcoming = None;
        }
        if let Some((_, state)) = &mut self.leveling.upcoming {
            state.poll();
            if matches!(state, State::Scanning(_)) {
                return;
            }
            self.leveling.upcoming = None;
        }
        let plan = self.leveling.automatic.as_mut().unwrap();
        while let Some(id) = plan.order.pop_front() {
            let Some(entry) = list.entry(id) else {
                continue;
            };
            if self
                .library
                .media_errors
                .get(&entry.media)
                .unwrap_or(&entry.error)
                .is_some()
            {
                continue;
            }
            let priority = if plan.next == Some(id) {
                Priority::Next
            } else {
                Priority::Background
            };
            let profile = plan.profile.clone();
            let path = entry.source.path();
            let state = self.leveling.start(
                PlaybackSource::Media(crate::media::MediaSource::new(path)),
                &profile,
                priority,
                self.library.loudness_cache(),
            );
            self.leveling.upcoming = Some((path.to_owned(), state));
            break;
        }
    }
}

struct Automatic {
    list: Arc<PlaylistSnapshot>,
    request: u64,
    profile: Profile,
    mode: PlaybackMode,
    next: Option<EntryId>,
    order: std::collections::VecDeque<EntryId>,
}

/// The three modes with their names, worded when drawn.
pub(super) fn modes() -> [(LevelingMode, String); 3] {
    [
        (LevelingMode::Off, tr::leveling_off()),
        (LevelingMode::Wait, tr::leveling_wait()),
        (LevelingMode::Fast, tr::leveling_fast()),
    ]
}

/// One mode's name.
pub(super) fn mode_label(mode: LevelingMode) -> String {
    modes()
        .into_iter()
        .find(|(value, _)| *value == mode)
        .map(|(_, name)| name)
        .unwrap_or_default()
}

impl PlayerApp {
    pub(super) fn leveling_status(&self) -> String {
        let duration = self
            .decoder
            .snapshot()
            .metrics()
            .and_then(crate::decoder::DecodeMetrics::duration_frames);
        self.leveling.status(duration)
    }

    fn leveling_route(&self) -> (String, String) {
        let settings = self.output.settings();
        match settings.mode.resolved() {
            SpatialBackendKind::WindowsSpatialAudio => {
                (tr::leveling_route_windows(), tr::leveling_route_objects())
            }
            SpatialBackendKind::SystemSpatial => {
                (tr::leveling_route_system(), tr::leveling_route_before())
            }
            _ => (
                tr::leveling_route_binaural(),
                if settings.headphones.ready() && !settings.headphones.bypassed {
                    tr::leveling_route_compensated()
                } else {
                    tr::leveling_route_facing()
                },
            ),
        }
    }

    pub(super) fn draw_leveling_settings(
        &mut self,
        ui: &mut egui::Ui,
        table: &mut super::settings_window::rows::Rows,
    ) {
        use super::settings_window::rows;
        use crate::theme;
        let row = table.row(ui, &tr::leveling_title());
        let [control, detail] = rows::split(ui, row);
        let mode = &mut self.preferences.volume_leveling;
        if rows::choices(ui, control, "normalization", mode, &modes(), true) {
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        }
        let note = match mode {
            LevelingMode::Off => tr::leveling_off_note(),
            LevelingMode::Wait => tr::leveling_wait_note(),
            LevelingMode::Fast => tr::leveling_fast_note(),
        };
        rows::text(ui, detail, &note, theme::TEXT_SECONDARY)
            .on_hover_text(tr::leveling_description());

        let reference = table.row(ui, &tr::leveling_reference());
        let [value, detail] = rows::split(ui, reference);
        let target = format!("−{:.0} LUFS", -TARGET);
        let headroom = format!("{} {:.0} dB", tr::leveling_headroom(), -CEILING);
        rows::text(ui, value, &format!("{target}  ·  {headroom}"), theme::TEXT)
            .on_hover_text(tr::leveling_target());
        rows::text(
            ui,
            detail,
            &format!(
                "{}  ·  {}",
                tr::leveling_limit(format!("{CEILING:.1}")),
                tr::leveling_boost(format!("{MAX_BOOST:.0}"))
            ),
            theme::TEXT_SECONDARY,
        );
        let enabled = *mode != LevelingMode::Off;
        let method = table.row(ui, &tr::leveling_measurement());
        let [value, detail] = rows::split(ui, method);
        let (route, note) = self.leveling_route();
        rows::text(ui, value, &route, theme::TEXT);
        rows::text(ui, detail, &note, theme::TEXT_SECONDARY);
        if !enabled {
            return;
        }

        self.draw_track_readings(ui);
    }

    fn draw_track_readings(&self, ui: &mut egui::Ui) {
        use super::settings_window::rows;
        use crate::theme;
        let strip = rows::band(ui, crate::ui_kit::NAV_CELL_HEIGHT);
        let [title, metrics] = rows::cut(ui, strip, rows::name_divider(strip) - strip.left());
        if let Some((_, State::Ready(report))) = &self.leveling.current {
            let m = report.measurement;
            let note = report
                .warning
                .as_deref()
                .map(tr::leveling_not_saved)
                .or_else(|| report.cached.then(tr::leveling_saved));
            let mut heading = title;
            if let Some(note) = note {
                heading = title.with_max_y(title.center().y);
                let saved = title.with_min_y(title.center().y);
                rows::text(
                    ui,
                    saved,
                    &note,
                    if report.warning.is_some() {
                        theme::WARNING
                    } else {
                        theme::LABEL
                    },
                );
            }
            rows::text(ui, heading, &tr::leveling_track(), theme::TEXT);
            for (i, (label, reading)) in [
                (tr::leveling_measured(), m.integrated()),
                (tr::leveling_peak(), m.true_peak()),
                (
                    tr::leveling_applied_gain(),
                    format!("{:+.1} dB", m.gain_db()),
                ),
            ]
            .iter()
            .enumerate()
            {
                let cell = rows::part(metrics, i, 3);
                if i == 2 {
                    ui.painter()
                        .rect_filled(cell.with_max_y(cell.bottom() - 1.), 0., theme::STAGE);
                }
                if i > 0 {
                    super::pages::vline(
                        ui.painter(),
                        cell.left(),
                        cell.top(),
                        cell.bottom(),
                        theme::RULE_SOFT,
                    );
                }
                let ink = if i == 2 {
                    theme::ACCENT_TEXT
                } else {
                    theme::TEXT
                };
                rows::text(ui, cell.with_max_y(cell.top() + 25.), label, theme::LABEL);
                let font = egui::FontId::monospace(if cell.width() >= 124. { 15. } else { 11.5 });
                super::shell::text(
                    ui.painter(),
                    egui::pos2(cell.left() + 10., cell.top() + 39.),
                    cell.width() - 16.,
                    reading,
                    font,
                    ink,
                );
                ui.interact(
                    cell.with_min_y(cell.top() + 25.),
                    ui.id().with(("loudness-reading", i)),
                    egui::Sense::hover(),
                )
                .on_hover_text(format!("{label}  {reading}"));
            }
        } else {
            rows::text(ui, title, &tr::leveling_track(), theme::LABEL);
            let ink = if matches!(self.leveling.current, Some((_, State::Failed(_)))) {
                theme::WARNING
            } else {
                theme::TEXT_SECONDARY
            };
            rows::text(ui, metrics, &self.leveling_status(), ink);
        }
    }
}

#[cfg(test)]
mod tests;
