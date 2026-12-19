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
mod library_integration;
mod lyric_ui;
pub(crate) mod meter_paint;
mod room_settings;
pub(crate) use room_settings::RoomMatrixUiState;
mod pages;
mod settings_window;
mod shell;
#[cfg(macinrender_output)]
pub(crate) use settings_window::ActiveEngine;
mod visual_settings;
use crate::scene3d;
use crate::theme;
use crate::ui_kit::{self, BadgeTone};

const SOURCE_WIDTH: f32 = 310.;
/// The cover and tags above the bitstream rows.
const SOURCE_HEADER_HEIGHT: f32 = 58.;

/// The selected file's cover, title, artist and album, with inferred values in
/// the secondary colour, the way its list row shows them.
fn source_header(
    ui: &mut egui::Ui,
    path: &std::path::Path,
    info: Option<&crate::library::MediaInfo>,
    covers: &mut crate::cover_textures::CoverTextures,
) {
    use crate::library::Origin;
    let empty = crate::library::MediaInfo::default();
    let info = info.unwrap_or(&empty);
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), SOURCE_HEADER_HEIGHT - 10.0),
        egui::Sense::hover(),
    );
    let painter = ui.painter_at(rect);
    let cover = egui::Rect::from_min_size(rect.min, egui::vec2(48.0, 48.0));
    match info
        .cover
        .as_deref()
        .and_then(|key| covers.get(ui.ctx(), key, crate::library::COVER_SIZES[1]))
    {
        Some(texture) => painter.image(
            texture.id(),
            cover,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        ),
        None => painter.rect(
            cover,
            egui::CornerRadius::ZERO,
            theme::STAGE,
            egui::Stroke::new(1.0, theme::RULE_SOFT),
            egui::StrokeKind::Inside,
        ),
    };
    let left = cover.right() + 10.0;
    let width = rect.right() - left;
    let (title, title_from) = info.title(path);
    let album = info.album(path);
    let lines = [
        Some((
            title,
            13.5,
            if title_from == Origin::Tag {
                theme::TEXT
            } else {
                theme::TEXT_SECONDARY
            },
        )),
        info.tags.performer().map(|artist| {
            (
                std::borrow::Cow::Borrowed(artist),
                11.5,
                theme::TEXT_SECONDARY,
            )
        }),
        album.map(|(album, from)| {
            (
                album,
                11.0,
                if from == Origin::Tag {
                    theme::LABEL
                } else {
                    theme::MUTED
                },
            )
        }),
    ];
    let mut y = rect.top() + 1.0;
    for (text, size, color) in lines.into_iter().flatten() {
        let mut job = egui::text::LayoutJob::single_section(
            text.into_owned(),
            egui::TextFormat::simple(egui::FontId::proportional(size), color),
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        let height = galley.size().y;
        painter.galley(egui::pos2(left, y), galley, color);
        y += height + 1.0;
    }
    ui.add_space(4.0);
    ui_kit::hairline(ui);
    ui.add_space(4.0);
}

