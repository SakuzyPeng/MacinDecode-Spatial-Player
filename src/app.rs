use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Align, Align2, Color32, Layout, RichText, Stroke};
use serde::{Deserialize, Serialize};

use crate::backend::{
    OutputDeviceSelection, OutputPhase, OutputSettings, OutputSnapshot, OutputStreamConfig,
    SpatialBackendKind, SpatialOutputController, SpeakerLayout, SpeakerRenderer,
};
use crate::bitstream_ui::{self, BitstreamAction};
use crate::decoder::{
    DecodeMetrics, DecodePhase, DecoderController, DecoderSnapshot, PREBUFFER_MILLISECONDS,
    PlaybackSource,
};
use crate::i18n::{self, tr};
use crate::inspection::InspectionController;
use crate::library::{LibraryController, Mutation};
use crate::media::MediaSource;
use crate::model::SelectedSource;
use crate::playlist::{
    BrowseState, EntryId, PlaybackCursor, PlaybackMode, PlaylistId, SavedBrowse, SessionState,
};
use crate::playlist_ui;
use crate::preferences::{AppPreferences, DataDirectory};
#[cfg(video_export)]
mod export_window;
mod head_puck;
#[cfg(macinrender_output)]
mod leveling;
pub(crate) mod library_grid;
mod library_integration;
pub(crate) mod listener_view;
mod lyric_ui;
pub(crate) mod meter_paint;
mod mount;
mod room_settings;
pub(crate) use room_settings::RoomMatrixUiState;
mod diagnostics;
pub(crate) mod dialog;
mod edit_dialog;
pub(crate) mod pages;
pub(crate) mod panel;
mod queue;
pub(crate) use pages::{files, layout_text};
pub(crate) use stage_page::{PANE_INSET, pane_band, pane_copy};
mod settings_window;
pub(crate) use settings_window::{form as settings_form, rows as settings_rows};
mod shell;
mod shortcuts_page;
mod stage_page;
#[cfg(spatial_output)]
mod system_media;
mod transport;
#[cfg(macinrender_output)]
pub(crate) use settings_window::ActiveEngine;
mod visual_settings;
use crate::scene3d;
use crate::shortcuts::{Action, Shortcuts};
use crate::theme;
use crate::ui_kit;
use crate::ui_kit::menu;

/// The meter bank on the stage page (design A's right column). The exported
/// video composes its own bank at `meter_paint::BANK_WIDTH`.
pub(super) const STAGE_BANK_WIDTH: f32 = 196.0;
/// Padding around each label of the scene toolbar's view tool groups.
const CAMERA_TOOL_PADDING: f32 = 12.0;

#[allow(
    clippy::struct_excessive_bools,
    reason = "independent UI toggles and pointer interaction flags are not one state machine"
)]
pub struct PlayerApp {
    #[cfg(spatial_output)]
    system_media: Option<system_media::SystemMedia>,
    lyrics: lyric_ui::PlayerLyrics,
    #[cfg(posebridge_input)]
    bridge_ui: crate::posebridge::ui::Panel,
    #[cfg(video_export)]
    export_window: Option<export_window::Window>,
    pub smoke: Option<crate::install_check::WindowSmoke>,
    about: crate::licenses::Page,
    sofa: crate::file_catalog::Catalog,
    hptf: crate::file_catalog::Catalog,
    skins: crate::skin_library::Catalog,
    library: LibraryController,
    browse: BrowseState,
    cursor: Option<PlaybackCursor>,
    playlist_ui: playlist_ui::State,
    shell: shell::Shell,
    covers: crate::cover_textures::CoverTextures,
    board: mount::Board,
    file_picker: Option<library_integration::FilePick>,
    /// The last library folder asked for, for the merge offer.
    folder_request: Option<PathBuf>,
    inspection_media: Option<MediaSource>,
    preferences: AppPreferences,
    preferences_observed: AppPreferences,
    preferences_dirty_at: Option<Instant>,
    browse_observed: SavedBrowse,
    browse_dirty_at: Option<Instant>,
    last_session_save: Instant,
    last_saved_intent: bool,
    checkpoint: SessionState,
    resume: Option<SessionState>,
    automatic_candidate: bool,
    failed_candidates: std::collections::HashSet<EntryId>,
    marked_failure_key: Option<(u64, u64)>,
    media_source: Option<MediaSource>,
    inspection: InspectionController,
    decoder: DecoderController,
    decoder_revision: u64,
    output: SpatialOutputController,
    output_revision: u64,
    backend: SpatialBackendKind,
    status: StatusLine,
    /// Since when the status has been a notice.
    notice_since: Option<Instant>,
    timeline_preview: f32,
    timeline_dragging: bool,
    playback_restore_pending: bool,
    playback_intent: bool,
    /// Whether the built-in demo is what is playing.
    ///
    /// It is deliberately not a library entry and not a playback cursor: it has
    /// no path, so a cursor for it would be a file that had gone missing to
    /// every part of the library that looks at one.
    demo: bool,
    /// Demo transport has no playlist whose playback mode it could own.
    demo_playback_mode: PlaybackMode,
    playback_mode: PlaybackMode,
    shuffle_history: Vec<EntryId>,
    shuffle_state: u64,
    automatic_reconfigure_guard: Option<(u64, u64)>,
    waiting_for_device: Option<DeviceWait>,
    volume: f32,
    muted: bool,
    /// Until when the volume button shows the number a key has set.
    volume_shown: Option<f64>,
    /// Until when the queue's button says that a menu has added songs.
    queue_added: Option<queue::Added>,
    #[cfg(macinrender_output)]
    leveling: leveling::Leveling,
    bitstream_details_open: bool,
    pending_output_change: Option<OutputSettings>,
    audio_settings_error: Option<String>,
    sofa_picker: Option<Pin<Box<dyn Future<Output = Option<rfd::FileHandle>>>>>,
    hptf_picker: Option<Pin<Box<dyn Future<Output = Option<rfd::FileHandle>>>>>,
    room_picker: Option<room_settings::RoomPicker>,
    rooms: room_settings::RoomFolder,
    room_geometry: room_settings::RoomGeometrySlot,
    /// Draw the room renderer's room when it forms the headphone feed.
    room_view_enabled: bool,
    /// The switch between the panner's box and the room view, on its own clock.
    room_switch: scene3d::switch::RoomSwitch,
    /// Screen edits not yet applied; `None` when the page shows the settings.
    room_screen_draft: Option<crate::backend::ScreenSettings>,
    room_levels_draft: Option<crate::backend::RoomLevels>,
    /// The drawn profile, read once per path and design rate: both ears', or
    /// the left one's while the ears are separate.
    hptf_drawing: Option<HptfDrawing>,
    /// The right ear's, while the ears are separate.
    hptf_drawing_right: Option<HptfDrawing>,
    /// Which ear the profile list chooses for while the ears are separate.
    hptf_ear: Ear,
    /// For each file the running import brings in, the ears it is for. Empty
    /// sends every file to the ear the list chooses for, which is what the
    /// file picker wants; a save that writes one file per ear says which.
    hptf_targets: Vec<Vec<Ear>>,
    /// The profile under the pointer, cached the same way so that sweeping the
    /// folder re-reads a file only when the row changes.
    hptf_ghost: Option<HptfDrawing>,
    /// Holds a saved profile's staging directory while the catalog imports out
    /// of it. Its presence is also what marks that import as a save, so the
    /// knobs come off in the same settings change that selects the new file.
    hptf_saving: Option<tempfile::TempDir>,
    /// The row each managed folder's list was last scrolled to.
    ///
    /// A bounded list can hold the selected file off screen, and the moment
    /// that matters most is a selection that moves without a click on its row
    /// — the import behind Save as profile… picks the new file itself.
    /// Remembering what was last brought into view makes the scroll a one-shot:
    /// it fires when the selection moves and leaves the list alone afterwards,
    /// so it never fights a hand on the wheel.
    sofa_shown: Option<PathBuf>,
    hptf_shown: Option<PathBuf>,
    settings_section: settings_window::SettingsSection,
    /// What the settings page's search field holds.
    settings_query: String,
    /// The shortcut that waits for its new key.
    key_change: shortcuts_page::KeyChange,
    head_camera: ui_kit::HeadCamera,
    listener_view: listener_view::ListenerView,
    sofa_filter: String,
    hptf_filter: String,
    skin_picker: Option<Pin<Box<dyn Future<Output = Option<rfd::FileHandle>>>>>,
    camera: scene3d::camera::Camera,
    /// Whether source channel names and dynamic-object numbers appear on each face.
    object_numbers_visible: bool,
    /// Whether the measured loudness channels are drawn. Measurement always
    /// runs on the audio side; this decides only what the picture carries.
    object_loudness_visible: bool,
    /// Whether sustained silence dims objects, independently of loudness display.
    fade_silent_objects: bool,
    /// Whether the meter bank occupies a strip to the right of the scene.
    meter_bank_open: bool,
    meter_grid: MeterGrid,
    /// Which quantity that strip reads out.
    meter_readout: MeterReadout,
    /// Meter ballistics, the one part of the loudness picture that depends on
    /// time rather than on the current frame.
    object_meters: ObjectMeters,
    /// The listener's chosen posture in the ordinary object scene.
    listener_seated: bool,
    /// The scene viewport's aspect ratio as last drawn, which the view
    /// presets in the toolbar fit the room to.
    scene_aspect: f32,
    /// Reused across frames so rebuilding the scene does not reallocate.
    scene_mesh: scene3d::mesh::MeshBuilder,
    /// The playback bar thumbnail's own mesh, so it never rebuilds the stage's.
    thumbnail_mesh: scene3d::mesh::MeshBuilder,
    /// False when eframe is not on the wgpu backend. The stage then draws
    /// nothing at all but its frame, which is why it is checked rather than
    /// assumed.
    scene_renderer_ready: bool,
    /// Set by [`eframe::App::ui`] and taken by [`eframe::App::logic`] to choose
    /// the visible or hidden playback polling cadence without duplicating
    /// eframe's viewport visibility rules.
    stage_drawn: bool,
}

const OUTPUT_DEVICE_STORAGE_KEY: &str = "preferred-output-device-v1";
const OUTPUT_SETTINGS_STORAGE_KEY: &str = "spatial-output-settings-v1";
const SCENE_CAMERA_STORAGE_KEY: &str = "scene-camera-v1";

struct DialogWake(egui::Context);
impl Wake for DialogWake {
    fn wake(self: Arc<Self>) {
        self.0.request_repaint();
    }
}

/// Visible dynamic-object numbers describe the fixed scene slots, not Core's
/// lifetime-stable element IDs. LFE owns zero separately, so the dynamic range
/// remains 1..=20 whether or not the presentation carries LFE.
fn object_display_number(slot: usize) -> u64 {
    u64::try_from(slot.saturating_add(1)).unwrap_or(u64::MAX)
}

/// Keep the last presented row count across seeks and changes of track.
/// Meter readings still reset whenever the source or selected view changes.
#[derive(Default)]
struct MeterGrid {
    request: u64,
    speakers: Option<SpeakerLayout>,
    count: usize,
}

impl MeterGrid {
    fn rows(&self, frame: Option<&crate::scene_view::SceneViewFrame>) -> usize {
        frame.map_or(self.count, |f| {
            f.objects().len() + usize::from(f.hidden_objects() > 0)
        })
    }
}

/// Per-slot meter ballistics over the mirror's energy bins.
///
/// The mirror stores energy rather than a meter reading on purpose, so the
/// ballistics live here, on the side that knows how much wall time has passed
/// since it last drew. That is also what makes the meter fall when the audio
/// stops: `SceneViewMirror::write` holds its last frame when a publication
/// carries no objects, so a decaying value stored there would freeze at
/// whatever it last was, while a value chased from here keeps releasing.
#[derive(Debug, Clone, Default)]
pub(crate) struct ObjectMeters {
    /// Linear level per slot, after attack and release.
    level: [f32; crate::scene_view::METER_SLOTS],
    /// The momentary loudness of the same slot as a linear RMS: the whole
    /// 400 ms ring, with no ballistics at all.
    ///
    /// Ballistics are a feel, and BS.1770's momentary loudness is a
    /// measurement — putting an attack and a release on it would make it a
    /// different quantity that merely resembled the standard's. The bank draws
    /// this one exactly as measured and lets the fast meter above be the one
    /// that moves.
    momentary: [f32; crate::scene_view::METER_SLOTS],
    /// How long each measured window has contained only zero PCM samples, in
    /// seconds. Reset to zero the instant a level comes back, because coming
    /// back is what the view exists to show: only the disappearance is allowed
    /// to take time.
    silent_for: [[f32; crate::scene_view::METER_SLOTS]; 2],
    /// Peak markers for both readings, kept in step whichever one is on screen
    /// so that switching the bank's unit does not make a marker lurch.
    peaks: [[PeakHold; crate::scene_view::METER_SLOTS]; 2],
    /// Seconds of clip indication still owed to each slot.
    clip_held: [f32; crate::scene_view::METER_SLOTS],
    lfe_elements: [Option<u64>; 2],
    /// The playback these levels belong to. A superseded one starts silent
    /// rather than releasing from the previous stream's last reading.
    key: Option<crate::decoder::PlaybackKey>,
    last_advanced: Option<Instant>,
}

/// The shared measurement selection for the scene and meter bank.
///
/// Both are measured from the same K-weighted energy the mirror carries; they
/// differ in how much of it they take, and that is not a detail. The fast meter
/// answers "is this object making a sound right now", the momentary one answers
/// "how loud is it, by the standard's definition" — and the second question has
/// an answer that other tools can be held to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MeterReadout {
    /// The `METER_WINDOW_MILLISECONDS` meter with attack and release, the same
    /// reading the scene draws. Reported as dBFS.
    #[default]
    Fast,
    /// BS.1770 momentary loudness: the whole 400 ms window, unballistic.
    /// Reported as LUFS-M.
    Momentary,
}

impl MeterReadout {
    /// The unit this reads in, which is also the button's whole label.
    pub(crate) const fn unit(self) -> &'static str {
        match self {
            Self::Fast => "dBFS",
            Self::Momentary => "LUFS-M",
        }
    }
    fn description(self) -> String {
        match self {
            Self::Fast => tr::bank_fast(),
            Self::Momentary => tr::bank_momentary(),
        }
    }
    const fn other(self) -> Self {
        match self {
            Self::Fast => Self::Momentary,
            Self::Momentary => Self::Fast,
        }
    }
    /// Index into `ObjectMeters::peaks`.
    const fn lane(self) -> usize {
        match self {
            Self::Fast => 0,
            Self::Momentary => 1,
        }
    }
    /// The decibel offset from a K-weighted mean square to this unit.
    ///
    /// BS.1770-4 defines loudness as `-0.691 + 10*log10(mean square)`; the
    /// fast dBFS reading is the same mean square without that offset. Naming
    /// the difference here is what keeps the two columns from being quietly
    /// the same number under two labels.
    const fn offset_decibels(self) -> f32 {
        match self {
            Self::Fast => 0.0,
            Self::Momentary => -0.691,
        }
    }
}

/// A meter's peak marker: hold it still, then let it fall.
#[derive(Debug, Clone, Copy, Default)]
struct PeakHold {
    level: f32,
    held_for: f32,
}

impl PeakHold {
    /// Take a new reading `elapsed` seconds after the last one.
    fn advance(&mut self, level: f32, elapsed: f32) {
        if level >= self.level {
            self.level = level;
            self.held_for = 0.0;
            return;
        }
        self.held_for += elapsed;
        // Only the part of this step that lands past the hold counts as fall
        // time. Charging the whole step would make the first frame after a long
        // hold drop the marker by the length of the hold.
        let falling = (self.held_for - scene3d::params::PEAK_HOLD_SECONDS).min(elapsed);
        if falling <= 0.0 {
            return;
        }
        // A fixed number of decibels per second, so the slide looks the same
        // wherever on the scale it starts. Never below the live level, which
        // would put the marker inside the bar it is supposed to lead.
        let fall = 10.0_f32.powf(-scene3d::params::PEAK_FALL_DECIBELS_PER_SECOND * falling / 20.0);
        self.level = (self.level * fall).max(level);
    }
}

impl ObjectMeters {
    /// Start over with the next frame, which shows other things.
    pub(crate) fn forget(&mut self) {
        self.key = None;
    }

    /// Chase each slot's recent mean square, then hand back the levels.
    pub(crate) fn advance(
        &mut self,
        frame: &crate::scene_view::SceneViewFrame,
        key: crate::decoder::PlaybackKey,
        sample_rate: u32,
        now: Instant,
    ) {
        if self.key != Some(key) {
            self.level = [0.0; crate::scene_view::METER_SLOTS];
            self.momentary = [0.0; crate::scene_view::METER_SLOTS];
            // A fresh playback starts fully present rather than inheriting the
            // previous stream's silence: nothing has been measured yet, and
            // "not measured" is not "quiet".
            self.silent_for = [[0.0; crate::scene_view::METER_SLOTS]; 2];
            // Peaks and clips are statements about audio that was played. None
            // of it belongs to the stream that starts here.
            self.peaks = [[PeakHold::default(); crate::scene_view::METER_SLOTS]; 2];
            self.clip_held = [0.0; crate::scene_view::METER_SLOTS];
            self.key = Some(key);
            self.last_advanced = None;
        }
        let elapsed = self
            .last_advanced
            .map_or(0.0, |last| now.duration_since(last).as_secs_f32());
        self.last_advanced = Some(now);

        let mut lfe_elements = [None; 2];
        for (slot, lfe) in lfe_elements.iter_mut().zip(frame.lfes()) {
            *slot = Some(lfe.element_id);
        }
        for (index, lfe_element) in lfe_elements.into_iter().enumerate() {
            if self.lfe_elements[index] == lfe_element {
                continue;
            }
            let slot = crate::scene_view::LFE_METER_SLOT + index;
            self.level[slot] = 0.0;
            self.momentary[slot] = 0.0;
            for timers in &mut self.silent_for {
                timers[slot] = 0.0;
            }
            self.clip_held[slot] = 0.0;
            for peaks in &mut self.peaks {
                peaks[slot] = PeakHold::default();
            }
            self.lfe_elements[index] = lfe_element;
        }

        let window = window_frames(sample_rate);
        let momentary_window = momentary_window_frames(sample_rate);
        for slot in 0..crate::scene_view::METER_SLOTS {
            // No audio measured yet is not the same as silence: leave the
            // meter where it is rather than releasing from a reading that was
            // never taken.
            let mut level = self.level[slot];
            let fast_window = frame.window_energy(slot, window);
            let target = root_mean_square(fast_window).unwrap_or(level);
            let tau = if target > level {
                scene3d::params::METER_ATTACK_MILLISECONDS
            } else {
                scene3d::params::METER_RELEASE_MILLISECONDS
            };
            // The same one-pole form the head tracker eases with.
            let alpha = 1.0 - (-elapsed * 1000.0 / tau).exp();
            level += (target - level) * alpha.clamp(0.0, 1.0);
            if fast_window.frames > 0
                && target == 0.0
                && fast_window.peak == 0.0
                && level < scene3d::params::METER_FLOOR_GAIN
            {
                level = 0.0;
            }
            self.level[slot] = level;

            // The momentary reading takes the whole ring and no ballistics, so
            // "not measured yet" is the only state it has to hold through.
            let long_window = frame.window_energy(slot, momentary_window);
            if let Some(momentary) = root_mean_square(long_window) {
                self.momentary[slot] = momentary;
            }
            let momentary = self.momentary[slot];
            for (lane, measured) in [fast_window, long_window].into_iter().enumerate() {
                if measured.peak > 0.0 {
                    self.silent_for[lane][slot] = 0.0;
                } else if measured.frames > 0 {
                    self.silent_for[lane][slot] += elapsed;
                }
            }
            self.peaks[MeterReadout::Fast.lane()][slot].advance(level, elapsed);
            self.peaks[MeterReadout::Momentary.lane()][slot].advance(momentary, elapsed);

            // Clipping is about the samples the renderer was handed, not about
            // how loud they sounded, so it reads the unweighted peak and keeps
            // a clock of its own.
            if frame.sample_peak(slot) >= 1.0 {
                self.clip_held[slot] = scene3d::params::CLIP_HOLD_SECONDS;
            } else {
                self.clip_held[slot] = (self.clip_held[slot] - elapsed).max(0.0);
            }
        }
    }

    /// What the bank should draw for `slot`: the reading, its peak marker and
    /// whether the object clipped recently.
    pub(crate) fn bank_row(&self, slot: usize, readout: MeterReadout) -> (f32, f32, bool) {
        let level = self.levels(readout)[slot];
        (
            level,
            self.peaks[readout.lane()][slot].level,
            self.clip_held[slot] > 0.0,
        )
    }

    /// Linear level per slot, as the meter currently reads it.
    pub(crate) const fn levels(
        &self,
        readout: MeterReadout,
    ) -> &[f32; crate::scene_view::METER_SLOTS] {
        match readout {
            MeterReadout::Fast => &self.level,
            MeterReadout::Momentary => &self.momentary,
        }
    }

    /// How present each slot should be drawn, `1.0` fully and `0.0` faded out.
    ///
    /// One number with two readings, because the nameplate and the object want
    /// different floors from the same fade: the plate takes it as an opacity
    /// and so disappears, while the cube uses it to recede toward the stage and
    /// stops at [`scene3d::params::SILENT_PRESENCE_FLOOR`].
    fn presence(&self, slot: usize, readout: MeterReadout) -> f32 {
        let Some(silent_for) = self.silent_for[readout.lane()].get(slot) else {
            return 1.0;
        };
        // Expressed as time remaining rather than as the fraction elapsed. The
        // two are equivalent, but this one lands on exactly zero at the end of
        // the fade — both sides of the subtraction round the same way — where
        // the elapsed form leaves a sliver of presence behind and an object
        // that is invisible but still counted as present.
        let remaining = (scene3d::params::SILENCE_HOLD_SECONDS
            + scene3d::params::SILENCE_FADE_SECONDS)
            - silent_for;
        (remaining / scene3d::params::SILENCE_FADE_SECONDS).clamp(0.0, 1.0)
    }

    /// Presence as the scene should draw it, given the fade switch.
    ///
    /// With the fade off every object is fully present, but the clock
    /// underneath keeps running: the switch decides what is *drawn*, never what
    /// is measured, so turning it back on shows the state the objects are
    /// actually in instead of restarting every hold from zero. It is also
    /// deliberately blind to whether the loudness readout is on — that is a
    /// third, independent switch, and an object worth hiding is worth hiding
    /// whether or not its level is being printed.
    pub(crate) fn drawn_presence(&self, slot: usize, fading: bool, readout: MeterReadout) -> f32 {
        if fading {
            self.presence(slot, readout)
        } else {
            1.0
        }
    }

    /// Slots that have faded out completely.
    fn faded_out(&self, objects: usize, readout: MeterReadout) -> usize {
        (0..objects.min(crate::scene_view::MAX_VIEW_OBJECTS))
            .filter(|slot| self.presence(*slot, readout) <= 0.0)
            .count()
    }
}

/// Where a level sits on the nameplate strip, on the footprint's decibel scale
/// so the two readings of the same object agree.
fn loudness_fraction(loudness: f32) -> f32 {
    let quiet =
        (loudness.max(0.0).log10() / scene3d::params::METER_FLOOR_GAIN.log10()).clamp(0.0, 1.0);
    1.0 - quiet
}

/// What a meter row says when the pointer rests on it: the things the row draws
/// as marks rather than as numbers.
fn meter_row_tooltip(
    label: &str,
    object: &crate::scene_view::ObjectView,
    peak: f32,
    clipped: bool,
    readout: MeterReadout,
) -> String {
    let (peak_sign, peak_magnitude) =
        decibel_cells((peak > 0.0).then(|| readout_decibels(peak, readout)));
    let (gain_sign, gain_magnitude) = decibel_cells(
        (object.gain > 0.0).then(|| readout_decibels(object.gain, MeterReadout::Fast)),
    );
    let heading = if object.channel_label.is_some() {
        tr::bank_row_channel(object.element_id, label)
    } else {
        tr::bank_row_object(object.element_id, label)
    };
    let levels = tr::bank_row_levels(
        format!("{}{gain_magnitude}", gain_sign.trim()),
        format!("{}{peak_magnitude}", peak_sign.trim()),
        readout.unit(),
    );
    if clipped {
        format!("{heading}\n{levels}\n{}", tr::bank_row_clipped())
    } else {
        format!("{heading}\n{levels}")
    }
}

/// A linear level in decibels, on the unit `readout` reads in.
fn readout_decibels(level: f32, readout: MeterReadout) -> f32 {
    20.0f32.mul_add(level.max(0.0).log10(), readout.offset_decibels())
}

/// The two cells a decibel readout occupies: a sign and a magnitude.
///
/// `None` represents a zero level (−∞). The nameplate and
/// the meter bank both lay the result out the same way — the sign owns one
/// cell, the magnitude is right-aligned against the last — so the same level
/// reads character for character the same in both places, and a reader
/// comparing the two is comparing values rather than typography.
fn decibel_cells(decibels: Option<f32>) -> (&'static str, String) {
    match decibels {
        None => ("−", "∞".to_owned()),
        // Just under zero is still zero once rounded, and "−0.0" reads as a
        // fault rather than as full scale.
        Some(value) if value > -0.05 => (" ", format!("{:.1}", value.abs())),
        Some(value) => ("−", format!("{:.1}", value.abs())),
    }
}

/// A nameplate's opacity: the dim it rests at, scaled by how present it is.
///
/// Two statements, deliberately kept apart. Dropping to
/// [`NAMEPLATE_SILENT_ALPHA`](scene3d::params::NAMEPLATE_SILENT_ALPHA) says
/// "this readout has nothing left to report", and happens the moment the level
/// crosses the floor — the same instant the digits themselves turn to `-∞`.
/// Presence then says how long that has been true, and takes the plate the rest
/// of the way: to nothing while the fade is switched on, or no further than the
/// dim while it is off.
fn plate_alpha(silent: bool, presence: f32) -> f32 {
    let rest = if silent {
        scene3d::params::NAMEPLATE_SILENT_ALPHA
    } else {
        1.0
    };
    rest * presence.clamp(0.0, 1.0)
}

/// A theme colour at a given opacity.
fn fade(colour: Color32, alpha: f32) -> Color32 {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "alpha is clamped to 0..=1 before scaling into a u8"
    )]
    let alpha = (alpha.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    Color32::from_rgba_unmultiplied(colour.r(), colour.g(), colour.b(), alpha)
}

/// Frames the fast meter averages before the ballistics see them.
/// A mean square from the mirror as a linear RMS, or `None` when the window
/// carried no audio at all — which is not the same as measuring silence.
fn root_mean_square(energy: crate::scene_view::ObjectEnergy) -> Option<f32> {
    if energy.frames == 0 {
        return None;
    }
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a mean square is a display value; f32 carries it well past the meter scale"
    )]
    let rms = energy.mean_square().sqrt() as f32;
    Some(rms)
}

/// The BS.1770 momentary window in frames, which is the mirror's whole ring.
///
/// Derived from the ring rather than restated as milliseconds: the ring was
/// sized to be exactly this window, and a second definition of the same 400 ms
/// is a second thing to keep in step.
fn momentary_window_frames(sample_rate: u32) -> u32 {
    let bins = u32::try_from(crate::scene_view::LOUDNESS_BINS).unwrap_or(u32::MAX);
    crate::scene_view::loudness_bin_frames(sample_rate).saturating_mul(bins)
}