#[allow(
    clippy::struct_excessive_bools,
    reason = "independent UI toggles and pointer interaction flags are not one state machine"
)]
pub struct PlayerApp {
    lyrics: lyric_ui::PlayerLyrics,
    #[cfg(posebridge_input)]
    bridge_ui: crate::posebridge::ui::Panel,
    #[cfg(video_export)]
    export_window: Option<export_window::Window>,
    pub smoke: Option<crate::install_check::WindowSmoke>,
    about: crate::licenses::Window,
    sofa: crate::file_catalog::Catalog,
    hptf: crate::file_catalog::Catalog,
    skins: crate::skin_library::Catalog,
    library: LibraryController,
    browse: BrowseState,
    cursor: Option<PlaybackCursor>,
    playlist_ui: playlist_ui::State,
    shell: shell::Shell,
    covers: crate::cover_textures::CoverTextures,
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
    #[cfg(macinrender_output)]
    leveling: leveling::Leveling,
    bitstream_details_open: bool,
    diagnostics_open: bool,
    settings_open: bool,
    settings_size: egui::Vec2,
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
    head_camera: ui_kit::HeadCamera,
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
    /// Which quantity that strip reads out.
    meter_readout: MeterReadout,
    /// Meter ballistics, the one part of the loudness picture that depends on
    /// time rather than on the current frame.
    object_meters: ObjectMeters,
    /// Listener pose. Head tracking will drive the two angles; until then the
    /// listener faces the room's front.
    figure: scene3d::figure::Figure,
    /// The listener's chosen posture in the ordinary object scene.
    listener_seated: bool,
    /// Reused across frames so rebuilding the scene does not reallocate.
    scene_mesh: scene3d::mesh::MeshBuilder,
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
        // Match the first labels and radio selection to the saved choice while
        // the library loads. Keep its recovery defaults independent of this read.
        let language = crate::preferences::saved_language(&directory.path);
        let covers = crate::cover_textures::CoverTextures::new(
            directory.path.join("covers"),
            context.clone(),
        );
        let library = LibraryController::new(directory, preferences.clone(), context.clone());
        preferences.language = language;
        crate::i18n::set_language(language.resolve());
        Self {
            library,
            #[cfg(video_export)]
            export_window: None,
            smoke: None,
            about: crate::licenses::Window::default(),
            sofa,
            hptf,
            skins,
            browse: BrowseState::default(),
            cursor: None,
            playlist_ui: playlist_ui::State::default(),
            shell: shell::Shell::default(),
            covers,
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
            status: StatusLine::idle(tr::status_add_or_drop),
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
            #[cfg(macinrender_output)]
            leveling: leveling::Leveling::default(),
            bitstream_details_open: false,
            diagnostics_open: false,
            settings_open: false,
            settings_size: egui::vec2(820.0, 640.0),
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
            head_camera: ui_kit::HeadCamera::Iso,
            sofa_filter: String::new(),
            hptf_filter: String::new(),
            skin_picker: None,
            camera,
            object_numbers_visible: true,
            object_loudness_visible: true,
            fade_silent_objects: true,
            meter_bank_open: false,
            meter_readout: MeterReadout::default(),
            object_meters: ObjectMeters::default(),
            figure: scene3d::figure::Figure::default(),
            listener_seated: false,
            scene_mesh: scene3d::mesh::MeshBuilder::default(),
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
                self.status = StatusLine::idle(tr::status_replaying);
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
        if let Some(source) = self.browsed_media() {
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
        let [yaw, pitch, roll] = head.pose.euler();
        self.figure.head_yaw = yaw;
        self.figure.head_pitch = pitch;
        self.figure.head_roll = roll;
        // A sensor turns whether or not anything is playing, and both the
        // listener figure and the header puck are drawn from it. Without this
        // a paused player redraws them on the two-second heartbeat below, so
        // the head lags the person wearing the sensor by whole seconds.
        if head.status.confidence() == crate::head_tracking::Confidence::Tracking {
            context.request_repaint_after(Duration::from_millis(33));
        }
        if self.output.room_switch_pending() {
            context.request_repaint_after(Duration::from_millis(100));
        }
        if let Some(result) = self.output.take_settings_result() {
            self.audio_settings_error = result.as_ref().err().cloned();
            self.status = match result {
                Ok(()) => StatusLine::idle(tr::status_settings_applied),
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
                        self.status = StatusLine::idle(tr::status_endpoint_restored);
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
                        self.status = StatusLine::idle(tr::status_adapting_topology);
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
                    self.status = StatusLine::idle(tr::status_switching_endpoint);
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
            Some(BitstreamAction::ToggleDetails) => {
                self.bitstream_details_open = !self.bitstream_details_open;
            }
            Some(BitstreamAction::Retry) => {
                if let Some(path) = self.selected_path().map(Path::to_path_buf) {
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

    #[allow(
        clippy::too_many_lines,
        reason = "the endpoint picker and header share one tightly coupled egui panel"
    )]
    /// The output device chooser: a combo box `width` wide that applies a
    /// change itself.
    pub(super) fn device_combo(&mut self, ui: &mut egui::Ui, width: f32) {
        let output = self.output.snapshot();
        let devices = self.output.devices().to_vec();
        let preferred = self.output.preferred_device().clone();
        let preferred_label = match &preferred {
            OutputDeviceSelection::SystemDefault if output.is_preview() => {
                output.device_label().to_owned()
            }
            OutputDeviceSelection::SystemDefault => match output.phase() {
                OutputPhase::Unavailable => tr::device_output_unavailable(),
                OutputPhase::Idle => tr::device_system_default(),
                _ => tr::device_system_default_with(output.device_label()),
            },
            #[cfg(all(windows_spatial_output, macinrender_output))]
            OutputDeviceSelection::WindowsSystemDefault { .. } => tr::device_system_default(),
            OutputDeviceSelection::EndpointId(id)
            | OutputDeviceSelection::WindowsDiscrete { id, .. } => {
                devices.iter().find(|device| device.id() == id).map_or_else(
                    || tr::device_preferred_unavailable(output.device_label()),
                    |device| device.label().to_owned(),
                )
            }
        };
        let source_objects = self
            .decoder
            .snapshot()
            .metrics()
            .map_or(0, DecodeMetrics::object_count);
        let system_output =
            self.output.settings().mode.resolved() == SpatialBackendKind::SystemSpatial;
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
        let mut selected = preferred.clone();
        let popup_style = ui.style().clone();
        let device_width = width;
        ui.allocate_ui_with_layout(
            egui::vec2(device_width, ui_kit::CONTROL_HEIGHT),
            Layout::left_to_right(Align::Center),
            |ui| {
                if system_output {
                    ui.disable();
                }
                egui::ComboBox::from_id_salt("output-device")
                    .selected_text(preferred_label)
                    .width(device_width)
                    .truncate()
                    .show_ui(ui, |ui| {
                        ui.set_style(popup_style);
                        let default_response = ui
                            .add_enabled_ui(default_eligible, |ui| {
                                ui.selectable_value(
                                    &mut selected,
                                    OutputDeviceSelection::SystemDefault,
                                    tr::device_system_default(),
                                )
                            })
                            .inner;
                        if !default_eligible {
                            let reason = default_device
                                .and_then(|device| device.spatial_error())
                                .map_or_else(
                                    || tr::device_default_too_small(required_objects.unwrap_or(0)),
                                    str::to_owned,
                                );
                            default_response.on_hover_text(reason);
                        }
                        ui.separator();
                        for device in &devices {
                            let required_objects = self.output.required_dynamic_objects(
                                source_objects,
                                self.scene_signature(),
                                Some(device),
                            );
                            let capacity = device.max_dynamic_objects();
                            let eligible = required_objects.is_none()
                                || capacity.is_some_and(|available| {
                                    available >= required_objects.unwrap_or(0)
                                });
                            let label = if device.is_default() {
                                tr::device_default_suffix(device.label())
                            } else {
                                device.label().to_owned()
                            };
                            let response = ui
                                .add_enabled_ui(eligible, |ui| {
                                    ui.selectable_value(
                                        &mut selected,
                                        OutputDeviceSelection::EndpointId(device.id().to_owned()),
                                        label,
                                    )
                                })
                                .inner;
                            if !eligible {
                                let reason = device.spatial_error().map_or_else(
                                    || {
                                        tr::device_too_small(
                                            capacity.unwrap_or(0),
                                            required_objects.unwrap_or(0),
                                        )
                                    },
                                    str::to_owned,
                                );
                                response.on_hover_text(reason);
                            }
                        }
                        ui.separator();
                        ui.add_enabled(false, egui::Label::new(device_detail));
                    });
            },
        );
        if selected != preferred {
            let mut settings = self.output.settings().clone();
            if settings.mode.resolved() == SpatialBackendKind::SafBinaural {
                settings.stereo_device = selected;
            } else {
                settings.native_device = selected;
            }
            self.change_output_settings(settings, ui.ctx());
        }
    }

    fn draw_header(&mut self, root: &mut egui::Ui) {
        let compact_header = root.available_width() < 1_100.0;
        egui::Panel::top("header")
            .exact_size(72.0)
            .frame(
                egui::Frame::NONE
                    .fill(theme::SURFACE)
                    .inner_margin(egui::Margin::symmetric(20, 0)),
            )
            .show(root, |ui| {
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(tr::shell_back_to_library())
                                .min_size(egui::vec2(0.0, ui_kit::CONTROL_HEIGHT)),
                        )
                        .clicked()
                    {
                        self.shell.leave_stage();
                    }
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("MacinDecode Spatial Player")
                                .size(21.0)
                                .strong()
                                .color(theme::TEXT),
                        );
                        ui.label(
                            RichText::new(backend_mode_name(
                                self.output.settings().mode.resolved(),
                            ))
                            .size(12.0)
                            .color(theme::MUTED),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui_kit::control_row(ui);
                        if ui.button(tr::header_about()).clicked() {
                            self.about.open = !self.about.open;
                        }
                        let demo_button = egui::Button::new(tr::header_demo()).selected(self.demo);
                        if ui
                            .add_enabled(
                                self.library.ready && cfg!(feature = "decode"),
                                demo_button,
                            )
                            .clicked()
                        {
                            self.activate_demo(!self.demo);
                        }
                        if ui.button(tr::header_visual_settings()).clicked() {
                            self.toggle_settings(true, ui.ctx());
                        }
                        if ui.button(tr::header_audio_settings()).clicked() {
                            self.toggle_settings(false, ui.ctx());
                        }
                        let device_width = if compact_header { 160.0 } else { 220.0 };
                        self.device_combo(ui, device_width);
                        if !compact_header {
                            ui.label(
                                RichText::new(tr::header_output_device().to_uppercase())
                                    .size(10.0)
                                    .strong()
                                    .color(theme::MUTED),
                            );
                        }
                    });
                });
                let clip = ui.clip_rect();
                let bottom = ui.max_rect().bottom() - 0.5;
                ui.painter().line_segment(
                    [
                        egui::pos2(clip.left(), bottom),
                        egui::pos2(clip.right(), bottom),
                    ],
                    Stroke::new(1.0, theme::BORDER),
                );
            });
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
                        self.status = StatusLine::idle(tr::status_preparing_settings);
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
                    self.status = StatusLine::idle(tr::status_reconfiguring);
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
                self.status = StatusLine::idle(tr::status_applying_prepared);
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
        if let Some(layout) = self.discrete_bed() {
            ui_kit::card(ui, |ui| {
                ui.label(RichText::new(tr::speakers_discrete(layout.label())).strong());
                ui.label(tr::speakers_discrete_note());
                #[cfg(all(target_os = "macos", macinrender_output))]
                if layout == crate::backend::SystemBed::Immersive(SpeakerLayout::SevenOneFour) {
                    ui.checkbox(&mut settings.atmos_label_assist, tr::speakers_atmos_label());
                }
            });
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
    /// it. A bridge recentre re-references the sensor and leaves the manual
    /// pose alone: zeroing it here would quietly discard the angles someone
    /// typed before a sensor was ever connected.
    fn recenter_listener(&mut self) {
        self.output.recenter_head();
        if self.output.settings().head_source != crate::head_tracking::HeadSource::PoseBridge {
            self.preferences.manual_head = [0.0; 3];
        }
    }

    /// The `PoseBridge` device panel, in a window of its own.
    ///
    /// It used to be a third tab bar inside the `Head` page of a fixed-width
    /// settings window. Its own viewport gives the device list and the
    /// diagnostics room, and lets the listener figure stay visible while a
    /// mounting is being checked — which is the only way to see that nodding
    /// reads as pitch rather than roll.
    #[cfg(posebridge_input)]
    fn draw_posebridge_window(&mut self, context: &egui::Context) {
        if !self.bridge_ui.is_open() {
            return;
        }
        let mut settings = self.output.settings().clone();
        let head = self.output.head_snapshot();
        // The device window can stay open after Head orientation changes.
        let enabled = settings.head_source == crate::head_tracking::HeadSource::PoseBridge
            && self.owns_head_orientation();
        let recenter = self.bridge_ui.draw_window(
            context,
            &mut settings.posebridge,
            &head,
            self.output.posebridge(),
            enabled,
            self.skins.active.as_ref(),
        );
        self.change_output_settings(settings, context);
        if recenter {
            self.recenter_listener();
        }
    }

    /// SAF HRTF's half of the HRTF page: which ears it borrows.
    fn draw_hrtf_page(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut OutputSettings,
        context: &egui::Context,
    ) {
        egui::Frame::NONE
            .fill(theme::SURFACE)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(if settings.sofa.is_empty() {
                            tr::hrtf_current_builtin()
                        } else {
                            tr::hrtf_current(
                                Path::new(&settings.sofa)
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy(),
                            )
                        })
                        .strong(),
                    );
                    ui_kit::badge(
                        ui,
                        &if settings.sofa.is_empty() {
                            tr::hrtf_builtin()
                        } else {
                            tr::hrtf_custom()
                        },
                        BadgeTone::Accent,
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button(tr::hrtf_choose()).clicked() {
                        self.sofa_picker = Some(Box::pin(
                            rfd::AsyncFileDialog::new()
                                .set_directory(&self.sofa.root)
                                .add_filter("SOFA HRIR", &["sofa"])
                                .pick_file(),
                        ));
                        context.request_repaint();
                    }
                    if ui.button(tr::hrtf_use_sadie()).clicked() {
                        settings.sofa.clear();
                    }
                    if ui.button(tr::hrtf_refresh()).clicked() {
                        self.sofa.refresh(Vec::new(), context);
                    }
                    if ui
                        .button(tr::hrtf_folder())
                        .on_hover_text(self.sofa.root.display().to_string())
                        .clicked()
                        && let Err(error) = opener::open(&self.sofa.root)
                    {
                        self.audio_settings_error =
                            Some(format!("Cannot open the SOFA folder: {error}"));
                    }
                });
            });

        if self.sofa.files.len() > 4 || !self.sofa_filter.is_empty() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui_kit::search_bar(ui, &mut self.sofa_filter, &tr::hrtf_filter(), 170.0);
            });
        }
        let (action, _) = egui::Frame::NONE
            .fill(theme::STAGE)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| {
                draw_catalog_files(
                    ui,
                    &self.sofa,
                    self.output.active_sofa().as_slice(),
                    Path::new(&settings.sofa),
                    &mut self.sofa_shown,
                    &self.sofa_filter,
                )
            })
            .inner;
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
        let (hovered, save_requested) = ui
            .add_enabled_ui(editable, |ui| {
                let hovered = self.draw_hptf_chooser(ui, settings, context);
                ui.add_space(6.0);
                let save = ui_kit::card(ui, |ui| draw_hptf_knobs(ui, settings, !self.hptf.busy()));
                (hovered, save)
            })
            .inner;
        ui.add_space(6.0);
        ui_kit::card(ui, |ui| {
            self.draw_hptf_response(ui, settings, hovered.as_ref(), save_requested, context);
        });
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

    fn draw_hptf_ear_selector(&mut self, ui: &mut egui::Ui, settings: &OutputSettings) {
        // Name the file and nothing else. A ParametricEQ profile carries no
        // target or measurement provenance, so the player cannot tell what a
        // given one equalises towards and must not imply that it knows.
        let provenance = tr::hptf_provenance();
        let row_height = ui
            .spacing()
            .interact_size
            .y
            .max(
                ui.text_style_height(&egui::TextStyle::Button)
                    + 2.0 * ui.spacing().button_padding.y,
            )
            .ceil();
        if settings.headphones.separate_ears {
            ui.columns(2, |cols| {
                for (ui, ear) in cols.iter_mut().zip(Ear::BOTH) {
                    let path = ear.profile(settings);
                    let name = tr::hptf_ear_profile(ear.label(), profile_or_none(path));
                    let choice = egui::Button::selectable(
                        self.hptf_ear == ear,
                        RichText::new(&name).color(ear.text_colour()),
                    )
                    .truncate();
                    if ui
                        .add_sized([ui.available_width(), row_height], choice)
                        .on_hover_text(format!("{name}\n{} {provenance}", ear.choose_hint()))
                        .clicked()
                    {
                        self.hptf_ear = ear;
                    }
                }
            });
        } else {
            let name = tr::hptf_profile(profile_or_none(&settings.headphones.shared.profile));
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), row_height),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_min_height(row_height);
                    ui.add(egui::Label::new(RichText::new(&name).strong()).truncate())
                        .on_hover_text(format!("{name}\n{provenance}"));
                },
            );
        }
    }

    /// Which profile, out of the managed folder — or which two.
    ///
    /// Reports the row under the pointer, which is the profile the response
    /// half draws as a ghost behind the chosen one.
    #[allow(clippy::too_many_lines)]
    fn draw_hptf_chooser(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut OutputSettings,
        context: &egui::Context,
    ) -> Option<HoveredCatalogFile> {
        egui::Frame::NONE
            .fill(theme::SURFACE)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let (shared, separate) = (tr::hptf_shared(), tr::hptf_separate());
                    ui_kit::segmented(
                        ui,
                        &mut settings.headphones.separate_ears,
                        &[(false, shared.as_str()), (true, separate.as_str())],
                    );
                });
                self.draw_hptf_ear_selector(ui, settings);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(!self.hptf.busy(), egui::Button::new(tr::hptf_choose()))
                        .clicked()
                    {
                        self.hptf_picker = Some(Box::pin(
                            rfd::AsyncFileDialog::new()
                                .set_directory(&self.hptf.root)
                                .add_filter("AutoEq ParametricEQ", &["txt"])
                                .pick_file(),
                        ));
                        context.request_repaint();
                    }
                    if ui
                        .add_enabled(!self.hptf.busy(), egui::Button::new(tr::hptf_refresh()))
                        .clicked()
                    {
                        // The curves are read from the files this
                        // re-reads, so drop them with it rather than
                        // let an edited profile keep its old picture.
                        self.hptf_drawing = None;
                        self.hptf_drawing_right = None;
                        self.hptf_ghost = None;
                        self.hptf.refresh(Vec::new(), context);
                    }
                    if ui
                        .button(tr::hptf_folder())
                        .on_hover_text(self.hptf.root.display().to_string())
                        .clicked()
                        && let Err(error) = opener::open(&self.hptf.root)
                    {
                        self.audio_settings_error =
                            Some(format!("Cannot open the HpTF folder: {error}"));
                    }
                });
            });
        if self.hptf.files.len() > 4 || !self.hptf_filter.is_empty() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui_kit::search_bar(ui, &mut self.hptf_filter, &tr::hptf_search(), 180.0);
            });
        }
        let edited = self.hptf_edited(settings);
        let active = self.output.active_hptf();
        let (action, hovered) = egui::Frame::NONE
            .fill(theme::STAGE)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| {
                draw_catalog_files(
                    ui,
                    &self.hptf,
                    active.as_ref().map_or(&[], |ears| ears.as_slice()),
                    Path::new(edited.profile(settings)),
                    &mut self.hptf_shown,
                    &self.hptf_filter,
                )
            })
            .inner;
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
        ui.horizontal(|ui| {
            ui.label(tr::hptf_response());
            if any_reference {
                ui.add(
                    egui::Label::new(
                        RichText::new(tr::hptf_dashed())
                            .size(11.5)
                            .color(theme::MUTED),
                    )
                    .truncate(),
                )
                .on_hover_text(tr::hptf_dashed_hint());
            }
        });
        let main_axis = traces
            .iter()
            .flat_map(|trace| [trace.curve.as_ref(), trace.reference])
            .flatten()
            .fold(HPTF_DEFAULT_AXIS, extend_hptf_axis);
        draw_hptf_curve(
            ui,
            &traces,
            ghost_curve.filter(|_| any_curve || any_reference),
            main_axis,
        );
        ui.scope(|ui| {
            ui.set_min_height(ui.text_style_height(&egui::TextStyle::Body));
            if separate {
                ui.columns(2, |cols| {
                    for ((ui, ear), path) in cols.iter_mut().zip(Ear::BOTH).zip(ears) {
                        ui.add(
                            egui::Label::new(
                                RichText::new(tr::hptf_ear_line(
                                    ear.label(),
                                    profile_or_none(path),
                                ))
                                .color(ear.text_colour()),
                            )
                            .truncate(),
                        );
                    }
                });
            } else if any_curve {
                ui.add(egui::Label::new(profile_name(ears[0])).truncate());
            }
        });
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
                        draw_hptf_curve(ui, &traces, ghost_curve, full_axis);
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
            if let Some(Err(error)) = drawing.map(HptfDrawing::running) {
                ui.colored_label(
                    theme::WARNING,
                    named(ear, tr::hptf_cannot_read(error.as_str())),
                );
            }
            // The parse comparison wins over the running one: it
            // names the band, it does not wait for playback, and
            // when the two parses differ the running comparison
            // would only report the same fault as a moved peak.
            if let Some(check) = drawing.and_then(|drawing| drawing.disagreement.as_ref()) {
                ui.colored_label(theme::WARNING, named(ear, profile_check_text(check)));
            } else if running
                && let Some(curve) = &trace.curve
                && let Some(note) = hptf_disagreement(curve, &readouts[ear as usize])
            {
                ui.colored_label(theme::WARNING, named(ear, note));
            }
        }
        // Reserve one readout per ear even while the audio thread is accepting
        // a newer revision. The scroll area must not shrink between acknowledgements.
        ui.scope(|ui| {
            let line = ui.text_style_height(&egui::TextStyle::Body);
            let gap = ui.spacing().item_spacing.y;
            ui.set_min_height(2.0 * line + gap);
            if running {
                for &(ear, _) in &drawings {
                    draw_hptf_readout(
                        ui,
                        &readouts[ear as usize],
                        adjustment,
                        separate.then_some(ear),
                    );
                }
            } else {
                let status = if !settings.headphones.ready() && separate {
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
                ui.add(egui::Label::new(status).truncate());
            }
        });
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

    /// The meter bank: one row per object, beside the scene rather than in it.
    ///
    /// The scene answers "where is the sound", and everything it draws has to
    /// survive being rotated, occluded and shared with nineteen other objects.
    /// This panel answers the questions that do not fit in there — exactly how
    /// loud, how loud was the peak, did it clip, and how does the level compare
    /// with the gain the metadata asked for — by giving up position entirely
    /// and taking a fixed row instead. Neither view is a smaller copy of the
    /// other.
    ///
    /// It is off by default: it costs the scene 240 points of width, which on a
    /// narrow window is the difference between a room and a corridor. The
    /// measurement itself runs regardless, so opening the panel mid-stream
    /// shows the objects as they are rather than starting from nothing.
    fn draw_meter_bank(
        &mut self,
        root: &mut egui::Ui,
        mirror_frame: Option<&crate::scene_view::SceneViewFrame>,
    ) {
        if !self.meter_bank_open
            || self.lyrics_need_space(
                root.ctx().content_rect().width() - SOURCE_WIDTH - meter_paint::BANK_WIDTH,
            )
        {
            return;
        }
        let readout = self.meter_readout;
        let lfes: Vec<_> = mirror_frame
            .into_iter()
            .flat_map(crate::scene_view::SceneViewFrame::lfes)
            .collect();
        egui::Panel::right("meter-bank")
            .exact_size(meter_paint::BANK_WIDTH)
            .resizable(false)
            // The frame already provides a clipped border. The automatic
            // separator is painted on the parent and can cross the transport.
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .inner_margin(egui::Margin::same(18)),
            )
            .show(root, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tr::bank_title().to_uppercase())
                            .size(10.0)
                            .strong()
                            .color(theme::MUTED),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        // The unit is the whole button: there are two of them,
                        // and the one not shown is the one a click gives you.
                        if ui
                            .add_sized(
                                [58.0, 22.0],
                                egui::Button::new(
                                    RichText::new(readout.unit())
                                        .size(10.0)
                                        .strong()
                                        .color(theme::TEXT),
                                ),
                            )
                            .on_hover_text(tr::bank_unit_hint(
                                readout.description(),
                                readout.other().description(),
                            ))
                            .clicked()
                        {
                            self.meter_readout = readout.other();
                        }
                    });
                });
                ui.label(
                    RichText::new(tr::bank_legend())
                        .size(10.0)
                        .color(theme::MUTED),
                );
                ui.add_space(10.0);

                let objects =
                    mirror_frame.map_or(&[][..], crate::scene_view::SceneViewFrame::objects);
                if objects.is_empty() && lfes.is_empty() {
                    ui.label(
                        RichText::new(tr::bank_nothing())
                            .size(11.0)
                            .color(theme::MUTED),
                    );
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt("meter-bank-rows")
                    .max_height(ui.available_height().max(0.0))
                    .min_scrolled_height(0.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.draw_meter_rows(ui, objects, &lfes, readout);
                        let hidden = mirror_frame
                            .map_or(0, crate::scene_view::SceneViewFrame::hidden_objects);
                        if hidden > 0 {
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(tr::bank_beyond_limit(hidden))
                                    .size(10.0)
                                    .color(theme::MUTED),
                            );
                        }
                    });
            });
    }

    /// One row per object, preceded by any LFE channels.
    fn draw_meter_rows(
        &self,
        ui: &mut egui::Ui,
        objects: &[crate::scene_view::ObjectView],
        lfes: &[crate::scene_view::LfeView],
        readout: MeterReadout,
    ) {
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
        for (slot, label, object) in rows {
            let reading = self.object_meters.bank_row(slot, readout);
            let (rect, response) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), meter_paint::ROW_HEIGHT),
                egui::Sense::hover(),
            );
            style.row(ui.painter(), rect, &label, &object, reading, readout);
            if slot >= crate::scene_view::LFE_METER_SLOT {
                let name = object.channel_label.map_or_else(
                    || format!("LFE {}", slot - crate::scene_view::LFE_METER_SLOT + 1),
                    str::to_owned,
                );
                response.on_hover_text(tr::bank_lfe_hint(name));
            } else {
                response.on_hover_text(meter_row_tooltip(
                    &label, &object, reading.1, reading.2, readout,
                ));
            }
        }
    }

    fn draw_source_sidebar(&mut self, root: &mut egui::Ui) {
        if self.lyrics_need_space(root.available_width() - SOURCE_WIDTH) {
            return;
        }
        egui::Panel::left("source-sidebar")
            .exact_size(SOURCE_WIDTH)
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(theme::BACKGROUND)
                    .inner_margin(egui::Margin::same(18)),
            )
            .show(root, |ui| {
                // Keep room for the playlist controls, status and at least one
                // complete row. The optional header repeats the selected row.
                const MIN_PLAYLIST_HEIGHT: f32 = 240.0;
                const INFO_BLOCK_HEIGHT: f32 = 256.0;
                const BLOCK_GAP: f32 = 18.0;

                let available = ui.available_rect_before_wrap();
                let show_header = available.height()
                    >= MIN_PLAYLIST_HEIGHT + BLOCK_GAP + INFO_BLOCK_HEIGHT + SOURCE_HEADER_HEIGHT;
                let info_height = INFO_BLOCK_HEIGHT
                    + if show_header {
                        SOURCE_HEADER_HEIGHT
                    } else {
                        0.0
                    };
                let info_rect = egui::Rect::from_min_max(
                    egui::pos2(available.left(), available.bottom() - info_height),
                    available.right_bottom(),
                );
                let source_rect = egui::Rect::from_min_max(
                    available.min,
                    egui::pos2(available.right(), info_rect.top() - BLOCK_GAP),
                );

                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(source_rect)
                        .layout(Layout::top_down(Align::Min)),
                    |ui| {
                        section_title(ui, &tr::sidebar_source().to_uppercase());
                        card(ui, |ui| self.draw_source_card(ui));
                    },
                );
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(info_rect)
                        .layout(Layout::top_down(Align::Min)),
                    |ui| self.draw_bitstream_info(ui, show_header),
                );
            });
    }

    fn draw_bitstream_info(&mut self, ui: &mut egui::Ui, show_header: bool) {
        section_title(ui, &tr::sidebar_bitstream_info().to_uppercase());
        #[cfg(macinrender_output)]
        let loudness = self.apac_loudness(ui.ctx());
        #[cfg(not(macinrender_output))]
        let loudness: Option<String> = None;
        let source = self.selected_source().cloned();
        let info = self.selected_info();
        let state = source
            .as_ref()
            .and_then(|source| self.inspection.state(source.path()));
        let covers = &mut self.covers;
        let action = card(ui, |ui| {
            if show_header && let Some(source) = &source {
                source_header(ui, source.path(), info.as_deref(), covers);
            }
            bitstream_ui::draw_card(ui, source.as_ref(), state, loudness.as_deref())
        });
        self.handle_bitstream_action(action);
    }

    fn draw_source_card(&mut self, ui: &mut egui::Ui) {
        // Allocate the entire card once. The footer has its own fixed slot,
        // so extra controls or virtual rows cannot push it into BITSTREAM INFO.
        let bounds = ui.available_rect_before_wrap();
        ui.set_min_size(bounds.size());
        if let Some(action) = playlist_ui::header(
            ui,
            &self.library.summaries,
            self.library.desired_browse,
            &mut self.playlist_ui,
        ) {
            self.handle_playlist_action(action);
        }
        ui.separator();
        // Moved files waiting for a decision outrank the last library message.
        let message = match self.library.relink_prompts.len() {
            0 => self.library.message(),
            waiting => tr::library_moved_waiting(i64::try_from(waiting).unwrap_or(i64::MAX)),
        };
        let status_text = self
            .library
            .error
            .as_deref()
            .unwrap_or(&message)
            .lines()
            .next()
            .unwrap_or_default();
        let status_height = ui
            .painter()
            .layout_no_wrap(
                status_text.to_owned(),
                egui::FontId::proportional(10.0),
                theme::MUTED,
            )
            .size()
            .y
            + if self.library.error.is_some() {
                4.0
            } else {
                0.0
            };
        let button_height =
            ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y;
        let footer_height = button_height.max(ui.spacing().interact_size.y)
            + ui.spacing().item_spacing.y
            + status_height
            + 2.0;
        let footer = egui::Rect::from_min_max(
            egui::pos2(
                bounds.left(),
                (bounds.bottom() - footer_height).max(ui.cursor().top()),
            ),
            bounds.right_bottom(),
        );
        let rows = egui::Rect::from_min_max(
            ui.cursor().min,
            egui::pos2(
                bounds.right(),
                (footer.top() - ui.spacing().item_spacing.y).max(ui.cursor().top()),
            ),
        );
        if let Some(list) = self.library.browse.clone() {
            for action in playlist_ui::contents(
                ui,
                rows,
                &list,
                &mut self.browse,
                self.cursor.as_ref(),
                &self.library.media_errors,
                &self.library.media_info,
                &mut self.covers,
            ) {
                self.handle_playlist_action(action);
            }
        } else {
            ui.put(rows, egui::Label::new(tr::sidebar_loading_playlist()));
        }
        let mut footer_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(footer)
                .layout(Layout::top_down(Align::Min)),
        );
        // Button frames extend past their layout rectangles. Give them half
        // the gutter to paint in, while the scrollable rows keep their own clip.
        let paint_bounds = footer.expand2(ui.spacing().item_spacing * 0.5);
        footer_ui.set_clip_rect(paint_bounds.intersect(ui.clip_rect()));
        footer_ui.add_enabled_ui(self.library.ready, |ui| {
            for action in playlist_ui::actions(ui, &self.library.summaries, &self.browse) {
                self.handle_playlist_action(action);
            }
        });
        self.draw_library_status(&mut footer_ui, status_height, message);
    }

    fn draw_library_status(&mut self, ui: &mut egui::Ui, status_height: f32, message: String) {
        if let Some(error) = self.library.error.clone() {
            ui.spacing_mut().interact_size.y = status_height;
            ui.spacing_mut().button_padding.y = 2.0;
            ui.horizontal(|ui| {
                if ui
                    .button(RichText::new(tr::sidebar_retry()).size(10.0))
                    .clicked()
                {
                    self.library.retry();
                }
                ui.add(
                    egui::Label::new(
                        RichText::new(error.lines().next().unwrap_or_default())
                            .size(10.0)
                            .color(theme::WARNING),
                    )
                    .truncate(),
                )
                .on_hover_text(error);
            });
        } else {
            ui.add(
                egui::Label::new(RichText::new(&message).size(10.0).color(theme::MUTED)).truncate(),
            )
            .on_hover_text(message);
        }
    }

    fn draw_scene(
        &mut self,
        root: &mut egui::Ui,
        mirror_frame: Option<&crate::scene_view::SceneViewFrame>,
    ) {
        self.lyrics.drop_zone = None;
        self.lyrics_panel(root);
        let decoder = self.decoder.snapshot().clone();
        let context = root.ctx().clone();
        let target_room = self.room_view();
        let mut head_command = None;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(theme::BACKGROUND)
                    .inner_margin(egui::Margin::same(20)),
            )
            .show(root, |ui| {
                head_command = self.scene_header(ui, mirror_frame, target_room.is_none());
                ui.add_space(10.0);
                if !self.display_enabled() {
                    metric_strip(ui, &decoder);
                    ui.add_space(16.0);
                }
                self.draw_stage(ui, &decoder, mirror_frame, target_room);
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
            ui.add(
                egui::Label::new(
                    RichText::new(tr::scene_fallback_objects(tracking.unsupported))
                        .color(theme::WARNING),
                )
                .wrap(),
            );
        }
        if tracking.head_relative > 0
            && self.output.settings().mode.resolved() == SpatialBackendKind::SystemSpatial
        {
            ui.add(
                egui::Label::new(RichText::new(tr::scene_head_unsupported()).color(theme::WARNING))
                    .wrap(),
            );
            if ui
                .add_enabled(
                    !self.output.settings_pending() && self.pending_output_change.is_none(),
                    egui::Button::new(tr::scene_use_binaural()),
                )
                .clicked()
            {
                ui.close();
                let mut settings = self.output.settings().clone();
                settings.mode = SpatialBackendKind::SafBinaural;
                self.change_output_settings(settings, ui.ctx());
            }
        }
    }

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
        let overflow = width < 600.;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = if compact { 4. } else { 6. };
            ui.spacing_mut().button_padding.x = if compact { 5. } else { 7. };
            if width >= 855. {
                ui.heading(RichText::new(tr::scene_title()).color(theme::TEXT));
            }
            let command = self.draw_head_puck(ui);
            if self.scene_renderer_ready && posture {
                let action = if self.listener_seated {
                    tr::scene_stand_up()
                } else {
                    tr::scene_sit_down()
                };
                if ui.button(action).clicked() {
                    self.listener_seated = !self.listener_seated;
                    ui.ctx().request_repaint();
                }
            }
            if !overflow {
                tracking_counts(ui, tracking, silent, compact);
            }
            self.lyric_menu(ui);
            if width >= 395.
                && ui
                    .add(egui::Button::new(tr::scene_panel()).selected(self.lyrics.open))
                    .on_hover_text(tr::scene_panel_hint())
                    .clicked()
            {
                self.lyrics.open = !self.lyrics.open;
                ui.ctx().request_repaint();
            }
            #[cfg(video_export)]
            {
                let open = self.export_window.is_some();
                let label = if width < 625. {
                    tr::scene_export_short()
                } else {
                    tr::scene_export()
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
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.menu_button(
                    RichText::new("...").color(if warning { theme::WARNING } else { theme::TEXT }),
                    |ui| {
                        ui.set_max_width(320.);
                        if overflow {
                            ui.horizontal(|ui| tracking_counts(ui, tracking, silent, false));
                        }
                        if ui.button(tr::scene_diagnostics()).clicked() {
                            self.diagnostics_open = true;
                            ui.close();
                        }
                        if warning {
                            ui.separator();
                            self.draw_tracking_status(ui, frame);
                        }
                    },
                )
                .response
                .on_hover_text(if warning {
                    tr::scene_options_warning()
                } else {
                    tr::scene_options()
                });
                if self.owns_head_orientation()
                    && ui
                        .button(tr::scene_recenter())
                        .on_hover_text(tr::scene_recenter_hint())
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
        let now = Instant::now();
        let pose = self.output.head_snapshot().pose;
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
        // switch on the way into it.
        let rotated = if room.is_none() {
            mirror_frame
                .copied()
                .map(|frame| frame.in_world_space(pose))
        } else {
            None
        };
        let mirror_frame = rotated.as_ref().or(mirror_frame);
        let outer = ui.available_rect_before_wrap();
        self.lyric_drop_zone(ui, outer);
        if outer.width() <= 40. || outer.height() <= 40. {
            return;
        }
        ui.advance_cursor_after_rect(outer);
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
            for (slot, object) in mirrored.objects().iter().enumerate() {
                objects[slot] = scene3d::scene::SceneObject {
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
                    trail: mirrored.trail(slot),
                    trail_jumps: mirrored.trail_jumps(slot),
                    trail_loudness: if self.meter_readout == MeterReadout::Momentary {
                        mirrored.trail_momentary(slot)
                    } else {
                        mirrored.trail_loudness(slot)
                    },
                };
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
        // The camera and captions have separate cards and hit regions.
        // Their contents share a single GPU pass.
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
        if let Some(card) = caption_card {
            ui.painter().rect(
                card,
                0.,
                theme::SURFACE,
                Stroke::new(1., theme::BORDER),
                egui::StrokeKind::Inside,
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
        if self.scene_renderer_ready && rect.width() > 0.0 && rect.height() > 0.0 {
            if page {
                self.scene_mesh.clear();
            } else {
                scene3d::scene::build(
                    &mut self.scene_mesh,
                    &camera,
                    rect.height(),
                    scene3d::scene::SceneInput {
                        board,
                        hide_objects,
                        objects,
                        show_element_numbers: self.object_numbers_visible,
                        hide_floor_marks: false,
                        show_loudness: self.object_loudness_visible,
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
                        figure: self.figure,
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

        self.lyric_return_button(ui, canvas);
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
        self.draw_camera_presets(ui, egui::Rect::from_min_max(canvas.min, rect.max));
        self.draw_camera_readout(ui, rect, if hide_objects { 0 } else { hidden_objects });
    }

    /// Live camera state, bottom-left of the stage.
    ///
    /// `faces` is the number of an axis-aligned box's faces still turned toward
    /// the viewer. It drops below three as the view approaches an axis, which is
    /// exactly when three-tone shading stops separating faces and the projection
    /// stops carrying depth — so it is worth showing rather than discovering.
    fn draw_camera_readout(&self, ui: &mut egui::Ui, stage: egui::Rect, hidden_objects: usize) {
        let faces = scene3d::mesh::visible_face_count(self.camera.direction());
        if hidden_objects > 0 {
            // The object array is fixed so the audio thread never allocates, so
            // a scene past the budget is genuinely incomplete on screen and has
            // to admit it rather than quietly showing the first twenty.
            ui.painter().text(
                egui::pos2(stage.left(), stage.bottom() - 18.0),
                Align2::LEFT_BOTTOM,
                tr::stage_more_not_shown(hidden_objects),
                egui::FontId::monospace(10.0),
                theme::WARNING,
            );
        }
        let text = format!(
            "{}   az {:.0}°   el {:.0}°   zoom {:.2}   faces/box {faces}",
            self.camera.projection_mode().label(),
            self.camera.azimuth_degrees(),
            self.camera.elevation_degrees(),
            self.camera.ortho_height(),
        );
        ui.painter().text(
            egui::pos2(stage.left(), stage.bottom() - 4.0),
            Align2::LEFT_BOTTOM,
            text,
            egui::FontId::monospace(10.0),
            if faces < 3 {
                theme::WARNING
            } else {
                theme::MUTED
            },
        );
    }

    /// Orbit and pan. Every angle stays reachable — this is an inspection
    /// tool, and a single fixed viewpoint leaves object positions ambiguous.
    fn drive_camera(&mut self, ui: &egui::Ui, response: &egui::Response) {
        let viewport_height = response.rect.height();
        if response.dragged() {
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

    /// Named viewpoints, in the theme's own square hairline idiom — no floating
    /// gizmo, no rounded HUD.
    fn draw_camera_presets(&mut self, ui: &mut egui::Ui, stage: egui::Rect) {
        use scene3d::camera::{Preset, ProjectionMode};

        let projection_mode = self.camera.projection_mode();
        let projection_hint = match projection_mode {
            ProjectionMode::Orthographic => tr::camera_to_perspective(),
            ProjectionMode::Perspective => tr::camera_to_orthographic(),
        };
        let buttons = [
            (tr::camera_iso(), Some(Preset::Iso)),
            (tr::camera_top(), Some(Preset::Top)),
            (tr::camera_back(), Some(Preset::Back)),
            (tr::camera_side(), Some(Preset::Side)),
            (tr::camera_reset(), None),
        ];
        let strip = egui::Rect::from_min_size(
            egui::pos2(stage.left(), stage.top()),
            egui::vec2(stage.width(), 30.0),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(strip)
                .layout(Layout::right_to_left(Align::Min)),
            |ui| {
                if stage.width() < 390. {
                    ui.spacing_mut().item_spacing.x = 4.;
                }
                if ui
                    .add_sized(
                        [58.0, 26.0],
                        egui::Button::new(
                            RichText::new(projection_mode.label())
                                .size(10.0)
                                .strong()
                                .color(theme::MUTED),
                        ),
                    )
                    .on_hover_text(projection_hint)
                    .clicked()
                {
                    self.camera.toggle_projection();
                }
                ui.add_space(4.0);

                for (label, preset) in buttons.into_iter().rev() {
                    if ui
                        .add_sized(
                            [52.0, 26.0],
                            egui::Button::new(
                                RichText::new(label).size(10.0).strong().color(theme::MUTED),
                            ),
                        )
                        .clicked()
                    {
                        if let Some(preset) = preset {
                            self.camera.apply_preset(
                                preset,
                                stage.width() / stage.height().max(f32::EPSILON),
                            );
                        } else {
                            self.camera.reset_view();
                        }
                    }
                }
            },
        );
    }

    fn draw_diagnostics_window(&mut self, context: &egui::Context) {
        if !self.diagnostics_open {
            return;
        }

        let decoder = self.decoder.snapshot().clone();
        let output = self.output.snapshot().clone();
        let tracking = self
            .output
            .scene_view()
            .read(self.decoder.playback_key())
            .map(|frame| frame.tracking());
        let remains_open = context.show_viewport_immediate(
            egui::ViewportId::from_hash_of("playback-diagnostics"),
            egui::ViewportBuilder::default()
                .with_title(tr::diag_window_title())
                .with_icon(crate::app_icon::load())
                .with_inner_size([460.0, 390.0])
                .with_min_inner_size([400.0, 300.0]),
            |root, _class| {
                let close_requested = root.ctx().input(|input| input.viewport().close_requested());
                draw_diagnostics_content(root, self.backend, &decoder, &output, tracking);
                !close_requested
            },
        );
        self.diagnostics_open = remains_open;
    }

    fn draw_bitstream_details_window(&mut self, context: &egui::Context) {
        if !self.bitstream_details_open {
            return;
        }
        let Some(source) = self.selected_source() else {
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
                .with_min_inner_size([560.0, 420.0]),
            |root, _class| {
                let close_requested = root.ctx().input(|input| input.viewport().close_requested());
                requested_action = bitstream_ui::draw_details(root, source, state);
                !close_requested
            },
        );
        self.bitstream_details_open = remains_open;
        self.handle_bitstream_action(requested_action);
    }

    #[allow(
        clippy::too_many_lines,
        reason = "transport layout and its immediate seek actions are intentionally colocated"
    )]
    pub(super) fn transport_state(&self) -> TransportState {
        let output_phase = self.output.snapshot().phase();
        let has_source = self.demo || self.cursor.is_some();
        let retry_failed_decode =
            self.decoder.snapshot().phase() == DecodePhase::Failed && has_source;
        #[cfg(macinrender_output)]
        let measuring = self.leveling.waiting;
        #[cfg(not(macinrender_output))]
        let measuring = false;
        let can_toggle = (!has_source && self.selected_source().is_some())
            || measuring
            || self.resume.is_some()
            || self.output.snapshot().can_play()
            || (output_phase == OutputPhase::Ended && has_source)
            || retry_failed_decode;
        let playing = if measuring {
            self.playback_intent
        } else {
            self.output.snapshot().is_playing()
        };
        let can_previous = self.can_select_neighbor(PlaylistStep::Previous);
        let can_next = self.can_select_neighbor(PlaylistStep::Next);
        let (duration_frames, sample_rate, seekable) =
            self.decoder
                .snapshot()
                .metrics()
                .map_or((None, 0, false), |metrics| {
                    (
                        metrics.duration_frames(),
                        metrics.sample_rate(),
                        metrics
                            .seekable_from_frame()
                            .is_some_and(|first| metrics.can_seek_to(first)),
                    )
                });
        TransportState {
            output_phase,
            has_source,
            retry_failed_decode,
            measuring,
            can_toggle,
            playing,
            can_previous,
            can_next,
            duration_frames,
            sample_rate,
            seekable,
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "the stage's transport is laid out in one place"
    )]
    fn draw_transport(&mut self, root: &mut egui::Ui) {
        let TransportState {
            playing,
            can_previous,
            can_toggle,
            can_next,
            duration_frames,
            sample_rate,
            seekable,
            ..
        } = self.transport_state();
        let mut selected_mode = self.effective_playback_mode();
        let (action, timeline) = egui::Panel::bottom("transport")
            .exact_size(136.0)
            .frame(
                egui::Frame::NONE
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .inner_margin(egui::Margin::symmetric(22, 14)),
            )
            .show(root, |ui| {
                let mut action = None;
                let mut timeline = TimelineInteraction::default();
                let (content, _) =
                    ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
                let status_rect =
                    egui::Rect::from_min_size(content.min, egui::vec2(content.width(), 20.0));
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(status_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        ui.colored_label(self.status.color(), "■");
                        #[cfg(feature = "openjoc")]
                        if let Some(mode) = self
                            .decoder
                            .snapshot()
                            .metrics()
                            .and_then(DecodeMetrics::openjoc_mode)
                        {
                            ui.add(
                                egui::Label::new(format!(
                                    "{} · {mode}",
                                    crate::decoder::eac3::LABEL
                                ))
                                .selectable(false),
                            )
                            .on_hover_text(tr::transport_openjoc_hint());
                        }
                        ui.add(
                            egui::Label::new(RichText::new(self.status.text.get()).color(
                                if matches!(self.status.kind, StatusKind::Warning) {
                                    theme::WARNING
                                } else {
                                    theme::MUTED
                                },
                            ))
                            .truncate(),
                        );
                    },
                );

                let control_height = 34.0 + ui.spacing().item_spacing.y + 20.0;
                let control_rect = egui::Rect::from_center_size(
                    content.center(),
                    egui::vec2(content.width(), control_height),
                );
                let volume_width = if content.width() >= 700.0 {
                    150.0
                } else {
                    120.0
                };
                let side_reserve = volume_width + 20.0;
                self.transport_art(
                    ui,
                    egui::pos2(content.left(), control_rect.top()),
                    volume_width,
                );
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(control_rect)
                        .layout(Layout::top_down(Align::Center)),
                    |ui| {
                        action =
                            transport_buttons(ui, [can_previous, can_toggle, can_next], playing);
                        timeline = transport_progress(
                            ui,
                            &mut self.timeline_preview,
                            side_reserve,
                            duration_frames,
                            sample_rate,
                            seekable,
                        );
                    },
                );

                let volume_rect = egui::Rect::from_center_size(
                    egui::pos2(
                        content.right() - volume_width / 2.0,
                        control_rect.bottom() - 10.0,
                    ),
                    egui::vec2(volume_width, 28.0),
                );
                volume_control(ui, volume_rect, &mut self.volume, &mut self.muted);
                #[cfg(macinrender_output)]
                self.draw_leveling_switch(ui, volume_rect, control_rect.top() + 17.0);

                let mode_rect = egui::Rect::from_center_size(
                    egui::pos2(
                        content.left() + volume_width / 2.0,
                        control_rect.bottom() - 10.0,
                    ),
                    egui::vec2(volume_width, 28.0),
                );
                ui.add_enabled_ui(
                    self.cursor
                        .as_ref()
                        .is_none_or(|cursor| cursor.playlist.is_some()),
                    |ui| {
                        playback_mode_control(ui, mode_rect, &mut selected_mode, self.demo);
                    },
                );
                (action, timeline)
            })
            .inner;

        self.apply_transport(action, &timeline, selected_mode);
    }

    /// Carry out what a transport control asked for: a button, a seek or a
    /// playback mode.
    pub(super) fn apply_transport(
        &mut self,
        action: Option<TransportAction>,
        timeline: &TimelineInteraction,
        selected_mode: PlaybackMode,
    ) {
        let TransportState {
            output_phase,
            has_source,
            retry_failed_decode,
            measuring,
            playing,
            sample_rate,
            ..
        } = self.transport_state();
        if self.effective_playback_mode() != selected_mode {
            if self.demo {
                self.demo_playback_mode = selected_mode;
            } else if let Some(id) = self
                .cursor
                .as_ref()
                .and_then(|c| c.playlist)
                .or(self.browse.playlist)
            {
                self.library.mutate(Mutation::Mode(id, selected_mode));
            }
            if !self.demo {
                self.shuffle_history.clear();
            }
            let demo = self.demo;
            self.status = StatusLine::idle(move || {
                tr::status_playback_mode(playback_mode_label(selected_mode, demo))
            });
        }

        self.timeline_dragging = timeline.dragging;
        if let Some(target_frame) = timeline.seek_target {
            self.seek_to_frame(target_frame, sample_rate);
        }

        match action {
            Some(TransportAction::Previous) => {
                self.select_neighbor(PlaylistStep::Previous);
            }
            Some(TransportAction::Toggle) if !has_source => {
                if let Some(id) = self.browse.saved.focus {
                    self.play_browsed_entry(id);
                }
            }
            Some(TransportAction::Toggle) if self.resume.is_some() || measuring => {
                self.playback_intent = !self.playback_intent;
            }
            Some(TransportAction::Toggle) if retry_failed_decode => {
                self.retry_current_source();
            }
            Some(TransportAction::Toggle) if output_phase == OutputPhase::Ended => {
                self.replay_current_source();
            }
            Some(TransportAction::Toggle) if playing => {
                self.playback_intent = false;
                self.output.pause();
            }
            Some(TransportAction::Toggle) => {
                self.playback_intent = true;
                self.output.play();
            }
            Some(TransportAction::Next) => {
                self.select_neighbor(PlaylistStep::Next);
            }
            None => {}
        }
    }
}

/// What the transport controls can do right now.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent facts about the playback state, read together"
)]
pub(super) struct TransportState {
    output_phase: OutputPhase,
    has_source: bool,
    retry_failed_decode: bool,
    measuring: bool,
    pub can_toggle: bool,
    pub playing: bool,
    pub can_previous: bool,
    pub can_next: bool,
    pub duration_frames: Option<u64>,
    pub sample_rate: u32,
    pub seekable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TransportAction {
    Previous,
    Toggle,
    Next,
}

fn transport_buttons(
    ui: &mut egui::Ui,
    enabled: [bool; 3],
    playing: bool,
) -> Option<TransportAction> {
    let [can_previous, can_toggle, can_next] = enabled;
    let button_size = egui::vec2(44.0, 34.0);
    let group_width = button_size.x * 3.0 + ui.spacing().item_spacing.x * 2.0;
    let (row, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), button_size.y),
        egui::Sense::hover(),
    );
    let group = egui::Rect::from_center_size(row.center(), egui::vec2(group_width, button_size.y));
    let mut action = None;
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(group)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            if ui
                .add_enabled(
                    can_previous,
                    egui::Button::new("◀◀")
                        .min_size(button_size)
                        .fill(theme::HOVER),
                )
                .on_hover_text(tr::transport_previous())
                .clicked()
            {
                action = Some(TransportAction::Previous);
            }
            let toggle_response = ui
                .add_enabled(
                    can_toggle,
                    egui::Button::new(if playing { "" } else { "▶" })
                        .min_size(button_size)
                        .fill(theme::HOVER),
                )
                .on_hover_text(if playing {
                    tr::transport_pause()
                } else {
                    tr::transport_play()
                });
            if playing {
                paint_pause_icon(ui, toggle_response.rect, can_toggle);
            }
            if toggle_response.clicked() {
                action = Some(TransportAction::Toggle);
            }
            if ui
                .add_enabled(
                    can_next,
                    egui::Button::new("▶▶")
                        .min_size(button_size)
                        .fill(theme::HOVER),
                )
                .on_hover_text(tr::transport_next())
                .clicked()
            {
                action = Some(TransportAction::Next);
            }
        },
    );
    action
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

fn playback_mode_hint(mode: PlaybackMode, demo: bool) -> String {
    match mode {
        PlaybackMode::Sequential if demo => tr::transport_play_once_hint(),
        PlaybackMode::Sequential => tr::playback_sequential_hint(),
        PlaybackMode::RepeatOne => tr::playback_repeat_one_hint(),
        PlaybackMode::RepeatAll => tr::playback_repeat_all_hint(),
        PlaybackMode::Shuffle => tr::playback_shuffle_hint(),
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

fn playback_mode_control(ui: &mut egui::Ui, rect: egui::Rect, mode: &mut PlaybackMode, demo: bool) {
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.spacing_mut().interact_size.y = rect.height();
            egui::ComboBox::from_id_salt("playback-mode")
                .selected_text(playback_mode_label(*mode, demo))
                .width(rect.width())
                .show_ui(ui, |ui| {
                    for option in PlaybackMode::ALL {
                        if demo
                            && !matches!(option, PlaybackMode::Sequential | PlaybackMode::RepeatOne)
                        {
                            continue;
                        }
                        ui.selectable_value(mode, option, playback_mode_label(option, demo))
                            .on_hover_text(playback_mode_hint(option, demo));
                    }
                });
        },
    );
}

fn paint_pause_icon(ui: &egui::Ui, button_rect: egui::Rect, enabled: bool) {
    let color = if enabled { theme::TEXT } else { theme::MUTED };
    let center = button_rect.center();
    let bar_size = egui::vec2(3.0, 14.0);
    for offset in [-3.5, 3.5] {
        let bar_center = egui::pos2(center.x + offset, center.y);
        ui.painter().rect_filled(
            egui::Rect::from_center_size(bar_center, bar_size),
            0.0,
            color,
        );
    }
}

#[derive(Default)]
pub(super) struct TimelineInteraction {
    seek_target: Option<u64>,
    dragging: bool,
}

fn transport_progress(
    ui: &mut egui::Ui,
    timeline_preview: &mut f32,
    side_reserve: f32,
    duration_frames: Option<u64>,
    sample_rate: u32,
    seekable: bool,
) -> TimelineInteraction {
    let row_width = ui.available_width();
    let time_width = 50.0;
    let spacing = ui.spacing().item_spacing.x;
    let max_group_width = (row_width - side_reserve * 2.0).max(260.0);
    let max_progress_width = (max_group_width - time_width * 2.0 - spacing * 2.0).max(140.0);
    let progress_width = (row_width * 0.45)
        .clamp(160.0, 420.0)
        .min(max_progress_width);
    let group_width = progress_width + time_width * 2.0 + ui.spacing().item_spacing.x * 2.0;
    let (row, _) = ui.allocate_exact_size(egui::vec2(row_width, 20.0), egui::Sense::hover());
    let group = egui::Rect::from_center_size(row.center(), egui::vec2(group_width, row.height()));

    let mut interaction = TimelineInteraction::default();
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(group)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            let duration = duration_frames.unwrap_or(0);
            let preview_frame = normalized_frame(*timeline_preview, duration);
            ui.add_sized(
                [time_width, 18.0],
                egui::Label::new(
                    RichText::new(format_timestamp(preview_frame, sample_rate))
                        .monospace()
                        .color(theme::MUTED),
                )
                .halign(Align::RIGHT),
            );
            ui.add_enabled_ui(seekable && duration > 0, |ui| {
                let response = transport_slider(ui, timeline_preview, progress_width);
                interaction.dragging = response.dragged() || response.is_pointer_button_down_on();
                if response.drag_stopped() || response.clicked() {
                    interaction.seek_target = Some(normalized_frame(*timeline_preview, duration));
                }
            });
            ui.add_sized(
                [time_width, 18.0],
                egui::Label::new(
                    RichText::new(if duration > 0 {
                        format_timestamp(duration, sample_rate)
                    } else {
                        "--:--".to_owned()
                    })
                    .monospace()
                    .color(theme::MUTED),
                )
                .halign(Align::LEFT),
            );
        },
    );
    interaction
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