fn window_frames(sample_rate: u32) -> u32 {
    (u64::from(sample_rate) * u64::from(scene3d::params::METER_WINDOW_MILLISECONDS) / 1000)
        .try_into()
        .unwrap_or(u32::MAX)
        .max(1)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputSyncAction {
    Configure,
    Preserve,
    Reset,
    Suspend,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlaylistStep {
    Previous,
    Next,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeviceResume {
    Queued,
    Seek,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DeviceWait {
    resume: DeviceResume,
    request_id: u64,
    playback_epoch: u64,
    frame: u64,
    scene: Option<crate::decoder::SceneSignature>,
}

impl DeviceWait {
    const fn belongs_to(&self, request_id: u64, playback_epoch: u64) -> bool {
        self.request_id == request_id && self.playback_epoch == playback_epoch
    }
}

const fn output_sync_action(
    decode_phase: DecodePhase,
    configured_for_playback: bool,
) -> OutputSyncAction {
    match (decode_phase, configured_for_playback) {
        (DecodePhase::Opening, _) => OutputSyncAction::Suspend,
        (DecodePhase::Ready | DecodePhase::EndOfStream, false) => OutputSyncAction::Configure,
        (
            DecodePhase::Seeking
            | DecodePhase::Buffering
            | DecodePhase::Ready
            | DecodePhase::EndOfStream,
            true,
        )
        | (DecodePhase::Seeking | DecodePhase::Buffering, false) => OutputSyncAction::Preserve,
        _ => OutputSyncAction::Reset,
    }
}

fn take_playback_restore(pending: &mut bool, playback_intent: bool) -> Option<bool> {
    std::mem::take(pending).then_some(playback_intent)
}

fn shuffle_seed() -> u64 {
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            duration.as_secs() ^ u64::from(duration.subsec_nanos())
        });
    if seed == 0 {
        0x9E37_79B9_7F4A_7C15
    } else {
        seed
    }
}

fn shuffled_source_index(
    selected_source: Option<usize>,
    item_count: usize,
    state: &mut u64,
) -> Option<usize> {
    let selected = selected_source.filter(|index| *index < item_count)?;
    let candidate_count = item_count.checked_sub(1)?;
    if candidate_count == 0 {
        return None;
    }

    let mut value = if *state == 0 {
        0x9E37_79B9_7F4A_7C15
    } else {
        *state
    };
    value ^= value << 13;
    value ^= value >> 7;
    value ^= value << 17;
    *state = value;

    let candidate_count = u64::try_from(candidate_count).unwrap_or(u64::MAX);
    let candidate = usize::try_from(value % candidate_count).unwrap_or(0);
    Some(if candidate >= selected {
        candidate + 1
    } else {
        candidate
    })
}

fn should_handle_completed_item(
    output_phase: OutputPhase,
    playback_intent: bool,
    output_matches_decoder: bool,
) -> bool {
    output_phase == OutputPhase::Ended && playback_intent && output_matches_decoder
}

/// How soon the next pass has to run, given what the output is doing.
///
/// This is not only a smoothness knob. While the window is minimized or hidden,
/// eframe runs no egui pass at all and drives [`eframe::App::logic`] instead, so
/// what this returns is the only thing keeping a backgrounded player moving
/// through its playlist — nothing else asks for the pass that would notice the
/// current item ended.
const fn output_repaint_delay(
    phase: OutputPhase,
    playback_intent: bool,
    showing: bool,
) -> Option<Duration> {
    match phase {
        // Objects move while playing, and the stage now shows them, so the
        // repaint has to keep up with motion rather than with a text label:
        // 50 ms was invisible under a phase message and is a visible stutter
        // under a travelling object.
        OutputPhase::Playing if showing => Some(Duration::from_millis(16)),
        // Motion only needs a frame rate when there is a frame. Hidden, the
        // tick exists solely to keep playback correct, and everything that
        // depends on it — errors, device recovery, the seek index landing — is
        // event-driven and none the worse for a quarter of a second.
        OutputPhase::Playing => Some(Duration::from_millis(250)),
        OutputPhase::Initializing => Some(Duration::from_millis(50)),
        // The item finished and the next one is still being opened. Poll until
        // the hand-off lands, rather than leaving a second of silence between
        // tracks. Deliberately not conditioned on `showing`: the hand-off is
        // exactly what has to stay prompt when nobody is watching. This is
        // self-limiting anyway — completing it leaves `Ended`, and reaching the
        // end of the playlist clears the intent.
        OutputPhase::Ended if playback_intent => Some(Duration::from_millis(20)),
        _ => None,
    }
}

fn advance_scene_preview(
    output: &mut SpatialOutputController,
    playing: bool,
    context: &egui::Context,
    now: Instant,
) {
    let previous_revision = output.revision();
    output.advance_preview(playing, now);
    // Recovery is checked before preview advancement. At decoded EOS there is
    // no decoder poll left to wake the next pass, and Failed has no playback
    // repaint cadence. Schedule one pass for a newly reported failure, without
    // keeping a latched/unrecoverable error repainting indefinitely.
    if output.revision() != previous_revision && output.snapshot().phase() == OutputPhase::Failed {
        context.request_repaint();
    }
}

fn cancel_output_change_after_decode_failure(
    output: &mut SpatialOutputController,
    pending: &mut Option<OutputSettings>,
) -> bool {
    let previous = pending.take();
    let interrupted = previous.is_some() || output.settings_pending();
    output.pause();
    output.reset();
    let _ = output.take_settings_result();
    if let Some(previous) = previous {
        output.install_settings(previous);
    }
    interrupted
}

const fn should_replay_current_on_completion(mode: PlaybackMode, item_count: usize) -> bool {
    match mode {
        PlaybackMode::RepeatOne => true,
        PlaybackMode::RepeatAll => item_count == 1,
        PlaybackMode::Sequential | PlaybackMode::Shuffle => false,
    }
}

impl PlayerApp {
    pub fn new(
        creation_context: &eframe::CreationContext<'_>,
        directory: Arc<DataDirectory>,
    ) -> Self {
        theme::install(&creation_context.egui_ctx);
        let scene_renderer_ready = creation_context
            .wgpu_render_state
            .as_ref()
            .is_some_and(scene3d::gpu::SceneRenderer::install);
        Self::from_storage(
            &creation_context.egui_ctx,
            creation_context.storage,
            scene_renderer_ready,
            directory,
        )
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one construction site naming every field is what keeps a new one from being forgotten"
    )]
    fn from_storage(
        context: &egui::Context,
        storage: Option<&dyn eframe::Storage>,
        scene_renderer_ready: bool,
        directory: Arc<DataDirectory>,
    ) -> Self {
        let preferred_device = storage
            .and_then(|storage| eframe::get_value(storage, OUTPUT_DEVICE_STORAGE_KEY))
            .unwrap_or_default();
        let output = SpatialOutputController::new();
        let settings = storage
            .and_then(|storage| {
                eframe::get_value::<OutputSettings>(storage, OUTPUT_SETTINGS_STORAGE_KEY)
            })
            .unwrap_or_else(|| OutputSettings {
                native_device: preferred_device,
                ..Default::default()
            });
        // A view angle is something the user worked to find; losing it on every
        // restart is a small tax on the whole point of a free camera.
        let camera = storage
            .and_then(|storage| eframe::get_value(storage, SCENE_CAMERA_STORAGE_KEY))
            .map_or_else(
                scene3d::camera::Camera::default,
                scene3d::camera::Camera::from_state,
            );
        let mut preferences = AppPreferences {
            output: settings.validated(),
            camera: camera.state(),
            ..Default::default()
        };
        let sofa = crate::file_catalog::Catalog::new(
            crate::file_catalog::SOFA,
            directory.path.join(crate::file_catalog::SOFA.slug),
        );
        let hptf = crate::file_catalog::Catalog::new(
            crate::file_catalog::HPTF,
            directory.path.join(crate::file_catalog::HPTF.slug),
        );
        let skins = crate::skin_library::Catalog::new(directory.path.join("skins"));
        let rooms = room_settings::RoomFolder::new(
            directory.path.join(crate::room_package::storage::DIRECTORY),
        );
        // Keep the library's recovery defaults independent of this early read.
        let (language, shortcuts) = crate::preferences::startup_controls(&directory.path);
        let covers = crate::cover_textures::CoverTextures::new(
            directory.path.join("covers"),
            context.clone(),
        );
        let library = LibraryController::new(directory, preferences.clone(), context.clone());
        preferences.language = language;
        preferences.shortcuts = shortcuts;
        crate::i18n::set_language(language.resolve());
        Self {
            #[cfg(spatial_output)]
            system_media: None,
            library,
            #[cfg(video_export)]
            export_window: None,
            smoke: None,
            about: crate::licenses::Page::default(),
            sofa,
            hptf,
            skins,
            browse: BrowseState::default(),
            cursor: None,
            playlist_ui: playlist_ui::State::default(),
            shell: shell::Shell::default(),
            covers,
            board: mount::Board::default(),
            file_picker: None,
            folder_request: None,
            inspection_media: None,
            preferences_observed: preferences.clone(),
            preferences,
            preferences_dirty_at: None,
            browse_observed: SavedBrowse::default(),
            browse_dirty_at: None,
            last_session_save: Instant::now(),
            last_saved_intent: false,
            checkpoint: SessionState::default(),
            resume: None,
            automatic_candidate: false,
            failed_candidates: std::collections::HashSet::new(),
            marked_failure_key: None,
            media_source: None,
            inspection: InspectionController::new(),
            decoder: DecoderController::new(),
            decoder_revision: 0,
            output,
            output_revision: 0,
            backend: SpatialBackendKind::Automatic,
            status: StatusLine::quiet(),
            notice_since: None,
            timeline_preview: 0.0,
            lyrics: lyric_ui::PlayerLyrics::default(),
            timeline_dragging: false,
            playback_restore_pending: false,
            playback_intent: false,
            demo: false,
            demo_playback_mode: PlaybackMode::RepeatOne,
            playback_mode: PlaybackMode::default(),
            shuffle_history: Vec::new(),
            shuffle_state: shuffle_seed(),
            automatic_reconfigure_guard: None,
            waiting_for_device: None,
            volume: 0.8,
            muted: false,
            volume_shown: None,
            queue_added: None,
            #[cfg(macinrender_output)]
            leveling: leveling::Leveling::default(),
            bitstream_details_open: false,
            pending_output_change: None,
            audio_settings_error: None,
            sofa_picker: None,
            #[cfg(posebridge_input)]
            bridge_ui: crate::posebridge::ui::Panel::default(),
            hptf_picker: None,
            room_picker: None,
            rooms,
            room_screen_draft: None,
            room_levels_draft: None,
            room_geometry: None,
            room_view_enabled: true,
            room_switch: scene3d::switch::RoomSwitch::default(),
            hptf_drawing: None,
            hptf_drawing_right: None,
            hptf_ear: Ear::Left,
            hptf_targets: Vec::new(),
            hptf_ghost: None,
            hptf_saving: None,
            sofa_shown: None,
            hptf_shown: None,
            settings_section: settings_window::SettingsSection::Output,
            settings_query: String::new(),
            key_change: shortcuts_page::KeyChange::default(),
            head_camera: ui_kit::HeadCamera::Iso,
            listener_view: listener_view::ListenerView::default(),
            sofa_filter: String::new(),
            hptf_filter: String::new(),
            skin_picker: None,
            camera,
            object_numbers_visible: true,
            object_loudness_visible: true,
            fade_silent_objects: true,
            meter_bank_open: false,
            meter_grid: MeterGrid::default(),
            meter_readout: MeterReadout::default(),
            object_meters: ObjectMeters::default(),
            listener_seated: false,
            scene_aspect: 16. / 9.,
            scene_mesh: scene3d::mesh::MeshBuilder::default(),
            thumbnail_mesh: scene3d::mesh::MeshBuilder::default(),
            scene_renderer_ready,
            // Assume the window is showing until a `logic` without a preceding
            // `ui` proves otherwise, so initial playback uses the visible cadence.
            stage_drawn: true,
        }
    }

    fn replay_current_source(&mut self) {
        self.resume = None;
        self.playback_intent = true;
        self.automatic_reconfigure_guard = None;
        self.waiting_for_device = None;
        match self.decoder.seek(0) {
            Ok(()) => {
                self.timeline_preview = 0.0;
                self.playback_restore_pending = true;
                self.status = StatusLine::notice(tr::status_replaying);
            }
            Err(error) => {
                self.playback_intent = false;
                self.playback_restore_pending = false;
                self.status = StatusLine::warning(error);
            }
        }
    }

    fn retry_current_source(&mut self) {
        self.retry_playback();
    }

    fn sync_inspection(&mut self, context: &egui::Context) {
        self.inspection.poll();
        if let Some(source) = self.inspected_media() {
            self.inspection.ensure_requested_source(source);
        } else {
            self.bitstream_details_open = false;
        }
        if self.inspection.has_pending() {
            context.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn sync_decoder(&mut self, context: &egui::Context) {
        if let Some(source) = self.playback_source() {
            self.decoder.ensure_open_source(&source);
        } else {
            self.decoder.close();
        }
        self.decoder.poll();
        if self.decoder_revision != self.decoder.revision() {
            self.decoder_revision = self.decoder.revision();
            self.status = decoder_status_line(self.decoder.snapshot());
        }
        if self.decoder.is_working() {
            context.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn wait_for_endpoint(&mut self, target: u64, duration: Option<u64>) {
        let request_id = self.decoder.request_id();
        let playback_epoch = self.decoder.playback_epoch();
        let (resume, frame) = if self
            .output
            .is_configured_for_playback(request_id, playback_epoch)
        {
            let snapshot = self.output.snapshot();
            // On an in-file layout change the previous bed is drained and the
            // first block of the new bed has already been returned to the FIFO.
            let resume = if snapshot.phase() == OutputPhase::Unavailable {
                DeviceResume::Queued
            } else {
                DeviceResume::Seek
            };
            (resume, snapshot.playhead_frames())
        } else {
            // Admission can precede the first device scan. No output has taken a block.
            (DeviceResume::Queued, target)
        };
        self.waiting_for_device = Some(DeviceWait {
            resume,
            request_id,
            playback_epoch,
            frame: frame.min(duration.unwrap_or(u64::MAX)),
            scene: self.scene_signature().cloned(),
        });
        self.output.pause();
        self.output.reset();
    }

    fn seek_for_endpoint_switch(&mut self, target: u64) -> Result<(), String> {
        // Indexing can still be in progress while the old endpoint is playing.
        // A rejected seek leaves both the current FIFO and transport untouched.
        self.decoder.seek(target)?;
        self.output.pause();
        self.playback_restore_pending = true;
        Ok(())
    }

    #[allow(
        clippy::too_many_lines,
        reason = "output synchronization keeps decode, device, renderer, and UI revisions atomic"
    )]
    fn sync_output(&mut self, context: &egui::Context, showing: bool) {
        let request_id = self.decoder.request_id();
        let playback_epoch = self.decoder.playback_epoch();
        let master_gain = if self.muted { 0.0 } else { self.volume };
        self.output.set_master_gain(master_gain);
        #[cfg(macinrender_output)]
        if self.leveling.needs_reset(
            request_id,
            self.preferences.volume_leveling != crate::preferences::LevelingMode::Off,
            self.decoder.snapshot().phase(),
        ) {
            self.leveling.reset(request_id);
        }
        if self.decoder.snapshot().phase() == DecodePhase::Failed {
            // A decoder failure can arrive before the replacement output is
            // configured. End the handoff here rather than waiting forever
            // for that output to acknowledge Ready/Failed.
            if cancel_output_change_after_decode_failure(
                &mut self.output,
                &mut self.pending_output_change,
            ) {
                self.audio_settings_error = Some(
                    "The audio settings change was cancelled after a decode failure; previous settings were retained.".into(),
                );
            }
            if self.handle_media_failure(context) {
                return;
            }
            self.playback_intent = false;
            self.playback_restore_pending = false;
            self.automatic_reconfigure_guard = None;
            self.waiting_for_device = None;
            self.timeline_dragging = false;
            self.output.poll();
            self.backend = self.output.settings().mode;
            self.output_revision = self.output.revision();
            self.status = decoder_status_line(self.decoder.snapshot());
            return;
        }
        self.output.poll();
        self.clear_successful_media_error();
        #[cfg(macinrender_output)]
        if self.finish_output_preparation(context) {
            return;
        }
        self.backend = self.output.settings().mode;
        let head = self.output.head_snapshot();
        // A sensor turns whether or not anything is playing, and both the
        // listener figure and the header puck are drawn from it. Without this
        // a paused player redraws them on the two-second heartbeat below, so
        // the head lags the person wearing the sensor by whole seconds.
        if head.status.confidence() == crate::head_tracking::Confidence::Tracking {
            context.request_repaint_after(Duration::from_millis(33));
        } else if showing
            && self.output.settings().head_source == crate::head_tracking::HeadSource::Osc
            && head.status.confidence() == crate::head_tracking::Confidence::Degraded
        {
            // Pick up the first datagram or recovery promptly while paused.
            context.request_repaint_after(Duration::from_millis(100));
        }
        if self.output.room_switch_pending() {
            context.request_repaint_after(Duration::from_millis(100));
        }
        if let Some(result) = self.output.take_settings_result() {
            self.audio_settings_error = result.as_ref().err().cloned();
            self.status = match result {
                Ok(()) => StatusLine::quiet(),
                Err(error) => {
                    StatusLine::warning(move || tr::status_settings_unchanged(error.as_str()))
                }
            };
        }
        if self
            .output
            .is_configured_for_playback(request_id, playback_epoch)
        {
            if self.output.snapshot().phase() == OutputPhase::Failed {
                if let Some(previous) = self.pending_output_change.take() {
                    let error = self
                        .output
                        .snapshot()
                        .error()
                        .unwrap_or("Output initialization failed")
                        .to_owned();
                    self.audio_settings_error = Some(error.clone());
                    let target = self.output.snapshot().playhead_frames();
                    if self.decoder.seek(target).is_ok() {
                        self.output.reset();
                        self.output.install_settings(previous);
                        self.playback_restore_pending = true;
                        self.status = StatusLine::warning(move || {
                            tr::status_restoring_output(error.as_str())
                        });
                        context.request_repaint_after(Duration::from_millis(20));
                        return;
                    }
                }
            } else if matches!(
                self.output.snapshot().phase(),
                OutputPhase::Ready
                    | OutputPhase::Playing
                    | OutputPhase::Paused
                    | OutputPhase::Ended
            ) {
                self.pending_output_change = None;
            }
        }

        let output_matches_decoder = self
            .output
            .is_configured_for_playback(request_id, playback_epoch);
        if self.handle_completed_playlist_item(context, output_matches_decoder) {
            return;
        }

        let ready_scene = matches!(
            self.decoder.snapshot().phase(),
            DecodePhase::Ready | DecodePhase::EndOfStream
        )
        .then(|| self.decoder.snapshot().metrics())
        .flatten();
        let desired_device = ready_scene.and_then(|m| {
            self.output.playback_device(
                request_id,
                playback_epoch,
                m.object_count(),
                self.scene_signature(),
            )
        });
        let ready_timing = ready_scene.map(|m| (m.target_frame(), m.duration_frames()));
        #[cfg(macinrender_output)]
        if self.sync_leveling(context, desired_device.as_ref()) {
            return;
        }

        if self
            .waiting_for_device
            .as_ref()
            .is_some_and(|waiting| !waiting.belongs_to(request_id, playback_epoch))
        {
            self.waiting_for_device = None;
        }
        let mut queued_wait = None;
        if let Some(waiting) = self.waiting_for_device.as_ref() {
            if desired_device.is_none() {
                self.status =
                    StatusLine::warning(self.output.device_wait_message(self.scene_signature()));
                context.request_repaint_after(Duration::from_secs(2));
                return;
            }
            if waiting.resume == DeviceResume::Seek {
                match self.decoder.seek(waiting.frame) {
                    Ok(()) => {
                        self.waiting_for_device = None;
                        self.playback_restore_pending = true;
                        self.status = StatusLine::notice(tr::status_endpoint_restored);
                        context.request_repaint_after(Duration::from_millis(20));
                    }
                    Err(error) => {
                        self.status = StatusLine::warning(move || {
                            tr::status_endpoint_restored_blocked(error.as_str())
                        });
                        context.request_repaint_after(Duration::from_millis(50));
                    }
                }
                return;
            }
            queued_wait = self.waiting_for_device.take();
            self.playback_restore_pending = true;
        }
        if let Some((target, duration)) = ready_timing
            && desired_device.is_none()
        {
            self.wait_for_endpoint(target, duration);
            self.status =
                StatusLine::warning(self.output.device_wait_message(self.scene_signature()));
            context.request_repaint_after(Duration::from_secs(2));
            return;
        }

        if let Some((guard_request, guard_frame)) = self.automatic_reconfigure_guard
            && guard_request == request_id
            && self.output.snapshot().playhead_frames() > guard_frame.saturating_add(2_048)
            && !matches!(self.output.snapshot().phase(), OutputPhase::Failed)
        {
            self.automatic_reconfigure_guard = None;
        }

        if matches!(self.output.snapshot().phase(), OutputPhase::Failed)
            && let Some(error) = self.output.snapshot().error()
            && is_reconfigurable_scene_error(error)
        {
            let target = self.output.snapshot().playhead_frames();
            if self.automatic_reconfigure_guard != Some((request_id, target)) {
                self.automatic_reconfigure_guard = Some((request_id, target));
                self.output.reset();
                match self.decoder.seek(target) {
                    Ok(()) => {
                        self.playback_restore_pending = true;
                        self.status = StatusLine::notice(tr::status_adapting_topology);
                        context.request_repaint_after(Duration::from_millis(20));
                        return;
                    }
                    Err(seek_error) => self.status = StatusLine::warning(seek_error),
                }
            }
        }

        if desired_device.is_some()
            && self
                .output
                .is_configured_for_playback(request_id, playback_epoch)
            && let Some(metrics) = self.decoder.snapshot().metrics()
            && desired_device.as_ref() != self.output.configured_device()
        {
            let target = self
                .output
                .snapshot()
                .playhead_frames()
                .min(metrics.duration_frames().unwrap_or(u64::MAX));
            match self.seek_for_endpoint_switch(target) {
                Ok(()) => {
                    self.status = StatusLine::notice(tr::status_switching_endpoint);
                    context.request_repaint_after(Duration::from_millis(20));
                    return;
                }
                Err(error) => self.status = StatusLine::warning(error),
            }
        }

        let configured_for_playback = self
            .output
            .is_configured_for_playback(request_id, playback_epoch);
        match output_sync_action(self.decoder.snapshot().phase(), configured_for_playback) {
            OutputSyncAction::Configure => {
                let config = self
                    .decoder
                    .snapshot()
                    .metrics()
                    .ok_or_else(|| "Ready decoder state has no Scene metrics".to_owned())
                    .and_then(|metrics| {
                        let scene_signature = queued_wait
                            .as_ref()
                            .and_then(|wait| wait.scene.as_ref())
                            .or_else(|| metrics.scene_signature())
                            .cloned()
                            .ok_or_else(|| {
                                "Ready decoder state has no renderable Scene signature".to_owned()
                            })?;
                        let output_device = desired_device.ok_or_else(|| {
                            "No active audio endpoint can host this Scene".to_owned()
                        })?;
                        OutputStreamConfig::new(
                            request_id,
                            playback_epoch,
                            queued_wait
                                .as_ref()
                                .map_or(metrics.target_frame(), |wait| wait.frame),
                            metrics.sample_rate(),
                            scene_signature,
                            output_device,
                        )
                    });
                match config {
                    Ok(config) => {
                        let reader = self.decoder.scene_reader();
                        #[cfg(macinrender_output)]
                        let reader = self.leveling.reader(reader);
                        self.output.ensure_configured(&config, reader);
                        if self
                            .output
                            .is_configured_for_playback(request_id, playback_epoch)
                            && let Some(resume) = take_playback_restore(
                                &mut self.playback_restore_pending,
                                self.playback_intent,
                            )
                        {
                            if resume {
                                self.output.play();
                            } else {
                                self.output.pause();
                            }
                        }
                    }
                    Err(error) => {
                        self.output.reset();
                        self.status = StatusLine::warning(error);
                    }
                }
            }
            OutputSyncAction::Preserve => {}
            OutputSyncAction::Suspend => self.output.suspend_for_source_change(),
            OutputSyncAction::Reset => self.output.reset(),
        }

        // The scene view's clock where no renderer provides one. Placed after
        // configuration so a preview built this frame also advances this frame,
        // and before the revision check so its snapshot reaches the status line
        // without a round trip.
        advance_scene_preview(
            &mut self.output,
            self.playback_intent,
            context,
            Instant::now(),
        );

        if self.output_revision != self.output.revision()
            || self.output.snapshot().phase() == OutputPhase::Failed
        {
            self.output_revision = self.output.revision();
            self.status = output_status_line(self.output.snapshot(), self.decoder.snapshot());
        }
        if !self.timeline_dragging
            && !matches!(self.decoder.snapshot().phase(), DecodePhase::Seeking)
            && self
                .output
                .is_configured_for_playback(request_id, playback_epoch)
            && let Some(metrics) = self.decoder.snapshot().metrics()
            && let Some(duration) = metrics.duration_frames()
            && duration > 0
        {
            const TIMELINE_STEPS: u64 = 10_000;
            let submitted = self.output.snapshot().playhead_frames().min(duration);
            let scaled = submitted.saturating_mul(TIMELINE_STEPS) / duration;
            let scaled = u16::try_from(scaled).unwrap_or(u16::MAX);
            self.timeline_preview = f32::from(scaled) / 10_000.0;
        }
        if let Some(delay) = output_repaint_delay(
            self.output.snapshot().phase(),
            self.playback_intent,
            showing,
        ) {
            context.request_repaint_after(delay);
        }
        #[cfg(spatial_output)]
        context.request_repaint_after(Duration::from_secs(2));
    }

    fn handle_bitstream_action(&mut self, action: Option<BitstreamAction>) {
        match action {
            Some(BitstreamAction::Retry) => {
                if let Some(path) = self.inspected_path().map(Path::to_path_buf) {
                    self.inspection.retry(&path);
                }
            }
            None => {}
        }
    }

    fn accept_dropped_files(&mut self, context: &egui::Context) {
        let mut paths = context.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| {
                    let path = file.path();
                    (!path.as_os_str().is_empty()).then(|| path.to_path_buf())
                })
                .collect::<Vec<_>>()
        });
        self.handle_lyric_drop(context, &mut paths);
        if !paths.is_empty() {
            self.append_sources(paths);
            // The synchronisation that opens the file runs in `logic`, which is
            // the pass after this one. Nothing else would ask for it.
            context.request_repaint();
        }
    }

    /// `lines` are those around the cell, which the menu's border shares.
    fn draw_device_cell(&mut self, ui: &mut egui::Ui, rect: egui::Rect, lines: egui::Rect) {
        let (label, hint) = self.device_label();
        let enabled = self.device_selectable();
        let response = shell::choice_cell(ui, rect, "output-device", &label, enabled);
        let response = response.on_hover_text(hint);
        if !enabled {
            return;
        }
        let chosen = menu::show_in(&response, lines, |ui| self.device_menu(ui));
        if let Some(Some(selected)) = chosen {
            let mut settings = self.output.settings().clone();
            settings.select_device(selected);
            self.change_output_settings(settings, ui.ctx());
        }
    }

    /// The system spatializer takes the system's own device.
    fn device_selectable(&self) -> bool {
        self.output.settings().mode.resolved() != SpatialBackendKind::SystemSpatial
    }

    /// The preferred device as its trigger names it, and what it adds on
    /// hovering.
    fn device_label(&self) -> (String, String) {
        let output = self.output.snapshot();
        let preferred = self.output.preferred_device();
        let label = match preferred {
            OutputDeviceSelection::SystemDefault if output.is_preview() => {
                output.device_label().to_owned()
            }
            OutputDeviceSelection::SystemDefault => match output.phase() {
                OutputPhase::Unavailable => tr::device_output_unavailable(),
                _ => tr::device_system_default(),
            },
            #[cfg(all(windows_spatial_output, macinrender_output))]
            OutputDeviceSelection::WindowsSystemDefault { .. } => tr::device_system_default(),
            OutputDeviceSelection::EndpointId(id)
            | OutputDeviceSelection::WindowsDiscrete { id, .. } => {
                let devices = self.output.devices();
                devices.iter().find(|device| device.id() == id).map_or_else(
                    || tr::device_preferred_unavailable(output.device_label()),
                    |device| device.label().to_owned(),
                )
            }
        };
        let hint = if matches!(preferred, OutputDeviceSelection::SystemDefault)
            && !output.is_preview()
            && !matches!(output.phase(), OutputPhase::Idle | OutputPhase::Unavailable)
        {
            tr::device_system_default_with(output.device_label())
        } else {
            label.clone()
        };
        (label, hint)
    }

    /// The devices to choose from. The settings page collects edits in one
    /// draft; the stage and the playback bar apply a choice at once.
    fn device_menu(&self, ui: &mut egui::Ui) -> Option<OutputDeviceSelection> {
        let preferred = self.output.preferred_device();
        let mut selected = preferred.clone();
        menu::scroll(ui, 9. * menu::ROW, |ui| {
            self.device_choices(ui, &mut selected);
        });
        (&selected != preferred).then_some(selected)
    }

    fn device_choices(&self, ui: &mut egui::Ui, selected: &mut OutputDeviceSelection) {
        let output = self.output.snapshot();
        let devices = self.output.devices();
        let source_objects = self
            .decoder
            .snapshot()
            .metrics()
            .map_or(0, DecodeMetrics::object_count);
        let default_device = devices.iter().find(|device| device.is_default());
        let required_objects = self.output.required_dynamic_objects(
            source_objects,
            self.scene_signature(),
            default_device,
        );
        let default_eligible = required_objects.is_none()
            || !self.output.device_catalog_ready()
            || default_device.is_some_and(|device| {
                device
                    .max_dynamic_objects()
                    .is_some_and(|available| available >= required_objects.unwrap_or(0))
            });
        let device_detail = if let Some(static_channels) = self
            .output
            .configured_device()
            .and_then(OutputDeviceSelection::static_channels)
        {
            tr::device_static_dynamic(output.reserved_dynamic_objects(), static_channels.len())
        } else if output.max_dynamic_objects() > 0 {
            tr::device_dynamic_slots(output.max_dynamic_objects())
        } else {
            output
                .error()
                .or_else(|| self.output.device_catalog_error())
                .map_or_else(tr::device_select_scene, str::to_owned)
        };
        let default = OutputDeviceSelection::SystemDefault;
        let default_response = menu::choice_enabled(
            ui,
            &tr::device_system_default(),
            *selected == default,
            default_eligible,
        );
        if default_response.clicked() {
            *selected = default;
        }
        if !default_eligible {
            let reason = default_device
                .and_then(|device| device.spatial_error())
                .map_or_else(
                    || tr::device_default_too_small(required_objects.unwrap_or(0)),
                    str::to_owned,
                );
            default_response.on_disabled_hover_text(reason);
        }
        menu::rule(ui);
        for device in devices {
            let required_objects = self.output.required_dynamic_objects(
                source_objects,
                self.scene_signature(),
                Some(device),
            );
            let capacity = device.max_dynamic_objects();
            let eligible = required_objects.is_none()
                || capacity.is_some_and(|available| available >= required_objects.unwrap_or(0));
            let label = if device.is_default() {
                tr::device_default_suffix(device.label())
            } else {
                device.label().to_owned()
            };
            let endpoint = OutputDeviceSelection::EndpointId(device.id().to_owned());
            let response = menu::choice_enabled(ui, &label, *selected == endpoint, eligible);
            if response.clicked() {
                *selected = endpoint;
            }
            if !eligible {
                let reason = device.spatial_error().map_or_else(
                    || tr::device_too_small(capacity.unwrap_or(0), required_objects.unwrap_or(0)),
                    str::to_owned,
                );
                response.on_disabled_hover_text(reason);
            }
        }
        menu::note(ui, &device_detail);
    }

    fn scene_signature(&self) -> Option<&crate::decoder::SceneSignature> {
        let request = self.decoder.request_id();
        let epoch = self.decoder.playback_epoch();
        self.waiting_for_device
            .as_ref()
            .filter(|wait| wait.belongs_to(request, epoch))
            .and_then(|wait| wait.scene.as_ref())
            .or_else(|| self.output.playback_scene(request, epoch))
            .or_else(|| {
                self.decoder
                    .snapshot()
                    .metrics()
                    .and_then(DecodeMetrics::scene_signature)
            })
    }

    fn discrete_bed(&self) -> Option<crate::backend::SystemBed> {
        self.scene_signature()
            .and_then(crate::backend::SystemBed::from_scene)
    }

    /// The room's virtual speakers, while they are what plays the objects.
    fn virtual_speakers_playing(&self) -> Option<SpeakerLayout> {
        self.output.settings().speakers_for(self.scene_signature())
    }

    /// Whether the stage shows those speakers in place of the objects.
    fn speakers_on_stage(&self) -> bool {
        self.preferences.speakers_on_stage && self.virtual_speakers_playing().is_some()
    }

    /// Read what the stage shows, once for the whole pass. The bank, the counts
    /// and the geometry then describe the same presentation-clock instant
    /// instead of racing the audio side for three separate snapshots — and the
    /// ballistics advance once, which they must, because a second call would
    /// charge the same wall time to the meters twice.
    fn read_stage(&mut self) -> Option<crate::scene_view::SceneViewFrame> {
        let key = self.decoder.playback_key();
        let request = self.decoder.request_id();
        let speakers = self
            .speakers_on_stage()
            .then_some(self.output.settings().room_speakers);
        // A new source or view owns different readings. Its row count is
        // unknown until the first frame, even if the decoder has opened it.
        if self.meter_grid.request != request || self.meter_grid.speakers != speakers {
            self.meter_grid.request = request;
            self.meter_grid.speakers = speakers;
            self.object_meters.forget();
        }
        // activate_entry closes the decoder before opening the next track.
        // Only abandon the grid when there is no longer a selection to play.
        if self.decoder.snapshot().phase() == DecodePhase::Idle
            && self.cursor.is_none()
            && !self.demo
        {
            self.meter_grid.count = 0;
        }
        let frame = match self.output.speaker_view().filter(|_| speakers.is_some()) {
            Some(view) => view.read(key),
            None => self.output.scene_view().read(key),
        }?;
        self.meter_grid.count = self.meter_grid.rows(Some(&frame));
        let sample_rate = self
            .decoder
            .snapshot()
            .metrics()
            .map_or(48_000, DecodeMetrics::sample_rate);
        self.object_meters
            .advance(&frame, key, sample_rate, Instant::now());
        Some(frame)
    }

    fn room_change_needs_preparation(
        &self,
        previous: &OutputSettings,
        settings: &OutputSettings,
    ) -> bool {
        if !previous.room_selected() || !settings.room_selected() {
            return false;
        }
        if self.output.snapshot().phase() == OutputPhase::Ended {
            return previous.room_sound_changed(settings);
        }
        // Room crossfades share one sample clock. A different rate needs a
        // prepared output and a seek on the original programme timeline.
        previous.room != settings.room
            && self.output.initial_room().is_none_or(|active| {
                let next = if settings.room.is_empty() {
                    Some(48_000)
                } else {
                    self.room_geometry
                        .as_ref()
                        .filter(|(path, _)| *path == settings.room)
                        .and_then(|(_, parsed)| parsed.as_ref().ok())
                        .map(|room| room.sample_rate)
                };
                next != Some(active.sample_rate)
            })
    }

    fn change_output_settings(&mut self, settings: OutputSettings, context: &egui::Context) {
        let previous = self.output.settings().clone();
        if settings == previous {
            return;
        }
        self.audio_settings_error = None;
        if self.demo
            && previous.demo_incompatibility().is_none()
            && let Some(reason) = settings.demo_incompatibility()
        {
            // Park at the presented sample (not the decoder's buffered head).
            // The same demo can continue after a manual change of settings.
            if self.output.is_configured_for_playback(
                self.decoder.request_id(),
                self.decoder.playback_epoch(),
            ) && let Err(error) = self.decoder.seek(self.output.snapshot().playhead_frames())
            {
                self.audio_settings_error = Some(error);
                return;
            }
            self.output.pause();
            self.output.reset();
            self.output.install_settings(settings);
            self.playback_restore_pending = true;
            self.status = StatusLine::warning(reason);
            context.request_repaint();
            return;
        }
        #[cfg(macinrender_output)]
        if self.output.clear_failed_start_for(&settings) {
            self.playback_restore_pending = true;
        }
        if (previous.needs_rebuild_for(&settings, self.scene_signature())
            || self.room_change_needs_preparation(&previous, &settings))
            && self.output.is_configured_for_playback(
                self.decoder.request_id(),
                self.decoder.playback_epoch(),
            )
        {
            let target = self.output.snapshot().playhead_frames().min(
                self.decoder
                    .snapshot()
                    .metrics()
                    .and_then(DecodeMetrics::duration_frames)
                    .unwrap_or(u64::MAX),
            );
            #[cfg(macinrender_output)]
            if matches!(
                settings.mode.resolved(),
                SpatialBackendKind::SafBinaural | SpatialBackendKind::SystemSpatial
            ) {
                let result = self.decoder.validate_seek(target).and_then(|()| {
                    let rate = self
                        .decoder
                        .snapshot()
                        .metrics()
                        .expect("validated seek metrics")
                        .sample_rate();
                    self.output.prepare_settings(
                        settings,
                        rate,
                        self.decoder.request_id(),
                        self.decoder.playback_epoch(),
                    )
                });
                match result {
                    Ok(()) => {
                        self.status = StatusLine::notice(tr::status_preparing_settings);
                    }
                    Err(error) => {
                        self.audio_settings_error = Some(error.clone());
                        self.status = StatusLine::warning(move || {
                            tr::status_settings_unchanged(error.as_str())
                        });
                    }
                }
                context.request_repaint_after(Duration::from_millis(20));
                return;
            }
            match self.decoder.seek(target) {
                Ok(()) => {
                    self.pending_output_change = Some(previous);
                    self.output.pause();
                    self.output.reset();
                    self.output.install_settings(settings);
                    self.playback_restore_pending = true;
                    self.status = StatusLine::notice(tr::status_reconfiguring);
                }
                Err(error) => {
                    self.audio_settings_error = Some(error.clone());
                    self.status =
                        StatusLine::warning(move || tr::status_settings_unchanged(error.as_str()));
                }
            }
        } else {
            self.output.hot_settings(settings);
        }
        context.request_repaint_after(Duration::from_millis(20));
    }

    fn poll_sofa_picker(&mut self, context: &egui::Context) {
        let Some(picker) = self.sofa_picker.as_mut() else {
            return;
        };
        let waker = Waker::from(Arc::new(DialogWake(context.clone())));
        let Poll::Ready(path) = picker.as_mut().poll(&mut Context::from_waker(&waker)) else {
            return;
        };
        self.sofa_picker = None;
        if let Some(path) = path {
            self.sofa.refresh(vec![path.path().to_path_buf()], context);
        }
    }

    /// Start each managed folder's first scan once the library can supply its
    /// stored index, and take whatever the scans and imports came back with.
    ///
    /// Split out of [`Self::logic`] because it is the one part of a hidden
    /// window's work a test can drive directly: an import is asynchronous, and
    /// without a handle on the step that takes its result there is nowhere to
    /// observe it from.
    fn poll_file_catalogs(&mut self, context: &egui::Context) {
        if self.library.ready && !self.sofa.started {
            self.sofa.files = self.library.sofa_index.take().unwrap_or_default();
            self.sofa.refresh(Vec::new(), context);
        }
        if self.library.ready && !self.hptf.started {
            self.hptf.files = self.library.hptf_index.take().unwrap_or_default();
            self.hptf.refresh(Vec::new(), context);
        }
        if let Some((files, imported)) = self.sofa.poll() {
            self.library
                .save_file_index(crate::file_catalog::SOFA, files);
            if let Some(path) = imported.first() {
                if let Some(path) = path.to_str() {
                    let mut settings = self.output.settings().clone();
                    path.clone_into(&mut settings.sofa);
                    self.change_output_settings(settings, context);
                } else {
                    self.audio_settings_error =
                        Some("This renderer requires a Unicode SOFA path".into());
                }
            }
        }
        let hptf_update = self.hptf.poll();
        // The catalog runs one operation at a time. Release that operation's
        // staging directory when it ends, including a failed import or worker
        // spawn, so a later ordinary import cannot inherit its save marker.
        let finished = !self.hptf.busy();
        let saved = finished && self.hptf_saving.take().is_some();
        let targets = if finished {
            std::mem::take(&mut self.hptf_targets)
        } else {
            Vec::new()
        };
        if let Some((files, imported)) = hptf_update {
            self.library
                .save_file_index(crate::file_catalog::HPTF, files);
            // A save arrives here like any other import. Taking the staging
            // directory back is what says this one was a save, and the knobs
            // have to come off in the same settings change that selects the
            // files they are now baked into — otherwise a frame of the new
            // profiles would run with the adjustment applied twice.
            if !imported.is_empty() {
                let mut settings = self.output.settings().clone();
                let edited = vec![self.hptf_edited(&settings)];
                let paths: Option<Vec<&str>> = imported.iter().map(|path| path.to_str()).collect();
                if let Some(paths) = paths {
                    for (index, path) in paths.into_iter().enumerate() {
                        for &ear in targets.get(index).unwrap_or(&edited) {
                            path.clone_into(ear.profile_mut(&mut settings));
                        }
                    }
                    if saved {
                        settings.headphones.tuning_mut().bass_db = 0.0;
                        settings.headphones.tuning_mut().tilt_db = 0.0;
                    }
                    self.change_output_settings(settings, context);
                } else {
                    self.audio_settings_error =
                        Some("This renderer requires a Unicode profile path".into());
                }
            }
        }
    }

    fn poll_hptf_picker(&mut self, context: &egui::Context) {
        if let Some(error) = self.output.take_hptf_error() {
            self.audio_settings_error = Some(error);
        }
        let Some(picker) = self.hptf_picker.as_mut() else {
            return;
        };
        let waker = Waker::from(Arc::new(DialogWake(context.clone())));
        let Poll::Ready(path) = picker.as_mut().poll(&mut Context::from_waker(&waker)) else {
            return;
        };
        self.hptf_picker = None;
        if let Some(path) = path {
            self.hptf.refresh(vec![path.path().to_path_buf()], context);
        }
    }

    #[cfg(macinrender_output)]
    fn finish_output_preparation(&mut self, context: &egui::Context) -> bool {
        let Some(prepared) = self
            .output
            .take_prepared_settings(self.decoder.request_id(), self.decoder.playback_epoch())
        else {
            return false;
        };
        let result = prepared.and_then(|prepared| {
            // Preparation may take seconds. Hand off at the current presented
            // position, never the position at which the user clicked.
            let target = self.output.snapshot().playhead_frames().min(
                self.decoder
                    .snapshot()
                    .metrics()
                    .and_then(DecodeMetrics::duration_frames)
                    .unwrap_or(u64::MAX),
            );
            self.decoder.seek(target)?;
            self.pending_output_change = Some(self.output.settings().clone());
            self.output.pause();
            self.output.install_prepared_settings(prepared);
            self.playback_restore_pending = true;
            Ok(())
        });
        match result {
            Ok(()) => {
                self.status = StatusLine::notice(tr::status_applying_prepared);
                context.request_repaint_after(Duration::from_millis(20));
                true
            }
            Err(error) => {
                self.audio_settings_error = Some(error.clone());
                self.status =
                    StatusLine::warning(move || tr::status_settings_unchanged(error.as_str()));
                false
            }
        }
    }

    fn draw_speaker_settings(&self, ui: &mut egui::Ui, settings: &mut OutputSettings) {
        use settings_form::{self as form, Setting};
        if let Some(layout) = self.discrete_bed() {
            let atmos = cfg!(all(target_os = "macos", macinrender_output))
                && layout == crate::backend::SystemBed::Immersive(SpeakerLayout::SevenOneFour);
            let mut cells = form::many(ui, 1 + usize::from(atmos));
            let value = tr::speakers_discrete(layout.label());
            Setting::new(&tr::speakers_layout(), &tr::speakers_discrete_note()).value(
                ui,
                cells.next(),
                &value,
                theme::TEXT_SECONDARY,
            );
            if atmos {
                Setting::new(&tr::speakers_atmos_label(), &tr::speakers_atmos_note())
                    .hint(&tr::speakers_atmos_label_hint())
                    .switch(ui, cells.next(), &mut settings.atmos_label_assist);
            }
            form::end_group(ui);
            return;
        }
        let support = self.output.triple_balance_support(settings.layout);
        draw_speakers_page(
            ui,
            settings,
            self.decoder
                .snapshot()
                .metrics()
                .map_or(0, DecodeMetrics::lfe_count),
            support,
            self.output
                .speaker_geometry_label(settings.speaker_renderer),
            self.output.offers_static_8144(),
        );
    }

    /// Recentre the listener, from wherever it was asked for.
    ///
    /// A manual recentre *is* a manual pose of zero, so the stored pose follows
    /// it. For OSC and `PoseBridge`, change the sensor reference and keep the
    /// manual angles the listener entered before connecting.
    fn recenter_listener(&mut self) {
        self.output.recenter_head();
        if !self.output.settings().head_source.sensor_controlled() {
            self.preferences.manual_head = [0.0; 3];
        }
    }

    /// SAF HRTF's half of the HRTF page: which ears it borrows.
    fn draw_hrtf_page(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut OutputSettings,
        context: &egui::Context,
    ) {
        use settings_form::{self as form, Button, Setting};
        let builtin = settings.sofa.is_empty();
        let current = if builtin {
            format!("SADIE II D1 · {}", tr::hrtf_builtin())
        } else {
            format!("{} · {}", profile_name(&settings.sofa), tr::hrtf_custom())
        };
        let row = form::row(ui);
        let sadie = tr::hrtf_use_sadie();
        let [reset] = Setting::new(&tr::catalog_current_hrir(), &current).buttons(
            ui,
            row,
            [Button::new(&sadie).enabled(!builtin)],
        );
        if reset.clicked() {
            settings.sofa.clear();
        }
        form::end_group(ui);
        let term = self.sofa_filter.trim().to_lowercase();
        let count = catalog_count(&self.sofa, &term);
        let labels = [
            tr::catalog_import(),
            tr::catalog_refresh(),
            tr::hrtf_folder(),
        ];
        let [import, refresh, folder] = form::filter(
            ui,
            &mut self.sofa_filter,
            &tr::hrtf_filter(),
            &count,
            [0, 1, 2].map(|i| Button::new(&labels[i])),
        );
        if import.on_hover_text(tr::hrtf_choose()).clicked() {
            self.sofa_picker = Some(Box::pin(
                rfd::AsyncFileDialog::new()
                    .set_directory(&self.sofa.root)
                    .add_filter("SOFA HRIR", &["sofa"])
                    .pick_file(),
            ));
            context.request_repaint();
        }
        if refresh.on_hover_text(tr::hrtf_refresh()).clicked() {
            self.sofa.refresh(Vec::new(), context);
        }
        if folder
            .on_hover_text(self.sofa.root.display().to_string())
            .clicked()
            && let Err(error) = opener::open(&self.sofa.root)
        {
            self.audio_settings_error = Some(format!("Cannot open the SOFA folder: {error}"));
        }
        let (action, _) = draw_catalog_files(
            ui,
            &self.sofa,
            self.output.active_sofa().as_slice(),
            Path::new(&settings.sofa),
            &mut self.sofa_shown,
            &self.sofa_filter,
        );
        if let Some(full_path) =
            action.and_then(|action| action.apply(&mut self.sofa, &mut self.library))
        {
            if let Some(path) = full_path.to_str() {
                path.clone_into(&mut settings.sofa);
            } else {
                self.audio_settings_error =
                    Some("This renderer requires a Unicode SOFA path".into());
            }
        }
    }

    /// The headphones page: which profile, the two knobs on top of it, and
    /// everything that follows from the two — in that order, because that is
    /// the order in which each answer depends on the one before it.
    fn draw_headphones_page(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut OutputSettings,
        context: &egui::Context,
        editable: bool,
    ) {
        ui.spacing_mut().item_spacing.y = 0.;
        let (hovered, save_requested) = ui
            .add_enabled_ui(editable, |ui| {
                let hovered = self.draw_hptf_chooser(ui, settings, context);
                let save = draw_hptf_knobs(ui, settings, !self.hptf.busy());
                (hovered, save)
            })
            .inner;
        self.draw_hptf_response(ui, settings, hovered.as_ref(), save_requested, context);
    }

    /// Which ear the profile list chooses for: the left one, which is also
    /// both ears' while they share a profile, or whichever the listener picked.
    fn hptf_edited(&self, settings: &OutputSettings) -> Ear {
        if settings.headphones.separate_ears {
            self.hptf_ear
        } else {
            Ear::Left
        }
    }

    /// The comparison and which ears share a profile, then the profile folder.
    fn draw_hptf_chooser(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut OutputSettings,
        context: &egui::Context,
    ) -> Option<HoveredCatalogFile> {
        use settings_form::{self as form, Setting};
        let [comparison, strategy] = form::cells(ui);
        let can_bypass = settings.hptf_applicable()
            && self.pending_output_change.is_none()
            && !self.output.renderer_change_pending();
        let state = self.hptf_state(settings);
        Setting::new(&tr::hptf_comparison(), &state).choice(
            ui,
            comparison,
            &mut settings.headphones.bypassed,
            &[
                (false, tr::hptf_apply()),
                (true, tr::settings_headphones_bypass()),
            ],
            can_bypass,
        );
        let separate = &mut settings.headphones.separate_ears;
        let note = if *separate {
            tr::hptf_separate_note()
        } else {
            tr::hptf_shared_note()
        };
        Setting::new(&tr::hptf_strategy(), &note)
            .hint(&tr::hptf_provenance())
            .choice(
                ui,
                strategy,
                separate,
                &[(false, tr::hptf_shared()), (true, tr::hptf_separate())],
                true,
            );
        if settings.headphones.separate_ears {
            // The list below chooses for the lit one.
            for (ear, cell) in Ear::BOTH.into_iter().zip(form::cells::<2>(ui)) {
                let name = match ear {
                    Ear::Left => tr::hptf_edit_left(),
                    Ear::Right => tr::hptf_edit_right(),
                };
                let profile = profile_or_none(ear.profile(settings));
                let edited = self.hptf_ear == ear;
                let tag = if edited {
                    tr::hptf_choosing()
                } else {
                    String::new()
                };
                if Setting::new(&name, &profile)
                    .hint(&ear.choose_hint())
                    .pick(ui, cell, edited, &tag)
                    .clicked()
                {
                    self.hptf_ear = ear;
                }
            }
        }
        form::end_group(ui);
        self.draw_hptf_folder(ui, context);
        let edited = self.hptf_edited(settings);
        let active = self.output.active_hptf();
        let (action, hovered) = draw_catalog_files(
            ui,
            &self.hptf,
            active.as_ref().map_or(&[], |ears| ears.as_slice()),
            Path::new(edited.profile(settings)),
            &mut self.hptf_shown,
            &self.hptf_filter,
        );
        form::end_group(ui);
        if let Some(full_path) =
            action.and_then(|action| action.apply(&mut self.hptf, &mut self.library))
        {
            if let Some(path) = full_path.to_str() {
                path.clone_into(edited.profile_mut(settings));
            } else {
                self.audio_settings_error =
                    Some("This renderer requires a Unicode profile path".into());
            }
        }
        hovered
    }

    /// The filter over the profile list and what can be done with its folder.
    fn draw_hptf_folder(&mut self, ui: &mut egui::Ui, context: &egui::Context) {
        use settings_form::{self as form, Button};
        let term = self.hptf_filter.trim().to_lowercase();
        let count = catalog_count(&self.hptf, &term);
        let idle = !self.hptf.busy();
        let labels = [
            tr::catalog_import(),
            tr::catalog_refresh(),
            tr::hptf_folder(),
        ];
        let [import, refresh, folder] = form::filter(
            ui,
            &mut self.hptf_filter,
            &tr::hptf_filter_short(),
            &count,
            [
                Button::new(&labels[0]).enabled(idle),
                Button::new(&labels[1]).enabled(idle),
                Button::new(&labels[2]),
            ],
        );
        if import.on_hover_text(tr::hptf_choose()).clicked() {
            self.hptf_picker = Some(Box::pin(
                rfd::AsyncFileDialog::new()
                    .set_directory(&self.hptf.root)
                    .add_filter("AutoEq ParametricEQ", &["txt"])
                    .pick_file(),
            ));
            context.request_repaint();
        }
        if refresh.on_hover_text(tr::hptf_refresh()).clicked() {
            self.hptf_drawing = None;
            self.hptf_drawing_right = None;
            self.hptf_ghost = None;
            self.hptf.refresh(Vec::new(), context);
        }
        if folder
            .on_hover_text(self.hptf.root.display().to_string())
            .clicked()
            && let Err(error) = opener::open(&self.hptf.root)
        {
            self.audio_settings_error = Some(format!("Cannot open the HpTF folder: {error}"));
        }
    }

    /// Everything that follows from the profiles and the knobs: the curves,
    /// the lines drawn behind them, whatever disagrees about them, and what the
    /// renderer reports about the ones it is actually running.
    #[allow(
        clippy::too_many_lines,
        reason = "one page reads top to bottom: curves, legends, checks, readout, save"
    )]
    fn draw_hptf_response(
        &mut self,
        ui: &mut egui::Ui,
        settings: &OutputSettings,
        hovered: Option<&HoveredCatalogFile>,
        save_requested: bool,
        context: &egui::Context,
    ) {
        let adjustment = settings.hptf_adjustment();
        let readouts = self.output.hptf_readout();
        let separate = settings.headphones.separate_ears;
        let ears = settings.headphones.ears();
        // Running means these profiles *and* these knobs: a
        // slider that has moved but not yet reached the
        // audio must not be called applied.
        let running = self.output.hptf_is_applied(settings);
        // The renderer designs at the rate its output runs;
        // 48 kHz is what a Scene output is created with, so
        // that is the curve to draw before one exists.
        let rate = readouts
            .iter()
            .map(|readout| readout.rate)
            .find(|&rate| rate != 0)
            .unwrap_or(48_000);
        let edited = self.hptf_edited(settings);
        let ghost_path = hptf_ghost(
            hovered.and_then(|file| file.path.to_str()),
            edited.profile(settings),
        );
        let left = hptf_curve(
            &mut self.hptf_drawing,
            (!ears[0].is_empty()).then_some(ears[0]),
            rate,
            adjustment,
        );
        let right = hptf_curve(
            &mut self.hptf_drawing_right,
            (separate && !ears[1].is_empty()).then_some(ears[1]),
            rate,
            adjustment,
        );
        let drawings: Vec<(Ear, Option<&HptfDrawing>)> = if separate {
            vec![(Ear::Left, left), (Ear::Right, right)]
        } else {
            vec![(Ear::Left, left)]
        };
        // A ghost answers "what does that file do", so it is
        // drawn as written — the knobs belong to the chain,
        // not to the file being pointed at.
        let ghost = hptf_curve(
            &mut self.hptf_ghost,
            ghost_path,
            rate,
            crate::hptf_profile::Adjustment::default(),
        );
        // During a live redesign, preview the new pair's common attenuation.
        // Dropping it to zero until each acknowledgement makes the plot pulse
        // between trimmed and untrimmed levels on every slider movement.
        let preview_trim = if !running
            && readouts.iter().any(|ear| ear.enabled)
            && settings.hptf_applicable()
            && settings.headphones.ready()
            && !settings.headphones.bypassed
            && settings.headphones.tuning().auto_trim
        {
            drawings.iter().try_fold(0.0_f32, |trim, (_, drawing)| {
                let curve = drawing.as_ref()?.running().as_ref().ok()?;
                Some(trim.min(-curve.max_response_db))
            })
        } else {
            None
        };
        let trim = if running {
            readouts[0].auto_trim_db
        } else {
            preview_trim.unwrap_or(0.0)
        };
        let traces: Vec<HptfTrace<'_>> = drawings
            .iter()
            .map(|&(ear, drawing)| HptfTrace {
                curve: drawing
                    .and_then(|drawing| drawing.running().as_ref().ok())
                    .map(|curve| curve.with_output_trim(trim)),
                reference: drawing.and_then(HptfDrawing::reference),
                colour: if separate {
                    ear.colour()
                } else {
                    theme::ACCENT
                },
            })
            .collect();
        let ghost_curve = ghost.and_then(|drawing| drawing.curve.as_ref().ok());
        let any_curve = traces.iter().any(|trace| trace.curve.is_some());
        let any_reference = traces.iter().any(|trace| trace.reference.is_some());
        let plot = settings_rows::ruled_band(ui, 3. * ui_kit::NAV_CELL_HEIGHT, theme::RULE_SOFT);
        let main_axis = traces
            .iter()
            .flat_map(|trace| [trace.curve.as_ref(), trace.reference])
            .flatten()
            .fold(HPTF_DEFAULT_AXIS, extend_hptf_axis);
        draw_hptf_curve(
            &mut settings_rows::child(ui, plot),
            plot.height(),
            hptf_key_height(plot, separate),
            &traces,
            ghost_curve.filter(|_| any_curve || any_reference),
            main_axis,
        );
        let states = if running {
            hptf_readouts(&readouts, adjustment, separate)
        } else {
            let message = if !settings.headphones.ready() && separate {
                tr::hptf_status_both()
            } else if settings.headphones.bypassed {
                tr::hptf_status_bypassed()
            } else if preview_trim.is_some() {
                tr::hptf_status_preview()
            } else if settings.headphones.ready() && settings.headphones.tuning().auto_trim {
                tr::hptf_status_selected_trim()
            } else if settings.headphones.ready() {
                tr::hptf_status_selected()
            } else {
                tr::hptf_status_choose()
            };
            vec![HptfState {
                text: message,
                ink: theme::TEXT_SECONDARY,
                detail: String::new(),
            }]
        };
        draw_hptf_key(ui, plot, settings, any_reference, &states);
        if let (Some(path), Some(file)) = (ghost_path, hovered) {
            let edited_drawn = traces
                .get(if separate { edited as usize } else { 0 })
                .is_some_and(|trace| trace.curve.is_some());
            file.response.clone().on_hover_ui_at_pointer(|ui| {
                draw_ghost_legend(
                    ui,
                    ghost,
                    path,
                    edited_drawn.then_some(edited.profile(settings)),
                    trim != 0.0,
                );
                if let Some(curve) = ghost_curve {
                    let full_axis = extend_hptf_axis(main_axis, curve);
                    let extends_plot = full_axis.0 > main_axis.0 || full_axis.1 < main_axis.1;
                    if (!any_curve && !any_reference) || extends_plot {
                        ui.set_width(240.);
                        if extends_plot && (any_curve || any_reference) {
                            ui.label(tr::hptf_full_comparison(
                                format!("{:+.0}", full_axis.0),
                                format!("{:+.0}", full_axis.1),
                            ));
                        }
                        draw_hptf_curve(ui, 104., 0., &traces, ghost_curve, full_axis);
                    }
                }
                if let Some(check) = ghost.and_then(|drawing| drawing.disagreement.as_ref()) {
                    ui.colored_label(theme::TEXT, profile_check_text(check));
                }
            });
        }
        // Each ear's notes, named when there are two to tell apart.
        let named = |ear: Ear, text: String| {
            if separate {
                tr::hptf_named(ear.label(), text)
            } else {
                text
            }
        };
        for (&(ear, drawing), trace) in drawings.iter().zip(&traces) {
            let mut warn = |text: String| {
                settings_form::remark(ui, &named(ear, text), theme::WARNING);
            };
            if let Some(Err(error)) = drawing.map(HptfDrawing::running) {
                warn(tr::hptf_cannot_read(error.as_str()));
            }
            // The parse comparison wins over the running one: it
            // names the band, it does not wait for playback, and
            // when the two parses differ the running comparison
            // would only report the same fault as a moved peak.
            if let Some(check) = drawing.and_then(|drawing| drawing.disagreement.as_ref()) {
                warn(profile_check_text(check));
            } else if running
                && let Some(curve) = &trace.curve
                && let Some(note) = hptf_disagreement(curve, &readouts[ear as usize])
            {
                warn(note);
            }
        }
        if save_requested {
            match self.stage_tuned_hptf(settings, adjustment) {
                Ok(staged) => {
                    self.hptf_saving = Some(staged.directory);
                    self.hptf_targets = staged.targets;
                    self.hptf.refresh(staged.files, context);
                }
                Err(error) => {
                    self.audio_settings_error = Some(format!("Cannot save this profile: {error}"));
                }
            }
        }
    }

    /// The profiles Save as profile… writes, and the ears each one is for:
    /// one while the ears share a profile or the same file, one per ear
    /// otherwise, each with the current setup's knobs baked in.
    fn stage_tuned_hptf(
        &self,
        settings: &OutputSettings,
        adjustment: crate::hptf_profile::Adjustment,
    ) -> Result<StagedSave, String> {
        let [left, right] = settings.headphones.ears();
        let tuned = |drawing: Option<&HptfDrawing>, path: &str| {
            drawing
                .filter(|drawing| drawing.path == path)
                .ok_or_else(|| "the profile has not been read yet".to_owned())
                .and_then(|drawing| drawing.profile.clone())
                .and_then(|base| base.with(adjustment))
        };
        let left_tuned = tuned(self.hptf_drawing.as_ref(), left)?;
        if !settings.headphones.separate_ears || left == right {
            let (directory, files) = stage_tuned_profiles(&[(&left_tuned, left)], adjustment)?;
            let ears = if settings.headphones.separate_ears {
                Ear::BOTH.to_vec()
            } else {
                vec![Ear::Left]
            };
            return Ok(StagedSave {
                directory,
                files,
                targets: vec![ears],
            });
        }
        let right_tuned = tuned(self.hptf_drawing_right.as_ref(), right)?;
        let (directory, files) =
            stage_tuned_profiles(&[(&left_tuned, left), (&right_tuned, right)], adjustment)?;
        Ok(StagedSave {
            directory,
            files,
            targets: vec![vec![Ear::Left], vec![Ear::Right]],
        })
    }

    /// The 196 pt bank shares its top and LFE bands with the other columns.
    /// Return the height of two object rows for the scene's metric strip.
    fn draw_meter_bank(
        &mut self,
        root: &mut egui::Ui,
        mirror_frame: Option<&crate::scene_view::SceneViewFrame>,
    ) -> Option<f32> {
        if !self.meter_bank_open
            || self.lyrics_need_space(
                root.ctx().content_rect().width() - shell::CONTROL_WIDTH - STAGE_BANK_WIDTH,
            )
        {
            return None;
        }
        let lfes: Vec<_> = mirror_frame
            .into_iter()
            .flat_map(crate::scene_view::SceneViewFrame::lfes)
            .collect();
        egui::Panel::right("meter-bank")
            .exact_size(STAGE_BANK_WIDTH)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(theme::SURFACE))
            .show(root, |ui| {
                let area = ui.max_rect();
                let painter = ui.painter_at(area);
                painter.line_segment(
                    [
                        egui::pos2(area.left() + 0.5, area.top()),
                        egui::pos2(area.left() + 0.5, area.bottom()),
                    ],
                    Stroke::new(1.0, theme::RULE),
                );
                let band =
                    egui::Rect::from_min_size(area.min, egui::vec2(area.width(), shell::TOP_BAND));
                let lfe_block = egui::Rect::from_min_max(
                    egui::pos2(area.left(), area.bottom() - shell::BOTTOM_BAND),
                    area.max,
                );
                for y in [band.bottom() - 0.5, lfe_block.top() + 0.5] {
                    painter.line_segment(
                        [egui::pos2(area.left(), y), egui::pos2(area.right(), y)],
                        Stroke::new(1.0, theme::RULE),
                    );
                }
                self.draw_bank_band(ui, band);
                let objects =
                    mirror_frame.map_or(&[][..], crate::scene_view::SceneViewFrame::objects);
                let rows_area = egui::Rect::from_min_max(
                    egui::pos2(area.left() + 1.0, band.bottom()),
                    egui::pos2(area.right(), lfe_block.top()),
                );
                let hidden =
                    mirror_frame.map_or(0, crate::scene_view::SceneViewFrame::hidden_objects);
                self.draw_meter_rows(ui, rows_area, lfe_block, objects, &lfes, hidden);
                let count = self.meter_grid.rows(mirror_frame);
                stage_page::meter_pair(rows_area, count, ui.pixels_per_point())
            })
            .inner
    }

    /// The bank's title, with the legend on hover, and the unit as a tool
    /// group: both units in view, the one in use pressed.
    fn draw_bank_band(&mut self, ui: &mut egui::Ui, band: egui::Rect) {
        let readout = self.meter_readout;
        let units = [MeterReadout::Fast, MeterReadout::Momentary];
        let labels = units.map(|unit| unit.unit().to_owned());
        let width: f32 = labels
            .iter()
            .map(|label| {
                ui.painter()
                    .layout_no_wrap(label.clone(), egui::FontId::proportional(12.0), theme::TEXT)
                    .size()
                    .x
                    + 12.0
            })
            .sum();
        let (group, clicked) = pages::tool_group_padded(
            ui,
            egui::pos2(band.right() - 10.0 - width, band.center().y - 15.0),
            &labels,
            usize::from(readout == MeterReadout::Momentary),
            12.0,
        );
        let group = ui
            .interact(group, ui.id().with("bank-unit"), egui::Sense::hover())
            .on_hover_text(tr::bank_unit_hint(
                readout.description(),
                readout.other().description(),
            ));
        let _ = group;
        if let Some(index) = clicked {
            self.meter_readout = units[index];
        }
        let title = shell::text(
            ui.painter(),
            egui::pos2(band.left() + 12.0, band.center().y),
            band.width() - width - 30.0,
            &tr::bank_title(),
            egui::FontId::proportional(12.5),
            theme::TEXT,
        );
        ui.interact(title, ui.id().with("bank-title"), egui::Sense::hover())
            .on_hover_text(tr::bank_legend());
    }

    /// The object rows share the height between the band and the LFE block,
    /// scrolling only when a row would be shorter than a readable minimum;
    /// the LFE block always has its two rows, "—" where a channel is absent.
    #[allow(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        clippy::cast_precision_loss,
        reason = "two regions of one bank share the painter and the label width"
    )]
    fn draw_meter_rows(
        &self,
        ui: &mut egui::Ui,
        rows_area: egui::Rect,
        lfe_block: egui::Rect,
        objects: &[crate::scene_view::ObjectView],
        lfes: &[crate::scene_view::LfeView],
        hidden: usize,
    ) {
        let readout = self.meter_readout;
        let signature = self
            .decoder
            .snapshot()
            .metrics()
            .and_then(DecodeMetrics::scene_signature);
        // The decoder can have advanced to another layout while the device
        // still presents an older frame. Match each LFE by its element ID.
        let lfe_names = std::array::from_fn(|i| {
            let signature = signature?;
            let element_id = lfes.get(i)?.element_id;
            let index = signature
                .lfe_element_ids()
                .iter()
                .position(|&id| id == element_id)?;
            signature.lfe_channel_labels[index]
        });
        let rows = meter_paint::bank_rows(objects, lfes, lfe_names);
        let style = meter_paint::MeterPainter::for_bank(ui.painter(), 1.0, &rows);
        let paint_row = |ui: &egui::Ui,
                         cell: egui::Rect,
                         slot: usize,
                         label: &str,
                         object: &crate::scene_view::ObjectView| {
            let inner = egui::Rect::from_center_size(
                cell.center(),
                egui::vec2(cell.width() - 24.0, meter_paint::ROW_HEIGHT),
            );
            let reading = self.object_meters.bank_row(slot, readout);
            style.row(ui.painter(), inner, label, object, reading, readout);
            let response =
                ui.interact(cell, ui.id().with(("bank-row", slot)), egui::Sense::hover());
            if slot >= crate::scene_view::LFE_METER_SLOT {
                let name = object.channel_label.map_or_else(
                    || format!("LFE {}", slot - crate::scene_view::LFE_METER_SLOT + 1),
                    str::to_owned,
                );
                response.on_hover_text(tr::bank_lfe_hint(name));
            } else {
                response.on_hover_text(meter_row_tooltip(
                    label, object, reading.1, reading.2, readout,
                ));
            }
        };

        // The LFE block: two rows, always.
        let half = (lfe_block.height() - 1.0) / 2.0;
        for index in 0..2 {
            let cell = egui::Rect::from_min_size(
                egui::pos2(
                    lfe_block.left() + 1.0,
                    lfe_block.top() + 1.0 + index as f32 * half,
                ),
                egui::vec2(lfe_block.width() - 1.0, half),
            );
            if index == 0 {
                ui.painter().line_segment(
                    [
                        egui::pos2(cell.left(), cell.bottom() - 0.5),
                        egui::pos2(cell.right(), cell.bottom() - 0.5),
                    ],
                    Stroke::new(1.0, theme::RULE_SOFT),
                );
            }
            let slot = crate::scene_view::LFE_METER_SLOT + index;
            if let Some((_, label, object)) = rows.iter().find(|(s, ..)| *s == slot) {
                paint_row(ui, cell, slot, label, object);
            } else {
                let painter = ui.painter();
                painter.text(
                    egui::pos2(cell.left() + 12.0, cell.center().y),
                    Align2::LEFT_CENTER,
                    meter_paint::lfe_label(index, None, false),
                    egui::FontId::monospace(scene3d::params::NAMEPLATE_TEXT_POINTS),
                    theme::MUTED,
                );
                painter.text(
                    egui::pos2(cell.right() - 12.0, cell.center().y),
                    Align2::RIGHT_CENTER,
                    "—",
                    egui::FontId::monospace(scene3d::params::NAMEPLATE_TEXT_POINTS),
                    theme::MUTED,
                );
            }
        }

        // The object rows.
        let object_rows: Vec<_> = rows
            .iter()
            .filter(|(slot, ..)| *slot < crate::scene_view::LFE_METER_SLOT)
            .collect();
        if object_rows.is_empty() {
            if lfes.is_empty() {
                ui.painter().text(
                    rows_area.center(),
                    Align2::CENTER_CENTER,
                    tr::bank_nothing(),
                    egui::FontId::proportional(11.0),
                    theme::MUTED,
                );
            }
            return;
        }
        let notes = usize::from(hidden > 0);
        let count = object_rows.len() + notes;
        let height = stage_page::meter_pitch(rows_area.height(), count);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rows_area));
        child.set_clip_rect(rows_area.intersect(ui.clip_rect()));
        child.spacing_mut().item_spacing = egui::Vec2::ZERO;
        egui::ScrollArea::vertical()
            .id_salt("meter-bank-rows")
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                let last = object_rows.len() + notes - 1;
                for (index, (slot, label, object)) in object_rows.into_iter().enumerate() {
                    let (cell, _) = ui.allocate_exact_size(
                        egui::vec2(rows_area.width(), height),
                        egui::Sense::hover(),
                    );
                    paint_row(ui, cell, *slot, label, object);
                    // The last row ends on the LFE block's own rule when the
                    // rows fill the column.
                    if index == last && count as f32 * height <= rows_area.height() + 0.5 {
                        continue;
                    }
                    ui.painter().line_segment(
                        [
                            egui::pos2(cell.left(), cell.bottom() - 0.5),
                            egui::pos2(cell.right(), cell.bottom() - 0.5),
                        ],
                        Stroke::new(1.0, theme::RULE_SOFT),
                    );
                }
                if hidden > 0 {
                    let (cell, _) = ui.allocate_exact_size(
                        egui::vec2(rows_area.width(), height),
                        egui::Sense::hover(),
                    );
                    ui.painter().text(
                        egui::pos2(cell.left() + 12.0, cell.center().y),
                        Align2::LEFT_CENTER,
                        tr::bank_beyond_limit(hidden),
                        egui::FontId::proportional(10.5),
                        theme::MUTED,
                    );
                }
            });
    }

    fn draw_scene(
        &mut self,
        root: &mut egui::Ui,
        mirror_frame: Option<&crate::scene_view::SceneViewFrame>,
        meter_pair: Option<f32>,
    ) {
        self.lyrics.drop_zone = None;
        // On narrow stages the transport and the sync dock share a band.
        let collapsed =
            self.lyrics_need_space(root.ctx().content_rect().width() - shell::CONTROL_WIDTH);
        self.lyrics_panel(root);
        if collapsed {
            self.draw_stage_band(root);
        }
        let decoder = self.decoder.snapshot().clone();
        let context = root.ctx().clone();
        let target_room = self.room_view();
        let mut head_command = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::BACKGROUND))
            .show(root, |ui| {
                // The toolbar band, ruled at 56 px like every top band.
                let area = ui.max_rect();
                let band =
                    egui::Rect::from_min_size(area.min, egui::vec2(area.width(), shell::TOP_BAND));
                ui.painter().line_segment(
                    [
                        egui::pos2(band.left(), band.bottom() - 0.5),
                        egui::pos2(band.right(), band.bottom() - 0.5),
                    ],
                    Stroke::new(1.0, theme::RULE),
                );
                let mut toolbar = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(band.shrink2(egui::vec2(14.0, 0.0)))
                        .layout(Layout::left_to_right(Align::Center)),
                );
                ui_kit::control_row(&mut toolbar);
                head_command = self.scene_header(&mut toolbar, mirror_frame, target_room.is_none());
                // The scene fills the rest, flush against the rules; the
                // metric strip, when shown, takes a ruled band above it.
                let mut top = band.bottom();
                if self.display_mode() == crate::lyrics::Mode::Off {
                    // Stereo and other sparse layouts have very tall rows.
                    // Bound the strip so the scene keeps the rest of the window.
                    let height = meter_pair
                        .unwrap_or(shell::BOTTOM_BAND - 1.)
                        .min(2. * shell::CELL);
                    let strip = egui::Rect::from_min_size(
                        egui::pos2(area.left(), top),
                        egui::vec2(area.width(), height),
                    );
                    metric_strip(ui, strip, &decoder);
                    top = strip.bottom();
                    ui.painter().line_segment(
                        [
                            egui::pos2(area.left(), top - 0.5),
                            egui::pos2(area.right(), top - 0.5),
                        ],
                        Stroke::new(1.0, theme::RULE),
                    );
                }
                let mut stage = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(egui::Rect::from_min_max(
                            egui::pos2(area.left(), top),
                            area.max,
                        ))
                        .layout(Layout::top_down(Align::Min)),
                );
                self.draw_stage(&mut stage, &decoder, mirror_frame, target_room);
            });
        if let Some(command) = head_command {
            self.apply_head_command(command, &context);
        }
    }

    fn draw_tracking_status(
        &mut self,
        ui: &mut egui::Ui,
        frame: Option<&crate::scene_view::SceneViewFrame>,
    ) {
        let Some(frame) = frame else {
            return;
        };
        let tracking = frame.tracking();
        if tracking.unsupported > 0 {
            menu::warning(ui, &tr::scene_fallback_objects(tracking.unsupported));
        }
        if tracking.head_relative > 0
            && self.output.settings().mode.resolved() == SpatialBackendKind::SystemSpatial
        {
            menu::warning(ui, &tr::scene_head_unsupported());
            let ready = !self.output.settings_pending() && self.pending_output_change.is_none();
            if menu::item_enabled(ui, &tr::scene_use_binaural(), ready).clicked() {
                ui.close();
                let mut settings = self.output.settings().clone();
                settings.mode = SpatialBackendKind::SafBinaural;
                self.change_output_settings(settings, ui.ctx());
            }
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "the scene toolbar's controls and its menu, in screen order"
    )]
    fn scene_header(
        &mut self,
        ui: &mut egui::Ui,
        frame: Option<&crate::scene_view::SceneViewFrame>,
        posture: bool,
    ) -> Option<head_puck::Command> {
        let tracking = frame.map(crate::scene_view::SceneViewFrame::tracking);
        let silent = frame.and_then(|f| {
            self.fade_silent_objects.then(|| {
                self.object_meters
                    .faded_out(f.objects().len(), self.meter_readout)
            })
        });
        let warning = tracking.is_some_and(|t| {
            t.unsupported > 0
                || (t.head_relative > 0
                    && self.output.settings().mode.resolved() == SpatialBackendKind::SystemSpatial)
        });
        let width = ui.available_width();
        let compact = width < 795.;
        let camera_available = self.camera_available();
        let mut overflow = width < 600. || (camera_available && compact);
        ui.horizontal(|ui| {
            let gap = if width < 430. {
                3.
            } else if compact {
                4.
            } else {
                6.
            };
            ui.spacing_mut().item_spacing.x = gap;
            ui.spacing_mut().button_padding.x = gap + 1.;
            if width >= 1330. || (width >= 855. && !camera_available) {
                ui.heading(RichText::new(tr::scene_title()).color(theme::TEXT));
            }
            let command = self.draw_head_puck(ui);
            if self.scene_renderer_ready && posture {
                let action = if self.listener_seated {
                    tr::scene_stand_up()
                } else {
                    tr::scene_sit_down()
                };
                // From inside there is nobody to see sitting. The button stays,
                // so that the ones beside it do not move.
                let seen = !self.camera.is_listener();
                if ui.add_enabled(seen, egui::Button::new(action)).clicked() {
                    self.listener_seated = !self.listener_seated;
                    ui.ctx().request_repaint();
                }
            }
            // Measure translated actions before placing the camera group.
            let options = scene_button_space(ui, "...");
            let recenter = self.owns_head_orientation();
            let right = options
                + if recenter {
                    scene_button_space(ui, &tr::scene_recenter())
                } else {
                    0.0
                };
            #[cfg(video_export)]
            let export = scene_button_space(ui, &tr::scene_export_short());
            #[cfg(not(video_export))]
            let export = 0.0;
            let panel = scene_button_space(ui, &tr::scene_panel());
            let actions = right + export + panel + gap;
            let lyric_width = scene_button_space(ui, &self.lyric_menu_name());
            let centre = ui.max_rect().center().x;
            let left = centre - ui.next_widget_position().x;
            let free = ui.max_rect().right() - centre;
            // Keep the group centred. If the projection pair does not fit,
            // keep the views and offer the rest in the View menu.
            let groups = [true, false].map(|full| (Self::camera_tools_width(ui, full), full));
            let place = |left: f32| {
                groups.into_iter().find_map(|(tools, full)| {
                    let wing = tools / 2. + gap;
                    if left >= wing && free >= wing + actions + lyric_width {
                        Some((tools, full, false))
                    } else if left >= wing + lyric_width && free >= wing + actions {
                        Some((tools, full, true))
                    } else {
                        None
                    }
                })
            };
            let camera_fits = camera_available && width >= 580.;
            // The counters make room for the views: spelled out, then in one
            // word each, then without the silent one, then only in the menu.
            let mut counters = (silent, compact);
            if !overflow && camera_fits {
                let steps = [counters, (silent, true), (None, true)];
                let fitting = steps.into_iter().find(|(silent, short)| {
                    let counters = tracking_counts_width(ui, silent.is_some(), *short);
                    place(left - counters).is_some()
                });
                if let Some(fitting) = fitting {
                    counters = fitting;
                } else {
                    overflow = place(left).is_some();
                }
            }
            if !overflow {
                tracking_counts(ui, tracking, counters.0, counters.1);
            }
            // The menu has whatever the row does not.
            overflow |= counters.0 != silent;
            let left = centre - ui.next_widget_position().x;
            let camera = camera_fits.then(|| place(left)).flatten();
            let lyric_left = camera.is_some_and(|(_, _, before)| before);
            if lyric_left {
                self.lyric_menu(ui);
            }
            if let Some((tools, full, _)) = camera {
                ui.add_space((centre - tools / 2. - ui.next_widget_position().x).max(0.));
                self.draw_camera_tools(ui, full);
            }
            if !lyric_left {
                self.lyric_menu(ui);
            }
            let inline_panel = ui.available_width() >= right + export + panel;
            let inline_camera = camera.is_some_and(|(_, full, _)| full);
            if inline_panel
                && ui
                    .add(egui::Button::new(tr::scene_panel()).selected(self.lyrics.open))
                    .on_hover_text(tr::scene_panel_hint())
                    .clicked()
            {
                self.lyrics.open = !self.lyrics.open;
                ui.ctx().request_repaint();
            }
            let meters = tr::stage_meter_toggle();
            if ui.available_width() >= right + export + scene_button_space(ui, &meters) + gap
                && !self.lyrics_need_space(
                    ui.ctx().content_rect().width() - shell::CONTROL_WIDTH - STAGE_BANK_WIDTH,
                )
                && ui
                    .add(egui::Button::new(meters).selected(self.meter_bank_open))
                    .on_hover_text(tr::bank_title())
                    .clicked()
            {
                self.meter_bank_open = !self.meter_bank_open;
                ui.ctx().request_repaint();
            }
            #[cfg(video_export)]
            {
                let open = self.export_window.is_some();
                let label = if ui.available_width()
                    >= right + scene_button_space(ui, &tr::scene_export())
                {
                    tr::scene_export()
                } else {
                    tr::scene_export_short()
                };
                if ui
                    .add_enabled(
                        open || self.decoder.snapshot().metrics().is_some(),
                        egui::Button::new(label).selected(open),
                    )
                    .clicked()
                {
                    self.toggle_export();
                }
            }
            let inline_recenter = recenter && ui.available_width() >= right;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let options = ui.add(egui::Button::new(RichText::new("...").color(if warning {
                    theme::WARNING
                } else {
                    theme::TEXT
                })));
                menu::show_end(&options, |ui| {
                    ui.set_min_width(180.);
                    if overflow {
                        tracking_band(ui, tracking, silent);
                    }
                    let recenter = recenter && !inline_recenter;
                    let camera = camera_available && !inline_camera;
                    if !inline_panel
                        && menu::choice(ui, &tr::scene_panel(), self.lyrics.open).clicked()
                    {
                        self.lyrics.open = !self.lyrics.open;
                        ui.close();
                    }
                    if recenter && menu::item(ui, &tr::scene_recenter()).clicked() {
                        self.recenter_listener();
                        ui.close();
                    }
                    if camera {
                        self.camera_menu(ui);
                    }
                    if !inline_panel || recenter || camera {
                        menu::rule(ui);
                    }
                    if menu::item(ui, &tr::scene_diagnostics()).clicked() {
                        self.show_diagnostics(ui.ctx());
                        ui.close();
                    }
                    if menu::choice(ui, &tr::bank_title(), self.meter_bank_open).clicked() {
                        self.meter_bank_open = !self.meter_bank_open;
                        ui.close();
                    }
                    if self.virtual_speakers_playing().is_some() {
                        let shown = &mut self.preferences.speakers_on_stage;
                        if menu::choice(ui, &tr::room_stage_menu(), *shown).clicked() {
                            *shown = !*shown;
                            ui.close();
                        }
                    }
                    if menu::item(ui, &tr::stage_visual_settings()).clicked() {
                        self.select_settings_section(settings_window::SettingsSection::Visual);
                        self.shell.open(shell::Page::Settings);
                        ui.close();
                    }
                    if warning {
                        self.draw_tracking_status(ui, frame);
                    }
                });
                options.on_hover_text(if warning {
                    tr::scene_options_warning()
                } else {
                    tr::scene_options()
                });
                if inline_recenter
                    && ui
                        .button(tr::scene_recenter())
                        .on_hover_text(
                            self.preferences
                                .shortcuts
                                .hint(&tr::scene_recenter_hint(), [Action::Recenter]),
                        )
                        .clicked()
                {
                    self.recenter_listener();
                }
            });
            command
        })
        .inner
    }

    /// The object scene stage.
    ///
    /// The `STAGE`-filled, hairline-bordered frame is unchanged from when this
    /// was a text-only box: the 3D view paints onto the same ground so there is
    /// no seam, and it deliberately gets no darker "viewport" backdrop of its
    /// own — that is the surest way to break the paper metaphor.
    ///
    #[allow(
        clippy::too_many_lines,
        reason = "stage geometry and labels share one frame and unit selection"
    )]
    fn draw_stage(
        &mut self,
        ui: &mut egui::Ui,
        decoder: &DecoderSnapshot,
        mirror_frame: Option<&crate::scene_view::SceneViewFrame>,
        target_room: Option<scene3d::room::RoomView>,
    ) {
        let outer = ui.available_rect_before_wrap();
        self.lyric_drop_zone(ui, outer);
        if outer.width() <= 40. || outer.height() <= 40. {
            return;
        }
        ui.advance_cursor_after_rect(outer);
        // The camera and the subtitle band have separate regions and hit
        // areas. Their contents share a single GPU pass.
        let inset = 19.;
        let base = outer.shrink(inset);
        let mut lyrics = self.playback_lyrics(ui.ctx(), base.aspect_ratio());
        let (canvas, caption_card) = lyrics.as_mut().map_or((base, None), |layer| {
            layer.fit_player(outer, inset, self.lyrics.page)
        });
        let rect = lyrics.as_ref().map_or(canvas, |f| f.scene_rect(canvas));
        let page = lyrics.as_ref().is_some_and(|f| f.pose.page >= 1.);
        let mut surround = outer;
        surround.max.y = rect.bottom() + inset;
        ui.painter().rect(
            surround,
            0.,
            theme::STAGE,
            Stroke::new(1., theme::BORDER),
            egui::StrokeKind::Inside,
        );
        // The subtitle band: flush under the scene, split from it by one rule.
        if let Some(card) = caption_card {
            ui.painter().rect_filled(
                egui::Rect::from_min_max(egui::pos2(card.left(), card.top() - 1.), card.max),
                0.,
                theme::SURFACE,
            );
            ui.painter().line_segment(
                [
                    egui::pos2(card.left(), card.top() - 0.5),
                    egui::pos2(card.right(), card.top() - 0.5),
                ],
                Stroke::new(1., theme::RULE),
            );
        }
        let camera_response = ui.interact(
            rect,
            ui.id().with("object-camera"),
            egui::Sense::click_and_drag(),
        );
        if !page {
            self.drive_camera(ui, &camera_response);
        }
        // Only now: a drag in the listener's view has just turned the head, and
        // whatever is locked to it turns in the same frame.
        let now = Instant::now();
        let pose = self.stage_pose();
        let room_view = self.room_switch.follow(target_room, pose, now);
        if self.room_switch.moving(now) {
            ui.ctx().request_repaint();
        }
        let room = room_view
            .as_ref()
            .map(|(view, progress)| scene3d::switch::InRoom {
                view,
                progress: *progress,
            });
        // The room view turns head-locked objects itself, and so does the
        // switch on the way into it. Speakers play them where they stand.
        let turns = room.is_none() && self.virtual_speakers_playing().is_none();
        let rotated = if turns {
            mirror_frame
                .copied()
                .map(|frame| frame.in_world_space(pose))
        } else {
            None
        };
        let mirror_frame = rotated.as_ref().or(mirror_frame);
        // The mirror is gated on the decoder's current playback key, so a frame
        // written before a seek, a source change or a device recovery is
        // rejected rather than drawn and the stage falls back to an empty room.
        // Off Windows nothing ever writes it, so that is the permanent state.
        //
        // These are locals because a SceneObject borrows its trail out of the
        // frame, which on `self` would be a self-referential struct. The array
        // is sized to the object budget, so it costs no allocation either way.
        let mut objects = [scene3d::scene::SceneObject::default(); crate::scene_view::METER_SLOTS];
        let mut hidden_objects = 0usize;
        let mut object_count = 0usize;
        let levels = *self.object_meters.levels(self.meter_readout);
        if let Some(mirrored) = mirror_frame {
            hidden_objects = mirrored.hidden_objects();
            for slot in 0..mirrored.objects().len() {
                objects[slot] = self.scene_object(mirrored, slot, &levels, true);
                object_count = object_count.saturating_add(1);
            }
        }
        let mut nameplate_count = object_count;
        let lfe_count = mirror_frame.map_or(0, |frame| frame.lfes().count());
        for (index, lfe) in mirror_frame
            .into_iter()
            .flat_map(crate::scene_view::SceneViewFrame::lfes)
            .enumerate()
        {
            objects[nameplate_count] = scene3d::scene::SceneObject {
                display_number: 0,
                lfe_slot: Some((index, lfe_count)),
                active: lfe.active,
                gain: lfe.gain,
                loudness: levels[crate::scene_view::LFE_METER_SLOT + index],
                presence: self.object_meters.drawn_presence(
                    crate::scene_view::LFE_METER_SLOT + index,
                    self.fade_silent_objects,
                    self.meter_readout,
                ),
                ..Default::default()
            };
            nameplate_count += 1;
        }
        let nameplates = &objects[..nameplate_count];
        let objects = &objects[..object_count];
        let (mut camera, mut board) =
            scene3d::screen::place(self.camera, room, lyrics.as_mut(), self.lyrics.page);
        // Only the projected glass claims the wheel. A zoom elsewhere changes
        // the projection, so fit it again from the flat player layout.
        if !page && self.zoom_camera(ui, &camera_response, canvas, lyrics.as_ref()) {
            if let Some(f) = &mut lyrics {
                f.fit_player(outer, inset, self.lyrics.page);
            }
            (camera, board) =
                scene3d::screen::place(self.camera, room, lyrics.as_mut(), self.lyrics.page);
        }
        let protected = lyrics.as_ref().and_then(|f| f.protected(canvas));
        let hide_objects = lyrics.as_ref().is_some_and(|f| f.style.hides_objects());
        if let Some(f) = &mut lyrics {
            self.move_cover(ui.ctx(), canvas, f);
            self.interact_lyrics(ui, &camera_response, canvas, f);
            for (key, region) in [
                (
                    "floating-display",
                    egui::Rect::from_min_max(canvas.min, rect.right_top()),
                ),
                ("subtitles", caption_card.unwrap_or(egui::Rect::NOTHING)),
            ] {
                if region.height() > 0.5 {
                    let response = ui.interact(region, ui.id().with(key), egui::Sense::click());
                    self.interact_lyrics(ui, &response, canvas, f);
                }
            }
        }
        let on_display = lyrics
            .as_ref()
            .zip(camera_response.interact_pointer_pos())
            .is_some_and(|(f, at)| f.hit(at, canvas).is_some());
        if !page && self.camera.is_listener() && camera_response.double_clicked() && !on_display {
            self.face_front(ui.ctx());
        }
        if self.scene_renderer_ready && rect.width() > 0.0 && rect.height() > 0.0 {
            if page {
                self.scene_mesh.clear();
            } else {
                scene3d::scene::build(
                    &mut self.scene_mesh,
                    &camera,
                    rect.size(),
                    scene3d::scene::SceneInput {
                        board,
                        hide_objects,
                        objects,
                        show_element_numbers: self.object_numbers_visible,
                        hide_floor_marks: false,
                        levels: if self.object_loudness_visible {
                            scene3d::scene::LevelDisplay::Footprints
                        } else {
                            scene3d::scene::LevelDisplay::Off
                        },
                        // Not from the mirror: the presentation's LFE layout is
                        // known as soon as the decoder reports metrics, well
                        // before the render callback produces a first quantum,
                        // and the slot should be drawn correctly from then on.
                        has_lfe: decoder.metrics().is_some_and(DecodeMetrics::has_lfe),
                        lfe_channel_labels: decoder
                            .metrics()
                            .and_then(DecodeMetrics::scene_signature)
                            .map_or([None; 2], |s| s.lfe_channel_labels),
                        lfe_count: decoder.metrics().map_or(0, DecodeMetrics::lfe_count),
                        figure: scene3d::figure::Figure::from_pose(pose),
                        seating: ui.ctx().animate_bool_with_time(
                            egui::Id::new("listener-seated"),
                            self.listener_seated,
                            scene3d::switch::Stages::SEATING_SECONDS,
                        ),
                        skin: self.skins.active.as_ref(),
                        room,
                    },
                );
            }
            let matrix = camera.view_projection(rect.width() / rect.height());
            let callback =
                scene3d::gpu::SceneCallback::new(&self.scene_mesh, matrix).with_lyrics(lyrics);
            if !callback.is_empty() {
                ui.painter().add(callback.into_shape(canvas));
            }
        }

        self.lyric_return_button(ui, listener_view::beside_plan(canvas, rect, &self.camera));
        self.lyrics.draw_notice(ui, canvas);
        if page {
            return;
        }
        if self.object_loudness_visible && !hide_objects {
            meter_paint::nameplates(
                ui.painter(),
                &camera,
                rect,
                nameplates,
                room,
                self.meter_readout,
                1.0,
                protected,
            );
        }
        if !hide_objects && let Some(side) = listener_view::plan_side(rect) {
            listener_view::plan(ui.painter(), rect, side, &camera, rect, objects, room, 1.0);
        }
        let view = egui::Rect::from_min_max(canvas.min, rect.max);
        self.scene_aspect = view.width() / view.height().max(f32::EPSILON);
        self.draw_camera_readout(ui, rect, if hide_objects { 0 } else { hidden_objects });
    }

    /// One mirrored object as the scene draws it: the stage with its trail,
    /// the playback bar's thumbnail without.
    fn scene_object<'a>(
        &self,
        mirrored: &'a crate::scene_view::SceneViewFrame,
        slot: usize,
        levels: &[f32],
        trail: bool,
    ) -> scene3d::scene::SceneObject<'a> {
        let object = &mirrored.objects()[slot];
        let mut drawn = scene3d::scene::SceneObject {
            channel_label: object.channel_label,
            display_number: object_display_number(slot),
            element_id: object.element_id,
            lfe_slot: None,
            position: object.position,
            active: object.active,
            gain: object.gain,
            loudness: levels.get(slot).copied().unwrap_or(0.0),
            presence: self.object_meters.drawn_presence(
                slot,
                self.fade_silent_objects,
                self.meter_readout,
            ),
            head_locked: object.tracking.head_locked(),
            screen_reference: object.screen_reference,
            ..Default::default()
        };
        if trail {
            drawn.trail = mirrored.trail(slot);
            drawn.trail_jumps = mirrored.trail_jumps(slot);
            drawn.trail_loudness = if self.meter_readout == MeterReadout::Momentary {
                mirrored.trail_momentary(slot)
            } else {
                mirrored.trail_loudness(slot)
            };
        }
        drawn
    }

    /// The playback bar's live thumbnail: the scene the stage would show, at a
    /// fixed view, from the frame this pass read. `false` when there is
    /// nothing live to draw and the cover should stand in.
    pub(super) fn draw_stage_thumbnail(
        &mut self,
        painter: &egui::Painter,
        rect: egui::Rect,
        mirror_frame: Option<&crate::scene_view::SceneViewFrame>,
    ) -> bool {
        let Some(frame) = mirror_frame else {
            return false;
        };
        let lfe_count = frame.lfes().count();
        if !self.scene_renderer_ready || (frame.objects().is_empty() && lfe_count == 0) {
            return false;
        }
        let pose = self.output.head_snapshot().pose;
        let frame = (*frame).in_world_space(pose);
        let levels = self.object_meters.levels(self.meter_readout);
        let lfe_levels = &levels[crate::scene_view::LFE_METER_SLOT..][..lfe_count];
        let mut objects =
            [scene3d::scene::SceneObject::default(); crate::scene_view::MAX_VIEW_OBJECTS];
        let count = frame.objects().len();
        for (slot, object) in objects.iter_mut().enumerate().take(count) {
            *object = self.scene_object(&frame, slot, levels, false);
        }
        let camera = scene3d::thumbnail::camera();
        scene3d::scene::build(
            &mut self.thumbnail_mesh,
            &camera,
            rect.size(),
            scene3d::thumbnail::input(&objects[..count], lfe_levels, pose),
        );
        let callback = scene3d::gpu::SceneCallback::new(
            &self.thumbnail_mesh,
            camera.view_projection(rect.width() / rect.height()),
        );
        painter.add(callback.for_thumbnail().into_shape(rect));
        true
    }

    /// Live camera state, bottom-left of the stage.
    ///
    /// `faces` is the number of an axis-aligned box's faces still turned toward
    /// the viewer. It drops below three as the view approaches an axis, which is
    /// exactly when three-tone shading stops separating faces and the projection
    /// stops carrying depth — so it is worth showing rather than discovering.
    fn draw_camera_readout(&self, ui: &mut egui::Ui, stage: egui::Rect, hidden_objects: usize) {
        let faces = scene3d::mesh::visible_face_count(self.camera.direction());
        let under = ui.painter().add(egui::Shape::Noop);
        let mut corner = egui::Rect::from_min_max(stage.left_bottom(), stage.left_bottom());
        if hidden_objects > 0 {
            // The object array is fixed so the audio thread never allocates, so
            // a scene past the budget is genuinely incomplete on screen and has
            // to admit it rather than quietly showing the first twenty.
            corner |= ui.painter().text(
                egui::pos2(stage.left(), stage.bottom() - 18.0),
                Align2::LEFT_BOTTOM,
                tr::stage_more_not_shown(hidden_objects),
                egui::FontId::monospace(10.0),
                theme::WARNING,
            );
        }
        let listener = self.camera.is_listener();
        let text = if listener {
            listener_view::readout(&self.camera)
        } else {
            format!(
                "{}   az {:.0}°   el {:.0}°   zoom {:.2}   faces/box {faces}",
                self.camera.projection_mode().label(),
                self.camera.azimuth_degrees(),
                self.camera.elevation_degrees(),
                self.camera.ortho_height(),
            )
        };
        corner |= ui.painter().text(
            egui::pos2(stage.left(), stage.bottom() - 4.0),
            Align2::LEFT_BOTTOM,
            text,
            egui::FontId::monospace(10.0),
            if faces < 3 && !listener {
                theme::WARNING
            } else {
                theme::MUTED
            },
        );
        // From inside, the floor runs right under this corner, footprints and
        // all. The picture gives way to what is written there.
        let entered = self.camera.entered();
        if entered > 0.0 {
            corner.min.y -= 4.0;
            corner.max.x += 8.0;
            let ground = theme::STAGE.gamma_multiply(entered);
            ui.painter()
                .set(under, egui::Shape::rect_filled(corner, 0.0, ground));
        }
    }

    /// Orbit and pan. Every angle stays reachable — this is an inspection
    /// tool, and a single fixed viewpoint leaves object positions ambiguous.
    fn drive_camera(&mut self, ui: &egui::Ui, response: &egui::Response) {
        let viewport_height = response.rect.height();
        if self.camera.is_listener() {
            self.drive_listener(ui, response);
        } else {
            self.listener_view = listener_view::ListenerView::default();
        }
        if response.dragged() && !self.camera.is_listener() {
            self.camera.cancel_animation();
            let delta = response.drag_delta();
            if ui.input(|input| input.modifiers.shift) {
                self.camera.pan([delta.x, delta.y], viewport_height);
            } else {
                self.camera.orbit([delta.x, delta.y]);
            }
        }
        let delta_seconds = ui.input(|input| input.stable_dt);
        if self.camera.advance(delta_seconds) {
            ui.ctx().request_repaint();
        }
    }

    fn zoom_camera(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        canvas: egui::Rect,
        lyrics: Option<&crate::lyrics::layout::Frame>,
    ) -> bool {
        let Some(point) = response.hover_pos() else {
            return false;
        };
        let (alt, scroll) = ui.input(|i| (i.modifiers.alt, i.smooth_scroll_delta.y));
        if alt
            || scroll.abs() <= f32::EPSILON
            || lyrics.is_some_and(|f| f.can_browse(point, canvas))
        {
            return false;
        }
        ui.input_mut(|i| i.smooth_scroll_delta.y = 0.);
        self.camera.cancel_animation();
        self.camera.zoom(-scroll);
        true
    }

    /// Whether there is a scene on the stage to look at from somewhere else.
    fn camera_available(&self) -> bool {
        self.scene_renderer_ready && self.display_mode() != crate::lyrics::Mode::Page
    }

    /// The named viewpoints and the projection as two tool groups in the
    /// scene toolbar (design A), not floating over the scene.
    fn camera_tools() -> ([String; 6], [String; 2]) {
        (
            [
                tr::camera_iso(),
                tr::camera_top(),
                tr::camera_back(),
                tr::camera_side(),
                tr::camera_listener(),
                tr::camera_reset(),
            ],
            [
                scene3d::camera::ProjectionMode::Orthographic
                    .label()
                    .to_owned(),
                scene3d::camera::ProjectionMode::Perspective
                    .label()
                    .to_owned(),
            ],
        )
    }

    fn camera_tools_width(ui: &egui::Ui, full: bool) -> f32 {
        let (presets, projections) = Self::camera_tools();
        presets
            .iter()
            .chain(&projections)
            .take(if full { 8 } else { 5 })
            .map(|label| pages::button_width(ui, label) - 24.0 + CAMERA_TOOL_PADDING)
            .sum::<f32>()
            + if full { 6.0 } else { 0. }
    }

    fn draw_camera_tools(&mut self, ui: &mut egui::Ui, full: bool) {
        use scene3d::camera::{Preset, ProjectionMode};
        let (presets, projections) = Self::camera_tools();
        let width = Self::camera_tools_width(ui, full);
        let (area, _) = ui.allocate_exact_size(egui::vec2(width, 30.0), egui::Sense::hover());
        let views = Preset::ALL.len();
        let listener = self.camera.is_listener();
        let (group, clicked) = pages::tool_group_padded(
            ui,
            area.left_top(),
            if full { &presets } else { &presets[..views] },
            // The others are angles to go to. This one is a view to be in.
            if listener { views - 1 } else { usize::MAX },
            CAMERA_TOOL_PADDING,
        );
        let right = pages::tool_group_width(ui, &presets[..views], CAMERA_TOOL_PADDING);
        let cell = egui::Rect::from_min_max(
            egui::pos2(
                group.left()
                    + pages::tool_group_width(ui, &presets[..views - 1], CAMERA_TOOL_PADDING),
                group.top(),
            ),
            egui::pos2(group.left() + right, group.bottom()),
        );
        ui.interact(cell, ui.id().with("listener-view"), egui::Sense::hover())
            .on_hover_text(self.listener_hint());
        if let Some(key) = self.preferences.shortcuts.label(Action::NextView) {
            let others = egui::Rect::from_min_max(group.min, cell.left_bottom());
            ui.interact(others, ui.id().with("next-view"), egui::Sense::hover())
                .on_hover_text(tr::camera_next_hint(key));
        }
        if let Some(index) = clicked {
            self.apply_camera_choice(Preset::ALL.get(index).copied(), ui.ctx());
        }
        if !full {
            return;
        }
        let mode = self.camera.projection_mode();
        // The listener sees in perspective, whatever the view outside is set to.
        let (projection, clicked) = ui
            .add_enabled_ui(!listener, |ui| {
                pages::tool_group_padded(
                    ui,
                    egui::pos2(group.right() + 6.0, area.top()),
                    &projections,
                    usize::from(listener || mode == ProjectionMode::Perspective),
                    CAMERA_TOOL_PADDING,
                )
            })
            .inner;
        if listener {
            return;
        }
        ui.interact(projection, ui.id().with("projection"), egui::Sense::hover())
            .on_hover_text(match mode {
                ProjectionMode::Orthographic => tr::camera_to_perspective(),
                ProjectionMode::Perspective => tr::camera_to_orthographic(),
            });
        if clicked.is_some_and(|i| (i == 1) != (mode == ProjectionMode::Perspective)) {
            self.camera.toggle_projection();
        }
    }

    /// The same choices as a submenu, for a toolbar too narrow to hold them.
    fn camera_menu(&mut self, ui: &mut egui::Ui) {
        use scene3d::camera::{Preset, ProjectionMode};
        let (presets, _) = Self::camera_tools();
        menu::sub(ui, &tr::camera_view(), |ui| {
            let listener = self.camera.is_listener();
            for (index, label) in presets.iter().enumerate() {
                let preset = Preset::ALL.get(index).copied();
                let response = if preset == Some(Preset::Listener) {
                    menu::choice(ui, label, listener).on_hover_text(self.listener_hint())
                } else {
                    menu::item(ui, label)
                };
                if response.clicked() {
                    self.apply_camera_choice(preset, ui.ctx());
                    ui.close();
                }
            }
            menu::rule(ui);
            let mode = self.camera.projection_mode();
            for wanted in [ProjectionMode::Orthographic, ProjectionMode::Perspective] {
                let chosen = !listener && mode == wanted;
                if menu::choice_enabled(ui, wanted.label(), chosen, !listener).clicked() {
                    if mode != wanted {
                        self.camera.toggle_projection();
                    }
                    ui.close();
                }
            }
        });
    }

    /// A preset fitted to the scene as last drawn, or `None` to reset.
    fn apply_camera_choice(
        &mut self,
        preset: Option<scene3d::camera::Preset>,
        context: &egui::Context,
    ) {
        let inside = self.camera.is_listener();
        if let Some(preset) = preset {
            self.camera.apply_preset(preset, self.scene_aspect);
        } else {
            self.camera.reset_view();
        }
        if inside && self.camera.is_listener() {
            // Like any preset, one more press goes back to where it starts.
            self.face_front(context);
        } else if inside != self.camera.is_listener() && lyric_ui::reduced(context) {
            // The eye flies in and out. Not for someone who asked for less.
            self.camera.advance(1.0);
        }
    }

    fn listener_hint(&self) -> String {
        if self.listener_heading().1 {
            tr::camera_listener_hint_turns()
        } else {
            tr::camera_listener_hint_glance()
        }
    }

    fn draw_bitstream_details_window(&mut self, context: &egui::Context) {
        if !self.bitstream_details_open {
            return;
        }
        let Some(source) = self.inspected_source() else {
            self.bitstream_details_open = false;
            return;
        };
        let state = self.inspection.state(source.path());
        let mut requested_action = None;
        let remains_open = context.show_viewport_immediate(
            egui::ViewportId::from_hash_of("bitstream-details"),
            egui::ViewportBuilder::default()
                .with_title(tr::bitstream_window_title())
                .with_icon(crate::app_icon::load())
                .with_inner_size([760.0, 680.0])
                .with_min_inner_size([576.0, 420.0]),
            |root, _class| {
                let close_requested = root.ctx().input(|input| input.viewport().close_requested());
                requested_action = bitstream_ui::draw_details(root, source, state);
                !close_requested
            },
        );
        self.bitstream_details_open = remains_open;
        self.handle_bitstream_action(requested_action);
    }
}