fn volume_control(ui: &mut egui::Ui, rect: egui::Rect, volume: &mut f32, muted: &mut bool) {
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            if speaker_button(ui, *muted, *volume).clicked() {
                if *muted {
                    if *volume <= f32::EPSILON {
                        *volume = 0.5;
                    }
                    *muted = false;
                } else {
                    *muted = true;
                }
            }

            let slider_width = (rect.width() - 28.0 - ui.spacing().item_spacing.x).max(56.0);
            let response = transport_slider(ui, volume, slider_width);
            if response.changed() {
                *muted = *volume <= f32::EPSILON;
            }
            response.on_hover_text(tr::transport_volume(format!("{:.0}", *volume * 100.0)));
        },
    );
}

fn speaker_button(ui: &mut egui::Ui, muted: bool, volume: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
    let response = response.on_hover_text(if muted {
        tr::transport_unmute()
    } else {
        tr::transport_mute()
    });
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
        self.bridge_ui
            .guard_close(context, &self.output.posebridge().view());
        // eframe calls `logic` immediately before every `ui`, and *only* `logic`
        // while the window is hidden, so what the flag carries into this call is
        // exactly "was anything drawn since the last one". Reading it beats
        // re-deriving visibility from `ViewportInfo`: the rule that actually
        // decides whether a pass runs is eframe's own, and copying it here would
        // leave two versions to drift apart.
        let showing = std::mem::take(&mut self.stage_drawn);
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
        if let Some(command) = self.head_shortcut(&context) {
            self.apply_head_command(command, &context);
        }
        // Read once for the whole pass. The bank, the counts and the geometry
        // then describe the same presentation-clock instant instead of racing
        // the audio side for three separate snapshots — and the ballistics
        // advance once, which they must, because a second call would charge the
        // same wall time to the meters twice.
        let mirror_frame = self.output.scene_view().read(self.decoder.playback_key());
        if let Some(mirrored) = mirror_frame.as_ref() {
            let sample_rate = self
                .decoder
                .snapshot()
                .metrics()
                .map_or(48_000, DecodeMetrics::sample_rate);
            self.object_meters.advance(
                mirrored,
                self.decoder.playback_key(),
                sample_rate,
                Instant::now(),
            );
        }
        if self.shell.page == shell::Page::Stage {
            self.draw_header(root);
            self.draw_source_sidebar(root);
            self.draw_transport(root);
            self.draw_meter_bank(root, mirror_frame.as_ref());
            self.draw_scene(root, mirror_frame.as_ref());
        } else {
            self.draw_rail(root);
            self.draw_playback_bar(root);
            self.draw_page(root);
        }
        self.cover_dialog(&context);
        self.draw_bitstream_details_window(&context);
        self.draw_diagnostics_window(&context);
        self.draw_unified_settings_window(&context);
        #[cfg(video_export)]
        if let Some(state) = frame.wgpu_render_state() {
            self.draw_export(&context, state);
        }
        #[cfg(posebridge_input)]
        self.draw_posebridge_window(&context);
        #[cfg(posebridge_input)]
        self.bridge_ui
            .draw_close_prompt(&context, self.output.posebridge());
        self.about.draw(&context);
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
        for action in playlist_ui::management(
            &context,
            &self.library.summaries,
            self.library.v1_backup.as_deref(),
            &playlist_ui::Folders {
                roots: &self.library.roots,
                prompts: &self.library.relink_prompts,
                conflict: self.folder_request.as_deref().filter(|_| {
                    self.library
                        .error
                        .as_deref()
                        .is_some_and(|error| error.contains(crate::library::CONTAINS_ROOTS))
                }),
            },
            &mut self.playlist_ui,
        ) {
            self.handle_playlist_action(action);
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

/// The line under the transport. Its text is formatted when drawn, so the
/// line an event left follows a change of language (see [`i18n::Text`]).
struct StatusLine {
    kind: StatusKind,
    text: i18n::Text,
}

impl StatusLine {
    fn idle(text: impl Into<i18n::Text>) -> Self {
        Self {
            kind: StatusKind::Idle,
            text: text.into(),
        }
    }

    fn ready(text: impl Into<i18n::Text>) -> Self {
        Self {
            kind: StatusKind::Ready,
            text: text.into(),
        }
    }

    fn warning(text: impl Into<i18n::Text>) -> Self {
        Self {
            kind: StatusKind::Warning,
            text: text.into(),
        }
    }

    const fn color(&self) -> Color32 {
        match self.kind {
            StatusKind::Idle => theme::MUTED,
            StatusKind::Ready => theme::SUCCESS,
            StatusKind::Warning => theme::WARNING,
        }
    }
}

enum StatusKind {
    Idle,
    Ready,
    Warning,
}

/// The two knobs that sit on top of a profile, and the trim under them.
///
/// Two knobs, and only two. A row of biquads to sculpt with would argue
/// against every other decision in an inspection tool; two named, checkable
/// controls do not. Reports whether the listener asked for what they add to
/// be written out as a profile of its own.
fn draw_hptf_knobs(ui: &mut egui::Ui, settings: &mut OutputSettings, can_save: bool) -> bool {
    let ready = settings.headphones.ready();
    let tuning = settings.headphones.tuning_mut();
    ui.checkbox(&mut tuning.auto_trim, tr::hptf_auto_trim())
        .on_hover_text(tr::hptf_auto_trim_hint());
    let mut save_requested = false;
    ui.add_enabled_ui(ready, |ui| {
        // Reserve the widest signed readout so crossing zero cannot move either label.
        let readout_width = ui
            .painter()
            .layout_no_wrap(
                "−2.00 dB/oct".into(),
                egui::TextStyle::Monospace.resolve(ui.style()),
                theme::TEXT,
            )
            .size()
            .x
            .ceil()
            + 2.0 * ui.spacing().button_padding.x;
        ui.spacing_mut().interact_size.x = readout_width;
        ui.spacing_mut().slider_width = ui
            .spacing()
            .slider_width
            .min((ui.available_width() - readout_width - 58.0).max(60.0));
        ui.add(ui_kit::slider(
            egui::Slider::new(
                &mut tuning.bass_db,
                -crate::hptf_profile::BASS_LIMIT_DB..=crate::hptf_profile::BASS_LIMIT_DB,
            )
            .text(tr::hptf_bass())
            .suffix(" dB")
            .fixed_decimals(1),
        ))
        .on_hover_text(tr::hptf_bass_hint());
        ui.add(ui_kit::slider(
            egui::Slider::new(
                &mut tuning.tilt_db,
                -crate::hptf_profile::TILT_LIMIT_DB..=crate::hptf_profile::TILT_LIMIT_DB,
            )
            .text(tr::hptf_tilt())
            .suffix(" dB/oct")
            .fixed_decimals(2),
        ))
        .on_hover_text(tr::hptf_tilt_hint(format!(
            "{:.0}",
            crate::hptf_profile::TILT_PIVOT_HZ
        )));
        let moved = tuning.bass_db != 0.0 || tuning.tilt_db != 0.0;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(moved, egui::Button::new(tr::hptf_reset()))
                .clicked()
            {
                tuning.bass_db = 0.0;
                tuning.tilt_db = 0.0;
            }
            if ui
                .add_enabled(can_save && moved, egui::Button::new(tr::hptf_save()))
                .on_hover_text(tr::hptf_save_hint())
                .clicked()
            {
                save_requested = true;
            }
        });
    });
    save_requested
}