/// The interface's name for a playback mode. `PlaybackMode::label` stays
/// English for the library worker's messages.
pub(crate) fn playback_mode_label(mode: PlaybackMode, demo: bool) -> String {
    match mode {
        PlaybackMode::Sequential if demo => tr::transport_play_once(),
        PlaybackMode::Sequential => tr::playback_sequential(),
        PlaybackMode::RepeatOne => tr::playback_repeat_one(),
        PlaybackMode::RepeatAll => tr::playback_repeat_all(),
        PlaybackMode::Shuffle => tr::playback_shuffle(),
    }
}

/// The interface's name for an output mode. `SpatialBackendKind::label`
/// stays English: the renderer also writes it into its device label.
pub(crate) fn backend_mode_name(mode: SpatialBackendKind) -> String {
    match mode {
        SpatialBackendKind::Automatic => tr::mode_automatic(),
        SpatialBackendKind::WindowsSpatialAudio => tr::mode_windows_passthrough(),
        SpatialBackendKind::SystemSpatial => tr::mode_system_spatial(),
        SpatialBackendKind::SafBinaural => tr::mode_software_binaural(),
    }
}

#[derive(Default)]
pub(super) struct TimelineInteraction {
    seek_target: Option<u64>,
    dragging: bool,
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "the normalized UI slider is clamped to a finite 0..=1 range"
)]
fn normalized_frame(value: f32, duration_frames: u64) -> u64 {
    if !value.is_finite() || duration_frames == 0 {
        return 0;
    }
    (f64::from(value.clamp(0.0, 1.0)) * duration_frames as f64).round() as u64
}

fn format_timestamp(frames: u64, sample_rate: u32) -> String {
    if sample_rate == 0 {
        return "--:--".to_owned();
    }
    let total_seconds = frames / u64::from(sample_rate);
    let seconds = total_seconds % 60;
    let minutes = (total_seconds / 60) % 60;
    let hours = total_seconds / 3_600;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

fn transport_slider(ui: &mut egui::Ui, value: &mut f32, width: f32) -> egui::Response {
    ui.spacing_mut().interact_size.y = 18.0;
    ui.spacing_mut().slider_width = width;
    ui.add(ui_kit::slider(
        egui::Slider::new(value, 0.0..=1.0).show_value(false),
    ))
}

/// Coming back from nothing at all, there has to be something to hear.
fn toggle_mute(volume: &mut f32, muted: &mut bool) {
    if *muted && *volume <= f32::EPSILON {
        *volume = 0.5;
    }
    *muted = !*muted;
}

/// One press of a volume key: to the next twentieth, so that as many presses
/// back lead to the same place. More of it is meant to be heard and ends a
/// mute, less of it is not.
fn step_volume(volume: &mut f32, muted: &mut bool, up: bool) {
    const STEPS: f32 = 20.0;
    let at = *volume * STEPS;
    let to = if up {
        (at + 0.01).floor() + 1.0
    } else {
        (at - 0.01).ceil() - 1.0
    };
    *volume = to.clamp(0.0, STEPS) / STEPS;
    *muted = *volume <= f32::EPSILON || *muted && !up;
}

fn volume_control(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    volume: &mut f32,
    muted: &mut bool,
    keys: &Shortcuts,
) {
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            if speaker_button(ui, *muted, *volume, keys).clicked() {
                toggle_mute(volume, muted);
            }

            let slider_width = (rect.width() - 28.0 - ui.spacing().item_spacing.x).max(56.0);
            let response = transport_slider(ui, volume, slider_width);
            if response.changed() {
                *muted = *volume <= f32::EPSILON;
            }
            response.on_hover_text(volume_hint(*volume, keys));
        },
    );
}