/// Name the two lines when a second profile is drawn behind the chosen one.
///
/// Nothing else on the page names the profile being pointed at, and the
/// pointer is about to leave it. `drawn` is the chosen profile when it has a
/// line of its own, and `as_written` says the two are not the same kind of
/// curve, because the output is trimming the chosen one and never a ghost.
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

/// What the renderer reports about the profile it is running — the only
/// numbers on the page that are its rather than ours.
///
/// `ear` names the ear when each uses its own profile.
fn draw_hptf_readout(
    ui: &mut egui::Ui,
    hptf: &crate::backend::HptfReadout,
    adjustment: crate::hptf_profile::Adjustment,
    ear: Option<Ear>,
) {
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
    let (text, colour) = if hptf.max_response_db > 0.0 {
        (
            tr::hptf_peaks(format!("{:+.1}", hptf.max_response_db), text),
            theme::WARNING,
        )
    } else {
        (text, ear.map_or(theme::TEXT, Ear::text_colour))
    };
    ui.add(egui::Label::new(RichText::new(format!("{prefix}{text}")).color(colour)).truncate());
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

/// The speakers page: the bed the system spatializer is handed.
#[allow(clippy::too_many_lines)]
fn draw_speakers_page(
    ui: &mut egui::Ui,
    settings: &mut OutputSettings,
    lfe_count: usize,
    triple_balance: Option<Result<(), &str>>,
    geometry: &str,
    offers_8144: bool,
) {
    ui_kit::card(ui, |ui| {
        ui_kit::horizontal_controls(ui, |ui| {
            ui.label(RichText::new(tr::speakers_renderer()).strong());
            egui::ComboBox::from_id_salt("speaker-renderer")
                .selected_text(settings.speaker_renderer.label())
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut settings.speaker_renderer,
                        SpeakerRenderer::SafVbap,
                        SpeakerRenderer::SafVbap.label(),
                    );
                    let response = ui
                        .add_enabled_ui(triple_balance.is_some_and(|result| result.is_ok()), |ui| {
                            ui.selectable_value(
                                &mut settings.speaker_renderer,
                                SpeakerRenderer::TripleBalance,
                                SpeakerRenderer::TripleBalance.label(),
                            )
                        })
                        .inner;
                    match triple_balance {
                        Some(Err(error)) => {
                            response.on_hover_text(tr::speakers_triple_unavailable(error));
                        }
                        None => {
                            response.on_hover_text(tr::speakers_checking());
                        }
                        Some(Ok(())) => {}
                    }
                });
        });
        ui.add_space(4.0);
        ui_kit::horizontal_controls(ui, |ui| {
            ui.label(RichText::new(tr::speakers_layout()).strong());
            let choices: Vec<_> = SpeakerLayout::ALL
                .into_iter()
                .filter(|layout| *layout != SpeakerLayout::EightOneFourFour || offers_8144)
                .map(|layout| (layout, layout.label()))
                .collect();
            ui_kit::segmented(ui, &mut settings.layout, &choices);
        });
        if settings.layout == SpeakerLayout::EightOneFourFour && !offers_8144 {
            ui.label(tr::speakers_8144_unconfirmed());
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new(tr::speakers_geometry(geometry))
                .size(11.0)
                .color(theme::MUTED),
        );
        if settings.speaker_renderer == SpeakerRenderer::TripleBalance {
            ui.checkbox(
                &mut settings.triple_balance_metadata_compatibility,
                tr::speakers_metadata_compatibility(),
            );
            ui.label(
                RichText::new(tr::speakers_metadata_compatibility_hint())
                    .size(11.5)
                    .color(theme::MUTED),
            );
        }
        #[cfg(all(target_os = "macos", macinrender_output))]
        {
            ui.add_space(8.0);
            ui_kit::hairline(ui);
            ui.add_space(8.0);
            let applicable = settings.atmos_label_applicable(None);
            let label = tr::speakers_atmos_label();
            ui_kit::setting_row(ui, &label, Some(&tr::speakers_atmos_label_hint()), |ui| {
                ui.add_enabled_ui(applicable, |ui| {
                    ui_kit::toggle_switch_with_label(ui, &mut settings.atmos_label_assist, &label);
                });
            });
        }
        if settings.offers_lfe_routing() {
            ui.add_space(8.0);
            ui_kit::hairline(ui);
            ui.add_space(8.0);
            ui_kit::horizontal_controls(ui, |ui| {
                ui.label(RichText::new(tr::speakers_lfe_routing()).strong());
                let (copy, direct) = (tr::speakers_lfe_copy(), tr::speakers_lfe_direct());
                ui_kit::segmented(
                    ui,
                    &mut settings.split_lfe,
                    &[(true, copy.as_str()), (false, direct.as_str())],
                );
            });
            if lfe_count > 1 {
                ui.label(
                    RichText::new(tr::speakers_lfe_note())
                        .size(11.0)
                        .color(theme::MUTED),
                );
            }
        }
    });
}