/// The volume, and the keys that change it.
fn volume_hint(volume: f32, keys: &Shortcuts) -> String {
    let level = tr::transport_volume(format!("{:.0}", volume * 100.0));
    keys.hint(&level, [Action::VolumeDown, Action::VolumeUp])
}

fn speaker_button(ui: &mut egui::Ui, muted: bool, volume: f32, keys: &Shortcuts) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
    let does = if muted {
        tr::transport_unmute()
    } else {
        tr::transport_mute()
    };
    let response = response.on_hover_text(keys.hint(&does, [Action::Mute]));
    let fill = if response.hovered() {
        theme::HOVER
    } else {
        theme::SURFACE
    };
    ui.painter().rect_filled(rect, 0.0, fill);
    ui.painter().rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0, theme::BORDER),
        egui::StrokeKind::Inside,
    );

    let center = rect.center();
    let color = if muted { theme::WARNING } else { theme::MUTED };
    ui.painter().rect_filled(
        egui::Rect::from_min_max(
            egui::pos2(center.x - 9.0, center.y - 3.0),
            egui::pos2(center.x - 5.0, center.y + 3.0),
        ),
        0.0,
        color,
    );
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(center.x - 5.0, center.y - 4.0),
            egui::pos2(center.x + 1.0, center.y - 8.0),
            egui::pos2(center.x + 1.0, center.y + 8.0),
            egui::pos2(center.x - 5.0, center.y + 4.0),
        ],
        color,
        Stroke::NONE,
    ));

    if muted {
        ui.painter().line_segment(
            [
                egui::pos2(center.x + 5.0, center.y - 4.0),
                egui::pos2(center.x + 11.0, center.y + 4.0),
            ],
            Stroke::new(1.5, color),
        );
        ui.painter().line_segment(
            [
                egui::pos2(center.x + 11.0, center.y - 4.0),
                egui::pos2(center.x + 5.0, center.y + 4.0),
            ],
            Stroke::new(1.5, color),
        );
    } else if volume > f32::EPSILON {
        ui.painter().line_segment(
            [
                egui::pos2(center.x + 5.0, center.y - 4.0),
                egui::pos2(center.x + 8.0, center.y),
            ],
            Stroke::new(1.5, color),
        );
        ui.painter().line_segment(
            [
                egui::pos2(center.x + 8.0, center.y),
                egui::pos2(center.x + 5.0, center.y + 4.0),
            ],
            Stroke::new(1.5, color),
        );
        if volume > 0.5 {
            ui.painter().line_segment(
                [
                    egui::pos2(center.x + 8.0, center.y - 6.0),
                    egui::pos2(center.x + 12.0, center.y),
                ],
                Stroke::new(1.5, color),
            );
            ui.painter().line_segment(
                [
                    egui::pos2(center.x + 12.0, center.y),
                    egui::pos2(center.x + 8.0, center.y + 6.0),
                ],
                Stroke::new(1.5, color),
            );
        }
    }

    response
}

impl eframe::App for PlayerApp {
    /// The half of the frame that has to keep running with nothing on screen.
    ///
    /// eframe runs **no egui pass at all** while the window is minimized or
    /// hidden — it calls this instead, precisely so that app logic keeps
    /// ticking. With the synchronisation living in [`Self::ui`], a backgrounded
    /// player reached the end of an item and simply stopped: nothing polled the
    /// output, so nothing saw `Ended` and nothing advanced the playlist, and
    /// because the repaint requests are issued from here too, nothing asked for
    /// the pass that would have noticed. The window slept until it was restored.
    ///
    /// eframe calls this immediately before every `ui` as well, so the visible
    /// path keeps the order it always had.
    fn logic(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(posebridge_input)]
        {
            let view = self.output.posebridge().view();
            self.bridge_ui.guard_close(context, &view);
            if self.bridge_ui.capturing() {
                let settings = self.output.settings();
                self.bridge_ui.advance_check(
                    &self.output.head_snapshot(),
                    &settings.posebridge,
                    &view,
                    self.owns_head_orientation()
                        && settings.head_source == crate::head_tracking::HeadSource::PoseBridge,
                );
                context.request_repaint_after(std::time::Duration::from_millis(33));
            }
        }
        // eframe calls `logic` immediately before every `ui`, and *only* `logic`
        // while the window is hidden, so what the flag carries into this call is
        // exactly "was anything drawn since the last one". Reading it beats
        // re-deriving visibility from `ViewportInfo`: the rule that actually
        // decides whether a pass runs is eframe's own, and copying it here would
        // leave two versions to drift apart.
        let showing = std::mem::take(&mut self.stage_drawn);
        #[cfg(spatial_output)]
        self.tick_with_media(context, showing);
        #[cfg(not(spatial_output))]
        self.tick(context, showing);
        self.poll_file_catalogs(context);
    }

    fn ui(&mut self, root: &mut egui::Ui, frame: &mut eframe::Frame) {
        #[cfg(not(video_export))]
        let _ = frame;
        let context = root.ctx().clone();
        self.stage_drawn = true;
        // `logic` necessarily sees the previous pass, so its first call after a
        // restore still schedules the hidden 250 ms cadence. A running `ui` is
        // authoritative evidence that the window is visible now; asking for the
        // visible cadence here makes the earliest request win without copying
        // eframe's viewport visibility rule.
        if let Some(delay) =
            output_repaint_delay(self.output.snapshot().phase(), self.playback_intent, true)
        {
            context.request_repaint_after(delay);
        }
        // Before the panels, so a key that belongs to the listener is consumed
        // rather than left for whichever widget happens to be drawn under the
        // pointer. Focus is resolved at the end of a pass, so the guard inside
        // reads the focus this key was typed against.
        self.read_keys(&context);
        let mirror_frame = self.read_stage();
        if self.shell.page == shell::Page::Stage {
            self.draw_stage_column(root, mirror_frame.as_ref());
            let meter_pair = self.draw_meter_bank(root, mirror_frame.as_ref());
            self.draw_scene(root, mirror_frame.as_ref(), meter_pair);
            self.file_dialog(&context);
        } else {
            self.draw_rail(root);
            self.draw_playback_bar(root, mirror_frame.as_ref());
            self.draw_queue(root);
            self.draw_page(root);
        }
        self.cover_dialog(&context);
        self.draw_bitstream_details_window(&context);
        #[cfg(video_export)]
        if let Some(state) = frame.wgpu_render_state() {
            self.draw_export(&context, state);
        }
        #[cfg(posebridge_input)]
        {
            let over = if self.shell.page == shell::Page::Settings {
                dialog::Over::Settings
            } else {
                dialog::Over::Library
            };
            self.bridge_ui
                .draw_close_prompt(&context, self.output.posebridge(), over);
        }
        if let Some(smoke) = &mut self.smoke {
            smoke.frame(
                &context,
                self.library.ready,
                self.library.error.as_deref(),
                self.scene_renderer_ready,
                #[cfg(video_export)]
                frame.wgpu_render_state(),
            );
        }
        // Resolve the drop against this pass's stage and inspector. Hidden
        // windows keep their last input in logic, so only read drops in ui.
        self.accept_dropped_files(&context);
        if context.input(|input| !input.raw.hovered_files.is_empty()) {
            self.drop_overlay(&context);
        }
    }

    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        self.flush_persistence();
    }

    fn on_exit(&mut self) {
        #[cfg(macinrender_output)]
        self.leveling.shutdown();
        self.sofa.shutdown();
        self.hptf.shutdown();
        self.rooms.shutdown();
        self.flush_persistence();
        self.library.shutdown();
        if let Some(error) = &self.library.error {
            rfd::MessageDialog::new()
                .set_title("MacinDecode Spatial Player")
                .set_description(format!("Some changes could not be saved.\n{error}"))
                .set_level(rfd::MessageLevel::Error)
                .show();
        }
    }
}

/// What the player has to say beyond what is on the page anyway. A track that
/// simply plays says nothing; its readings are in the diagnostics. The text is
/// formatted when drawn, so the line an event left follows a change of
/// language (see [`i18n::Text`]).
struct StatusLine {
    kind: StatusKind,
    text: i18n::Text,
}

impl StatusLine {
    fn quiet() -> Self {
        Self {
            kind: StatusKind::Quiet,
            text: String::new().into(),
        }
    }

    fn notice(text: impl Into<i18n::Text>) -> Self {
        Self {
            kind: StatusKind::Notice,
            text: text.into(),
        }
    }

    fn warning(text: impl Into<i18n::Text>) -> Self {
        Self {
            kind: StatusKind::Warning,
            text: text.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StatusKind {
    Quiet,
    /// Work the listener waits for, or something this track cannot do. Shown
    /// once it has stood for [`NOTICE_DELAY`].
    Notice,
    Warning,
}

/// Opening a file or seeking is over sooner than this, and a line that came
/// and went with every jump would only flicker.
const NOTICE_DELAY: Duration = Duration::from_secs(1);

/// The two knobs that sit on top of a profile, and the trim under them.
///
/// Two knobs, and only two. A row of biquads to sculpt with would argue
/// against every other decision in an inspection tool; two named, checkable
/// controls do not. Reports whether the listener asked for what they add to
/// be written out as a profile of its own.
fn draw_hptf_knobs(ui: &mut egui::Ui, settings: &mut OutputSettings, can_save: bool) -> bool {
    use settings_form::{self as form, Button, Level, Setting};
    let ready = settings.headphones.ready();
    let tuning = settings.headphones.tuning_mut();
    let [trim, save, bass, tilt] = form::cells(ui);
    Setting::new(&tr::hptf_auto_label(), &tr::hptf_auto_trim())
        .hint(&tr::hptf_auto_trim_hint())
        .switch(ui, trim, &mut tuning.auto_trim);
    let level = |limit: f32, suffix, decimals| Level {
        range: -limit..=limit,
        suffix,
        speed: if decimals == 1 { 0.1 } else { 0.01 },
        decimals,
        neutral: Some(0.),
        enabled: ready,
    };
    Setting::new(&tr::hptf_bass(), "")
        .hint(&tr::hptf_bass_hint())
        .level(
            ui,
            bass,
            &mut tuning.bass_db,
            None,
            &level(crate::hptf_profile::BASS_LIMIT_DB, " dB", 1),
        );
    let pivot = format!("{:.0}", crate::hptf_profile::TILT_PIVOT_HZ);
    Setting::new(&tr::hptf_tilt(), "")
        .hint(&tr::hptf_tilt_hint(pivot))
        .level(
            ui,
            tilt,
            &mut tuning.tilt_db,
            None,
            &level(crate::hptf_profile::TILT_LIMIT_DB, " dB/oct", 2),
        );
    let moved = tuning.bass_db != 0. || tuning.tilt_db != 0.;
    let label = tr::hptf_save();
    let [response] = Setting::new(&tr::hptf_save_title(), &tr::hptf_save_note())
        .hint(&tr::hptf_save_hint())
        .buttons(
            ui,
            save,
            [Button::new(&label).enabled(ready && moved && can_save)],
        );
    form::end_group(ui);
    response.on_hover_text(tr::hptf_save_hint()).clicked()
}

/// One of the renderer's figures at the end of the key, or why there is none.
struct HptfState {
    text: String,
    ink: Color32,
    /// The full report, on hovering.
    detail: String,
}

/// How much of the plot its key takes. It goes by the page alone: neither
/// pointing at a file nor an update of the filter moves the curves.
fn hptf_key_height(plot: egui::Rect, separate: bool) -> f32 {
    if settings_form::paired(plot) && !separate {
        36.
    } else {
        56.
    }
}

/// What the lines are, along the top of their plot, and at its right end what
/// the renderer reports of them.
fn draw_hptf_key(
    ui: &mut egui::Ui,
    plot: egui::Rect,
    settings: &OutputSettings,
    reference: bool,
    states: &[HptfState],
) {
    use settings_form::{GAP, INSET, line, text_width};
    let separate = settings.headphones.separate_ears;
    let y = plot.top() + 18.;
    let mut end = plot.right() - GAP;
    for (index, state) in states.iter().enumerate().rev() {
        let width = text_width(ui, &state.text, 11.);
        let left = (end - width).max(plot.center().x);
        line(
            ui,
            egui::pos2(left, y),
            end - left,
            &state.text,
            11.,
            state.ink,
        );
        let area = egui::Rect::from_x_y_ranges(left..=end, y - 9.0..=y + 9.);
        let id = ui.id().with(("hptf-state", index));
        let response = ui.interact(area, id, egui::Sense::hover());
        if !state.detail.is_empty() {
            response.on_hover_text(&state.detail);
        }
        end = left - 16.;
    }
    let title = tr::hptf_response();
    let left = plot.left() + INSET;
    let (title_end, _) = line(
        ui,
        egui::pos2(left, y),
        end - left,
        &title,
        12.,
        theme::TEXT,
    );
    let (mut x, y, end) = if hptf_key_height(plot, separate) < 40. {
        (title_end + 24., y, end)
    } else {
        (left, y + 20., plot.right() - GAP)
    };
    let mut entry = |ui: &egui::Ui, label: &str, ink: Color32, stroke: Stroke, dashed: bool| {
        let sample = [egui::pos2(x, y), egui::pos2(x + 18., y)];
        if dashed {
            let line = egui::Shape::dashed_line(&sample, stroke, 4., 3.);
            ui.painter().extend(line);
        } else {
            ui.painter().line_segment(sample, stroke);
        }
        let room = (end - x - 26.).min(240.);
        let (label_end, _) = line(ui, egui::pos2(x + 26., y), room, label, 11., ink);
        x = label_end + 24.;
    };
    let headphones = &settings.headphones;
    for ear in Ear::BOTH {
        let profile = ear.profile(settings);
        if profile.is_empty() || (ear == Ear::Right && !separate) {
            continue;
        }
        let name = profile_title(profile);
        let label = if separate {
            tr::hptf_ear_line(ear.label(), name)
        } else {
            name
        };
        let colour = if headphones.separate_ears {
            ear.colour()
        } else {
            theme::ACCENT
        };
        let stroke = Stroke::new(1.5, colour);
        entry(ui, &label, ear.text_colour(), stroke, false);
    }
    if reference {
        let stroke = Stroke::new(1.4, theme::TEXT.gamma_multiply(0.6));
        entry(ui, &tr::hptf_dashed(), theme::LABEL, stroke, true);
    }
}

/// The pointer tooltip can also show a comparison outside the main axis.
/// The main trace includes the output trim, the hovered file never does.
fn draw_ghost_legend(
    ui: &mut egui::Ui,
    ghost: Option<&HptfDrawing>,
    path: &str,
    drawn: Option<&str>,
    as_written: bool,
) {
    if let Some(Err(error)) = ghost.map(|drawing| &drawing.curve) {
        ui.colored_label(
            theme::MUTED,
            tr::hptf_named(profile_name(path), error.as_str()),
        );
    } else {
        ui.horizontal_wrapped(|ui| {
            if let Some(drawn) = drawn {
                ui.colored_label(theme::ACCENT, profile_name(drawn));
                ui.label(tr::hptf_versus());
            }
            ui.colored_label(
                theme::MUTED,
                if as_written {
                    tr::hptf_as_written(profile_name(path))
                } else {
                    profile_name(path)
                },
            );
        });
    }
}

/// Both ears share one automatic trim. Keep the full per-ear report,
/// including the number of adjustment bands, on the corresponding value.
fn hptf_readouts(
    readouts: &[crate::backend::HptfReadout; 2],
    adjustment: crate::hptf_profile::Adjustment,
    separate: bool,
) -> Vec<HptfState> {
    let mut states = Vec::new();
    for ear in Ear::BOTH {
        if ear == Ear::Right && !separate {
            break;
        }
        let readout = &readouts[ear as usize];
        let (label, ink) = if readout.max_response_db > 0. {
            (
                tr::hptf_peak_alert(format!("{:+.1}", readout.max_response_db)),
                theme::WARNING,
            )
        } else {
            (
                tr::hptf_preamp(format!("{:+.1}", readout.preamp_db)),
                ear.text_colour(),
            )
        };
        states.push(HptfState {
            text: if separate {
                tr::hptf_ear_line(ear.label(), label)
            } else {
                label
            },
            ink,
            detail: hptf_readout_text(readout, adjustment, separate.then_some(ear)),
        });
    }
    let trim = readouts[0].auto_trim_db;
    if trim != 0. {
        states.push(HptfState {
            text: tr::hptf_trimmed(format!("{trim:+.1}")),
            ink: theme::LABEL,
            detail: String::new(),
        });
    }
    states
}

fn hptf_readout_text(
    hptf: &crate::backend::HptfReadout,
    adjustment: crate::hptf_profile::Adjustment,
    ear: Option<Ear>,
) -> String {
    // Count the adjustment apart from the file, so
    // that the file and the listener never have to
    // be told apart afterwards.
    let added = u32::try_from(adjustment.bands().len()).unwrap_or_default();
    let prefix = ear.map_or_else(String::new, |ear| format!("{} · ", ear.label()));
    let bands = if added == 0 {
        tr::hptf_bands(hptf.bands)
    } else {
        tr::hptf_bands_adjusted(added, hptf.bands.saturating_sub(added))
    };
    let mut text = tr::hptf_in_use(bands, format!("{:+.1}", hptf.preamp_db));
    if hptf.auto_trim_db != 0.0 {
        text = format!(
            "{text} · {}",
            tr::hptf_trimmed(format!("{:+.1}", hptf.auto_trim_db))
        );
    }
    if hptf.max_response_db > 0.0 {
        text = tr::hptf_peaks(format!("{:+.1}", hptf.max_response_db), text);
    }
    format!("{prefix}{text}")
}

/// Write tuned profiles into a staging directory for the catalog to import,
/// with its original base name and adjustment.
///
/// The provenance goes in a comment both parsers skip. The knobs stop being
/// separate here, and that line is the only thing that will still say so.
///
/// Reports the directory alongside the files, because the files only live as
/// long as it does: the caller holds it until the import has read them.
fn stage_tuned_profiles(
    tuned: &[(&crate::hptf_profile::Profile, &str)],
    adjustment: crate::hptf_profile::Adjustment,
) -> Result<(tempfile::TempDir, Vec<PathBuf>), String> {
    let directory = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut files = Vec::with_capacity(tuned.len());
    for (index, &(profile, source)) in tuned.iter().enumerate() {
        // Keep each write independent even when the volume treats the two
        // names as equal. The catalog resolves destination collisions.
        let folder = directory.path().join(index.to_string());
        std::fs::create_dir(&folder).map_err(|e| e.to_string())?;
        let file = folder.join(adjusted_profile_name(source, adjustment));
        let origin = if source.is_empty() {
            "No profile".to_owned()
        } else {
            profile_name(source)
        };
        std::fs::write(
            &file,
            format!(
                "# {origin} with {}\n{}",
                adjustment_summary(adjustment),
                profile.to_parametric_eq()
            ),
        )
        .map_err(|e| e.to_string())?;
        files.push(file);
    }
    Ok((directory, files))
}

fn speaker_renderer_choices(
    ui: &mut egui::Ui,
    settings: &mut OutputSettings,
    triple_balance: Option<Result<(), &str>>,
) {
    let refusal = match triple_balance {
        Some(Ok(())) => None,
        Some(Err(error)) => Some(tr::speakers_triple_unavailable(error)),
        None => Some(tr::speakers_checking()),
    };
    let current = &mut settings.speaker_renderer;
    for renderer in [SpeakerRenderer::SafVbap, SpeakerRenderer::TripleBalance] {
        let refusal = refusal
            .as_deref()
            .filter(|_| renderer == SpeakerRenderer::TripleBalance);
        let response = menu::choice_enabled(
            ui,
            renderer.label(),
            *current == renderer,
            refusal.is_none(),
        );
        if response.clicked() {
            *current = renderer;
        }
        if let Some(refusal) = refusal {
            response.on_disabled_hover_text(refusal);
        }
    }
}

/// The speakers page: the bed the system spatializer is handed.
fn draw_speakers_page(
    ui: &mut egui::Ui,
    settings: &mut OutputSettings,
    lfe_count: usize,
    triple_balance: Option<Result<(), &str>>,
    geometry: &str,
    offers_8144: bool,
) {
    use settings_form::{self as form, Setting};
    let mac = cfg!(target_os = "macos");
    let atmos = cfg!(all(target_os = "macos", macinrender_output));
    let mut cells = form::many(ui, 4 + usize::from(mac) + usize::from(atmos));
    let current = settings.speaker_renderer.label();
    Setting::new(&tr::speakers_renderer(), &tr::speakers_objects_note())
        .hint(&tr::engine_speakers_summary())
        .dropdown(ui, cells.next(), current, true, |ui| {
            speaker_renderer_choices(ui, settings, triple_balance);
        });
    let layouts = SpeakerLayout::ALL
        .into_iter()
        .filter(|layout| *layout != SpeakerLayout::EightOneFourFour || offers_8144)
        .map(|layout| (layout, layout.label().to_owned()))
        .collect::<Vec<_>>();
    Setting::new(&tr::speakers_layout(), &tr::speakers_layout_note())
        .hint(&tr::speakers_discrete_note())
        .choice(ui, cells.next(), &mut settings.layout, &layouts, true);
    Setting::new(
        &tr::speakers_metadata_compatibility(),
        &tr::speakers_compatibility_note(),
    )
    .hint(&tr::speakers_metadata_compatibility_hint())
    .enabled(settings.speaker_renderer == SpeakerRenderer::TripleBalance)
    .switch(
        ui,
        cells.next(),
        &mut settings.triple_balance_metadata_compatibility,
    );
    #[cfg(all(target_os = "macos", macinrender_output))]
    Setting::new(&tr::speakers_atmos_label(), &tr::speakers_atmos_note())
        .hint(&tr::speakers_atmos_label_hint())
        .enabled(settings.atmos_label_applicable(None))
        .switch(ui, cells.next(), &mut settings.atmos_label_assist);
    if mac {
        let enabled = settings.offers_lfe_routing();
        let note = if enabled {
            tr::speakers_lfe_short()
        } else {
            tr::output_not_applicable()
        };
        let ink = if lfe_count > 1 && enabled {
            theme::TEXT
        } else {
            theme::LABEL
        };
        Setting::new(&tr::speakers_lfe_routing(), &note)
            .ink(ink)
            .hint(&tr::speakers_lfe_note())
            .choice(
                ui,
                cells.next(),
                &mut settings.split_lfe,
                &[
                    (true, tr::speakers_lfe_copy()),
                    (false, tr::speakers_lfe_direct()),
                ],
                enabled,
            );
    }
    let geometry = tr::speakers_geometry(geometry);
    Setting::reading(&tr::speakers_geometry_title(), &geometry).plain(ui, cells.next());
    if settings.layout == SpeakerLayout::EightOneFourFour && !offers_8144 {
        form::remark(ui, &tr::speakers_8144_unconfirmed(), theme::WARNING);
    }
    form::end_group(ui);
}

/// Where the sensor's own controls go on the head page: beside the tracking
/// status, and beside the preview.
#[cfg_attr(
    not(posebridge_input),
    allow(dead_code, reason = "only the sensor fills the places left to it")
)]
pub(crate) struct HeadConsole {
    pub(crate) sensor: settings_form::Cell,
    pub(crate) rows: settings_form::Cells,
    /// The preview, which stays in view while the tools below it change.
    pub(crate) preview: egui::Rect,
}

/// The head page: where the listener is facing, and who decides that.
///
/// Reports the orientation to apply and whether the listener asked to be
/// recentred, plus the places a sensor-driven preview leaves to the sensor.
fn draw_head_page(
    ui: &mut egui::Ui,
    settings: &mut OutputSettings,
    mode: SpatialBackendKind,
    head: &crate::head_tracking::HeadSnapshot,
    camera: &mut ui_kit::HeadCamera,
    skin: Option<&scene3d::skin::Skin>,
    keys: &Shortcuts,
) -> (Option<[f32; 3]>, bool, Option<HeadConsole>) {
    use crate::head_tracking::HeadSource;
    use settings_form::{self as form, Beside, Button, Setting};
    if !mode.carries_head_orientation() {
        form::remark(ui, &tr::head_system(), theme::LABEL);
        return (None, false, None);
    }
    let [source, view, status, side] = form::cells(ui);
    form::end_group(ui);
    let current = settings.head_source;
    let note = match current {
        HeadSource::Off => tr::head_fixed_note(),
        HeadSource::Manual => tr::head_manual_note(),
        HeadSource::AirPods => tr::head_airpods_note(),
        HeadSource::Osc => tr::head_osc_note(),
        HeadSource::PoseBridge | HeadSource::Automatic => current.name(),
    };
    let (_, chosen) = Setting::new(&tr::head_orientation(), &note).dropdown(
        ui,
        source,
        &current.tag(),
        true,
        |ui| head_puck::source_choices(ui, current),
    );
    if let Some(Some(chosen)) = chosen {
        settings.head_source = chosen;
    }
    Setting::new(&tr::head_view(), &tr::head_preview_note()).choice(
        ui,
        view,
        camera,
        &ui_kit::HeadCamera::ALL.map(|(view, _)| (view, head_camera_name(view))),
        true,
    );
    // A tenth of a degree is as fine as it is shown. Anything less would read
    // as minus zero.
    let mut angles = head
        .pose
        .euler()
        .map(|angle| if angle.abs() < 0.05 { 0. } else { angle });
    let interactive = !settings.head_source.sensor_controlled();
    let can_recenter = interactive || head.status == crate::head_tracking::HeadStatus::OscActive;
    #[cfg(posebridge_input)]
    let can_recenter =
        can_recenter || matches!(head.status, crate::head_tracking::HeadStatus::BridgeActive);
    let label = tr::head_recenter();
    let tracking = head_puck::status_text(head.status, keys);
    let [reset] = Setting::new(&tr::head_status(), &tracking).buttons(
        ui,
        status,
        [Button::new(&label).enabled(can_recenter)],
    );
    let (preview, mut rows) = form::beside(ui, 4, Beside::Left(4. * form::ROW));
    let canvas = egui::Rect::from_min_max(preview.min, preview.max - egui::vec2(1., 1.));
    let [yaw, pitch, roll] = angles.map(|angle| format!("{:.0}", angle.round() + 0.));
    let pose = tr::head_angles(pitch, roll, yaw);
    let caption = if interactive {
        tr::head_drag_hint()
    } else {
        pose.clone()
    };
    let caption = form::Caption::new(ui, canvas, &caption);
    let head_out = ui_kit::draw_head_3d(
        &mut settings_rows::child(ui, canvas),
        canvas.size(),
        caption.height(),
        &mut angles,
        interactive,
        *camera,
        skin,
    );
    caption.paint(ui, canvas);
    let recenter = head_out.recenter || reset.clicked();
    form::end_group(ui);
    if settings.head_source == HeadSource::Osc {
        draw_osc_input(ui, side, &mut rows, &mut settings.osc);
        return (None, recenter, None);
    }
    if !interactive {
        let console = HeadConsole {
            sensor: side,
            rows,
            preview,
        };
        return (None, recenter, Some(console));
    }
    draw_head_pose(ui, side, settings, &pose);
    let turned = draw_head_angles(ui, &mut rows, &mut angles);
    let manual = (head_out.changed || turned).then_some(angles);
    if manual.is_some() {
        settings.head_source = HeadSource::Manual;
    }
    (manual, recenter, None)
}

fn draw_osc_input(
    ui: &mut egui::Ui,
    port: settings_form::Cell,
    rows: &mut settings_form::Cells,
    osc: &mut crate::head_tracking::OscSettings,
) {
    use settings_form::{Level, Setting};
    Setting::new(&tr::head_osc_port(), &tr::head_osc_format()).number(
        ui,
        port,
        egui::DragValue::new(&mut osc.port)
            .range(1..=u16::MAX)
            .update_while_editing(false),
    );
    Setting::reading(&tr::head_osc_address(), &osc.endpoint().to_string()).plain(ui, rows.next());
    Setting::new(&tr::head_osc_network(), &tr::head_osc_network_note())
        .hint(&tr::head_osc_network_hint())
        .switch(ui, rows.next(), &mut osc.network);
    let milliseconds = |range| Level {
        range,
        suffix: " ms",
        speed: 1.0,
        decimals: 0,
        neutral: None,
        enabled: true,
    };
    Setting::new(&tr::pb_smoothing_short(), "").level(
        ui,
        rows.next(),
        &mut osc.smoothing_ms,
        None,
        &milliseconds(0..=50),
    );
    Setting::new(&tr::pb_expiry_short(), "")
        .hint(&tr::head_osc_expiry())
        .level(
            ui,
            rows.next(),
            &mut osc.max_age_ms,
            None,
            &milliseconds(50..=500),
        );
}

/// Where the listener faces and, in a build that reads sensors, the way to
/// let one decide it.
fn draw_head_pose(
    ui: &mut egui::Ui,
    cell: settings_form::Cell,
    settings: &mut OutputSettings,
    pose: &str,
) {
    use settings_form::Setting;
    let name = tr::head_pose();
    let hint = tr::head_euler();
    let setting = Setting::reading(&name, pose).hint(&hint);
    #[cfg(posebridge_input)]
    {
        let label = tr::pb_switch_source();
        let [switch] = setting.buttons(ui, cell, [settings_form::Button::new(&label)]);
        if switch.clicked() {
            settings.head_source = crate::head_tracking::HeadSource::PoseBridge;
        }
    }
    #[cfg(not(posebridge_input))]
    {
        let _ = settings;
        setting.plain(ui, cell);
    }
}

/// The three angles and the poses that set all of them at once.
fn draw_head_angles(
    ui: &mut egui::Ui,
    rows: &mut settings_form::Cells,
    angles: &mut [f32; 3],
) -> bool {
    use settings_form::{Level, Setting};
    let mut changed = false;
    for (index, (name, limit)) in [
        (tr::head_yaw(), 180.),
        (tr::head_pitch(), 85.),
        (tr::head_roll(), 180.),
    ]
    .into_iter()
    .enumerate()
    {
        let level = Level {
            range: -limit..=limit,
            suffix: "°",
            speed: 0.5,
            decimals: 1,
            neutral: None,
            enabled: true,
        };
        changed |= Setting::new(&name, "").level(ui, rows.next(), &mut angles[index], None, &level);
    }
    let mut preset = None;
    let presets = [
        (Some([45., 0., 0.]), tr::head_preset_left()),
        (Some([-45., 0., 0.]), tr::head_preset_right()),
        (Some([0., 30., 0.]), tr::head_preset_up()),
        (Some([15., -10., 22.]), tr::head_preset_tilt()),
    ];
    Setting::new(&tr::head_presets(), "").choice(ui, rows.next(), &mut preset, &presets, true);
    if let Some(preset) = preset {
        *angles = preset;
        changed = true;
    }
    changed
}

fn head_camera_name(view: ui_kit::HeadCamera) -> String {
    match view {
        ui_kit::HeadCamera::Iso => tr::head_camera_iso(),
        ui_kit::HeadCamera::Front => tr::head_camera_front(),
        ui_kit::HeadCamera::Side => tr::head_camera_side(),
        ui_kit::HeadCamera::Top => tr::head_camera_top(),
    }
}

/// Three visible rows keep the response graph fixed while filtering profiles.
const CATALOG_HEIGHT: f32 = 2. * ui_kit::NAV_CELL_HEIGHT;

enum CatalogAction {
    Select(PathBuf),
    ForgetMissing(Option<PathBuf>),
}

impl CatalogAction {
    fn apply(
        self,
        catalog: &mut crate::file_catalog::Catalog,
        library: &mut crate::library::LibraryController,
    ) -> Option<PathBuf> {
        match self {
            Self::Select(path) => Some(path),
            Self::ForgetMissing(path) => {
                if catalog.forget_missing(path.as_deref()) {
                    library.save_file_index(catalog.kind, catalog.files.clone());
                }
                None
            }
        }
    }
}

struct HoveredCatalogFile {
    path: PathBuf,
    response: egui::Response,
}

/// Draw a managed folder and report the requested action and the file under the pointer.
///
/// `shown` is the row this list last scrolled to, and it is what keeps
/// bringing the selection into view a one-shot rather than a scroll position
/// the panel re-asserts every frame. It is cleared when the selection is not
/// one of the rows, so a file that comes back — reimported, or dropped into
/// the folder again — is scrolled to instead of being taken for already shown.
/// The catalog's own line: how many entries, a scan in progress, or the
/// worker's error, worded when it is drawn.
fn catalog_notice(catalog: &crate::file_catalog::Catalog) -> String {
    use crate::file_catalog::{HPTF, Notice};
    let hptf = catalog.kind == HPTF;
    match &catalog.notice {
        Notice::None => String::new(),
        Notice::Count(count) if hptf => tr::catalog_hptf_count(*count),
        Notice::Count(count) => tr::catalog_sofa_count(*count),
        Notice::Scanning if hptf => tr::catalog_hptf_scanning(),
        Notice::Scanning => tr::catalog_sofa_scanning(),
        Notice::Error(error) => error.clone(),
    }
}

fn catalog_file_status(status: crate::file_catalog::FileStatus<'_>) -> String {
    use crate::file_catalog::FileStatus;
    match status {
        FileStatus::InUse => tr::catalog_in_use(),
        FileStatus::Available => tr::catalog_available(),
        FileStatus::Missing => tr::catalog_missing(),
        FileStatus::Unreadable => tr::catalog_unreadable(),
        FileStatus::Other(code) => code.to_owned(),
    }
}

/// How many of the folder's files the filter leaves.
fn catalog_count(catalog: &crate::file_catalog::Catalog, term: &str) -> String {
    let total = catalog.files.len();
    if term.is_empty() {
        return total.to_string();
    }
    let matches = catalog.files.iter().filter(|file| file.matches(term));
    format!("{} / {total}", matches.count())
}

/// A scan in progress or what it found wrong, over the files.
fn catalog_warnings(
    ui: &mut egui::Ui,
    catalog: &crate::file_catalog::Catalog,
) -> Option<CatalogAction> {
    use crate::file_catalog::Notice;
    use settings_form::{self as form, Button, Setting};
    let missing = catalog
        .files
        .iter()
        .filter(|entry| entry.is_missing())
        .count();
    let failed = matches!(catalog.notice, Notice::Error(_));
    if missing == 0 && !failed && !matches!(catalog.notice, Notice::Scanning) {
        return None;
    }
    let notice = catalog_notice(catalog);
    let ink = if failed { theme::WARNING } else { theme::LABEL };
    if missing == 0 {
        form::remark(ui, &notice, ink);
        return None;
    }
    let row = form::row(ui);
    let label = tr::catalog_clear_missing(missing);
    let [clear] = Setting::new(&tr::catalog_missing_title(missing), &notice)
        .ink(ink)
        .buttons(ui, row, [Button::danger(&label).enabled(!catalog.busy())]);
    clear
        .on_hover_text(tr::catalog_clear_missing_hint())
        .clicked()
        .then_some(CatalogAction::ForgetMissing(None))
}

fn draw_catalog_files(
    ui: &mut egui::Ui,
    catalog: &crate::file_catalog::Catalog,
    in_use: &[&str],
    selected: &Path,
    shown: &mut Option<PathBuf>,
    filter: &str,
) -> (Option<CatalogAction>, Option<HoveredCatalogFile>) {
    use crate::file_catalog::HPTF;
    use settings_form as form;
    let term = filter.trim().to_lowercase();
    let bring_into_view = shown.as_deref() != Some(selected);
    let (mut action, mut hovered, mut present) = (catalog_warnings(ui, catalog), None, false);
    let hptf = catalog.kind == HPTF;
    let height = if hptf {
        CATALOG_HEIGHT
    } else {
        (ui.clip_rect().height() - CATALOG_HEIGHT).max(CATALOG_HEIGHT)
    };
    let scroll = egui::ScrollArea::vertical()
        .id_salt(("catalog-files", catalog.kind.slug))
        .max_height(height)
        .auto_shrink([false, true]);
    settings_rows::scroll(ui, scroll, |ui| {
        if hptf {
            ui.set_min_height(CATALOG_HEIGHT);
        }
        let files: Vec<_> = catalog
            .files
            .iter()
            .filter(|file| file.matches(&term))
            .collect();
        if files.is_empty() {
            let note = if catalog.files.is_empty() {
                tr::catalog_none()
            } else {
                tr::catalog_empty()
            };
            form::remark(ui, &note, theme::LABEL);
        }
        let mut cells = form::list(ui, files.len());
        for file in files {
            let full_path = catalog.root.join(&file.path);
            let chosen = selected == full_path;
            let active = in_use.iter().any(|path| Path::new(path) == full_path);
            let cell = cells.next();
            let (response, forget) = catalog_file(ui, cell, catalog, file, chosen, active);
            if forget {
                action = Some(CatalogAction::ForgetMissing(Some(file.path.clone())));
            }
            // Only a row that can be chosen can be asked about; one still
            // importing has no settled file to read.
            if file.selectable() && response.hovered() {
                hovered = Some(HoveredCatalogFile {
                    path: full_path.clone(),
                    response: response.clone(),
                });
            }
            if chosen {
                present = true;
                if bring_into_view {
                    // Minimal scrolling: a row already on screen stays
                    // where it is rather than being jerked to the middle. With
                    // its rule, for the list to start on a whole row.
                    ui.scroll_to_rect(cell.rect, None);
                }
            }
            if response.clicked() {
                action = Some(CatalogAction::Select(full_path));
            }
        }
    });
    *shown = present.then(|| selected.to_path_buf());
    (action, hovered)
}

/// One file of a managed folder and its state. A missing one can be taken off
/// the list; reports whether that was asked for.
fn catalog_file(
    ui: &mut egui::Ui,
    cell: settings_form::Cell,
    catalog: &crate::file_catalog::Catalog,
    file: &crate::file_catalog::Entry,
    selected: bool,
    active: bool,
) -> (egui::Response, bool) {
    use settings_form::{Button, Item};
    let name = file.path.display().to_string();
    let mut end = cell.rect.right();
    let mut forget = false;
    if file.is_missing() {
        let label = tr::catalog_forget();
        let width = pages::button_width(ui, &label);
        let area = cell.boxed(end - settings_form::GAP - width, end - settings_form::GAP);
        let id = ui.id().with(("forget", &name));
        forget = Button::danger(&label)
            .enabled(!catalog.busy())
            .show(ui, area, id)
            .on_hover_text(tr::catalog_forget_hint(&name))
            .clicked();
        end = area.left() - settings_form::GAP;
    }
    let (tag, tag_ink) = if active {
        (tr::catalog_in_use(), ui_kit::SUCCESS_TEXT)
    } else if selected && file.selectable() {
        (tr::catalog_selected(), theme::ACCENT_TEXT)
    } else {
        (
            catalog_file_status(file.display_status(active)),
            theme::LABEL,
        )
    };
    let response = Item {
        name: &name,
        tag: &tag,
        tag_ink,
        selected,
        enabled: file.selectable(),
    }
    .show(ui, cell, end);
    (response, forget)
}

/// Centre and height of the geometry under a nameplate. An LFE cabinet has
/// an anchor until the room switch shrinks its mesh to zero.
fn nameplate_anchor(
    object: &scene3d::scene::SceneObject<'_>,
    room: Option<scene3d::switch::InRoom<'_>>,
    entered: f32,
) -> Option<([f32; 3], f32)> {
    match object.lfe_slot {
        Some((index, count)) => scene3d::scene::LfeCabinet::for_slot(index, count, room)
            .map(|cabinet| (cabinet.centre, cabinet.size[1])),
        None => Some((
            scene3d::scene::object_position(object, object.position, room, entered),
            scene3d::params::OBJECT_EDGE,
        )),
    }
}

/// One of the two ears a headphone profile can be chosen for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ear {
    Left = 0,
    Right = 1,
}