/// The head page: where the listener is facing, and who decides that.
///
/// Reports the orientation to apply and whether the listener asked to be
/// recentred; under system spatial audio neither is ours to answer.
#[allow(
    clippy::too_many_lines,
    reason = "one card reads top to bottom: source, preview, angles, presets, status"
)]
fn draw_head_page(
    ui: &mut egui::Ui,
    settings: &mut OutputSettings,
    mode: SpatialBackendKind,
    head: &crate::head_tracking::HeadSnapshot,
    camera: &mut ui_kit::HeadCamera,
    skin: Option<&scene3d::skin::Skin>,
) -> (Option<[f32; 3]>, bool) {
    let mut manual = None;
    let mut recenter = false;
    if !mode.carries_head_orientation() {
        ui_kit::card(ui, |ui| {
            ui.label(tr::head_system());
        });
        return (None, false);
    }

    ui_kit::card(ui, |ui| {
        ui_kit::horizontal_controls(ui, |ui| {
            ui.label(RichText::new(tr::head_orientation()).strong());
            egui::ComboBox::from_id_salt("head-source")
                .selected_text(settings.head_source.name())
                .show_ui(ui, |ui| {
                    for source in crate::head_tracking::HeadSource::ALL {
                        ui.add_enabled_ui(source.available(), |ui| {
                            ui.selectable_value(&mut settings.head_source, source, source.name());
                        });
                    }
                });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let views = ui_kit::HeadCamera::ALL.map(|(view, _)| (view, head_camera_name(view)));
                let views: Vec<_> = views
                    .iter()
                    .map(|(view, name)| (*view, name.as_str()))
                    .collect();
                ui_kit::segmented(ui, camera, &views);
            });
        });

        ui.add_space(10.0);
        let mut angles = head.pose.euler();
        let mut changed = false;
        let interactive = settings.head_source != crate::head_tracking::HeadSource::PoseBridge;

        ui.horizontal_top(|ui| {
            let head_out = ui_kit::draw_head_3d(
                ui,
                egui::vec2(228.0, 204.0),
                &mut angles,
                interactive,
                *camera,
                skin,
            );
            changed |= head_out.changed;
            recenter |= head_out.recenter;

            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui_kit::section_title(ui, &tr::head_euler());
                ui.add_enabled_ui(interactive, |ui| {
                    let axes = [tr::head_yaw(), tr::head_pitch(), tr::head_roll()];
                    for (index, label) in axes.into_iter().enumerate() {
                        ui.horizontal(|ui| {
                            let limit = if index == 1 { 85.0 } else { 180.0 };
                            let axis_label = ui.add_sized(
                                [44.0, 22.0],
                                egui::Label::new(RichText::new(label).strong()),
                            );
                            changed |= ui
                                .add_sized(
                                    [84.0, 32.0],
                                    egui::DragValue::new(&mut angles[index])
                                        .speed(0.5)
                                        .range(-limit..=limit)
                                        .suffix("°"),
                                )
                                .labelled_by(axis_label.id)
                                .changed();
                        });
                    }
                });
                ui.add_space(6.0);
                if interactive {
                    ui.horizontal_wrapped(|ui| {
                        for (title, preset) in [
                            (tr::head_preset_left(), [45.0, 0.0, 0.0]),
                            (tr::head_preset_right(), [-45.0, 0.0, 0.0]),
                            (tr::head_preset_up(), [0.0, 30.0, 0.0]),
                            (tr::head_preset_tilt(), [15.0, -10.0, 22.0]),
                        ] {
                            if ui.add(egui::Button::new(title).small()).clicked() {
                                angles = preset;
                                changed = true;
                            }
                        }
                    });
                    ui.add_space(6.0);
                }
                ui.horizontal_wrapped(|ui| {
                    recenter |= ui.button(tr::head_recenter()).clicked();
                    ui_kit::badge(ui, &head.status.name(), BadgeTone::Neutral);
                });
                if interactive {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(tr::head_drag_hint())
                            .size(10.5)
                            .color(theme::MUTED),
                    );
                }
            });
        });

        if changed && interactive {
            manual = Some(angles);
            settings.head_source = crate::head_tracking::HeadSource::Manual;
        }
    });
    (manual, recenter)
}