impl Ear {
    const BOTH: [Self; 2] = [Self::Left, Self::Right];

    fn label(self) -> String {
        match self {
            Self::Left => tr::hptf_ear_left(),
            Self::Right => tr::hptf_ear_right(),
        }
    }

    fn choose_hint(self) -> String {
        match self {
            Self::Left => tr::hptf_choose_left(),
            Self::Right => tr::hptf_choose_right(),
        }
    }

    /// The ear's trace colour. Shared profiles use the left trace colour.
    const fn colour(self) -> egui::Color32 {
        match self {
            Self::Left => theme::ACCENT,
            Self::Right => theme::SUCCESS,
        }
    }

    fn text_colour(self) -> egui::Color32 {
        self.colour().lerp_to_gamma(theme::INK, 0.5)
    }

    fn profile(self, settings: &OutputSettings) -> &str {
        settings.headphones.ears()[self as usize]
    }

    fn profile_mut(self, settings: &mut OutputSettings) -> &mut String {
        let headphones = &mut settings.headphones;
        if !headphones.separate_ears {
            return &mut headphones.shared.profile;
        }
        match self {
            Self::Left => &mut headphones.pair.left,
            Self::Right => &mut headphones.pair.right,
        }
    }
}

/// What Save as profile… staged for the catalog to import: the directory the
/// files live in until then, the files, and for each the ears it is for.
struct StagedSave {
    directory: tempfile::TempDir,
    files: Vec<PathBuf>,
    targets: Vec<Vec<Ear>>,
}

/// A profile's name, or that there is none.
fn profile_or_none(path: &str) -> String {
    if path.is_empty() {
        tr::hptf_none()
    } else {
        profile_name(path)
    }
}

/// The name a profile goes by on screen. The folder is one line above it and the
/// full path is rarely the useful half.
fn profile_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// A headphone profile without what every `AutoEq` file name repeats.
fn profile_title(path: &str) -> String {
    let name = profile_name(path);
    let stem = name.strip_suffix(".txt").unwrap_or(&name);
    stem.strip_suffix(" ParametricEQ")
        .unwrap_or(stem)
        .to_owned()
}

/// A profile read once for drawing, with what the renderer's own parser made of
/// the same text.
struct HptfDrawing {
    path: String,
    rate: u32,
    /// The file's own reading, kept so that turning a knob never goes back to
    /// disk — a slider drag would otherwise read the file once a frame.
    profile: Result<crate::hptf_profile::Profile, String>,
    /// The file alone.
    curve: Result<crate::hptf_profile::Curve, String>,
    /// What the renderer read differently, if anything. `None` also covers
    /// "there is no renderer in this binary to ask" — see `backend::hptf_parse`.
    disagreement: Option<ProfileCheck>,
    /// The knobs `adjusted` was designed for. At rest there is nothing to
    /// design, and `curve` is what runs.
    adjustment: crate::hptf_profile::Adjustment,
    adjusted: Option<Result<crate::hptf_profile::Curve, String>>,
}

impl HptfDrawing {
    /// What the output runs: the file, or the file with the knobs on it.
    fn running(&self) -> &Result<crate::hptf_profile::Curve, String> {
        self.adjusted.as_ref().unwrap_or(&self.curve)
    }

    /// The file alone, but only while the knobs have moved it off itself —
    /// otherwise the two lines would be one line drawn twice.
    fn reference(&self) -> Option<&crate::hptf_profile::Curve> {
        if self.path.is_empty() {
            return None;
        }
        self.adjusted.as_ref().and(self.curve.as_ref().ok())
    }
}

/// How the renderer's parser read a profile differently from this side's.
/// Cached with the file's drawing and worded each time it is drawn.
enum ProfileCheck {
    Differs(crate::hptf_profile::Disagreement),
    RendererRejects(String),
    OursWrong,
}

fn profile_check_text(check: &ProfileCheck) -> String {
    use crate::hptf_profile::{BandField, Disagreement};
    match check {
        ProfileCheck::Differs(Disagreement::Preamp { ours, renderer }) => {
            tr::hptf_reading_preamp(format!("{ours:+.3}"), format!("{renderer:+.3}"))
        }
        ProfileCheck::Differs(Disagreement::FilterCount { ours, renderer }) => {
            tr::hptf_reading_filters(*ours, *renderer)
        }
        ProfileCheck::Differs(Disagreement::Kind {
            band,
            ours,
            renderer,
        }) => tr::hptf_reading_kind(*band, format!("{ours:?}"), format!("{renderer:?}")),
        ProfileCheck::Differs(Disagreement::Value {
            band,
            field,
            ours,
            renderer,
        }) => tr::hptf_reading_value(
            *band,
            match field {
                BandField::Fc => tr::hptf_field_fc(),
                BandField::Gain => tr::hptf_field_gain(),
                BandField::Q => tr::hptf_field_q(),
            },
            format!("{ours}"),
            format!("{renderer}"),
        ),
        ProfileCheck::RendererRejects(error) => tr::hptf_renderer_rejects(error.as_str()),
        ProfileCheck::OursWrong => tr::hptf_ours_wrong(),
    }
}

/// What was done to a profile, in the words the knobs use. Empty when nothing
/// was.
fn adjustment_summary(adjustment: crate::hptf_profile::Adjustment) -> String {
    let mut parts = Vec::new();
    if adjustment.bass_db != 0.0 {
        parts.push(format!("bass {:+.1} dB", adjustment.bass_db));
    }
    if adjustment.tilt_db_per_octave != 0.0 {
        parts.push(format!(
            "tilt {:+.2} dB per octave",
            adjustment.tilt_db_per_octave
        ));
    }
    parts.join(", ")
}

/// What a saved profile is called: the file it came from and what was done to
/// it, so a month later the folder still says which is which.
fn adjusted_profile_name(path: &str, adjustment: crate::hptf_profile::Adjustment) -> String {
    let stem = Path::new(path)
        .file_stem()
        .map_or_else(|| "Adjustment".into(), |stem| stem.to_string_lossy());
    format!("{stem} ({}).txt", adjustment_summary(adjustment))
}

/// The drawing for `path` at `rate`, kept in `slot` and re-read from disk only
/// when one of them changes. `None` clears the slot.
///
/// A biquad's response depends on the rate it was designed at, so the rate is
/// half of the key: the same file at two rates is two curves. The cross-check
/// against the renderer's own parser rides along here because it wants the same
/// text and the same once-per-change cadence, and because it needs no output —
/// a profile can be checked while it is being looked at, not only once it plays.
fn hptf_curve<'a>(
    slot: &'a mut Option<HptfDrawing>,
    path: Option<&str>,
    rate: u32,
    adjustment: crate::hptf_profile::Adjustment,
) -> Option<&'a HptfDrawing> {
    let Some(path) = path else {
        *slot = None;
        return None;
    };
    if slot
        .as_ref()
        .is_none_or(|drawing| drawing.path != path || drawing.rate != rate)
    {
        let text = std::fs::read_to_string(path).map_err(|error| error.to_string());
        let ours = text
            .as_deref()
            .map_err(Clone::clone)
            .and_then(crate::hptf_profile::Profile::parse);
        // Two independent readings of one documented format. All four outcomes
        // say something; only "both read it the same way" says nothing.
        let renderer = text.as_deref().ok().and_then(crate::backend::hptf_parse);
        let disagreement = match (&ours, &renderer) {
            (Ok(ours), Some(Ok(renderer))) => {
                ours.disagreement(renderer).map(ProfileCheck::Differs)
            }
            (Ok(_), Some(Err(error))) => Some(ProfileCheck::RendererRejects(error.clone())),
            (Err(_), Some(Ok(_))) => Some(ProfileCheck::OursWrong),
            _ => None,
        };
        *slot = Some(HptfDrawing {
            path: path.to_owned(),
            rate,
            curve: ours
                .as_ref()
                .map_err(Clone::clone)
                .map(|ours| crate::hptf_profile::Curve::of(ours, rate)),
            profile: ours,
            disagreement,
            adjustment: crate::hptf_profile::Adjustment::default(),
            adjusted: None,
        });
    }
    let drawing = slot.as_mut()?;
    // The knobs move far more often than the file does, and designing a cascade
    // is cheap where reading one is not, so they key a second, smaller cache.
    if drawing.adjustment != adjustment {
        let adjusted = (!adjustment.is_flat()).then(|| {
            drawing
                .profile
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|profile| profile.with(adjustment))
                .map(|profile| crate::hptf_profile::Curve::of(&profile, rate))
        });
        drawing.adjustment = adjustment;
        drawing.adjusted = adjusted;
    }
    slot.as_ref()
}

/// Which profile to ghost behind the drawn one.
///
/// Pointing at a row is a question, not a choice: the answer is drawn and
/// nothing reaches the renderer, so comparing two profiles cannot crossfade the
/// audio being judged. Ghosting the drawn profile behind itself would answer
/// nothing, and that is not a corner case — clicking a row leaves the pointer
/// on it, so the frame that selects a profile is also a frame that hovers it.
fn hptf_ghost<'a>(hovered: Option<&'a str>, drawn: &str) -> Option<&'a str> {
    hovered.filter(|path| Path::new(path) != Path::new(drawn))
}

// Top and bottom in dB. Only selected curves and their unadjusted
// references can expand the main axis. The tooltip can fit the preview too.
const HPTF_DEFAULT_AXIS: (f32, f32) = (3.0, -12.0);

fn extend_hptf_axis((top, bottom): (f32, f32), curve: &crate::hptf_profile::Curve) -> (f32, f32) {
    (
        top.max(curve.max_response_db.ceil()),
        bottom.min(curve.floor().floor()),
    )
}

/// The response a profile's cascade applies to the headphone feed: what the
/// output runs, the file alone behind it once a knob has moved them apart, and
/// whatever is being pointed at fainter still.
///
/// Drawn with the preamp folded in, so the top rule is full scale and the height
/// of the curve below it is the headroom the preamp bought.
#[allow(
    clippy::cast_precision_loss,
    reason = "the index is bounded by the stored curve's length, far inside \
              what f32 represents exactly"
)]
#[allow(
    clippy::too_many_lines,
    reason = "one plot: its frame, its two axes and every line drawn over them"
)]
fn draw_hptf_curve(
    ui: &mut egui::Ui,
    height: f32,
    key: f32,
    traces: &[HptfTrace<'_>],
    ghost: Option<&crate::hptf_profile::Curve>,
    (top, bottom): (f32, f32),
) {
    const LABELS: f32 = 16.0;
    const COLUMNS: usize = 512;
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::hover(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect.with_max_y(rect.bottom() - 1.), 0., theme::STAGE);

    if ghost.is_none()
        && traces
            .iter()
            .all(|trace| trace.curve.is_none() && trace.reference.is_none())
    {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            tr::hptf_no_response(),
            egui::FontId::proportional(12.0),
            theme::MUTED,
        );
        return;
    }

    let plot = egui::Rect::from_min_max(
        egui::pos2(rect.left(), rect.top() + key),
        egui::pos2(rect.right(), rect.bottom() - LABELS),
    );
    let y = |db: f32| plot.top() + (top - db) / (top - bottom) * plot.height();
    let x = |hz: f64| plot.left() + crate::hptf_profile::Curve::position(hz) * plot.width();
    let font = egui::FontId::monospace(9.0);
    let base = rect.bottom() - 4.;
    for (hz, label) in [(100.0, "100"), (1000.0, "1k"), (10_000.0, "10k")] {
        painter.line_segment(
            [
                egui::pos2(x(hz), plot.top()),
                egui::pos2(x(hz), rect.bottom() - 1.),
            ],
            Stroke::new(1.0, theme::RULE_SOFT),
        );
        let at = egui::pos2(x(hz) + 4., base);
        painter.text(at, Align2::LEFT_BOTTOM, label, font.clone(), theme::LABEL);
    }
    let edge = settings_form::GAP;
    for (at, align, label) in [
        (plot.left() + edge, Align2::LEFT_BOTTOM, "20 Hz"),
        (plot.right() - edge, Align2::RIGHT_BOTTOM, "20k"),
    ] {
        let at = egui::pos2(at, base);
        painter.text(at, align, label, font.clone(), theme::LABEL);
    }
    // The two labels keep out of the space between their lines, which is where
    // most profiles run.
    for (db, colour, align, gap, label) in [
        (
            -6.0_f32,
            theme::RULE_SOFT,
            Align2::RIGHT_TOP,
            3.,
            "\u{2212}6",
        ),
        (0.0, theme::MUTED, Align2::RIGHT_BOTTOM, -2., "0 dBFS"),
    ] {
        painter.line_segment(
            [
                egui::pos2(plot.left(), y(db)),
                egui::pos2(plot.right(), y(db)),
            ],
            Stroke::new(1.0, colour),
        );
        let at = egui::pos2(plot.right() - edge, y(db) + gap);
        painter.text(at, align, label, font.clone(), theme::LABEL);
    }

    // The stored curve is far denser than any panel is wide, and the extra
    // vertices only cost tessellation. COLUMNS still leaves more than one sample
    // per pixel at the settings window's width.
    let points_of = |curve: &crate::hptf_profile::Curve| -> Vec<egui::Pos2> {
        let last = curve.points.len().saturating_sub(1);
        let step = curve.points.len().div_ceil(COLUMNS).max(1);
        (0..curve.points.len())
            .step_by(step)
            .chain(std::iter::once(last))
            .map(|index| {
                let across = index as f32 / last.max(1) as f32;
                egui::pos2(plot.left() + across * plot.width(), y(curve.points[index]))
            })
            .collect()
    };
    let trace = |curve: &crate::hptf_profile::Curve, stroke: Stroke| {
        painter.add(egui::Shape::line(points_of(curve), stroke));
    };
    // Behind, and thin enough to read as the question rather than the answer.
    if let Some(ghost) = ghost {
        painter.with_clip_rect(plot).add(egui::Shape::line(
            points_of(ghost),
            Stroke::new(1.4, theme::MUTED.gamma_multiply(0.55)),
        ));
    }
    // Dashed rather than another shade: the file alone is the same profile as
    // the solid line, not a different one, and a dash says "before" where a
    // third colour would say "other".
    // With one profile the dash is ink-coloured; with one per ear each dash
    // takes its ear's colour, faded, so the two "before" lines stay paired
    // with their own "after" ones.
    let single = traces.len() == 1;
    for trace_of in traces {
        if let Some(reference) = trace_of.reference {
            let colour = if single {
                theme::TEXT.gamma_multiply(0.6)
            } else {
                trace_of.colour.gamma_multiply(0.6)
            };
            painter.extend(egui::Shape::dashed_line(
                &points_of(reference),
                Stroke::new(1.4, colour),
                4.0,
                3.0,
            ));
        }
    }
    for trace_of in traces {
        if let Some(curve) = &trace_of.curve {
            trace(curve, Stroke::new(1.5, trace_of.colour));
            // Only the drawn profiles get their peak marked: that dot is the
            // number the renderer is asked to confirm, and the ghost is not
            // running. Square, like every other mark in the interface.
            painter.rect_filled(
                egui::Rect::from_center_size(
                    egui::pos2(x(f64::from(curve.peak_hz)), y(curve.max_response_db)),
                    egui::vec2(5.0, 5.0),
                ),
                egui::CornerRadius::ZERO,
                trace_of.colour,
            );
        }
    }
}

/// One ear's line on the response plot — or both ears', while they share a
/// profile: what the output runs, and the file alone behind it once a knob
/// has moved them apart.
struct HptfTrace<'a> {
    curve: Option<crate::hptf_profile::Curve>,
    reference: Option<&'a crate::hptf_profile::Curve>,
    colour: egui::Color32,
}

/// Where our reading of a profile and the renderer's disagree.
///
/// Two independent parses of one documented format: when they differ, the
/// running cascade is the truth and the drawing is the thing to distrust, so say
/// so rather than let a wrong picture stand.
fn hptf_disagreement(
    curve: &crate::hptf_profile::Curve,
    readout: &crate::backend::HptfReadout,
) -> Option<String> {
    if readout.bands != curve.bands {
        return Some(tr::hptf_showing_bands(readout.bands, curve.bands));
    }
    if (readout.preamp_db - curve.preamp_db).abs() > 0.01 {
        return Some(tr::hptf_showing_preamp(
            format!("{:+.2}", readout.preamp_db),
            format!("{:+.2}", curve.preamp_db),
        ));
    }
    // Both peaks include the file preamp and any additional output trim.
    if (readout.max_response_db - curve.max_response_db).abs() > 0.1 {
        return Some(tr::hptf_showing_peak(
            format!("{:+.2}", readout.max_response_db),
            format!("{:+.2}", curve.max_response_db),
        ));
    }
    None
}

fn is_reconfigurable_scene_error(error: &str) -> bool {
    [
        "Scene dynamic-object count changed",
        "Scene LFE layout changed",
        "Scene configuration generation changed",
        "Selected Scene presentation changed",
        "Scene dynamic-object element IDs changed",
        "Scene speaker assignments changed",
        "Scene LFE element ID changed",
    ]
    .iter()
    .any(|prefix| error.starts_with(prefix))
}

/// Every line here captures plain data and formats when drawn, so it
/// follows a change of language while the decoder's state stands still.
fn decoder_status_line(decoder: &DecoderSnapshot) -> StatusLine {
    let source: Option<String> = decoder
        .path()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .map(str::to_owned);
    let source = move || source.clone().unwrap_or_else(tr::decoder_source);
    let detail = decoder.detail().map(str::to_owned);
    match decoder.phase() {
        DecodePhase::Unavailable => StatusLine::notice(move || {
            detail
                .clone()
                .unwrap_or_else(tr::decoder_worker_unavailable)
        }),
        DecodePhase::Idle => StatusLine::quiet(),
        DecodePhase::Opening => StatusLine::notice(move || tr::decoder_opening(source())),
        DecodePhase::Seeking => {
            let (target, rate) = decoder.metrics().map_or((0, 0), |metrics| {
                (metrics.target_frame(), metrics.sample_rate())
            });
            let time = format_timestamp(target, rate);
            StatusLine::notice(move || tr::status_seeking_to(time.as_str()))
        }
        DecodePhase::Buffering => {
            let buffered = decoder
                .metrics()
                .map_or(0, DecodeMetrics::buffered_milliseconds);
            StatusLine::notice(move || tr::decoder_buffering(buffered, PREBUFFER_MILLISECONDS))
        }
        DecodePhase::Ready | DecodePhase::EndOfStream => seek_status_line(decoder),
        DecodePhase::Failed => StatusLine::warning(move || {
            tr::decoder_failed(
                detail.clone().unwrap_or_else(tr::decoder_unknown_error),
                source(),
            )
        }),
    }
}

fn output_status_line(output: &OutputSnapshot, decoder: &DecoderSnapshot) -> StatusLine {
    match output.phase() {
        OutputPhase::Unavailable | OutputPhase::Idle => decoder_status_line(decoder),
        OutputPhase::Initializing => {
            let device = output.device_label().to_owned();
            StatusLine::notice(move || tr::output_opening(device.as_str()))
        }
        OutputPhase::Playing if output.is_buffering() => StatusLine::notice(tr::output_buffering),
        OutputPhase::Ready | OutputPhase::Playing | OutputPhase::Paused | OutputPhase::Ended => {
            seek_status_line(decoder)
        }
        OutputPhase::Failed => {
            let preview = output.is_preview();
            let error = output.error().map(str::to_owned);
            StatusLine::warning(move || {
                let error = error.clone();
                if preview {
                    tr::preview_failed(error.unwrap_or_else(tr::preview_unknown_error))
                } else {
                    tr::output_failed(error.unwrap_or_else(tr::output_unknown_error))
                }
            })
        }
    }
}

/// Why the timeline of a track that plays cannot be moved, if it cannot.
fn seek_status_line(decoder: &DecoderSnapshot) -> StatusLine {
    let Some(metrics) = decoder.metrics() else {
        return StatusLine::quiet();
    };
    if metrics.waiting_for_seek_index() {
        StatusLine::notice(tr::seek_indexing)
    } else if let Some(error) = metrics.index_error().map(str::to_owned) {
        StatusLine::notice(move || tr::seek_unavailable(error.as_str()))
    } else if !metrics.has_seek_target() {
        StatusLine::notice(tr::seek_no_point)
    } else {
        StatusLine::quiet()
    }
}

fn decode_phase_label(phase: DecodePhase) -> String {
    match phase {
        DecodePhase::Unavailable => tr::phase_unavailable(),
        DecodePhase::Idle => tr::phase_idle(),
        DecodePhase::Opening => tr::phase_opening(),
        DecodePhase::Seeking => tr::phase_seeking(),
        DecodePhase::Buffering => tr::phase_buffering(),
        DecodePhase::Ready => tr::phase_ready(),
        DecodePhase::EndOfStream => tr::phase_end_of_stream(),
        DecodePhase::Failed => tr::phase_failed(),
    }
}

fn output_phase_label(phase: OutputPhase) -> String {
    match phase {
        OutputPhase::Unavailable => tr::diag_phase_unavailable(),
        OutputPhase::Idle => tr::diag_phase_idle(),
        OutputPhase::Initializing => tr::diag_phase_initializing(),
        OutputPhase::Ready => tr::diag_phase_ready(),
        OutputPhase::Playing => tr::diag_phase_playing(),
        OutputPhase::Paused => tr::diag_phase_paused(),
        OutputPhase::Ended => tr::diag_phase_ended(),
        OutputPhase::Failed => tr::diag_phase_failed(),
    }
}

fn output_clock_label(clock: crate::backend::OutputClock) -> String {
    use crate::backend::OutputClock;
    match clock {
        OutputClock::Unknown => tr::diag_clock_unknown(),
        OutputClock::Callback => tr::diag_clock_callback(),
        OutputClock::SystemMedia => tr::diag_clock_system_media(),
        OutputClock::Preview => tr::diag_clock_preview(),
    }
}

/// What a policy outputs, for the diagnostics footer.
fn backend_availability(mode: SpatialBackendKind) -> String {
    match mode {
        SpatialBackendKind::Automatic => tr::diag_availability_automatic(),
        SpatialBackendKind::WindowsSpatialAudio => tr::diag_availability_windows(),
        SpatialBackendKind::SystemSpatial => tr::diag_availability_system(),
        SpatialBackendKind::SafBinaural => tr::diag_availability_binaural(),
    }
}

fn tracking_issue_text(issue: crate::decoder::TrackingIssue) -> String {
    use crate::decoder::TrackingIssue;
    match issue {
        TrackingIssue::ReservedOperationMode(value) => tr::diag_issue_reserved_operation(value),
        TrackingIssue::ReservedObjectMode(value) => tr::diag_issue_reserved_object(value),
        TrackingIssue::MissingGlobalControl => tr::diag_issue_missing_global(),
        TrackingIssue::UnboundSource => tr::diag_issue_unbound(),
        TrackingIssue::ConflictingGroups => tr::diag_issue_conflicting(),
        TrackingIssue::Unknown => tr::diag_issue_unknown(),
    }
}

/// Container names are technical and stay as the decoder gives them; the
/// demo's label says it was synthesised, so that one is translated.
fn container_label(container: crate::decoder::DecodeContainer) -> String {
    match container {
        crate::decoder::DecodeContainer::Generated => tr::diag_container_demo(),
        other => other.label().to_owned(),
    }
}

/// The text button, both insets and one gap to the next control.
fn scene_button_space(ui: &egui::Ui, label: &str) -> f32 {
    let font = egui::TextStyle::Body.resolve(ui.style());
    ui.painter()
        .layout_no_wrap(label.to_owned(), font, theme::TEXT)
        .size()
        .x
        .ceil()
        + 2.0 * ui.spacing().button_padding.x
        + ui.spacing().item_spacing.x
}

/// The side of a counter's badge.
const TRACKING_BADGE: f32 = 28.0;

/// Keep each label and its badge together in the scene title row. On
/// narrow stages the same counts are available in the options menu.
fn tracking_counts(
    ui: &mut egui::Ui,
    tracking: Option<crate::decoder::TrackingSummary>,
    silent: Option<usize>,
    compact: bool,
) {
    let scene = tracking.map(|t| t.scene_relative + t.unspecified + t.unsupported);
    let locked = tracking.map(|t| t.head_relative);
    let mut pair = |label, count, fill, ink, hint| {
        let name = ui.label(RichText::new(label).size(11.).color(theme::MUTED));
        let badge = draw_tracking_count_badge(ui, count, fill, ink);
        name.union(badge).on_hover_text(hint);
    };
    pair(
        if compact {
            tr::count_scene_short()
        } else {
            tr::count_scene()
        },
        scene,
        theme::ACCENT,
        Color32::BLACK,
        tr::count_scene_hint(),
    );
    pair(
        if compact {
            tr::count_head_short()
        } else {
            tr::count_head()
        },
        locked,
        theme::ACCENT,
        Color32::WHITE,
        tr::count_head_hint(),
    );
    if let Some(count) = silent {
        pair(
            tr::count_silent(),
            Some(count),
            theme::MUTED,
            theme::BACKGROUND,
            tr::count_silent_hint(),
        );
    }
}

/// How wide [`tracking_counts`] is, with the gap after it.
fn tracking_counts_width(ui: &egui::Ui, silent: bool, compact: bool) -> f32 {
    let names = if compact {
        [tr::count_scene_short(), tr::count_head_short()]
    } else {
        [tr::count_scene(), tr::count_head()]
    };
    names
        .into_iter()
        .chain(silent.then(tr::count_silent))
        .map(|name| {
            let font = egui::FontId::proportional(11.);
            let label = ui.painter().layout_no_wrap(name, font, theme::MUTED);
            label.size().x + TRACKING_BADGE + 2. * ui.spacing().item_spacing.x
        })
        .sum()
}

/// The same counts as the band above a menu's rows: one cell each, the badge
/// filling the end of its cell.
fn tracking_band(
    ui: &mut egui::Ui,
    tracking: Option<crate::decoder::TrackingSummary>,
    silent: Option<usize>,
) {
    let scene = tracking.map(|t| t.scene_relative + t.unspecified + t.unsupported);
    let locked = tracking.map(|t| t.head_relative);
    let mut cells = vec![
        (
            tr::count_scene(),
            tr::count_scene_hint(),
            scene,
            theme::ACCENT,
            Color32::BLACK,
        ),
        (
            tr::count_head(),
            tr::count_head_hint(),
            locked,
            theme::ACCENT,
            Color32::WHITE,
        ),
    ];
    if let Some(count) = silent {
        cells.push((
            tr::count_silent(),
            tr::count_silent_hint(),
            Some(count),
            theme::MUTED,
            theme::BACKGROUND,
        ));
    }
    let font = egui::FontId::proportional(11.);
    let widest = cells
        .iter()
        .map(|c| {
            ui.painter()
                .layout_no_wrap(c.0.clone(), font.clone(), theme::LABEL)
                .size()
                .x
        })
        .fold(0., f32::max);
    #[allow(clippy::cast_precision_loss, reason = "two or three cells")]
    let count = cells.len() as f32;
    let (_, band) = ui.allocate_space(egui::vec2(count * (widest + 20. + menu::ROW), menu::ROW));
    ui.painter().rect_filled(band, 0., theme::SIDE);
    for (i, (label, hint, value, fill, ink)) in cells.into_iter().enumerate() {
        let cell = settings_rows::part(band, i, if silent.is_some() { 3 } else { 2 });
        let badge = cell
            .with_min_x(cell.right() - menu::ROW)
            .with_max_y(cell.bottom() - 1.);
        shell::text(
            ui.painter(),
            egui::pos2(cell.left() + 9., cell.center().y),
            cell.width() - menu::ROW - 13.,
            &label,
            font.clone(),
            theme::LABEL,
        );
        ui.painter().rect_filled(badge, 0., fill);
        ui.painter().text(
            badge.center(),
            egui::Align2::CENTER_CENTER,
            value.map_or_else(|| "—".to_owned(), |v| v.to_string()),
            egui::FontId::proportional(12.),
            ink,
        );
        ui.interact(
            cell,
            ui.id().with(("tracking-cell", i)),
            egui::Sense::hover(),
        )
        .on_hover_text(hint);
    }
    ui.painter()
        .rect_filled(band.with_min_y(band.bottom() - 1.), 0., theme::RULE_SOFT);
}

/// The count strip above the stage.
///
/// `silent` is `None` when there is nothing to report — the badge is then left
/// out entirely rather than drawn as a dash, because a dash already means "no
/// data" for the two reference-frame counts and the two senses must not blur.
fn draw_tracking_count_badge(
    ui: &mut egui::Ui,
    count: Option<usize>,
    fill: Color32,
    colour: Color32,
) -> egui::Response {
    let text = count.map_or_else(|| "—".to_owned(), |value| value.to_string());
    let (rect, response) =
        ui.allocate_exact_size(egui::Vec2::splat(TRACKING_BADGE), egui::Sense::hover());
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), &text));
    ui.painter().rect_filled(rect, 0.0, fill);

    let mut galley =
        ui.painter()
            .layout_no_wrap(text.clone(), egui::FontId::monospace(12.0), colour);
    let available = rect.shrink(4.0).size();
    let size = galley.mesh_bounds.size();
    let scale = (available.x / size.x.max(1.0))
        .min(available.y / size.y.max(1.0))
        .min(1.0);
    if scale < 1.0 {
        galley = ui
            .painter()
            .layout_no_wrap(text, egui::FontId::monospace(12.0 * scale), colour);
    }
    // Centre the visible digits, including font bearings, rather than the line's leading.
    let origin = rect.center() - galley.mesh_bounds.center().to_vec2();
    ui.painter().galley(origin, galley, colour);
    response
}

fn decode_metric_values(decoder: &DecoderSnapshot) -> [(String, String, String); 4] {
    let metrics = decoder.metrics();
    let phase = decode_phase_label(decoder.phase());
    [
        (
            tr::metric_objects(),
            metrics.map_or_else(|| "—".to_owned(), |value| value.object_count().to_string()),
            metrics.map_or(phase, |value| {
                tr::metric_presentation(value.presentation_index())
            }),
        ),
        (
            tr::metric_lfe(),
            metrics.map_or_else(|| "—".to_owned(), |value| value.lfe_count().to_string()),
            tr::metric_lfe_channel(),
        ),
        (
            tr::metric_position(),
            metrics.map_or_else(
                || "—".to_owned(),
                |value| {
                    if value.state_complete() {
                        tr::metric_position_ready()
                    } else {
                        tr::metric_position_wait()
                    }
                },
            ),
            metrics.map_or_else(tr::metric_oamd_pending, |value| {
                tr::metric_updates(value.metadata_updates())
            }),
        ),
        (
            tr::metric_buffer(),
            metrics.map_or_else(
                || "—".to_owned(),
                |value| format!("{} ms", value.buffered_milliseconds()),
            ),
            metrics.map_or_else(tr::metric_buffer_offline, |value| {
                tr::metric_buffer_frames(value.buffered_frames(), value.buffer_capacity_frames())
            }),
        ),
    ]
}

/// Four equal cells, flush with the toolbar and the adjacent meter bank.
fn metric_strip(ui: &egui::Ui, strip: egui::Rect, decoder: &DecoderSnapshot) {
    let painter = ui.painter_at(strip);
    let width = strip.width() / 4.;
    let inset = (width * 0.08).clamp(6., 16.);
    let label_width = (width - 2. * inset).max(1.);
    let value_size = (strip.height() * 0.28)
        .clamp(14., 21.)
        .min((label_width / 5.8).max(12.));
    let offset = (strip.height() * 0.32).min(29.);
    let mut left = strip.left();
    for (index, (title, value, detail)) in decode_metric_values(decoder).into_iter().enumerate() {
        let cell = egui::Rect::from_min_size(
            egui::pos2(left, strip.top()),
            egui::vec2(width, strip.height()),
        );
        painter.rect_filled(
            cell,
            0.,
            if index == 0 {
                theme::STAGE
            } else {
                theme::SURFACE
            },
        );
        if index > 0 {
            painter.vline(
                left + 0.5,
                cell.y_range(),
                Stroke::new(1., theme::RULE_SOFT),
            );
        }
        let centre = cell.center().y;
        for (line, y, size, ink) in [
            (&title.to_uppercase(), centre - offset, 10., theme::LABEL),
            (&value, centre, value_size, theme::TEXT),
            (&detail, centre + offset, 10., theme::LABEL),
        ] {
            shell::text(
                &painter,
                egui::pos2(left + inset, y),
                label_width,
                line,
                egui::FontId::proportional(size),
                ink,
            );
        }
        ui.interact(
            cell,
            ui.id().with(("stage-metric", index)),
            egui::Sense::hover(),
        )
        .on_hover_text(format!("{title}  {value}\n{detail}"));
        left = cell.right();
    }
}