fn head_camera_name(view: ui_kit::HeadCamera) -> String {
    match view {
        ui_kit::HeadCamera::Iso => tr::head_camera_iso(),
        ui_kit::HeadCamera::Front => tr::head_camera_front(),
        ui_kit::HeadCamera::Side => tr::head_camera_side(),
        ui_kit::HeadCamera::Top => tr::head_camera_top(),
    }
}

/// How many rows of a managed folder the settings panel shows at once.
///
/// A managed folder has no upper bound — one row per file, each costing a full
/// interactive height — so these two lists are the one part of the panel that
/// can outgrow any screen. Four rows read as a list rather than as a stack of
/// buttons, and the cap is computed from the style rather than written in
/// pixels so it follows the theme instead of drifting from it. That also
/// leaves a sliver of the fifth row showing, which is the cheapest way to say
/// there is more below.
const CATALOG_ROWS_SHOWN: f32 = 4.0;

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

fn draw_catalog_files(
    ui: &mut egui::Ui,
    catalog: &crate::file_catalog::Catalog,
    in_use: &[&str],
    selected: &Path,
    shown: &mut Option<PathBuf>,
    filter: &str,
) -> (Option<CatalogAction>, Option<HoveredCatalogFile>) {
    let filter_lower = filter.trim().to_lowercase();
    let row = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
    let bring_into_view = shown.as_deref() != Some(selected);
    let (mut action, mut hovered, mut present) = (None, None, false);
    let missing = catalog
        .files
        .iter()
        .filter(|entry| entry.is_missing())
        .count();
    let notice = catalog_notice(catalog);
    if !notice.is_empty() || missing > 0 {
        ui.horizontal_wrapped(|ui| {
            ui.label(notice);
            if missing > 0
                && ui
                    .add_enabled(
                        !catalog.busy(),
                        egui::Button::new(tr::catalog_clear_missing(missing)).small(),
                    )
                    .on_hover_text(tr::catalog_clear_missing_hint())
                    .clicked()
            {
                action = Some(CatalogAction::ForgetMissing(None));
            }
        });
    }
    egui::ScrollArea::vertical()
        .id_salt(("catalog-files", catalog.kind.slug))
        .max_height(row * CATALOG_ROWS_SHOWN)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if !filter_lower.is_empty() && catalog.files.len() > 4 {
                ui.set_min_height(row * CATALOG_ROWS_SHOWN);
            }
            for file in &catalog.files {
                let display_name = file.path.display().to_string();
                if !filter_lower.is_empty() && !display_name.to_lowercase().contains(&filter_lower)
                {
                    continue;
                }
                let full_path = catalog.root.join(&file.path);
                let is_selected = selected == full_path;
                let active = in_use.iter().any(|path| Path::new(path) == full_path);
                let row = egui::Button::selectable(
                    is_selected,
                    format!(
                        "{display_name} · {}",
                        catalog_file_status(file.display_status(active))
                    ),
                );
                let response = if file.is_missing() {
                    ui.horizontal_wrapped(|ui| {
                        let label = ui.add_enabled(false, row);
                        if ui
                            .add_enabled(
                                !catalog.busy(),
                                egui::Button::new(tr::catalog_forget()).small(),
                            )
                            .on_hover_text(tr::catalog_forget_hint(file.path.display().to_string()))
                            .clicked()
                        {
                            action = Some(CatalogAction::ForgetMissing(Some(file.path.clone())));
                        }
                        label
                    })
                    .inner
                } else {
                    ui.add_enabled(file.selectable(), row)
                };
                // Only a row that can be chosen can be asked about; one still
                // importing has no settled file to read.
                if file.selectable() && response.hovered() {
                    hovered = Some(HoveredCatalogFile {
                        path: full_path.clone(),
                        response: response.clone(),
                    });
                }
                if is_selected {
                    present = true;
                    if bring_into_view {
                        // Minimal scrolling: a row already on screen stays
                        // where it is rather than being jerked to the middle.
                        response.scroll_to_me(None);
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

/// Centre and height of the geometry under a nameplate. An LFE cabinet has
/// an anchor until the room switch shrinks its mesh to zero.
fn nameplate_anchor(
    object: &scene3d::scene::SceneObject<'_>,
    room: Option<scene3d::switch::InRoom<'_>>,
) -> Option<([f32; 3], f32)> {
    match object.lfe_slot {
        Some((index, count)) => scene3d::scene::LfeCabinet::for_slot(index, count, room)
            .map(|cabinet| (cabinet.centre, cabinet.size[1])),
        None => Some((
            scene3d::scene::object_position(object, object.position, room),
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
    traces: &[HptfTrace<'_>],
    ghost: Option<&crate::hptf_profile::Curve>,
    (top, bottom): (f32, f32),
) {
    const LABELS: f32 = 13.0;
    const COLUMNS: usize = 512;
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 104.0),
        egui::Sense::hover(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, theme::STAGE);
    painter.rect_stroke(
        rect,
        2.0,
        Stroke::new(1.0, theme::BORDER),
        egui::StrokeKind::Inside,
    );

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

    let plot = egui::Rect::from_min_max(rect.min, egui::pos2(rect.max.x, rect.max.y - LABELS));
    let y = |db: f32| plot.top() + (top - db) / (top - bottom) * plot.height();
    let x = |hz: f64| plot.left() + crate::hptf_profile::Curve::position(hz) * plot.width();

    for (hz, label) in [(100.0, "100"), (1000.0, "1k"), (10_000.0, "10k")] {
        painter.line_segment(
            [
                egui::pos2(x(hz), plot.top()),
                egui::pos2(x(hz), plot.bottom()),
            ],
            Stroke::new(1.0, theme::BORDER),
        );
        painter.text(
            egui::pos2(x(hz), rect.max.y - 1.0),
            Align2::CENTER_BOTTOM,
            label,
            egui::FontId::monospace(8.0),
            theme::MUTED,
        );
    }
    for (hz, align, label) in [
        (crate::hptf_profile::MIN_HZ, Align2::LEFT_BOTTOM, "20 Hz"),
        (crate::hptf_profile::MAX_HZ, Align2::RIGHT_BOTTOM, "20k"),
    ] {
        painter.text(
            egui::pos2(x(hz), rect.max.y - 1.0),
            align,
            label,
            egui::FontId::monospace(8.0),
            theme::MUTED,
        );
    }
    for (db, colour, label) in [
        (-6.0_f32, theme::BORDER, "-6"),
        (0.0, theme::MUTED, "0 dBFS"),
    ] {
        painter.line_segment(
            [
                egui::pos2(plot.left(), y(db)),
                egui::pos2(plot.right(), y(db)),
            ],
            Stroke::new(1.0, colour),
        );
        painter.text(
            egui::pos2(plot.left() + 3.0, y(db) - 1.0),
            Align2::LEFT_BOTTOM,
            label,
            egui::FontId::monospace(8.0),
            theme::MUTED,
        );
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
        DecodePhase::Unavailable => StatusLine::idle(move || {
            detail
                .clone()
                .unwrap_or_else(tr::decoder_worker_unavailable)
        }),
        DecodePhase::Idle => StatusLine::idle(tr::decoder_idle),
        DecodePhase::Opening => StatusLine::idle(move || tr::decoder_opening(source())),
        DecodePhase::Seeking => {
            let target = decoder.metrics().map_or(0, DecodeMetrics::target_frame);
            StatusLine::idle(move || tr::decoder_seeking(target, source()))
        }
        DecodePhase::Buffering => {
            let buffered = decoder
                .metrics()
                .map_or(0, DecodeMetrics::buffered_milliseconds);
            StatusLine::idle(move || tr::decoder_buffering(buffered, PREBUFFER_MILLISECONDS))
        }
        DecodePhase::Ready => {
            let metrics = decoder.metrics().expect("ready decode state has metrics");
            let (objects, lfe, buffered) = (
                metrics.object_count(),
                metrics.lfe_count(),
                metrics.buffered_milliseconds(),
            );
            let suffix = seek_index_suffix(decoder);
            StatusLine::ready(move || tr::decoder_ready(buffered, lfe, objects) + &suffix.get())
        }
        DecodePhase::EndOfStream => {
            let metrics = decoder
                .metrics()
                .expect("end-of-stream decode state has metrics");
            let (units, milliseconds) = (
                metrics.decoded_access_units(),
                metrics.decoded_milliseconds(),
            );
            StatusLine::ready(move || tr::decoder_ended(milliseconds, source(), units))
        }
        DecodePhase::Failed => StatusLine::warning(move || {
            tr::decoder_failed(
                detail.clone().unwrap_or_else(tr::decoder_unknown_error),
                source(),
            )
        }),
    }
}

fn output_status_line(output: &OutputSnapshot, decoder: &DecoderSnapshot) -> StatusLine {
    if output.is_preview() {
        return preview_status_line(output, decoder);
    }
    let frame = output.playhead_frames();
    let suffix = seek_index_suffix(decoder);
    let error = output.error().map(str::to_owned);
    match output.phase() {
        OutputPhase::Unavailable | OutputPhase::Idle => decoder_status_line(decoder),
        OutputPhase::Initializing => {
            let device = output.device_label().to_owned();
            StatusLine::idle(move || tr::output_opening(device.as_str()))
        }
        OutputPhase::Ready => {
            let (reserved, available) = (
                output.reserved_dynamic_objects(),
                output.max_dynamic_objects(),
            );
            StatusLine::ready(move || tr::output_ready(available, reserved) + &suffix.get())
        }
        OutputPhase::Playing if output.is_buffering() => {
            StatusLine::idle(move || tr::output_buffering(frame) + &suffix.get())
        }
        OutputPhase::Playing if output.queued_output_frames().is_some() => {
            let queued = output.queued_output_frames().unwrap_or(0);
            let underruns = output.underruns();
            StatusLine::ready(move || {
                tr::output_playing_queued(frame, queued, underruns) + &suffix.get()
            })
        }
        OutputPhase::Playing => {
            let (buffers, underruns) = (output.object_buffer_submissions(), output.underruns());
            StatusLine::ready(move || tr::output_playing(buffers, frame, underruns) + &suffix.get())
        }
        OutputPhase::Paused => StatusLine::idle(move || tr::output_paused(frame)),
        OutputPhase::Ended => StatusLine::ready(move || tr::output_ended(frame)),
        OutputPhase::Failed => StatusLine::warning(move || {
            tr::output_failed(error.clone().unwrap_or_else(tr::output_unknown_error))
        }),
    }
}

/// The same states, worded so nobody reads the stage as audible.
///
/// The preview walks the decoded scene without an audio device behind it, so
/// every line here says so rather than borrowing playback's vocabulary.
fn preview_status_line(output: &OutputSnapshot, decoder: &DecoderSnapshot) -> StatusLine {
    let frame = output.playhead_frames();
    let suffix = seek_index_suffix(decoder);
    match output.phase() {
        OutputPhase::Playing => {
            StatusLine::ready(move || tr::preview_playing(frame) + &suffix.get())
        }
        OutputPhase::Paused => StatusLine::idle(move || tr::preview_paused(frame)),
        OutputPhase::Ended => StatusLine::ready(move || tr::preview_ended(frame)),
        OutputPhase::Failed => {
            let error = output.error().map(str::to_owned);
            StatusLine::warning(move || {
                tr::preview_failed(error.clone().unwrap_or_else(tr::preview_unknown_error))
            })
        }
        _ => {
            let objects = output.reserved_dynamic_objects();
            StatusLine::ready(move || tr::preview_ready(objects) + &suffix.get())
        }
    }
}

/// How far seeking has come, appended to a status line. Empty when seeking
/// needs no mention.
fn seek_index_suffix(decoder: &DecoderSnapshot) -> i18n::Text {
    let Some(metrics) = decoder.metrics() else {
        return String::new().into();
    };
    if metrics.waiting_for_seek_index() {
        tr::seek_indexing.into()
    } else if metrics.is_indexing() {
        tr::seek_checkpoints.into()
    } else {
        let error = metrics.index_error().map(str::to_owned);
        (move || {
            error
                .as_deref()
                .map_or_else(String::new, tr::seek_unavailable)
        })
        .into()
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
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(28.0), egui::Sense::hover());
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

fn section_title(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).size(11.0).strong().color(theme::MUTED));
    ui.add_space(4.0);
}

fn card<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::NONE
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .inner_margin(egui::Margin::same(14))
        .show(ui, contents)
        .inner
}

fn key_value(ui: &mut egui::Ui, key: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(key).size(12.0).color(theme::MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(value).size(12.0).color(theme::TEXT));
        });
    });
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

fn metric_strip(ui: &mut egui::Ui, decoder: &DecoderSnapshot) {
    let values = decode_metric_values(decoder);

    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 96.0), egui::Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 0.0, theme::SURFACE);
    let cell_width = rect.width() / 4.0;
    let first_cell = egui::Rect::from_min_size(rect.min, egui::vec2(cell_width, rect.height()));
    painter.rect_filled(first_cell, 0.0, theme::STAGE);
    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0, theme::BORDER),
        egui::StrokeKind::Inside,
    );

    let mut left = rect.left();
    let value_count = values.len();
    for (index, (title, value, detail)) in values.into_iter().enumerate() {
        let right = if index + 1 == value_count {
            rect.right()
        } else {
            left + cell_width
        };
        if index > 0 {
            painter.line_segment(
                [
                    egui::pos2(left, rect.top()),
                    egui::pos2(left, rect.bottom()),
                ],
                Stroke::new(1.0, theme::BORDER),
            );
        }
        let cell = egui::Rect::from_min_max(
            egui::pos2(left + 16.0, rect.top() + 12.0),
            egui::pos2(right - 12.0, rect.bottom() - 10.0),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(cell)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.label(
                    RichText::new(title.to_uppercase())
                        .size(10.0)
                        .strong()
                        .color(theme::MUTED),
                );
                ui.label(RichText::new(&value).size(21.0).strong().color(theme::TEXT));
                ui.label(RichText::new(&detail).size(10.0).color(theme::MUTED));
            },
        );
        left = right;
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "the diagnostics viewport deliberately keeps its ordered key/value layout together"
)]
fn draw_diagnostics_content(
    root: &mut egui::Ui,
    backend: SpatialBackendKind,
    decoder: &DecoderSnapshot,
    output: &OutputSnapshot,
    tracking: Option<crate::decoder::TrackingSummary>,
) {
    egui::CentralPanel::default()
        .frame(
            egui::Frame::NONE
                .fill(theme::BACKGROUND)
                .inner_margin(egui::Margin::same(22)),
        )
        .show(root, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.heading(RichText::new(tr::diag_title()).color(theme::TEXT));
                    ui.label(
                        RichText::new(tr::diag_subtitle())
                            .size(11.0)
                            .color(theme::MUTED),
                    );
                    ui.add_space(16.0);
                    if let Some(tracking) = tracking {
                        section_title(ui, &tr::diag_content_tracking().to_uppercase());
                        card(ui, |ui| {
                            key_value(
                                ui,
                                &tr::diag_scene_head(),
                                &format!(
                                    "{} / {}",
                                    tracking.scene_relative, tracking.head_relative
                                ),
                            );
                            key_value(
                                ui,
                                &tr::diag_unspecified(),
                                &tracking.unspecified.to_string(),
                            );
                            key_value(
                                ui,
                                &tr::diag_unsupported(),
                                &tracking.unsupported.to_string(),
                            );
                            if let Some((element, issue)) = tracking.first_issue {
                                ui.colored_label(
                                    theme::WARNING,
                                    tr::diag_issue(element, tracking_issue_text(issue)),
                                );
                            }
                        });
                        ui.add_space(16.0);
                    }
                    section_title(ui, &tr::diag_session().to_uppercase());
                    card(ui, |ui| {
                        let metrics = decoder.metrics();
                        key_value(
                            ui,
                            &tr::diag_container(),
                            &metrics.map_or_else(tr::diag_not_connected, |value| {
                                container_label(value.container())
                            }),
                        );
                        ui.separator();
                        key_value(
                            ui,
                            &tr::diag_decoder_session(),
                            &decode_phase_label(decoder.phase()),
                        );
                        ui.separator();
                        key_value(
                            ui,
                            &tr::diag_scene_elements(),
                            &metrics.map_or_else(
                                || "—".to_owned(),
                                |value| {
                                    tr::diag_scene_elements_value(
                                        value.lfe_count(),
                                        value.object_count(),
                                    )
                                },
                            ),
                        );
                        ui.separator();
                        key_value(
                            ui,
                            &tr::diag_decoded(),
                            &metrics.map_or_else(
                                || "0 / 0".to_owned(),
                                |value| {
                                    format!(
                                        "{} / {}",
                                        value.decoded_access_units(),
                                        value.decoded_scene_frames()
                                    )
                                },
                            ),
                        );
                        ui.separator();
                        key_value(
                            ui,
                            &tr::diag_scene_buffer(),
                            &metrics.map_or_else(
                                || "0 ms".to_owned(),
                                |value| format!("{} ms", value.buffered_milliseconds()),
                            ),
                        );
                        ui.separator();
                        key_value(ui, &tr::diag_backend_policy(), &backend_mode_name(backend));
                        ui.separator();
                        key_value(
                            ui,
                            &tr::diag_available_modes(),
                            &SpatialBackendKind::ALL
                                .into_iter()
                                .filter(|mode| {
                                    *mode != SpatialBackendKind::Automatic && mode.supported()
                                })
                                .count()
                                .to_string(),
                        );
                        ui.separator();
                        key_value(
                            ui,
                            &tr::diag_spatial_stream(),
                            &output_phase_label(output.phase()),
                        );
                        ui.separator();
                        key_value(ui, &tr::diag_endpoint(), output.device_label());
                        ui.separator();
                        key_value(
                            ui,
                            &if backend.resolved() == SpatialBackendKind::WindowsSpatialAudio {
                                tr::diag_dynamic_objects()
                            } else {
                                tr::diag_scene_objects()
                            },
                            &if backend.resolved() == SpatialBackendKind::WindowsSpatialAudio {
                                tr::diag_dynamic_objects_value(
                                    output.active_dynamic_objects(),
                                    output.max_dynamic_objects(),
                                    output.reserved_dynamic_objects(),
                                )
                            } else {
                                tr::diag_scene_objects_value(
                                    output.active_dynamic_objects(),
                                    output.reserved_dynamic_objects(),
                                )
                            },
                        );
                        ui.separator();
                        key_value(ui, &tr::diag_clock(), &output_clock_label(output.clock()));
                        ui.separator();
                        key_value(
                            ui,
                            &tr::diag_queued(),
                            &output
                                .queued_output_frames()
                                .map_or_else(tr::diag_not_reported, |n| n.to_string()),
                        );
                        ui.separator();
                        key_value(
                            ui,
                            &tr::diag_render_updates(),
                            &format!(
                                "{} / {}",
                                output.render_updates(),
                                output.submitted_frames()
                            ),
                        );
                        ui.separator();
                        key_value(
                            ui,
                            &tr::diag_object_buffers(),
                            &format!(
                                "{} / {}",
                                output.object_buffer_submissions(),
                                output.position_updates()
                            ),
                        );
                        ui.separator();
                        key_value(ui, &tr::diag_underruns(), &output.underruns().to_string());
                        #[cfg(all(target_os = "macos", macinrender_output))]
                        if let Some(status) = output.atmos_assist_status() {
                            ui.separator();
                            ui.label(
                                RichText::new(tr::diag_atmos_helper())
                                    .size(11.0)
                                    .color(theme::MUTED),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(status).size(11.0).color(theme::TEXT),
                                )
                                .wrap(),
                            );
                        }
                    });
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new(format!(
                            "{} {}{}",
                            backend_availability(backend),
                            tr::diag_independent(),
                            output.error().map_or_else(String::new, |error| format!(
                                " {}",
                                tr::diag_error(error)
                            ))
                        ))
                        .size(10.0)
                        .color(theme::MUTED),
                    );
                });
        });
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
                    seek = transport_progress(ui, &mut progress, 170., Some(1000), 100, seekable)
                        .seek_target;
                    volume_control(
                        ui,
                        egui::Rect::from_min_size(egui::pos2(750., 40.), egui::vec2(150., 28.)),
                        &mut volume,
                        &mut muted,
                    );
                },
            );
            output.textures_delta.clear();
            (output, seek)
        };
        let (idle, _) = frame(vec![], true);
        let tracks = |colour| {
            idle.shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Rect(shape)
                        if shape.fill == colour
                            && (shape.rect.height() - 4.0).abs() < f32::EPSILON =>
                    {
                        Some(shape.rect)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let rails = tracks(theme::MUTED);
        let fills = tracks(theme::ACCENT);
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
                    ui_kit::card(ui, |ui| draw_hptf_knobs(ui, &mut settings, true));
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
                assert!(
                    (rect.width() - 84.).abs() < 0.01 && (rect.height() - 32.).abs() < 0.01,
                    "{rect:?}"
                );
            }
            if let Some(previous) = previous {
                assert_eq!(bounds, previous);
            }
            previous = Some(bounds);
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
        let (three, _, spacing) = drawn_list(&folder_of(3), Path::new(""));
        let row = spacing.interact_size.y + spacing.item_spacing.y;
        let cap = row * CATALOG_ROWS_SHOWN;

        // A short folder is bounded, not padded: the cap is a ceiling and the
        // panel keeps the space a small folder does not need.
        assert!(
            three < cap,
            "three files took {three} of a {cap} cap; the list is being padded out"
        );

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