fn draw_drop_overlay(context: &egui::Context, rect: egui::Rect, message: &str) {
    let painter = context.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("drop-overlay"),
    ));
    painter.rect_filled(
        rect,
        0.0,
        Color32::from_rgba_unmultiplied(255, 253, 247, 244),
    );
    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(2.0, theme::ACCENT),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        message,
        egui::FontId::proportional((rect.width() / 23.).clamp(11., 22.)),
        theme::TEXT,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A profile's check is cached with its drawing, once per file, so it has
    /// to be worded when drawn or it would keep the language it was read in.
    #[test]
    fn volume_keys_go_by_twentieths_and_only_more_ends_a_mute() {
        let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
        let (mut volume, mut muted) = (0.8, false);
        for (up, expected) in [(true, 0.85), (true, 0.9), (false, 0.85), (false, 0.8)] {
            step_volume(&mut volume, &mut muted, up);
            assert!(near(volume, expected) && !muted, "{volume}");
        }
        // From a level set by hand, to the next whole one on that side.
        for (from, up, expected) in [
            (0.83, true, 0.85),
            (0.83, false, 0.8),
            (0.99, true, 1.),
            (1., true, 1.),
            (0.02, true, 0.05),
        ] {
            let mut volume = from;
            step_volume(&mut volume, &mut muted, up);
            assert!(near(volume, expected) && !muted, "{from} to {volume}");
        }
        // Nothing left to hear is as good as muted, as with the slider.
        let (mut volume, mut muted) = (0.05, false);
        step_volume(&mut volume, &mut muted, false);
        assert!(near(volume, 0.) && muted);
        step_volume(&mut volume, &mut muted, true);
        assert!(near(volume, 0.05) && !muted);

        let (mut volume, mut muted) = (0.8, false);
        toggle_mute(&mut volume, &mut muted);
        assert!(near(volume, 0.8) && muted);
        step_volume(&mut volume, &mut muted, false);
        assert!(near(volume, 0.75) && muted, "less is no reason to be heard");
        step_volume(&mut volume, &mut muted, true);
        assert!(near(volume, 0.8) && !muted);
        // Coming back from nothing, there is something to hear.
        let (mut volume, mut muted) = (0., true);
        toggle_mute(&mut volume, &mut muted);
        assert!(near(volume, 0.5) && !muted);
    }

    #[test]
    fn a_cached_profile_check_follows_the_interface_language() {
        let check = ProfileCheck::Differs(crate::hptf_profile::Disagreement::Value {
            band: 2,
            field: crate::hptf_profile::BandField::Gain,
            ours: -2.0,
            renderer: -2.5,
        });
        assert_eq!(
            profile_check_text(&check),
            "Reading filter 2's gain as -2, but the renderer reads -2.5."
        );
        crate::i18n::with_language(crate::i18n::Language::SimplifiedChinese, || {
            assert_eq!(
                profile_check_text(&check),
                "这里把第 2 个滤波器的增益读作 -2，但渲染器读作 -2.5。"
            );
        });
    }

    #[test]
    fn transport_rails_show_position_at_rest_and_respond_to_dragging() {
        let context = egui::Context::default();
        theme::install(&context);
        let mut progress = 0.25;
        let mut volume = 0.5;
        let mut muted = false;
        let mut frame = |events, seekable| {
            let mut seek = None;
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(920., 200.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    seek = shell::progress_row(
                        ui,
                        egui::Rect::from_min_size(egui::pos2(100., 40.), egui::vec2(400., 16.)),
                        &mut progress,
                        1000,
                        100,
                        seekable,
                    )
                    .seek_target;
                    volume_control(
                        ui,
                        egui::Rect::from_min_size(egui::pos2(750., 40.), egui::vec2(150., 28.)),
                        &mut volume,
                        &mut muted,
                        &Shortcuts::default(),
                    );
                },
            );
            output.textures_delta.clear();
            (output, seek)
        };
        let (idle, _) = frame(vec![], true);
        let tracks = |colours: &[egui::Color32]| {
            let mut rects = idle
                .shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Rect(shape)
                        if colours.contains(&shape.fill)
                            && (shape.rect.height() - 4.0).abs() < f32::EPSILON =>
                    {
                        Some(shape.rect)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            rects.sort_by(|a, b| a.left().total_cmp(&b.left()));
            rects
        };
        // The progress track and the volume rail, each with its filled part.
        let rails = tracks(&[theme::RULE_SOFT, theme::MUTED]);
        let fills = tracks(&[theme::ACCENT]);
        assert_eq!((rails.len(), fills.len()), (2, 2));
        for (rail, fill) in rails.iter().zip(&fills) {
            assert!(rail.contains_rect(*fill) && fill.width() > 0. && fill.width() < rail.width());
        }
        let mut drag = |index: usize, seekable: bool| {
            let rail = rails[index];
            let start = egui::pos2(fills[index].right(), rail.center().y);
            let end = egui::pos2(rail.right(), start.y);
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(vec![egui::Event::PointerMoved(start)], seekable);
            frame(
                vec![egui::Event::PointerMoved(start), button(start, true)],
                seekable,
            );
            frame(vec![egui::Event::PointerMoved(end)], seekable);
            frame(vec![button(end, false)], seekable).1
        };
        assert_eq!(drag(0, false), None);
        assert_eq!(drag(0, true), Some(1000));
        drag(1, true);
        assert!((volume - 1.0).abs() < f32::EPSILON && !muted);
    }

    #[test]
    fn headphone_adjustment_rails_are_visible_at_rest_and_accept_drags() {
        let context = egui::Context::default();
        theme::install(&context);
        let mut settings = OutputSettings::default();
        settings.headphones.shared.profile = "profile.txt".into();
        let mut frame = |events| {
            let mut output = context.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    draw_hptf_knobs(ui, &mut settings, true);
                },
            );
            output.textures_delta.clear();
            output
                .shapes
                .into_iter()
                .filter_map(|item| match item.shape {
                    egui::Shape::Rect(shape)
                        if shape.fill == theme::MUTED
                            && shape.rect.width() > 100.
                            && shape.rect.height() <= 8. =>
                    {
                        Some(shape.rect)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let rails = frame(vec![]);
        assert_eq!(rails.len(), 2);
        for rail in rails {
            let start = rail.center();
            let end = egui::pos2(rail.right() - 12., start.y);
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(vec![egui::Event::PointerMoved(start), button(start, true)]);
            frame(vec![egui::Event::PointerMoved(end)]);
            frame(vec![button(end, false)]);
        }
        let tuning = settings.headphones.tuning();
        assert!(tuning.bass_db > 0. && tuning.tilt_db > 0.);
    }

    #[test]
    fn orientation_fields_keep_the_same_bounds_across_poses() {
        use crate::head_tracking::{HeadSnapshot, Quaternion};
        let context = egui::Context::default();
        context.enable_accesskit();
        theme::install(&context);
        let mut settings = OutputSettings::default();
        let mut camera = ui_kit::HeadCamera::Iso;
        let mut previous = None;
        for angles in [[0.; 3], [-179.9, 84.9, 120.5], [16., -12., -169.5]] {
            let head = HeadSnapshot {
                pose: Quaternion::from_euler(angles),
                ..Default::default()
            };
            let mut output = context.run_ui(egui::RawInput::default(), |ui| {
                draw_head_page(
                    ui,
                    &mut settings,
                    SpatialBackendKind::SafBinaural,
                    &head,
                    &mut camera,
                    None,
                    &Shortcuts::default(),
                );
            });
            output.textures_delta.clear();
            let bounds: Vec<_> = output
                .platform_output
                .accesskit_update
                .unwrap()
                .nodes
                .into_iter()
                .filter(|(_, n)| n.role() == egui::accesskit::Role::SpinButton)
                .map(|(_, n)| n.bounds().unwrap())
                .collect();
            assert_eq!(bounds.len(), 3);
            for rect in &bounds {
                // Inside the number's frame.
                let width = f64::from(settings_form::NUMBER) - 2.;
                assert!((rect.width() - width).abs() < 0.01, "{rect:?}");
            }
            if let Some(previous) = previous {
                assert_eq!(bounds, previous);
            }
            previous = Some(bounds);
        }
    }

    /// However the listener is turned, the figure stays in its picture and
    /// clear of the caption, which takes two lines in a narrow pane.
    #[test]
    fn the_listener_never_covers_its_caption() {
        use crate::head_tracking::{HeadSnapshot, Quaternion};
        let context = egui::Context::default();
        theme::install(&context);
        let mut settings = OutputSettings::default();
        for lang in i18n::Language::ALL {
            i18n::with_language(lang, || {
                for width in [636., 896., 1228.] {
                    for angles in [[0.; 3], [45., 35., 45.], [-130., -60., 90.]] {
                        let head = HeadSnapshot {
                            pose: Quaternion::from_euler(angles),
                            ..Default::default()
                        };
                        let input = ui_kit::tests::window(egui::vec2(width, 600.), 1.);
                        let mut output = context.run_ui(input, |ui| {
                            draw_head_page(
                                ui,
                                &mut settings,
                                SpatialBackendKind::SafBinaural,
                                &head,
                                &mut ui_kit::HeadCamera::Iso,
                                None,
                                &Shortcuts::default(),
                            );
                        });
                        output.textures_delta.clear();
                        let caption = ui_kit::tests::label_box(&output, &tr::head_drag_hint());
                        let figure = output.shapes.iter().find_map(|clipped| {
                            let egui::Shape::Mesh(mesh) = &clipped.shape else {
                                return None;
                            };
                            Some((mesh.calc_bounds(), clipped.clip_rect))
                        });
                        let (figure, picture) = figure.expect("the listener");
                        assert!(
                            picture.contains_rect(figure) && picture.contains_rect(caption),
                            "{width} {angles:?}: {figure:?} {caption:?} in {picture:?}"
                        );
                        assert!(
                            figure.bottom() <= caption.top(),
                            "{width} {angles:?}: {figure:?} over {caption:?}"
                        );
                    }
                }
            });
        }
    }

    /// The claim `hptf_profile` exists to make — that it reads the format the
    /// way the renderer does — checked against the renderer rather than against
    /// a hand-written expectation.
    #[cfg(macinrender_output)]
    #[test]
    fn both_readings_of_one_profile_agree_band_for_band() {
        // Every token the table maps, plus the shapes where a drift would hide:
        // a disabled band, a missing Gain and Q, a slot with no type at all, an
        // unknown type, a comment and a CRLF line.
        const PROFILE: &str = "\
# a profile written to exercise the token table\r
Preamp: -4.1 dB
Filter 1: ON LSC Fc 105 Hz Gain 9.7 dB Q 0.70
Filter 2: ON PK Fc 46 Hz Gain -9.2 dB Q 0.37
Filter 3: OFF PK Fc 900 Hz Gain 3.0 dB Q 2.00
Filter 4: ON HSC Fc 10000 Hz Gain -1.1 dB Q 0.70
Filter 5: ON LP Fc 19000 Hz
Filter 6: ON HP Fc 21 Hz Q 0.50
Filter 7: ON BP Fc 3000 Hz Gain 0 dB Q 1.41
Filter 8: ON NO Fc 8000 Hz Gain 0 dB Q 6.00
Filter 9: ON
Filter 10: ON WAT Fc 500 Hz Gain 1 dB Q 1
";
        let ours = crate::hptf_profile::Profile::parse(PROFILE).unwrap();
        let renderer = crate::backend::hptf_parse(PROFILE)
            .expect("a build with a renderer must have one to ask")
            .expect("the renderer must read this profile");
        assert_eq!(ours.disagreement(&renderer), None);
        // Seven enabled: the OFF band, the typeless slot and the unknown type
        // are dropped, and both sides have to drop the same three.
        assert_eq!(ours.bands(), 7);

        // Agreement means nothing unless the comparison can fail, so move one
        // digit of one Q and watch it.
        let drifted =
            crate::hptf_profile::Profile::parse(&PROFILE.replace("Q 0.37", "Q 0.38")).unwrap();
        assert!(drifted.disagreement(&renderer).is_some());
    }

    /// The knobs invent bands that no file wrote, so nothing pins them but the
    /// renderer: this designs a real cascade from a real adjustment and checks
    /// the peak against the curve the panel draws for it.
    #[cfg(macinrender_output)]
    #[test]
    fn the_renderer_designs_the_derived_bands_the_way_they_are_drawn() {
        use macindecode_macinrender as native;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("one-dip.txt");
        std::fs::write(
            &path,
            b"Preamp: 0 dB\nFilter 1: ON PK Fc 1000 Hz Gain -3 dB Q 1\n",
        )
        .unwrap();
        let mut session = native::Session::new(&native::Config {
            renderer: native::RendererSettings {
                endpoint_geometry: None,
                speaker_renderer: native::SpeakerRenderer::SafVbap,
                binaural: true,
                layout: "4+7+0".into(),
                sofa: String::new(),
                split_lfe: true,
                room: None,
            },
            output: native::OutputKind::Null,
            device_id: String::new(),
            input_rate: 48_000,
        })
        .unwrap();
        let control = session.control();
        let profile = path.to_str().unwrap();

        // Both knobs off their rest, so the request goes through the in-memory
        // entrypoint and carries all four derived bands.
        let adjustment = crate::hptf_profile::Adjustment {
            bass_db: 4.0,
            tilt_db_per_octave: -1.0,
        };
        let request = crate::backend::HptfRequest {
            settings: native::HptfSettings {
                profile: profile.to_owned(),
                right: None,
                auto_trim: false,
            },
            adjustment,
        };
        assert_eq!(request.apply(&control, 1), Ok(true));
        session.reset(1, 0).unwrap();
        let status = control.hptf_status().unwrap();
        assert_eq!(status.applied_revision, 1);
        // One from the file, one shelf for the bass and three for the tilt.
        assert_eq!(
            status.left.bands,
            1 + u32::try_from(adjustment.bands().len()).unwrap()
        );

        let text = std::fs::read_to_string(profile).unwrap();
        let adjusted = crate::hptf_profile::Profile::parse(&text)
            .unwrap()
            .with(adjustment)
            .unwrap();
        let drawn = crate::hptf_profile::Curve::of(&adjusted, status.left.rate);
        assert!(
            (drawn.preamp_db - status.left.preamp_db).abs() < 0.01,
            "preamp drawn {:+.3} vs designed {:+.3}",
            drawn.preamp_db,
            status.left.preamp_db
        );
        assert!(
            (drawn.max_response_db - status.left.max_response_db).abs() < 0.1,
            "peak drawn {:+.3} vs designed {:+.3}",
            drawn.max_response_db,
            status.left.max_response_db
        );

        // Back to rest is back to the file's own cascade, through the file
        // entrypoint, with nothing of the adjustment left in it.
        let plain = crate::backend::HptfRequest {
            adjustment: crate::hptf_profile::Adjustment::default(),
            ..request
        };
        assert_eq!(plain.apply(&control, 2), Ok(true));
        session.reset(2, 0).unwrap();
        assert_eq!(control.hptf_status().unwrap().left.bands, 1);
    }

    #[cfg(macinrender_output)]
    #[test]
    fn both_ears_take_the_knobs_an_ear_without_a_profile_included() {
        use macindecode_macinrender as native;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("left.txt");
        std::fs::write(
            &path,
            b"Preamp: -1 dB\nFilter 1: ON PK Fc 1000 Hz Gain -3 dB Q 1\n",
        )
        .unwrap();
        let mut session = native::Session::new(&native::Config {
            renderer: native::RendererSettings {
                endpoint_geometry: None,
                speaker_renderer: native::SpeakerRenderer::SafVbap,
                binaural: true,
                layout: "4+7+0".into(),
                sofa: String::new(),
                split_lfe: true,
                room: None,
            },
            output: native::OutputKind::Null,
            device_id: String::new(),
            input_rate: 48_000,
        })
        .unwrap();
        let control = session.control();
        let adjustment = crate::hptf_profile::Adjustment {
            bass_db: 3.0,
            tilt_db_per_octave: 0.0,
        };
        let added = u32::try_from(adjustment.bands().len()).unwrap();
        let request = crate::backend::HptfRequest {
            settings: native::HptfSettings {
                profile: path.to_str().unwrap().to_owned(),
                right: Some(String::new()),
                auto_trim: false,
            },
            adjustment,
        };
        assert_eq!(request.apply(&control, 1), Ok(true));
        session.reset(1, 0).unwrap();
        let status = control.hptf_status().unwrap();
        assert_eq!(status.applied_revision, 1);
        assert_eq!((status.left.bands, status.right.bands), (1 + added, added));
        // The knobs' own preamp, on each ear's.
        let shift = adjustment.preamp_db();
        assert!((f64::from(status.left.preamp_db) - (-1.0 + shift)).abs() < 1e-3);
        assert!((f64::from(status.right.preamp_db) - shift).abs() < 1e-3);

        // At rest the empty ear is passed through and the other runs its file.
        let plain = crate::backend::HptfRequest {
            adjustment: crate::hptf_profile::Adjustment::default(),
            ..request
        };
        assert_eq!(plain.apply(&control, 2), Ok(true));
        session.reset(2, 0).unwrap();
        let status = control.hptf_status().unwrap();
        assert_eq!((status.left.bands, status.right.bands), (1, 0));
        assert!(!status.right.enabled);
    }

    #[cfg(macinrender_output)]
    #[test]
    fn displayed_profile_response_matches_native_auto_trim() {
        use macindecode_macinrender as native;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("boost.txt");
        std::fs::write(
            &path,
            b"Preamp: 0 dB\nFilter 1: ON PK Fc 1000 Hz Gain 6 dB Q 1\n",
        )
        .unwrap();
        let mut session = native::Session::new(&native::Config {
            renderer: native::RendererSettings {
                endpoint_geometry: None,
                speaker_renderer: native::SpeakerRenderer::SafVbap,
                binaural: true,
                layout: "4+7+0".into(),
                sofa: String::new(),
                split_lfe: true,
                room: None,
            },
            output: native::OutputKind::Null,
            device_id: String::new(),
            input_rate: 48_000,
        })
        .unwrap();
        let control = session.control();
        let profile = path.to_str().unwrap();
        for auto_trim in [false, true] {
            let revision = 1 + u64::from(auto_trim);
            assert_eq!(
                control.set_hptf(
                    &native::HptfSettings {
                        profile: profile.to_owned(),
                        right: None,
                        auto_trim,
                    },
                    revision
                ),
                Ok(true)
            );
            session.reset(revision, 0).unwrap();
            let status = control.hptf_status().unwrap();
            assert_eq!(status.applied_revision, revision);
            let readout = crate::backend::HptfReadout {
                enabled: status.left.enabled,
                bands: status.left.bands,
                rate: status.left.rate,
                preamp_db: status.left.preamp_db,
                auto_trim_db: status.left.auto_trim_db,
                max_response_db: status.left.max_response_db,
            };
            let original = crate::hptf_profile::Curve::read(profile, status.left.rate).unwrap();
            let mut drawn = original.with_output_trim(status.left.auto_trim_db);
            assert!(original.max_response_db > 5.9);
            if auto_trim {
                assert!(drawn.max_response_db.abs() < 0.01);
            }
            for (before, after) in original.points.iter().zip(&drawn.points) {
                assert!((after - before - status.left.auto_trim_db).abs() < 0.0001);
            }
            assert_eq!(hptf_disagreement(&drawn, &readout), None);
            drawn.max_response_db += 1.0;
            assert!(
                hptf_disagreement(&drawn, &readout).is_some(),
                "auto trim must not suppress a real discrepancy"
            );
        }
    }

    #[test]
    fn decode_failure_unlocks_output_settings_and_restores_the_previous_choice() {
        let mut output = SpatialOutputController::new();
        let previous = output.settings().clone();
        let mut replacement = previous.clone();
        replacement.native_device = OutputDeviceSelection::EndpointId("replacement".into());
        output.install_settings(replacement.clone());
        let mut pending = Some(previous.clone());
        assert!(cancel_output_change_after_decode_failure(
            &mut output,
            &mut pending
        ));
        assert!(pending.is_none());
        assert!(!output.settings_pending());
        assert_eq!(output.settings(), &previous);
        output.hot_settings(replacement.clone());
        assert_eq!(output.take_settings_result(), Some(Ok(())));
        assert_eq!(output.settings(), &replacement);
        assert!(!cancel_output_change_after_decode_failure(
            &mut output,
            &mut pending
        ));
        assert_eq!(
            output.settings(),
            &replacement,
            "later failed-state polls must preserve a new user choice"
        );
    }

    #[cfg(macinrender_output)]
    #[test]
    fn decode_failure_discards_a_preparation_that_has_not_handed_off() {
        let mut output = SpatialOutputController::new();
        let previous = output.settings().clone();
        output
            .prepare_settings(
                OutputSettings {
                    mode: SpatialBackendKind::SafBinaural,
                    sofa: "missing-decode-recovery-test.sofa".into(),
                    null_output: true,
                    ..previous.clone()
                },
                48_000,
                1,
                0,
            )
            .unwrap();
        let mut pending = None;
        assert!(output.settings_pending());
        assert!(cancel_output_change_after_decode_failure(
            &mut output,
            &mut pending
        ));
        assert!(!output.settings_pending());
        assert!(output.take_prepared_settings(1, 0).is_none());
        output.poll();
        assert_eq!(output.settings(), &previous);
    }

    #[test]
    #[cfg(all(feature = "decode", not(spatial_output)))]
    fn a_preview_failure_after_decoded_eos_schedules_recovery_without_spinning() {
        use crate::decoder::{
            DecodedSceneBlock, PlaybackKey, SceneObjectPcm, SceneSignature, scene_queue_pair,
        };

        let key = PlaybackKey::new(1, 0);
        let (queue, reader) = scene_queue_pair(key);
        for (start, id) in [(0, 7), (2048, 8)] {
            queue
                .try_push(
                    key,
                    DecodedSceneBlock::new(
                        48_000,
                        start,
                        2048,
                        1,
                        0,
                        None,
                        true,
                        vec![SceneObjectPcm::new(id, None, vec![0.0; 2048])],
                        None,
                        Vec::new(),
                    ),
                )
                .expect("queue scene");
        }
        queue.mark_end_of_stream(key);
        let config = OutputStreamConfig::new(
            1,
            0,
            0,
            48_000,
            SceneSignature::new(1, 0, None, vec![7], None),
            OutputDeviceSelection::SystemDefault,
        )
        .expect("preview config");
        let mut output = SpatialOutputController::new();
        output.ensure_configured(&config, reader);
        let context = egui::Context::default();
        let raw = egui::RawInput::default();
        for _ in 0..3 {
            let _ = context.run_logic(&raw, |_| {});
        }
        let now = Instant::now();
        let _ = context.run_logic(&raw, |ctx| {
            advance_scene_preview(&mut output, true, ctx, now);
        });
        assert!(!context.has_requested_repaint());
        let _ = context.run_logic(&raw, |ctx| {
            advance_scene_preview(&mut output, true, ctx, now + Duration::from_millis(100));
        });
        assert_eq!(output.snapshot().phase(), OutputPhase::Failed);
        assert!(
            context.has_requested_repaint(),
            "recovery needs another logic pass at decoded EOS"
        );
        for tick in 2..=4 {
            let _ = context.run_logic(&raw, |ctx| {
                advance_scene_preview(
                    &mut output,
                    true,
                    ctx,
                    now + Duration::from_millis(tick * 100),
                );
            });
        }
        assert!(
            !context.has_requested_repaint(),
            "a latched failure must not keep waking the UI"
        );
    }

    #[test]
    fn presence_holds_then_fades_and_a_returning_level_restores_it_at_once() {
        let mut meters = ObjectMeters::default();
        assert!((meters.presence(0, MeterReadout::Fast) - 1.0).abs() < f32::EPSILON);

        // Inside the hold, a silent object is still fully present: the hold is
        // there to cross phrase gaps and decay tails without flicker.
        meters.silent_for[MeterReadout::Fast.lane()][0] =
            scene3d::params::SILENCE_HOLD_SECONDS - 0.01;
        assert!((meters.presence(0, MeterReadout::Fast) - 1.0).abs() < f32::EPSILON);

        // Halfway through the fade, halfway out.
        meters.silent_for[MeterReadout::Fast.lane()][0] =
            scene3d::params::SILENCE_HOLD_SECONDS + scene3d::params::SILENCE_FADE_SECONDS / 2.0;
        let half = meters.presence(0, MeterReadout::Fast);
        assert!(
            (half - 0.5).abs() < 0.01,
            "half a fade in, presence was {half}"
        );

        // Past the fade it stays at zero rather than going negative.
        meters.silent_for[MeterReadout::Fast.lane()][0] =
            scene3d::params::SILENCE_HOLD_SECONDS + scene3d::params::SILENCE_FADE_SECONDS * 4.0;
        assert!(meters.presence(0, MeterReadout::Fast).abs() < f32::EPSILON);

        // Coming back is immediate. Disappearing may take time; reappearing may
        // not, because reappearing is the event the view exists to show.
        meters.silent_for[MeterReadout::Fast.lane()][0] = 0.0;
        assert!((meters.presence(0, MeterReadout::Fast) - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn the_silent_count_reports_only_the_slots_that_faded_all_the_way_out() {
        let mut meters = ObjectMeters::default();
        let gone = scene3d::params::SILENCE_HOLD_SECONDS + scene3d::params::SILENCE_FADE_SECONDS;
        meters.silent_for[MeterReadout::Fast.lane()][0] = gone;
        meters.silent_for[MeterReadout::Fast.lane()][1] = gone;
        // Still inside the hold, so not yet counted — the badge reports what has
        // actually left the picture, not what is merely quiet this instant.
        meters.silent_for[MeterReadout::Fast.lane()][2] =
            scene3d::params::SILENCE_HOLD_SECONDS / 2.0;
        assert_eq!(meters.faded_out(4, MeterReadout::Fast), 2);
        // A slot beyond the reported object count is not counted at all.
        meters.silent_for[MeterReadout::Fast.lane()][5] = gone;
        assert_eq!(meters.faded_out(4, MeterReadout::Fast), 2);
        assert_eq!(meters.faded_out(6, MeterReadout::Fast), 3);
    }

    #[test]
    fn turning_the_fade_off_restores_presence_without_stopping_the_silence_clock() {
        let mut meters = ObjectMeters::default();
        meters.silent_for[MeterReadout::Fast.lane()][0] =
            scene3d::params::SILENCE_HOLD_SECONDS + scene3d::params::SILENCE_FADE_SECONDS;
        assert!(meters.drawn_presence(0, true, MeterReadout::Fast).abs() < f32::EPSILON);

        // Switching the fade off is a drawing decision, so the object is back
        // at once and at full strength.
        assert!((meters.drawn_presence(0, false, MeterReadout::Fast) - 1.0).abs() < f32::EPSILON);

        // The clock it came back from is still running underneath, so switching
        // the fade on again finds the object where it actually is instead of
        // handing it a fresh hold. Nothing here reads the loudness switch: the
        // readout and the fade are separate controls.
        assert!(meters.presence(0, MeterReadout::Fast).abs() < f32::EPSILON);
        assert!(meters.drawn_presence(0, true, MeterReadout::Fast).abs() < f32::EPSILON);
    }

    #[test]
    fn a_silent_nameplate_rests_at_a_dim_of_its_own_and_only_the_fade_takes_it_away() {
        // A plate with something to report is at full strength, however long
        // its object has been playing.
        assert!((plate_alpha(false, 1.0) - 1.0).abs() < f32::EPSILON);

        // With the fade off, presence is pinned at 1.0, so this is where a plate
        // reading -∞ spends the entire session. It has to be a step back rather
        // than a disappearance: the readout is still correct, it just has
        // nothing left to say.
        let resting = plate_alpha(true, 1.0);
        assert!(
            (resting - scene3d::params::NAMEPLATE_SILENT_ALPHA).abs() < f32::EPSILON,
            "a silent plate rested at {resting}"
        );
        assert!(resting > 0.0, "resting is a dim, not a disappearance");

        // With the fade on, the same dim is only where the plate starts. Only
        // presence takes it to nothing, which is where the draw loop stops
        // laying it out at all.
        assert!(plate_alpha(true, 0.5) < resting);
        assert!(plate_alpha(true, 0.0).abs() < f32::EPSILON);
    }

    /// A published object whose window measured `mean_square`, peaking at `peak`.
    fn measured(mean_square: f64, frames: u32, peak: f32) -> crate::scene_view::ObjectView {
        crate::scene_view::ObjectView {
            active: true,
            gain: 1.0,
            energy: crate::scene_view::ObjectEnergy {
                sum_squares: mean_square * f64::from(frames),
                frames,
                peak,
            },
            ..Default::default()
        }
    }

    #[test]
    fn quiet_pcm_stays_visible_and_only_measured_silence_fades() {
        let mirror = crate::scene_view::SceneViewMirror::new();
        let key = crate::decoder::PlaybackKey::new(1, 1);
        let mut meters = ObjectMeters::default();
        let start = Instant::now();
        let bin = crate::scene_view::loudness_bin_frames(48_000);
        let level = 0.008_f32; // About −42 dB, as in the reported JOC track.
        let quiet = measured(f64::from(level).powi(2), bin, 0.035);
        let very_quiet = measured(1e-12, bin, 1e-6);
        let zero = measured(0.0, bin, 0.0);
        let missing = measured(0.0, 0, 0.0);
        for step in 0..310_u32 {
            mirror.write(
                key,
                [quiet, zero, very_quiet, missing],
                i64::from(step * bin),
                48_000,
            );
            meters.advance(
                &mirror.read(key).unwrap(),
                key,
                48_000,
                start + Duration::from_millis(u64::from(step) * 10),
            );
        }
        for readout in [MeterReadout::Fast, MeterReadout::Momentary] {
            assert_eq!(meters.faded_out(4, readout), 1);
            assert!(meters.presence(1, readout).abs() < f32::EPSILON);
            assert!(meters.bank_row(2, readout).0 > 0.0);
            assert!((meters.bank_row(0, readout).0 - level).abs() < 1e-5);
        }
        assert!(loudness_fraction(level) > 0.0);

        mirror.write(
            key,
            [quiet, very_quiet, zero, missing],
            i64::from(310 * bin),
            48_000,
        );
        meters.advance(
            &mirror.read(key).unwrap(),
            key,
            48_000,
            start + Duration::from_millis(3100),
        );
        assert_eq!(meters.faded_out(4, MeterReadout::Fast), 0);
        assert_eq!(meters.faded_out(4, MeterReadout::Momentary), 0);
    }

    #[test]
    fn a_peak_marker_rises_at_once_holds_still_and_then_falls_at_a_fixed_rate() {
        let mut peak = PeakHold::default();
        peak.advance(0.5, 0.1);
        assert!(
            (peak.level - 0.5).abs() < f32::EPSILON,
            "a marker that lags the level it marks is not a peak marker"
        );

        // Through the hold it does not move, however far the level has fallen.
        peak.advance(0.001, scene3d::params::PEAK_HOLD_SECONDS - 0.05);
        assert!((peak.level - 0.5).abs() < f32::EPSILON);

        // Crossing the end of the hold charges only the part of the step that
        // is past it, so a long hold does not buy a long fall in one frame.
        peak.advance(0.001, 0.1);
        let crossed = 20.0 * (0.5_f32 / peak.level).log10();
        assert!(
            (crossed - scene3d::params::PEAK_FALL_DECIBELS_PER_SECOND * 0.05).abs() < 0.01,
            "the step across the boundary fell {crossed} dB"
        );

        // Past it, a fixed number of decibels per second.
        let before = peak.level;
        peak.advance(0.001, 0.5);
        let fallen = 20.0 * (before / peak.level).log10();
        assert!(
            (fallen - scene3d::params::PEAK_FALL_DECIBELS_PER_SECOND * 0.5).abs() < 0.01,
            "the marker fell {fallen} dB in half a second"
        );

        // And never below the live level: a marker inside the bar it is meant
        // to lead would be reporting the present as the past.
        peak.advance(0.3, 10.0);
        assert!(peak.level >= 0.3);
    }

    #[test]
    fn a_clip_latches_long_enough_to_be_seen_and_then_expires_on_its_own() {
        let mirror = crate::scene_view::SceneViewMirror::new();
        let key = crate::decoder::PlaybackKey::new(1, 1);
        let bin = crate::scene_view::loudness_bin_frames(48_000);
        let mut meters = ObjectMeters::default();
        let start = Instant::now();

        mirror.write(key, [measured(0.25, bin, 1.0)], 0, 48_000);
        meters.advance(&mirror.read(key).unwrap(), key, 48_000, start);
        assert!(
            meters.bank_row(0, MeterReadout::Fast).2,
            "a sample at full scale has to light the indicator on the frame it lands"
        );

        // Push the clipping bin out of the ring with quiet audio. Until it is
        // gone the indication is simply still true.
        let bins = u32::try_from(crate::scene_view::LOUDNESS_BINS).unwrap();
        for step in 1..=bins {
            let at = i64::from(step) * i64::from(bin);
            mirror.write(key, [measured(0.0, bin, 0.0)], at, 48_000);
        }
        let quiet = mirror.read(key).unwrap();
        assert!(quiet.sample_peak(0).abs() < f32::EPSILON);

        // The hold outlives the ring, so the indicator is still lit ...
        meters.advance(&quiet, key, 48_000, start + Duration::from_secs_f32(0.5));
        assert!(meters.bank_row(0, MeterReadout::Fast).2);
        // ... and then goes out by itself, because twenty objects is too many
        // to ask anyone to reset by hand.
        meters.advance(
            &quiet,
            key,
            48_000,
            start + Duration::from_secs_f32(scene3d::params::CLIP_HOLD_SECONDS + 0.6),
        );
        assert!(!meters.bank_row(0, MeterReadout::Fast).2);
    }

    #[test]
    fn the_bank_reads_whichever_window_its_unit_names() {
        let mirror = crate::scene_view::SceneViewMirror::new();
        let key = crate::decoder::PlaybackKey::new(1, 1);
        let bin = crate::scene_view::loudness_bin_frames(48_000);
        let bins = u32::try_from(crate::scene_view::LOUDNESS_BINS).unwrap();
        // Fill the ring with full-scale audio, then let the newest few bins go
        // quiet: the fast window sees only the silence, the momentary window
        // still holds most of what came before.
        for step in 0..bins {
            let at = i64::from(step) * i64::from(bin);
            mirror.write(key, [measured(1.0, bin, 1.0)], at, 48_000);
        }
        for step in bins..bins + 4 {
            let at = i64::from(step) * i64::from(bin);
            mirror.write(key, [measured(0.0, bin, 0.0)], at, 48_000);
        }
        let frame = mirror.read(key).unwrap();

        let mut meters = ObjectMeters::default();
        let start = Instant::now();
        // Several long steps, so the ballistics have finished releasing and the
        // reading under test is the window rather than the decay.
        for step in 0..6 {
            meters.advance(&frame, key, 48_000, start + Duration::from_secs(step));
        }

        let (fast, ..) = meters.bank_row(0, MeterReadout::Fast);
        let (momentary, ..) = meters.bank_row(0, MeterReadout::Momentary);
        assert!(
            fast < scene3d::params::METER_FLOOR_GAIN,
            "the fast meter should have released onto the silence, read {fast}"
        );
        let decibels = readout_decibels(momentary, MeterReadout::Momentary);
        assert!(
            (decibels + 1.15).abs() < 0.1,
            "thirty-six bins of full scale in a forty-bin window read {decibels} LUFS-M"
        );
    }

    #[test]
    fn the_two_units_differ_by_the_offset_the_standard_defines() {
        // Same energy, same window; only the unit changes. If these ever drift
        // apart by anything else, one of the two columns is lying about what it
        // measured rather than about how it labels it.
        let fast = readout_decibels(0.25, MeterReadout::Fast);
        let momentary = readout_decibels(0.25, MeterReadout::Momentary);
        assert!((fast - momentary - 0.691).abs() < 1e-4);
        assert_eq!(MeterReadout::Fast.other(), MeterReadout::Momentary);
        assert_eq!(MeterReadout::Momentary.other(), MeterReadout::Fast);
        assert_ne!(MeterReadout::Fast.lane(), MeterReadout::Momentary.lane());
    }

    #[test]
    fn a_readout_never_outgrows_the_cells_reserved_for_it() {
        // The nameplate and the bank both lay out a sign cell and a magnitude
        // right-aligned against the last. That only aligns if no value on the
        // scale, in either unit, needs more room than was reserved.
        for readout in [MeterReadout::Fast, MeterReadout::Momentary] {
            for step in 0..=40_u8 {
                let level = 10_f32.powf(-f32::from(step));
                let (sign, magnitude) = decibel_cells(Some(readout_decibels(level, readout)));
                assert!(
                    sign == "−" || sign == " ",
                    "{readout:?} signed with {sign:?}"
                );
                // One cell goes to the sign, so the digits get the rest.
                assert!(
                    magnitude.chars().count() < scene3d::params::NAMEPLATE_CELLS,
                    "{readout:?} rendered {sign}{magnitude} at level {level}"
                );
            }
        }
        // Silence is the one reading with no digits, and it still owns a sign.
        let (sign, magnitude) = decibel_cells(None);
        assert_eq!(sign, "−");
        assert_eq!(magnitude, "∞");
    }

    #[test]
    fn the_momentary_window_is_the_whole_ring_and_nothing_else() {
        // Stated once, in the mirror. A second definition in milliseconds here
        // would be a second thing to keep in step with the ring's size.
        let expected = crate::scene_view::loudness_bin_frames(48_000)
            * u32::try_from(crate::scene_view::LOUDNESS_BINS).unwrap();
        assert_eq!(momentary_window_frames(48_000), expected);
        assert_eq!(momentary_window_frames(48_000), 19_200);
    }

    #[test]
    fn the_nameplate_strip_and_the_footprint_share_one_decibel_floor() {
        // Two readings of the same object in two places; if their floors ever
        // drift, a strip can sit empty under a footprint core that is not, and
        // the picture contradicts itself.
        assert!(loudness_fraction(0.0).abs() < f32::EPSILON);
        assert!(loudness_fraction(scene3d::params::METER_FLOOR_GAIN).abs() < f32::EPSILON);
        assert!((loudness_fraction(1.0) - 1.0).abs() < f32::EPSILON);
        assert!((loudness_fraction(4.0) - 1.0).abs() < f32::EPSILON);
        // Monotonic in between, so a louder object never reads shorter.
        let mut previous = 0.0;
        for step in 0..=20_u8 {
            let gain = scene3d::params::METER_FLOOR_GAIN.powf(1.0 - f32::from(step) / 20.0);
            let fraction = loudness_fraction(gain);
            assert!(
                fraction >= previous,
                "gain {gain} gave {fraction} after {previous}"
            );
            previous = fraction;
        }
    }

    #[test]
    fn dynamic_object_numbers_are_one_based_and_do_not_reserve_lfe_zero() {
        assert_eq!(object_display_number(0), 1);
        assert_eq!(
            object_display_number(crate::scene_view::MAX_VIEW_OBJECTS - 1),
            22
        );
    }

    #[test]
    fn output_sync_preserves_same_request_during_buffering() {
        assert_eq!(
            output_sync_action(DecodePhase::Buffering, true),
            OutputSyncAction::Preserve
        );
    }

    #[test]
    fn output_sync_preserves_renderer_while_a_new_epoch_buffers() {
        assert_eq!(
            output_sync_action(DecodePhase::Buffering, false),
            OutputSyncAction::Preserve
        );
    }

    #[test]
    fn output_sync_preserves_renderer_while_seeking() {
        assert_eq!(
            output_sync_action(DecodePhase::Seeking, false),
            OutputSyncAction::Preserve
        );
    }

    #[test]
    fn output_sync_configures_an_unconfigured_ready_decoder() {
        assert_eq!(
            output_sync_action(DecodePhase::Ready, false),
            OutputSyncAction::Configure
        );
    }

    #[test]
    fn output_sync_suspends_during_a_new_open_request() {
        assert_eq!(
            output_sync_action(DecodePhase::Opening, true),
            OutputSyncAction::Suspend
        );
    }

    #[test]
    fn playback_restore_uses_the_latest_transport_intent() {
        let mut pending = true;
        assert_eq!(take_playback_restore(&mut pending, true), Some(true));
        assert!(!pending);

        let mut pending = true;
        assert_eq!(take_playback_restore(&mut pending, false), Some(false));
    }

    #[test]
    fn shuffle_never_immediately_repeats_the_current_item() {
        let mut state = 7;
        for current in 0..4 {
            for _ in 0..32 {
                let next = shuffled_source_index(Some(current), 4, &mut state)
                    .expect("a four-item playlist has another shuffle target");
                assert!(next < 4);
                assert_ne!(next, current);
            }
        }
        assert_eq!(shuffled_source_index(Some(0), 1, &mut state), None);
    }

    #[test]
    fn sequential_playback_is_the_default_mode() {
        assert_eq!(PlaybackMode::default(), PlaybackMode::Sequential);
    }

    #[test]
    fn repeat_modes_replay_a_single_item_playlist() {
        assert!(should_replay_current_on_completion(
            PlaybackMode::RepeatOne,
            3
        ));
        assert!(should_replay_current_on_completion(
            PlaybackMode::RepeatAll,
            1
        ));
        assert!(!should_replay_current_on_completion(
            PlaybackMode::RepeatAll,
            3
        ));
        assert!(!should_replay_current_on_completion(
            PlaybackMode::Sequential,
            1
        ));
    }

    #[test]
    fn a_backgrounded_player_keeps_asking_for_the_passes_it_needs() {
        // While the window is hidden these delays are the only thing that runs
        // the player at all: eframe skips the egui pass entirely and drives
        // `App::logic`, which is reached only because a previous pass asked for
        // it. Returning None in a state that still has work to do is what left a
        // minimized player stopped at the end of a track.
        assert_eq!(
            output_repaint_delay(OutputPhase::Playing, true, true),
            Some(Duration::from_millis(16))
        );
        assert_eq!(
            output_repaint_delay(OutputPhase::Initializing, true, true),
            Some(Duration::from_millis(50))
        );
        assert!(
            output_repaint_delay(OutputPhase::Ended, true, true).is_some(),
            "an item ended with more to play and nothing would drive the hand-off"
        );
        assert_eq!(
            output_repaint_delay(OutputPhase::Ended, false, true),
            None,
            "a finished playlist must settle instead of polling forever"
        );
        assert_eq!(output_repaint_delay(OutputPhase::Paused, true, true), None);
        assert_eq!(output_repaint_delay(OutputPhase::Ready, true, true), None);
    }

    #[test]
    fn a_hidden_player_slows_down_without_dropping_the_hand_off() {
        // Motion only needs a frame rate when there is a frame. What must not
        // slow down is the one thing a listener notices with the window away:
        // the gap between one item and the next.
        let showing = output_repaint_delay(OutputPhase::Playing, true, true);
        let hidden = output_repaint_delay(OutputPhase::Playing, true, false);
        assert!(
            hidden > showing,
            "hidden playback still asks for a frame rate: {hidden:?}"
        );

        assert_eq!(
            output_repaint_delay(OutputPhase::Ended, true, false),
            output_repaint_delay(OutputPhase::Ended, true, true),
            "the playlist hand-off must not slow down just because nobody looks"
        );
        assert_eq!(
            output_repaint_delay(OutputPhase::Ended, false, false),
            None,
            "a finished playlist must settle whether or not it is on screen"
        );
    }

    #[test]
    fn completion_is_handled_only_for_the_current_playback_epoch() {
        assert!(should_handle_completed_item(OutputPhase::Ended, true, true));
        assert!(!should_handle_completed_item(
            OutputPhase::Ended,
            true,
            false
        ));
        assert!(!should_handle_completed_item(
            OutputPhase::Playing,
            true,
            true
        ));
        assert!(!should_handle_completed_item(
            OutputPhase::Ended,
            false,
            true
        ));
    }

    #[test]
    fn device_wait_is_scoped_to_the_playback_epoch() {
        let waiting = DeviceWait {
            resume: DeviceResume::Seek,
            scene: None,
            request_id: 7,
            playback_epoch: 3,
            frame: 96_000,
        };
        assert!(waiting.belongs_to(7, 3));
        assert!(!waiting.belongs_to(7, 4));
        assert!(!waiting.belongs_to(8, 3));
    }

    #[test]
    fn normalized_timeline_maps_to_absolute_frames() {
        assert_eq!(normalized_frame(0.0, 480_000), 0);
        assert_eq!(normalized_frame(0.25, 480_000), 120_000);
        assert_eq!(normalized_frame(1.0, 480_000), 480_000);
    }

    #[test]
    fn timestamp_uses_hours_only_when_needed() {
        assert_eq!(format_timestamp(48_000 * 65, 48_000), "01:05");
        assert_eq!(format_timestamp(48_000 * 3_661, 48_000), "01:01:01");
        assert_eq!(format_timestamp(0, 0), "--:--");
    }

    #[test]
    fn only_scene_signature_failures_trigger_automatic_reconfiguration() {
        assert!(is_reconfigurable_scene_error(
            "Scene configuration generation changed from 1 to 2"
        ));
        assert!(!is_reconfigurable_scene_error(
            "Windows returned an invalid Spatial Audio object buffer"
        ));
    }

    #[test]
    fn a_profile_is_read_again_only_when_the_file_or_the_design_rate_changes() {
        let band = "Filter 1: ON PK Fc 1000 Hz Gain 1.0 dB Q 1.00\n";
        let folder = tempfile::tempdir().unwrap();
        let first = folder.path().join("first.txt");
        let second = folder.path().join("second.txt");
        std::fs::write(&first, band).unwrap();
        std::fs::write(&second, band.repeat(2)).unwrap();
        let first = first.to_str().unwrap();
        let second = second.to_str().unwrap();

        // The band count says whether the file was read again, and says it in an
        // integer.
        let mut slot = None;
        let bands =
            |slot: &Option<HptfDrawing>| slot.as_ref().unwrap().curve.as_ref().unwrap().bands;

        assert!(
            hptf_curve(
                &mut slot,
                Some(first),
                48_000,
                crate::hptf_profile::Adjustment::default()
            )
            .is_some()
        );
        assert_eq!(bands(&slot), 1);

        // Rewriting the file behind the cache is how the next call proves it did
        // not go back to disk.
        std::fs::write(first, band.repeat(3)).unwrap();
        assert!(
            hptf_curve(
                &mut slot,
                Some(first),
                48_000,
                crate::hptf_profile::Adjustment::default()
            )
            .is_some()
        );
        assert_eq!(bands(&slot), 1);

        // A rate change is a different curve from the same file, so it re-reads.
        assert!(
            hptf_curve(
                &mut slot,
                Some(first),
                44_100,
                crate::hptf_profile::Adjustment::default()
            )
            .is_some()
        );
        assert_eq!(bands(&slot), 3);
        assert!(
            hptf_curve(
                &mut slot,
                Some(second),
                44_100,
                crate::hptf_profile::Adjustment::default()
            )
            .is_some()
        );
        assert_eq!(bands(&slot), 2);

        // Turning the profile off has to take its picture with it.
        assert!(
            hptf_curve(
                &mut slot,
                None,
                44_100,
                crate::hptf_profile::Adjustment::default()
            )
            .is_none()
        );
        assert!(slot.is_none());
    }

    #[test]
    fn the_preview_can_expand_its_own_axis_beyond_the_selected_curve() {
        let curve = |max: f32, min: f32| crate::hptf_profile::Curve {
            bands: 1,
            preamp_db: 0.0,
            max_response_db: max,
            peak_hz: 1_000.0,
            points: vec![min, max],
        };
        let main = extend_hptf_axis(HPTF_DEFAULT_AXIS, &curve(1.5, -14.3));
        let preview = extend_hptf_axis(main, &curve(7.2, -20.4));
        assert_eq!(
            [main.0.to_bits(), main.1.to_bits()],
            [3_f32.to_bits(), (-15_f32).to_bits()]
        );
        assert_eq!(
            [preview.0.to_bits(), preview.1.to_bits()],
            [8_f32.to_bits(), (-21_f32).to_bits()]
        );
    }

    /// The provenance line is the only record left that the knobs were ever
    /// separate from the file, so it has to be a comment both parsers skip:
    /// carrying it must not change one thing about what the file says.
    #[test]
    fn a_staged_profile_carries_its_provenance_without_changing_what_it_says() {
        use crate::hptf_profile::{Adjustment, Profile};
        let adjustment = Adjustment {
            bass_db: 2.5,
            tilt_db_per_octave: -1.0,
        };
        let tuned =
            Profile::parse("Preamp: -3.0 dB\nFilter 1: ON PK Fc 120 Hz Gain 4.0 dB Q 1.10\n")
                .unwrap()
                .with(adjustment)
                .unwrap();
        let (directory, files) =
            stage_tuned_profiles(&[(&tuned, "/hptf/Sony_MDR-MV1.txt")], adjustment).unwrap();
        let [file] = files.try_into().unwrap();

        assert_eq!(
            file.file_name().and_then(std::ffi::OsStr::to_str),
            Some("Sony_MDR-MV1 (bass +2.5 dB, tilt -1.00 dB per octave).txt")
        );
        let written = std::fs::read_to_string(&file).unwrap();
        assert_eq!(
            written.lines().next(),
            Some("# Sony_MDR-MV1.txt with bass +2.5 dB, tilt -1.00 dB per octave")
        );
        // Read back with that line still on it: preamp and every band the
        // same, which is what makes it provenance rather than content.
        assert_eq!(tuned.disagreement(&Profile::parse(&written).unwrap()), None);

        // The file lives exactly as long as the directory does, which is why
        // the directory is handed back beside it rather than dropped here.
        drop(directory);
        assert!(!file.exists());
    }

    #[test]
    fn a_saved_profile_is_named_after_the_file_and_what_was_done_to_it() {
        use crate::hptf_profile::Adjustment;
        let bass = Adjustment {
            bass_db: 2.5,
            ..Adjustment::default()
        };
        assert_eq!(
            adjusted_profile_name("/hptf/Sony_MDR-MV1.txt", bass),
            "Sony_MDR-MV1 (bass +2.5 dB).txt"
        );
        let both = Adjustment {
            bass_db: -1.0,
            tilt_db_per_octave: -1.0,
        };
        let name = adjusted_profile_name("/hptf/Sony_MDR-MV1.txt", both);
        assert_eq!(
            name,
            "Sony_MDR-MV1 (bass -1.0 dB, tilt -1.00 dB per octave).txt"
        );
        // Nothing here that a filesystem refuses, on any of the three targets.
        assert!(!name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']));
        // The sign is always printed: "+2.5" and "2.5" would not sort or read
        // as the same kind of thing beside a "-1.0".
        assert!(adjustment_summary(bass).starts_with("bass +"));
        assert!(adjustment_summary(Adjustment::default()).is_empty());
    }

    #[test]
    fn ear_labels_remain_legible_on_selected_and_hovered_backgrounds() {
        let context = egui::Context::default();
        theme::install(&context);
        let style = context.global_style();
        let luminance = |colour: egui::Color32| {
            let linear = egui::Rgba::from(colour);
            0.2126 * linear.r() + 0.7152 * linear.g() + 0.0722 * linear.b()
        };
        for ear in Ear::BOTH {
            for background in [
                style.visuals.selection.bg_fill,
                style.visuals.widgets.hovered.weak_bg_fill,
                theme::SURFACE,
            ] {
                let contrast =
                    (luminance(background) + 0.05) / (luminance(ear.text_colour()) + 0.05);
                assert!(contrast >= 4.5, "{ear:?} contrast: {contrast:.2}");
            }
        }
    }

    /// Build a folder listing of `count` selectable files.
    fn folder_of(count: usize) -> crate::file_catalog::Catalog {
        let mut catalog =
            crate::file_catalog::Catalog::new(crate::file_catalog::HPTF, PathBuf::from("/hptf"));
        catalog.files = (0..count)
            .map(|index| crate::file_catalog::Entry {
                path: PathBuf::from(format!("profile-{index}.txt")),
                sha256: None,
                status: "unverified".to_owned(),
            })
            .collect();
        catalog
    }

    /// Draw one folder listing and hand back the height it took and the row it
    /// remembered. Twice, because a scroll area sizes itself from the content
    /// it measured on the previous pass.
    fn drawn_list(
        catalog: &crate::file_catalog::Catalog,
        selected: &Path,
    ) -> (f32, Option<PathBuf>, egui::style::Spacing) {
        let context = egui::Context::default();
        let mut shown = None;
        let (mut height, mut spacing) = (0.0, egui::style::Spacing::default());
        for _ in 0..2 {
            shown = None;
            context
                .run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(390.0, 2000.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        spacing = ui.spacing().clone();
                        height = ui
                            .scope(|ui| {
                                draw_catalog_files(ui, catalog, &[], selected, &mut shown, "");
                            })
                            .response
                            .rect
                            .height();
                    },
                )
                .drop_without_applying_deltas();
        }
        (height, shown, spacing)
    }

    #[test]
    fn a_folder_list_stops_growing_at_the_rows_the_panel_shows() {
        let (three, _, _) = drawn_list(&folder_of(3), Path::new(""));
        let cap = CATALOG_HEIGHT;
        assert!((three - cap).abs() < 0.5);
        // A short list keeps the plot stationary even with a single match.
        let (one, _, _) = drawn_list(&folder_of(1), Path::new(""));
        assert!((one - three).abs() < 0.5);

        // Past the ceiling the list stops growing, and goes on not growing.
        let (forty, _, _) = drawn_list(&folder_of(40), Path::new(""));
        let (four_hundred, _, _) = drawn_list(&folder_of(400), Path::new(""));
        assert!(
            forty <= cap + 0.5,
            "forty files took {forty}, past the {cap} cap"
        );
        assert!(
            (forty - four_hundred).abs() < 0.5,
            "{forty} for forty files and {four_hundred} for four hundred: the list still grows"
        );
    }

    /// The cap can hold the chosen file off screen, so the list scrolls to it —
    /// once. What makes it once is the remembered row, and remembering a row
    /// the folder does not have would leave that file unscrolled-to when it
    /// arrived, which is exactly the case the save flow lands in.
    #[test]
    fn a_folder_list_remembers_only_a_selection_it_could_show() {
        let folder = folder_of(40);
        let (_, shown, _) = drawn_list(&folder, Path::new("/hptf/profile-30.txt"));
        assert_eq!(shown.as_deref(), Some(Path::new("/hptf/profile-30.txt")));

        // Nothing selected, and a selection this folder does not hold, are the
        // same answer: there was no row to bring into view.
        let (_, shown, _) = drawn_list(&folder, Path::new(""));
        assert_eq!(shown, None);
        let (_, shown, _) = drawn_list(&folder, Path::new("/hptf/not-here.txt"));
        assert_eq!(shown, None);
    }

    #[test]
    fn a_profile_is_never_ghosted_behind_itself() {
        assert_eq!(
            hptf_ghost(Some("/hptf/other.txt"), "/hptf/drawn.txt"),
            Some("/hptf/other.txt")
        );
        // The frame that selects a row is also a frame that hovers it.
        assert_eq!(hptf_ghost(Some("/hptf/drawn.txt"), "/hptf/drawn.txt"), None);
        assert_eq!(hptf_ghost(None, "/hptf/drawn.txt"), None);
        // With nothing selected the ghost is the whole drawing.
        assert_eq!(
            hptf_ghost(Some("/hptf/other.txt"), ""),
            Some("/hptf/other.txt")
        );
    }
}
