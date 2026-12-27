//! The library pages: albums, an album, songs, artists, an artist, search
//! and playlists (`docs/LIBRARY_PLAN.md`, "各页"). They read the immutable
//! catalog snapshot and emit what to play; nothing here touches storage.
#![allow(
    clippy::too_many_lines,
    reason = "each page lays out its ruled regions in one place, top to bottom"
)]
#![allow(
    clippy::unused_self,
    reason = "every page is a method of the app, whether or not it reads app state yet"
)]
#![allow(
    clippy::cast_precision_loss,
    reason = "positions are computed from small indexes on screen"
)]
use std::sync::{Arc, Weak};

mod artists;
pub(crate) mod files;
mod search;
const BROWSER_WIDTH: f32 = 220.;

use super::edit_dialog::{EditDialog, Outcome};
use super::library_grid::{self, Tracks};
use super::shell::{CELL, Icon, Page, TOP_BAND, icon_button, paint_icon, text};
use super::{PlayerApp, egui, passage, theme, tr};
use crate::library::catalog::{Album, AlbumArtist, Catalog, Name, Song};
use crate::library::{Mutation, Origin};
use crate::media::MediaCodec;
use crate::media::format::Format;
use crate::playlist::MediaId;
use crate::playlist_ui::{clock, codec_label};
use crate::ui_kit::{menu, table as grid};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

pub(super) const FIRST_COLUMN_INSET: f32 = 20.0;
const POSTER_GAP: f32 = 3.0;
/// Three navigation cells for the square cover and one for credits and the gap.
const POSTER_SIDE: f32 = 3.0 * CELL;
const POSTER_HEIGHT: f32 = 4.0 * CELL - POSTER_GAP;
/// Seconds that a clicked cover stays where it is before it flies to its page.
/// The second press of most double-clicks has come by then.
const HOLD: f64 = 0.12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum CodecFilter {
    #[default]
    All,
    Codec(MediaCodec),
    Demo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum FavouritesTab {
    #[default]
    Songs,
    Albums,
    Artists,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum SongOrder {
    #[default]
    Album,
    Title,
    Artist,
}

impl SongOrder {
    fn label(self) -> String {
        match self {
            Self::Album => tr::library_column_album(),
            Self::Title => tr::library_column_title(),
            Self::Artist => tr::library_column_artist(),
        }
    }

    fn arrange(self, catalog: &Catalog, indices: &mut [usize], descending: bool) {
        match self {
            Self::Album => {} // The catalog already supplies album, disc and track order.
            Self::Title => indices.sort_by_cached_key(|&s| catalog.songs[s].title.to_lowercase()),
            Self::Artist => indices
                .sort_by_cached_key(|&s| song_artist(&catalog.songs[s].artist).to_lowercase()),
        }
        if descending {
            indices.reverse();
        }
    }
}

/// Who has the keyboard on the search page.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum SearchFocus {
    /// The field takes it as soon as it is drawn: whoever comes to this page
    /// wants to type.
    #[default]
    Wanted,
    /// The field has it whenever nothing else does.
    Held,
    /// Escape has given it up, so that single letters are keys of the window
    /// again.
    Left,
}

/// What the pages remember between frames. Nothing here is stored.
#[derive(Default)]
pub(super) struct State {
    codec: CodecFilter,
    list_view: bool,
    order: SongOrder,
    descending: bool,
    artists: artists::Selection,
    saved_artists: artists::Selection,
    artist_order: Cache,
    query: String,
    search_focus: SearchFocus,
    /// Leave the clicked row on screen until a second click can no longer
    /// turn the navigation into playback.
    pending_open: Option<Pending>,
    opened: Option<Opened>,
    /// All indexes below refer to this one snapshot. A weak reference keeps
    /// its identity unique without keeping the old songs and artwork alive.
    catalog: Weak<Catalog>,
    selection: files::Selection,
    pub(in crate::app) dialog: Option<files::Dialog>,
    album_codec: Option<(String, MediaCodec)>,
    /// The open Edit info dialog.
    pub edit: Option<EditDialog>,
    favourites: FavouritesTab,
    saved: Saved,
    songs: Cache,
    search_codec: CodecFilter,
    found: Option<Arc<search::Results>>,
}

/// A page that a click will open.
struct Pending {
    page: Page,
    /// When, and until when a second click makes it a double-click.
    due: f64,
    until: f64,
    at: Pos2,
}

/// The page of an album whose cover is flying to it, before a double-click on
/// the cover can be told from a click.
struct Opened {
    page: Page,
    until: f64,
    at: Pos2,
    /// The second press has taken the page back.
    back: bool,
}

#[derive(Default)]
struct Saved {
    list_view: bool,
    songs: Cache,
    albums: Cache,
    artists: Cache,
}

/// Catalog indexes derived from one snapshot under one key.
#[derive(Default)]
struct Cache {
    key: String,
    songs: Arc<[usize]>,
}

impl State {
    fn use_catalog(&mut self, catalog: &Arc<Catalog>) {
        let current = Arc::downgrade(catalog);
        if !self.catalog.ptr_eq(&current) {
            self.catalog = current;
            self.selection.refresh(catalog);
            self.artist_order = Cache::default();
            self.songs = Cache::default();
            self.found = None;
            self.saved = Saved {
                list_view: self.saved.list_view,
                ..Saved::default()
            };
        }
    }

    fn sort_by(&mut self, key: SongOrder) {
        self.descending = self.order == key && !self.descending;
        self.order = key;
    }

    fn sort_headers(
        &mut self,
        ui: &mut egui::Ui,
        body: Rect,
        columns: &mut [Column],
        artist: bool,
        album: bool,
    ) {
        let headers = cells(columns, body, body.top(), library_grid::FILE_HEIGHT);
        let keys = std::iter::once(SongOrder::Title)
            .chain(artist.then_some(SongOrder::Artist))
            .chain(album.then_some(SongOrder::Album));
        for (i, key) in (1..).zip(keys) {
            let response = ui.interact(headers[i], ui.id().with(("song-order", i)), Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::Button,
                    true,
                    self.order == key,
                    key.label(),
                )
            });
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.sort_by(key);
            }
            if self.order == key {
                columns[i]
                    .title
                    .push_str(if self.descending { " ▼" } else { " ▲" });
            }
        }
        if !artist || !album {
            columns[0].menu = true;
            let trigger = ui.interact(
                headers[0],
                ui.id().with("compact-song-order"),
                Sense::click(),
            );
            // Between the rail's line and that of the first column.
            let lines = menu::ruled(headers[0]);
            let lines = lines.with_max_x(lines.right() + 0.5);
            menu::show_in(&trigger, lines, |ui| {
                for key in [SongOrder::Album, SongOrder::Title, SongOrder::Artist] {
                    if menu::choice(ui, &key.label(), self.order == key).clicked() {
                        self.sort_by(key);
                        ui.close();
                    }
                }
            });
        }
    }

    fn detail_click(
        &self,
        page: Page,
        double: bool,
        catalog: &Catalog,
        songs: &[usize],
    ) -> Request {
        if double
            && self
                .pending_open
                .as_ref()
                .is_some_and(|first| first.page == page)
        {
            Request::Play(playable(catalog, songs), 0)
        } else {
            Request::Open(page)
        }
    }

    pub(super) fn leave_page(&mut self) {
        self.pending_open = None;
        self.opened = None;
        self.selection.clear();
        self.dialog = None;
        self.search_focus = SearchFocus::default();
    }

    #[cfg(test)]
    pub fn favourites_tab(&self) -> FavouritesTab {
        self.favourites
    }

    #[cfg(test)]
    pub fn set_query(&mut self, query: &str) {
        query.clone_into(&mut self.query);
    }
}

impl Cache {
    fn get(&mut self, key: String, make: impl FnOnce() -> Vec<usize>) -> Arc<[usize]> {
        if self.key != key {
            self.songs = make().into();
            self.key = key;
        }
        Arc::clone(&self.songs)
    }
}

/// Something a page asked for.
enum Request {
    Open(Page),
    Edit(EditDialog),
    Playlist(crate::playlist_ui::Action),
    Back,
    /// Play the listed files in order, beginning at `start`.
    Play(Vec<MediaId>, usize),
    Demo,
    AddFolder,
    AddFiles,
    OpenFolder(std::path::PathBuf),
    /// An edit or a favourite, for the library thread.
    Mutate(Mutation),
}

/// A table column: a fixed width, or the one that takes what is left.
struct Column {
    title: String,
    width: Option<f32>,
    right: bool,
    /// The heading opens a menu, so it carries the arrow of one.
    menu: bool,
}

fn col(title: String, width: f32) -> Column {
    Column {
        title,
        width: Some(width),
        right: false,
        menu: false,
    }
}

fn flex(title: String) -> Column {
    Column {
        title,
        width: None,
        right: false,
        menu: false,
    }
}

fn right(title: String, width: f32) -> Column {
    Column {
        title,
        width: Some(width),
        right: true,
        menu: false,
    }
}

/// The cells of a row, left to right.
fn cells(columns: &[Column], area: Rect, top: f32, height: f32) -> Vec<Rect> {
    let fixed: f32 = columns.iter().filter_map(|c| c.width).sum();
    let rest = (area.width() - fixed).max(0.0);
    let mut x = area.left();
    columns
        .iter()
        .map(|c| {
            let w = c.width.unwrap_or(rest);
            let r = Rect::from_min_size(pos2(x, top), vec2(w, height));
            x += w;
            r
        })
        .collect()
}

pub(super) fn hline(painter: &egui::Painter, left: f32, right: f32, y: f32, colour: Color32) {
    painter.line_segment(
        [pos2(left, y - 0.5), pos2(right, y - 0.5)],
        Stroke::new(1.0, colour),
    );
}

pub(super) fn vline(painter: &egui::Painter, x: f32, top: f32, bottom: f32, colour: Color32) {
    painter.line_segment(
        [pos2(x - 0.5, top), pos2(x - 0.5, bottom)],
        Stroke::new(1.0, colour),
    );
}

/// A cell's text: inset, cut to fit, right aligned for numbers.
fn cell_text(
    painter: &egui::Painter,
    cell: Rect,
    first: bool,
    right: bool,
    value: &str,
    colour: Color32,
    mono: bool,
) {
    let inset = if first { FIRST_COLUMN_INSET } else { 10.0 };
    let font = if mono {
        FontId::monospace(11.0)
    } else {
        FontId::proportional(12.0)
    };
    if right {
        let galley = painter.layout_no_wrap(value.to_owned(), font, colour);
        painter.galley(
            pos2(
                cell.right() - 10.0 - galley.size().x,
                cell.center().y - galley.size().y / 2.0,
            ),
            galley,
            colour,
        );
    } else {
        text(
            painter,
            pos2(cell.left() + inset, cell.center().y),
            cell.width() - inset - 8.0,
            value,
            font,
            colour,
        );
    }
}

/// The 57 px band with its title; returns the band and the rest below it.
fn top_band(ui: &egui::Ui, area: Rect, title: &str) -> (Rect, Rect) {
    let band = Rect::from_min_size(area.min, vec2(area.width(), TOP_BAND));
    let painter = ui.painter();
    painter.rect_filled(band, 0.0, theme::BACKGROUND);
    hline(
        painter,
        band.left(),
        band.right(),
        band.bottom(),
        theme::RULE,
    );
    painter.text(
        pos2(band.left() + FIRST_COLUMN_INSET, band.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(16.0),
        theme::TEXT,
    );
    (
        band,
        Rect::from_min_max(pos2(area.left(), band.bottom()), area.max),
    )
}

/// How a boxed button reads.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Plain,
    /// The group's one solid button.
    Primary,
    /// What it does cannot be undone from here.
    Danger,
    /// A view that is on.
    Lit,
}

/// A boxed text button 30 px high. `primary` is the group's one solid button.
pub(crate) fn button(
    ui: &mut egui::Ui,
    rect: Rect,
    label: &str,
    primary: bool,
    enabled: bool,
) -> egui::Response {
    let tone = if primary { Tone::Primary } else { Tone::Plain };
    toned(ui, rect, label, tone, enabled)
}

pub(crate) fn toned(
    ui: &mut egui::Ui,
    rect: Rect,
    label: &str,
    tone: Tone,
    enabled: bool,
) -> egui::Response {
    let response = ui.interact(
        rect,
        ui.id()
            .with(("button", label, rect.min.x.to_bits(), rect.min.y.to_bits())),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| {
        if matches!(tone, Tone::Lit) {
            egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, true, label)
        } else {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label)
        }
    });
    let elided = if enabled {
        paint_button(ui.painter(), rect, label, tone, response.hovered())
    } else {
        let inks = (theme::SURFACE, theme::MUTED, theme::RULE);
        paint_box(ui.painter(), rect, label, inks)
    };
    if elided {
        response.on_hover_text(label)
    } else {
        response
    }
}

/// The look of a boxed button. Returns whether its name was cut.
pub(super) fn paint_button(
    painter: &egui::Painter,
    rect: Rect,
    label: &str,
    tone: Tone,
    hovered: bool,
) -> bool {
    let inks = match tone {
        Tone::Primary => (theme::ACCENT, theme::SURFACE, theme::ACCENT),
        Tone::Danger if hovered => (crate::ui_kit::WARNING_SOFT, theme::WARNING, theme::WARNING),
        Tone::Danger => (theme::SURFACE, theme::WARNING, theme::RULE),
        Tone::Lit => (theme::ACCENT_SOFT, theme::ACCENT_TEXT, theme::RULE),
        Tone::Plain if hovered => (theme::HOVER, theme::TEXT, theme::RULE),
        Tone::Plain => (theme::SURFACE, theme::TEXT, theme::RULE),
    };
    paint_box(painter, rect, label, inks)
}

/// A name in the middle of a box, set smaller before it is cut.
fn paint_box(
    painter: &egui::Painter,
    rect: Rect,
    label: &str,
    (fill, ink, edge): (Color32, Color32, Color32),
) -> bool {
    painter.rect(rect, 0.0, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    let width = (rect.width() - 8.).max(1.);
    let font = if painter
        .layout_no_wrap(label.to_owned(), FontId::proportional(12.), ink)
        .size()
        .x
        > width
    {
        10.5
    } else {
        12.
    };
    let mut job =
        egui::text::LayoutJob::simple(label.to_owned(), FontId::proportional(font), ink, width);
    job.halign = egui::Align::Center;
    job.wrap.max_rows = 1;
    let galley = painter.layout_job(job);
    let elided = galley.elided;
    let top = super::settings_rows::line_top(painter, rect, font);
    painter.galley(pos2(rect.center().x, top), galley, ink);
    elided
}

pub(super) fn button_width(ui: &egui::Ui, label: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(label.to_owned(), FontId::proportional(12.0), theme::TEXT)
        .size()
        .x
        + 24.0
}

/// A tool group: a framed row of unframed choices, the chosen one lit, split
/// by short rules. Returns the index clicked.
pub(super) fn tool_group(
    ui: &mut egui::Ui,
    origin: Pos2,
    labels: &[String],
    chosen: usize,
) -> (Rect, Option<usize>) {
    tool_group_padded(ui, origin, labels, chosen, 20.0)
}

/// How wide [`tool_group_padded`] draws these labels.
pub(super) fn tool_group_width(ui: &egui::Ui, labels: &[String], padding: f32) -> f32 {
    labels
        .iter()
        .map(|label| button_width(ui, label) - 24.0 + padding)
        .sum()
}

/// [`tool_group`] with `padding` around each label, for narrow columns.
pub(super) fn tool_group_padded(
    ui: &mut egui::Ui,
    origin: Pos2,
    labels: &[String],
    chosen: usize,
    padding: f32,
) -> (Rect, Option<usize>) {
    let widths: Vec<f32> = labels
        .iter()
        .map(|l| button_width(ui, l) - 24.0 + padding)
        .collect();
    let total: f32 = widths.iter().sum();
    let outer = Rect::from_min_size(origin, vec2(total, 30.0));
    let mut clicked = None;
    let mut x = outer.left();
    for (i, (label, w)) in labels.iter().zip(&widths).enumerate() {
        let r = Rect::from_min_size(pos2(x, outer.top()), vec2(*w, outer.height()));
        let response = ui.interact(
            r,
            ui.id().with(("tool", label, origin.x.to_bits(), i)),
            Sense::click(),
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::Button,
                ui.is_enabled(),
                i == chosen,
                label,
            )
        });
        let painter = ui.painter();
        let (fill, ink) = if i == chosen {
            (theme::PRESSED, theme::ACCENT_TEXT)
        } else if response.hovered() {
            (theme::HOVER, theme::TEXT)
        } else {
            (theme::SURFACE, theme::TEXT_SECONDARY)
        };
        painter.rect_filled(r, 0.0, fill);
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(11.5),
            ink,
        );
        if i > 0 {
            vline(
                painter,
                x + 0.5,
                r.top() + 8.0,
                r.bottom() - 8.0,
                theme::RULE,
            );
        }
        if response.clicked() {
            clicked = Some(i);
        }
        x += w;
    }
    ui.painter().rect_stroke(
        outer,
        0.0,
        Stroke::new(1.0, theme::RULE),
        StrokeKind::Inside,
    );
    (outer, clicked)
}

fn artist_name(artist: &AlbumArtist) -> String {
    match artist {
        AlbumArtist::Named(name) => name.clone(),
        AlbumArtist::Various => tr::library_various_artists(),
        AlbumArtist::Unknown => tr::library_unknown_artist(),
    }
}

fn song_artist(artist: &Name) -> String {
    artist
        .named()
        .map_or_else(tr::library_unknown_artist, str::to_owned)
}

fn album_title(album: &Album) -> String {
    album
        .title
        .named()
        .map_or_else(tr::library_unknown_album, str::to_owned)
}

/// A JOC object count does not distinguish a 5.1 core from a 7.1 core.
pub(crate) fn layout_text(format: &Format) -> String {
    if let Some(objects) = format.objects {
        let count = tr::shell_objects(i64::from(objects));
        return match &format.layout {
            Some(layout) => format!("{layout} · {count}"),
            None => count,
        };
    }
    if let Some(layout) = &format.layout {
        return layout.clone();
    }
    if let Some(order) = format.ambisonic_order {
        return format!("HOA {order}");
    }
    "—".to_owned()
}

impl CodecFilter {
    fn codec(self) -> Option<MediaCodec> {
        if let Self::Codec(codec) = self {
            Some(codec)
        } else {
            None
        }
    }
}

fn song_summary(catalog: &Catalog, songs: &[usize]) -> String {
    let total = songs
        .iter()
        .filter_map(|&i| catalog.songs[i].duration_ms())
        .sum();
    format!("{} · {}", tr::library_file_count(songs.len()), clock(total))
}

fn band_summary(ui: &egui::Ui, area: Rect, title: &str, facts: &str) {
    let x = area.left()
        + FIRST_COLUMN_INSET
        + ui.painter()
            .layout_no_wrap(title.into(), FontId::proportional(16.), theme::TEXT)
            .size()
            .x
        + 14.;
    if area.right() > x + 20. {
        let rect = area.with_min_x(x).with_max_x(area.right() - 8.);
        text(
            ui.painter(),
            rect.left_center(),
            rect.width(),
            facts,
            FontId::proportional(11.5),
            theme::LABEL,
        );
        ui.interact(rect, ui.id().with("library-summary"), Sense::hover())
            .on_hover_text(facts);
    }
}

/// Where a boxed button goes in its column: 10 pt from both lines.
pub(crate) fn inset(cell: Rect) -> Rect {
    Rect::from_center_size(cell.center(), vec2((cell.width() - 20.).max(1.), 30.))
}

fn segment(
    ui: &mut egui::Ui,
    slot: Rect,
    label: &str,
    active: bool,
    first: bool,
    last: bool,
) -> bool {
    let rect = Rect::from_center_size(slot.center(), vec2(slot.width(), 30.));
    let response = ui.interact(
        rect,
        ui.id().with((
            "library-option",
            rect.left().to_bits(),
            rect.top().to_bits(),
        )),
        Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), active, label)
    });
    let painter = ui.painter();
    let (bg, fg) = if active {
        (theme::ACCENT_SOFT, theme::ACCENT_TEXT)
    } else if response.hovered() || response.has_focus() {
        (theme::HOVER, theme::TEXT)
    } else {
        (theme::SURFACE, theme::TEXT_SECONDARY)
    };
    painter.rect_filled(rect, 0., bg);
    hline(
        painter,
        rect.left(),
        rect.right(),
        rect.top() + 1.,
        theme::RULE,
    );
    hline(
        painter,
        rect.left(),
        rect.right(),
        rect.bottom(),
        theme::RULE,
    );
    if first {
        vline(
            painter,
            rect.left() + 1.,
            rect.top(),
            rect.bottom(),
            theme::RULE,
        );
    }
    if last {
        vline(
            painter,
            rect.right(),
            rect.top(),
            rect.bottom(),
            theme::RULE,
        );
    } else {
        vline(
            painter,
            rect.right() + 0.5,
            rect.top() + 6.,
            rect.bottom() - 6.,
            theme::RULE,
        );
    }
    if active {
        painter.rect_filled(rect.with_min_y(rect.bottom() - 2.), 0., theme::ACCENT);
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.5),
        fg,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn playable(catalog: &Catalog, songs: &[usize]) -> Vec<MediaId> {
    songs
        .iter()
        .map(|&i| &catalog.songs[i].file)
        .filter(|file| !file.unavailable)
        .map(|file| file.media)
        .collect()
}

/// An album with the artist it is credited to. The favourites open it there.
fn credited<'a>(
    catalog: &'a Catalog,
    key: &str,
) -> Option<(&'a crate::library::catalog::Artist, &'a Album)> {
    let album = &catalog.albums[catalog.album(key)?];
    let owner = catalog.artist(album.artist.named()?)?;
    Some((owner, album))
}

fn play_tools(
    ui: &mut egui::Ui,
    slots: [Rect; 2],
    play_label: &str,
    catalog: &Catalog,
    songs: &[usize],
    requests: &mut Vec<Request>,
) {
    let enabled = songs.iter().any(|&i| !catalog.songs[i].file.unavailable);
    let shuffle = button(
        ui,
        inset(slots[0]),
        &tr::library_shuffle_play(),
        false,
        enabled,
    )
    .clicked();
    let play = button(ui, inset(slots[1]), play_label, true, enabled).clicked();
    if shuffle || play {
        let mut media = playable(catalog, songs);
        if shuffle {
            shuffle_in_place(&mut media);
        }
        requests.push(Request::Play(media, 0));
    }
}

/// The dark rule between a poster's cover and its credits. It lies on the
/// cover, and goes with it to the album's page.
fn credits_rule(painter: &egui::Painter, cover: Rect) {
    hline(
        painter,
        cover.left(),
        cover.right(),
        cover.bottom(),
        theme::INK,
    );
}

fn codec_name(codec: MediaCodec) -> &'static str {
    match codec {
        MediaCodec::Ac4 => "AC-4",
        MediaCodec::Eac3 => "E-AC-3",
        MediaCodec::Apac => "APAC",
    }
}

fn passes(filter: CodecFilter, codecs: impl IntoIterator<Item = MediaCodec>) -> bool {
    match filter {
        CodecFilter::All => true,
        CodecFilter::Demo => false,
        CodecFilter::Codec(wanted) => codecs.into_iter().any(|c| c == wanted),
    }
}

impl PlayerApp {
    pub(super) fn draw_page(&mut self, root: &mut egui::Ui) {
        let mut requests = Vec::new();
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::BACKGROUND))
            .show(root, |ui| {
                let area = ui.max_rect();
                let catalog = Arc::clone(&self.library.catalog);
                self.shell.pages.use_catalog(&catalog);
                match self.shell.page.clone() {
                    Page::Albums => self.albums_page(ui, area, &catalog, &mut requests),
                    Page::Album(key) => self.album_page(ui, area, &catalog, &key, &mut requests),
                    Page::Songs => self.songs_page(ui, area, &catalog, &mut requests),
                    Page::Artists | Page::Artist(_) => {
                        self.artists_page(ui, area, &catalog, &mut requests);
                    }
                    Page::Search => self.search_page(ui, area, &catalog, &mut requests),
                    Page::Playlists => self.playlists_page(ui, area),
                    Page::Favourites => self.favourites_page(ui, area, &catalog, &mut requests),
                    Page::Settings => self.settings_page(ui, area),
                    Page::Stage => {}
                }
            });
        let now = root.input(|i| i.time);
        if root.input(|i| i.pointer.any_click() || i.key_pressed(egui::Key::Escape)) {
            self.shell.pages.pending_open = None;
        }
        for request in requests {
            match request {
                Request::Open(page) => {
                    let delay = root
                        .ctx()
                        .options(|o| o.input_options.max_double_click_delay);
                    let flies = matches!(&page, Page::Album(key)
                        if self.cover_flies(root.ctx(), key)
                            && (self.shell.page != Page::Favourites
                                || credited(&self.library.catalog, key).is_none()));
                    self.shell.pages.pending_open = Some(Pending {
                        page,
                        due: now + if flies { HOLD } else { delay },
                        until: now + delay,
                        at: root.input(|i| i.pointer.interact_pos()).unwrap_or_default(),
                    });
                }
                Request::Edit(dialog) => self.shell.pages.edit = Some(dialog),
                Request::Playlist(action) => self.handle_playlist_action(action),
                Request::Back => self.shell.go_back(),
                Request::Play(media, start) => self.play_now(media, start),
                Request::Demo => {
                    self.activate_demo(true);
                    self.shell.enter_stage();
                }
                Request::AddFolder => self.choose_folder(),
                Request::AddFiles => {
                    if let Some(id) = self.library.desired_browse {
                        self.switch_playlist(id);
                    }
                    self.shell.open(Page::Playlists);
                    self.choose_sources();
                }
                Request::OpenFolder(path) => self.library.open_containing_folder(path),
                Request::Mutate(mutation) => self.library.mutate(mutation),
            }
        }
        self.file_dialog(root.ctx());
        if let Some(dialog) = &mut self.shell.pages.edit {
            match dialog.show(root.ctx()) {
                Outcome::Open => {}
                Outcome::Cancel => self.shell.pages.edit = None,
                Outcome::Save(mutation) => {
                    self.library.mutate(mutation);
                    self.shell.pages.edit = None;
                }
            }
        }
        // A page key or rail action takes priority even on the pass when
        // the album's hold expires. Keep the last drawn page in history.
        if self.shell.turn_requested() {
            self.shell.pages.pending_open = None;
            self.shell.pages.opened = None;
        } else {
            self.open_pending(root, now);
            self.second_click(root, now);
        }
    }

    fn open_pending(&mut self, root: &egui::Ui, now: f64) {
        let Some(pending) = self.shell.pages.pending_open.take() else {
            return;
        };
        let soon = pending.due < pending.until;
        // A press during the hold may be the second of a double-click.
        let pressed = soon && root.input(|i| i.pointer.primary_down());
        if now < pending.due || pressed {
            root.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(
                    (pending.due - now).max(0.),
                ));
            self.shell.pages.pending_open = Some(pending);
            return;
        }
        let catalog = Arc::clone(&self.library.catalog);
        let owner = match &pending.page {
            Page::Album(key) if self.shell.page == Page::Favourites => credited(&catalog, key),
            _ => None,
        };
        if let Some((owner, album)) = owner {
            self.shell.pages.artists.choose(owner, Some(album));
            self.shell.push(Page::Artist(owner.name.clone()));
        } else {
            if soon {
                self.shell.pages.opened = Some(Opened {
                    page: pending.page.clone(),
                    until: pending.until,
                    at: pending.at,
                    back: false,
                });
            }
            self.shell.push(pending.page);
        }
        root.ctx().request_repaint();
    }

    /// A second primary press starts the return trip while we wait for the
    /// release. Only a completed double-click commits it and plays the album.
    fn second_click(&mut self, root: &egui::Ui, now: f64) {
        let Some(mut opened) = self.shell.pages.opened.take() else {
            return;
        };
        let here = self.shell.page == opened.page;
        if !opened.back && (!here || now >= opened.until) {
            return;
        }
        let reach = root.ctx().options(|o| o.input_options.max_click_dist);
        let place = Rect::from_center_size(opened.at, egui::Vec2::splat(2. * reach));
        let cover = root
            .interact(place, egui::Id::new("second-click"), Sense::CLICK)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let pressed = cover.is_pointer_button_down_on()
            && root.input(|i| {
                i.focused && i.pointer.primary_down() && i.pointer.could_any_button_be_click()
            });
        if (pressed || cover.clicked_by(egui::PointerButton::Primary)) && here {
            self.shell.go_back();
            opened.back = true;
        }
        if cover.double_clicked() {
            let catalog = &self.library.catalog;
            if let Page::Album(key) = &opened.page
                && let Some(index) = catalog.album(key)
            {
                self.play_now(playable(catalog, &catalog.albums[index].songs), 0);
            }
        } else if opened.back && !pressed {
            // A drag, a cancelled press or a late release leaves the first
            // click in effect. Restore the single detail entry we just popped.
            self.shell.push(opened.page);
        } else if pressed || now < opened.until {
            if now < opened.until {
                root.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(opened.until - now));
            }
            self.shell.pages.opened = Some(opened);
        }
    }

    /// The media row playback is on, for lighting its row.
    fn playing_media(&self) -> Option<MediaId> {
        (!self.demo)
            .then(|| self.cursor.as_ref().map(|c| c.entry.media))
            .flatten()
    }

    /// The catalog song playback is on.
    pub(super) fn playing_song(&self) -> Option<usize> {
        let media = self.playing_media()?;
        self.library.catalog.song_for(media)
    }

    fn albums_page(
        &mut self,
        ui: &mut egui::Ui,
        area: Rect,
        catalog: &Arc<Catalog>,
        requests: &mut Vec<Request>,
    ) {
        let (band, body) = top_band(ui, area, &tr::nav_albums());
        // Codec filter: every codec with its count, and the demo.
        let count = |codec| {
            catalog
                .albums
                .iter()
                .filter(|a| a.codecs.contains(&codec))
                .count()
        };
        let filters = [
            (
                CodecFilter::All,
                tr::library_filter_all(catalog.albums.len() + 1),
            ),
            (
                CodecFilter::Codec(MediaCodec::Ac4),
                format!("AC-4 {}", count(MediaCodec::Ac4)),
            ),
            (
                CodecFilter::Codec(MediaCodec::Eac3),
                format!("E-AC-3 {}", count(MediaCodec::Eac3)),
            ),
            (
                CodecFilter::Codec(MediaCodec::Apac),
                format!("APAC {}", count(MediaCodec::Apac)),
            ),
            (CodecFilter::Demo, tr::library_filter_demo()),
        ];
        let labels: Vec<String> = filters.iter().map(|(_, l)| l.clone()).collect();
        let chosen = filters
            .iter()
            .position(|(f, _)| *f == self.shell.pages.codec)
            .unwrap_or(0);
        let left = band.left() + 120.0;
        let (group, clicked) = tool_group(ui, pos2(left, band.center().y - 15.0), &labels, chosen);
        if let Some(i) = clicked {
            self.shell.pages.codec = filters[i].0;
        }
        let views = [tr::library_view_posters(), tr::library_view_list()];
        let (views_rect, clicked) = tool_group(
            ui,
            pos2(group.right() + 12.0, group.top()),
            &views,
            usize::from(self.shell.pages.list_view),
        );
        if let Some(i) = clicked {
            self.shell.pages.list_view = i == 1;
        }
        let add = tr::playlist_add_folder();
        let add_rect = Rect::from_min_size(
            pos2(band.right() - 16.0 - button_width(ui, &add), group.top()),
            vec2(button_width(ui, &add), 30.0),
        );
        if add_rect.left() > views_rect.right() + 8.0
            && button(ui, add_rect, &add, false, true).clicked()
        {
            requests.push(Request::AddFolder);
        }
        if catalog.albums.is_empty() && self.shell.pages.codec != CodecFilter::Demo {
            self.first_run(ui, body, requests);
            return;
        }
        let filter = self.shell.pages.codec;
        let albums: Vec<usize> = (0..catalog.albums.len())
            .filter(|&a| passes(filter, catalog.albums[a].codecs.iter().copied()))
            .collect();
        let demo = matches!(filter, CodecFilter::All | CodecFilter::Demo);
        if self.shell.pages.list_view {
            self.album_table(ui, body, catalog, &albums, demo, requests);
        } else {
            self.poster_wall(ui, body, catalog, &albums, demo, requests);
        }
    }

    /// The empty library: what to do first.
    fn first_run(&mut self, ui: &mut egui::Ui, body: Rect, requests: &mut Vec<Request>) {
        let painter = ui.painter();
        let center = body.center();
        painter.text(
            center - vec2(0.0, 48.0),
            Align2::CENTER_CENTER,
            tr::library_empty_title(),
            FontId::proportional(16.0),
            theme::TEXT,
        );
        painter.text(
            center - vec2(0.0, 22.0),
            Align2::CENTER_CENTER,
            tr::library_empty_body(),
            FontId::proportional(12.0),
            theme::TEXT_SECONDARY,
        );
        let labels = [
            tr::playlist_add_folder(),
            tr::playlist_add_files(),
            tr::library_play_demo(),
        ];
        let widths: Vec<f32> = labels.iter().map(|l| button_width(ui, l)).collect();
        let total = widths.iter().sum::<f32>() + 16.0;
        let mut x = center.x - total / 2.0;
        for (i, (label, w)) in labels.iter().zip(widths).enumerate() {
            let rect = Rect::from_min_size(pos2(x, center.y + 4.0), vec2(w, 30.0));
            if button(ui, rect, label, i == 0, i < 2 || cfg!(feature = "decode")).clicked() {
                requests.push(
                    [Request::AddFolder, Request::AddFiles, Request::Demo]
                        .into_iter()
                        .nth(i)
                        .unwrap_or(Request::AddFolder),
                );
            }
            x += w + 8.0;
        }
    }

    /// Keep the four-cell row pitch when the window or the queue changes width.
    /// The demo occupies the first slot and uses the same credits layout.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "column counts are small and derived from a finite width"
    )]
    fn poster_wall(
        &mut self,
        ui: &mut egui::Ui,
        body: Rect,
        catalog: &Arc<Catalog>,
        albums: &[usize],
        demo: bool,
        requests: &mut Vec<Request>,
    ) {
        use egui::emath::GuiRounding as _;

        let tiles = albums.len() + usize::from(demo);
        let columns =
            (((body.width() + POSTER_GAP) / (POSTER_SIDE + POSTER_GAP)).round() as usize).max(1);
        let pitch = (body.width() + POSTER_GAP) / columns as f32;
        // Share surplus width evenly. When a column is narrower than the
        // target square the credits take up the freed vertical space.
        let side = (pitch - POSTER_GAP).floor().min(POSTER_SIDE);
        let inset = (pitch - POSTER_GAP - side) / 2.0;
        let scale = ui.pixels_per_point();
        let top_adjust = grid::scroll_origin_adjustment(ui, body.top());
        let rows = tiles.div_ceil(columns);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
        child.set_clip_rect(ui.clip_rect().intersect(body));
        child.spacing_mut().item_spacing = vec2(0.0, POSTER_GAP);
        let playing = self.playing_media();
        let mut posters = 0;
        egui::ScrollArea::vertical()
            .id_salt("poster-wall")
            .auto_shrink([false, false])
            .show_rows(&mut child, POSTER_HEIGHT, rows, |ui, range| {
                for row in range {
                    let (line, _) =
                        ui.allocate_exact_size(vec2(body.width(), POSTER_HEIGHT), Sense::hover());
                    for column in 0..columns {
                        let index = row * columns + column;
                        if index >= tiles {
                            break;
                        }
                        let left = (body.left() + inset + column as f32 * pitch)
                            .round_to_pixels(scale)
                            .round_ui();
                        let tile = Rect::from_min_size(
                            pos2(left, line.top() + top_adjust),
                            vec2(side, POSTER_HEIGHT),
                        );
                        if demo && index == 0 {
                            self.demo_tile(ui, tile, requests);
                        } else {
                            let album = albums[index - usize::from(demo)];
                            self.album_tile(ui, tile, catalog, album, playing, requests);
                        }
                    }
                }
                posters = passage::here(ui.ctx());
            });
        self.passage.parts.veil = posters..passage::here(ui.ctx());
    }

    fn demo_tile(&mut self, ui: &mut egui::Ui, tile: Rect, requests: &mut Vec<Request>) {
        let cover = Rect::from_min_size(tile.min, vec2(tile.width(), tile.width()));
        let response = ui.interact(tile, ui.id().with("demo-tile"), Sense::click());
        let painter = ui.painter();
        painter.rect_filled(
            cover,
            0.0,
            if response.hovered() {
                theme::HOVER
            } else {
                theme::STAGE
            },
        );
        paint_icon(painter, cover.center(), Icon::Stage, theme::ACCENT);
        credits_rule(painter, cover);
        let band = Rect::from_min_max(pos2(tile.left(), cover.bottom()), tile.max);
        self.paint_band(
            ui,
            band,
            &tr::library_filter_demo(),
            &tr::shell_demo_badge(),
            &tr::shell_demo_artist(),
            &tr::library_demo_tag(),
            self.demo,
        );
        if response.clicked() && cfg!(feature = "decode") {
            requests.push(Request::Demo);
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "one tile, drawn from its catalog entry"
    )]
    fn album_tile(
        &mut self,
        ui: &mut egui::Ui,
        tile: Rect,
        catalog: &Catalog,
        index: usize,
        playing: Option<MediaId>,
        requests: &mut Vec<Request>,
    ) {
        let album = &catalog.albums[index];
        let cover = Rect::from_min_size(tile.min, vec2(tile.width(), tile.width()));
        let start = passage::here(ui.ctx());
        let response = ui
            .interact(
                tile,
                ui.id().with(("album-tile", &album.key)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let texture = album.cover.as_deref().and_then(|key| {
            self.covers
                .get(ui.ctx(), key, crate::library::COVER_SIZES[1])
        });
        let painter = ui.painter();
        if let Some(texture) = texture {
            painter.image(
                texture.id(),
                cover,
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            painter.rect_filled(cover, 0.0, theme::STAGE);
            paint_icon(painter, cover.center(), Icon::Albums, theme::LABEL);
        }
        let end = passage::here(ui.ctx());
        if response.hovered() {
            painter.rect_stroke(
                cover,
                0.0,
                Stroke::new(2.0, theme::ACCENT),
                StrokeKind::Inside,
            );
        }
        credits_rule(painter, cover);
        let cover = passage::Cover {
            at: cover,
            picture: start..end,
            trim: end..passage::here(ui.ctx()),
        };
        let band = tile.with_min_y(cover.at.bottom());
        self.passage
            .parts
            .cover(&album.key, cover, painter.clip_rect());
        let badge = match album.codecs.len() {
            0 => String::new(),
            1 => codec_name(album.codecs[0]).to_owned(),
            n => format!("{} +{}", codec_name(album.codecs[0]), n - 1),
        };
        let year = album.year.map(|y| y.to_string()).unwrap_or_default();
        let is_playing = playing
            .and_then(|m| catalog.song_for(m))
            .is_some_and(|s| catalog.songs[s].album == index);
        self.paint_band(
            ui,
            band,
            &album_title(album),
            &badge,
            &artist_name(&album.artist),
            &year,
            is_playing,
        );
        if response.clicked() {
            requests.push(self.shell.pages.detail_click(
                Page::Album(album.key.clone()),
                response.double_clicked(),
                catalog,
                &album.songs,
            ));
        }
    }

    /// The band under a poster, below its [`credits_rule`]: title and badge,
    /// then artist and the right-hand note.
    #[allow(clippy::too_many_arguments, reason = "the band's four texts")]
    fn paint_band(
        &self,
        ui: &egui::Ui,
        band: Rect,
        title: &str,
        badge: &str,
        artist: &str,
        note: &str,
        playing: bool,
    ) {
        let painter = ui.painter();
        painter.rect_filled(
            band,
            0.0,
            if playing {
                theme::PRESSED
            } else {
                theme::SURFACE
            },
        );
        let top = band.center().y - 9.0;
        let bottom = band.center().y + 9.0;
        let badge_width = if badge.is_empty() {
            0.0
        } else {
            let galley = painter.layout_no_wrap(
                badge.to_owned(),
                FontId::proportional(10.0),
                theme::ACCENT_TEXT,
            );
            let rect = Align2::RIGHT_CENTER.anchor_size(
                pos2(band.right() - 6.0, top),
                galley.size() + vec2(8.0, 3.0),
            );
            painter.rect_filled(rect, 0.0, theme::ACCENT_SOFT);
            painter.galley(rect.min + vec2(4.0, 1.5), galley, theme::ACCENT_TEXT);
            rect.width() + 6.0
        };
        text(
            painter,
            pos2(band.left() + 8.0, top),
            band.width() - 20.0 - badge_width,
            title,
            FontId::proportional(12.5),
            if playing {
                theme::ACCENT_TEXT
            } else {
                theme::TEXT
            },
        );
        let note_width = painter
            .layout_no_wrap(note.to_owned(), FontId::proportional(10.5), theme::LABEL)
            .size()
            .x;
        painter.text(
            pos2(band.right() - 6.0, bottom),
            Align2::RIGHT_CENTER,
            note,
            FontId::proportional(10.5),
            theme::LABEL,
        );
        text(
            painter,
            pos2(band.left() + 8.0, bottom),
            band.width() - 24.0 - note_width,
            artist,
            FontId::proportional(11.0),
            theme::TEXT_SECONDARY,
        );
    }

    fn album_table(
        &mut self,
        ui: &mut egui::Ui,
        body: Rect,
        catalog: &Arc<Catalog>,
        albums: &[usize],
        demo: bool,
        requests: &mut Vec<Request>,
    ) {
        let album_at = |row: usize| {
            row.checked_sub(usize::from(demo))
                .map(|i| &catalog.albums[albums[i]])
        };
        let tracks = Tracks::new(body);
        let [version, layout, duration] = tracks.tail(body);
        let columns = [
            flex(tr::library_column_album()),
            col(tr::library_column_artist(), tracks.controls(body).width()),
            col(tr::library_column_codecs(), version.width()),
            right(tr::library_column_year(), layout.width() / 2.),
            right(tr::library_column_songs(), layout.width() / 2.),
            right(tr::library_column_duration(), duration.width()),
        ];
        let ctx = ui.ctx().clone();
        let saved = self.shell.page == Page::Favourites;
        let events = table(
            ui,
            body,
            if saved {
                "favourite-album-table"
            } else {
                "album-table"
            },
            &columns,
            albums.len() + usize::from(demo),
            (demo && self.demo).then_some(0),
            TableKind::Albums,
            |painter, i, cells, _, response| {
                let values = if let Some(album) = album_at(i) {
                    let codecs: Vec<&str> = album.codecs.iter().map(|&c| codec_name(c)).collect();
                    [
                        album_title(album),
                        artist_name(&album.artist),
                        codecs.join(" / "),
                        album.year.map_or_else(|| "—".into(), |y| y.to_string()),
                        album.songs.len().to_string(),
                        clock(album.duration_ms),
                    ]
                } else {
                    [
                        tr::shell_demo_title(),
                        tr::shell_demo_artist(),
                        tr::shell_demo_badge(),
                        "—".into(),
                        "1".into(),
                        "—".into(),
                    ]
                };
                for (c, (cell, value)) in cells.iter().zip(values).enumerate() {
                    let colour = if c == 0 {
                        theme::TEXT
                    } else if c == 2 {
                        theme::ACCENT_TEXT
                    } else {
                        theme::TEXT_SECONDARY
                    };
                    let mut rect = *cell;
                    if c == 0
                        && let Some(album) = album_at(i)
                    {
                        let cover = Rect::from_center_size(
                            pos2(cell.left() + FIRST_COLUMN_INSET + 14., cell.center().y),
                            vec2(28., 28.),
                        );
                        self.album_cover(&ctx, painter, cover, album);
                        rect = rect.with_min_x(cover.right());
                    }
                    if !columns[c].right && album_at(i).is_some() {
                        search::cell(painter, response, rect, &value, colour, "");
                        continue;
                    }
                    cell_text(
                        painter,
                        rect,
                        c == 0 && album_at(i).is_none(),
                        columns[c].right,
                        &value,
                        colour,
                        c >= 3,
                    );
                }
            },
        );
        for event in events.into_iter().filter(|e| !e.secondary) {
            if let Some(album) = album_at(event.row) {
                requests.push(self.shell.pages.detail_click(
                    Page::Album(album.key.clone()),
                    event.double,
                    catalog,
                    &album.songs,
                ));
            } else if cfg!(feature = "decode") {
                requests.push(Request::Demo);
            }
        }
    }

    fn album_page(
        &mut self,
        ui: &mut egui::Ui,
        area: Rect,
        catalog: &Arc<Catalog>,
        key: &str,
        requests: &mut Vec<Request>,
    ) {
        let Some(index) = catalog.album(key) else {
            // The catalog was rebuilt and this album's members changed.
            let (_, body) = top_band(ui, area, &tr::nav_albums());
            self.not_found(ui, body, requests);
            return;
        };
        let album = &catalog.albums[index];
        let filter = self
            .shell
            .pages
            .album_codec
            .as_ref()
            .filter(|(k, c)| k == key && album.codecs.len() > 1 && album.codecs.contains(c))
            .map(|(_, codec)| *codec);
        let songs = album
            .songs
            .iter()
            .copied()
            .filter(|&s| filter.is_none_or(|c| catalog.songs[s].format.codec == c))
            .collect::<Vec<_>>();
        let (band, body) = top_band(ui, area, "");
        if icon_button(
            ui,
            Rect::from_min_size(
                pos2(band.left() + 14.0, band.center().y - 15.0),
                vec2(30.0, 30.0),
            ),
            Icon::Back,
            true,
            false,
            false,
            &tr::library_back(),
        )
        .clicked()
        {
            requests.push(Request::Back);
        }
        let painter = ui.painter();
        painter.text(
            pos2(band.left() + 56.0, band.center().y),
            Align2::LEFT_CENTER,
            tr::library_album_position(index + 1, catalog.albums.len()),
            FontId::proportional(12.0),
            theme::LABEL,
        );
        let show = tr::playlist_open_folder();
        let show_rect = Rect::from_min_size(
            pos2(
                band.right() - 16.0 - button_width(ui, &show),
                band.center().y - 15.0,
            ),
            vec2(button_width(ui, &show), 30.0),
        );
        if button(ui, show_rect, &show, false, !songs.is_empty()).clicked() {
            let target = songs
                .iter()
                .copied()
                .map(|s| &catalog.songs[s].file)
                .min_by_key(|file| {
                    (
                        !self.shell.pages.selection.ids.contains(&file.media),
                        file.unavailable,
                    )
                })
                .unwrap();
            requests.push(Request::OpenFolder(target.path.clone()));
        }
        let edit = tr::edit_info();
        let edit_rect = Rect::from_min_size(
            pos2(
                show_rect.left() - 8.0 - button_width(ui, &edit),
                show_rect.top(),
            ),
            vec2(button_width(ui, &edit), 30.0),
        );
        if button(ui, edit_rect, &edit, false, true).clicked() {
            self.shell.pages.edit = Some(EditDialog::album(catalog, index));
        }

        let add = tr::library_add_to_playlist();
        let width = button_width(ui, &add);
        let add_rect = Rect::from_min_size(
            pos2(edit_rect.left() - width - 8., edit_rect.top()),
            vec2(width, 30.),
        );
        let add_button = button(ui, add_rect, &add, false, !songs.is_empty());
        menu::show(&add_button, |ui| {
            let queued = files::play_next_item(ui, playable(catalog, &songs));
            requests.extend(queued.map(Request::Playlist));
            menu::rule(ui);
            if let Some(action) =
                files::destinations(ui, &self.library.summaries, None, false, || {
                    songs.iter().map(|&s| catalog.songs[s].file.media).collect()
                })
            {
                requests.push(Request::Playlist(action));
            }
        });
        // The head: the cover cell, then the name, the facts table and actions.
        let head = Rect::from_min_size(body.min, vec2(body.width(), 3. * CELL));
        let cover = Rect::from_min_size(head.min, vec2(3. * CELL - 1., 3. * CELL - 1.));
        let painter = ui.painter();
        hline(
            painter,
            head.left(),
            head.right(),
            head.bottom(),
            theme::RULE,
        );
        vline(
            painter,
            cover.right() + 1.0,
            head.top(),
            head.bottom(),
            theme::RULE,
        );
        self.album_cover(ui.ctx(), ui.painter(), cover, album);
        let info = Rect::from_min_max(pos2(cover.right() + 1.0, head.top()), head.max);
        let painter = ui.painter();
        text(
            painter,
            pos2(info.left() + FIRST_COLUMN_INSET, info.top() + 28.0),
            info.width() - 40.0,
            &album_title(album),
            FontId::proportional(18.0),
            if album.title_from == Origin::Tag {
                theme::TEXT
            } else {
                theme::TEXT_SECONDARY
            },
        );
        let facts = Rect::from_min_max(
            pos2(info.left(), info.top() + 52.0),
            pos2(info.right(), info.top() + 52.0 + 2.0 * 30.0),
        );
        let fact_columns = [
            (
                tr::library_column_artist(),
                artist_name(&album.artist),
                album.artist_from == Origin::Tag,
            ),
            (
                tr::library_column_year(),
                album.year.map_or_else(|| "—".into(), |y| y.to_string()),
                true,
            ),
            (
                tr::library_column_genre(),
                album.genre.clone().unwrap_or_else(|| "—".into()),
                true,
            ),
            (tr::library_column_files(), songs.len().to_string(), true),
            (
                tr::library_column_duration(),
                clock(
                    songs
                        .iter()
                        .filter_map(|&s| catalog.songs[s].duration_ms())
                        .sum(),
                ),
                true,
            ),
        ];
        // Continue the file table's three technical columns through the album facts.
        let tracks = Tracks::new(area);
        let [genre, count, duration] = tracks.tail(facts);
        let widths = [
            genre.left() - facts.left() - 88.,
            88.,
            genre.width(),
            count.width(),
            duration.width(),
        ];
        hline(
            painter,
            facts.left(),
            facts.right(),
            facts.top() + 1.0,
            theme::RULE_SOFT,
        );
        hline(
            painter,
            facts.left(),
            facts.right(),
            facts.top() + 30.0,
            theme::RULE_SOFT,
        );
        hline(
            painter,
            facts.left(),
            facts.right(),
            facts.bottom(),
            theme::RULE_SOFT,
        );
        painter.rect_filled(
            Rect::from_min_max(
                pos2(facts.left(), facts.top() + 1.0),
                pos2(facts.right(), facts.top() + 29.0),
            ),
            0.0,
            theme::SIDE,
        );
        let mut x = facts.left();
        for (i, ((label, value, tagged), width)) in fact_columns.iter().zip(widths).enumerate() {
            let cell = |top: f32| Rect::from_min_size(pos2(x, top), vec2(width, 29.0));
            cell_text(
                painter,
                cell(facts.top() + 1.0),
                i == 0,
                i == 4,
                label,
                theme::LABEL,
                false,
            );
            cell_text(
                painter,
                cell(facts.top() + 30.0),
                i == 0,
                i == 4,
                value,
                if *tagged {
                    theme::TEXT
                } else {
                    theme::TEXT_SECONDARY
                },
                matches!(i, 1 | 3 | 4),
            );
            if i > 0 {
                vline(
                    painter,
                    x + 0.5,
                    facts.top(),
                    facts.bottom(),
                    theme::RULE_SOFT,
                );
            }
            x += width;
        }
        // Actions: play, shuffle play, and what is worth knowing.
        let y = facts.bottom() + 16.0;
        let play = tr::transport_play();
        let play_rect = Rect::from_min_size(
            pos2(info.left() + FIRST_COLUMN_INSET, y),
            vec2(button_width(ui, &play).max(80.0), 30.0),
        );
        let enabled = songs.iter().any(|&i| !catalog.songs[i].file.unavailable);
        if button(ui, play_rect, &play, true, enabled).clicked() {
            requests.push(Request::Play(playable(catalog, &songs), 0));
        }
        let shuffle = tr::library_shuffle_play();
        let shuffle_rect = Rect::from_min_size(
            pos2(play_rect.right() + 8.0, y),
            vec2(button_width(ui, &shuffle), 30.0),
        );
        if button(ui, shuffle_rect, &shuffle, false, enabled).clicked() {
            let mut order = playable(catalog, &songs);
            shuffle_in_place(&mut order);
            requests.push(Request::Play(order, 0));
        }
        if let Some(on) = favourite_button(
            ui,
            pos2(shuffle_rect.right() + 8.0, y),
            album.favourite,
            album.songs.iter().all(|&s| catalog.songs[s].identified()),
        ) {
            requests.push(Request::Mutate(Mutation::FavouriteAlbum {
                content_ids: album
                    .songs
                    .iter()
                    .flat_map(|&s| catalog.songs[s].content_ids().map(str::to_owned))
                    .collect(),
                on,
            }));
        }
        if album.codecs.len() > 1 {
            let strip = Rect::from_min_max(
                pos2(tracks.version + 10., y),
                pos2(info.right() - 10., y + 30.),
            );
            for (i, codec) in std::iter::once(None)
                .chain(album.codecs.iter().copied().map(Some))
                .enumerate()
            {
                let slot = super::settings_rows::part(strip, i, album.codecs.len() + 1);
                let label =
                    codec.map_or_else(tr::library_filter_all_plain, |c| codec_name(c).to_owned());
                if segment(
                    ui,
                    slot,
                    &label,
                    filter == codec,
                    i == 0,
                    i == album.codecs.len(),
                ) {
                    self.shell.pages.album_codec = codec.map(|c| (key.to_owned(), c));
                    self.shell.pages.selection.clear();
                    ui.ctx().request_repaint();
                }
            }
        }

        let rest = Rect::from_min_max(pos2(body.left(), head.bottom()), body.max);
        self.song_table(
            ui,
            rest,
            catalog,
            &songs,
            false,
            &format!("album-{key}-{filter:?}"),
            requests,
        );
    }

    fn not_found(&mut self, ui: &mut egui::Ui, body: Rect, requests: &mut Vec<Request>) {
        ui.painter().text(
            body.center() - vec2(0.0, 20.0),
            Align2::CENTER_CENTER,
            tr::library_not_found(),
            FontId::proportional(13.0),
            theme::TEXT_SECONDARY,
        );
        let label = tr::library_back();
        let rect = Rect::from_center_size(
            body.center() + vec2(0.0, 16.0),
            vec2(button_width(ui, &label), 30.0),
        );
        if button(ui, rect, &label, false, true).clicked() {
            requests.push(Request::Back);
        }
    }

    /// The cover of an album that is a thing of its own on this page. It flies
    /// from here to the album's page and back.
    fn album_cover(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        rect: Rect,
        album: &Album,
    ) {
        let start = passage::here(ctx);
        self.library_cover(ctx, painter, rect, album);
        let end = passage::here(ctx);
        let cover = passage::Cover {
            at: rect,
            picture: start..end,
            trim: end..end,
        };
        self.passage
            .parts
            .cover(&album.key, cover, painter.clip_rect());
    }

    fn library_cover(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        rect: Rect,
        album: &Album,
    ) {
        if let Some(texture) = album.cover.as_deref().and_then(|key| {
            self.covers.get(
                ctx,
                key,
                crate::library::COVER_SIZES[usize::from(rect.width() > 64.)],
            )
        }) {
            painter.image(
                texture.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        } else {
            painter.rect_filled(rect, 0., theme::STAGE);
            paint_icon(painter, rect.center(), Icon::Albums, theme::LABEL);
        }
    }

    /// The song table shared by an album, the songs page, an artist and
    /// search. The same file order drives selection, playback and transfers.
    #[allow(clippy::too_many_arguments, reason = "one table, several pages")]
    fn song_table(
        &mut self,
        ui: &mut egui::Ui,
        body: Rect,
        catalog: &Arc<Catalog>,
        songs: &[usize],
        wide: bool,
        id: &str,
        requests: &mut Vec<Request>,
    ) {
        let tracks = Tracks::new(ui.max_rect());
        let [version, layout, duration] = tracks.tail(body);
        let mut columns = vec![
            right(tr::library_column_number(), library_grid::NUMBER_WIDTH),
            flex(tr::library_column_title()),
        ];
        let artist = wide
            && tracks.show_artist(body)
            && !matches!(self.shell.page, Page::Artists | Page::Artist(_))
            && !(self.shell.page == Page::Favourites
                && self.shell.pages.favourites == FavouritesTab::Artists);
        let album = wide && tracks.show_album(body);
        if artist {
            columns.push(col(
                tr::library_column_artist(),
                tracks.centre - tracks.control_left,
            ));
        }
        if album {
            columns.push(col(
                tr::library_column_album(),
                tracks.version - tracks.centre,
            ));
        }
        let version_column = columns.len();
        columns.push(col(tr::library_column_codec(), version.width()));
        columns.push(col(tr::library_column_layout(), layout.width()));
        columns.push(right(tr::library_column_duration(), duration.width()));
        if matches!(self.shell.page, Page::Songs | Page::Search)
            || (self.shell.page == Page::Favourites
                && self.shell.pages.favourites == FavouritesTab::Songs)
        {
            self.shell
                .pages
                .sort_headers(ui, body, &mut columns, artist, album);
        }
        let mut selection = std::mem::take(&mut self.shell.pages.selection);
        selection.prepare(id, catalog, songs);
        let query = (self.shell.page == Page::Search)
            .then(|| self.shell.pages.found.clone())
            .flatten();
        let query = query.as_ref().map_or("", |f| f.query.as_str());
        let lit = self
            .playing_media()
            .and_then(|m| catalog.song_for(m))
            .and_then(|s| songs.iter().position(|&i| i == s));
        let mut body = body;
        if !selection.ids.is_empty() {
            let bar = body.with_min_y(body.bottom() - grid::HEADER);
            files::info_bar(ui, bar, tracks, &mut selection, catalog);
            body = body.with_max_y(bar.top());
        }
        let mut focused = false;
        let keyboard = !menu::has_keys(ui.ctx()) && ui.memory(|m| m.top_modal_layer().is_none());
        let ctx = ui.ctx().clone();
        let events = table(
            ui,
            body,
            id,
            &columns,
            songs.len(),
            lit,
            TableKind::Files { covers: wide },
            |painter, i, cells, row, response| {
                let song = &catalog.songs[songs[i]];
                let is_playing = lit == Some(i);
                focused |= response.has_focus();
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::Button,
                        true,
                        selection.ids.contains(&song.file.media),
                        format!(
                            "{}   {}",
                            song.title,
                            song.file
                                .path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                        ),
                    )
                });
                if response.secondary_clicked() && !selection.ids.contains(&song.file.media) {
                    selection.select(catalog, songs, i, egui::Modifiers::NONE);
                }
                if response.clicked() || response.secondary_clicked() {
                    response.request_focus();
                }
                menu::context(response, |ui| {
                    let chosen = selection.ordered(catalog, songs);
                    files::menu(ui, catalog, &chosen, &self.library.summaries, requests);
                });
                if selection.ids.contains(&song.file.media) {
                    painter.rect_filled(row.shrink2(vec2(0.0, 0.5)), 0.0, theme::ACCENT_SOFT);
                    if is_playing {
                        painter.rect_filled(row.with_max_x(row.left() + 3.), 0., theme::ACCENT);
                    }
                }
                // Number: the track number, never the row's position.
                if is_playing {
                    paint_level(painter, cells[0]);
                } else {
                    let number = match (song.disc, song.track) {
                        (Some(d), Some(t)) if d > 1 => format!("{d}-{t}"),
                        (_, Some(t)) => t.to_string(),
                        _ => "—".into(),
                    };
                    cell_text(painter, cells[0], false, true, &number, theme::LABEL, true);
                }
                let title_colour = if song.file.unavailable {
                    theme::WARNING
                } else if is_playing {
                    theme::ACCENT_TEXT
                } else if song.title_from == Origin::Tag {
                    theme::TEXT
                } else {
                    theme::TEXT_SECONDARY
                };
                let mut title = cells[1];
                if wide {
                    let cover = library_grid::cover(title);
                    self.library_cover(&ctx, painter, cover, &catalog.albums[song.album]);
                    title = title.with_min_x(cover.right());
                }
                let content = |rect: Rect, value: &str, ink: Color32| {
                    search::cell(painter, response, rect, value, ink, query);
                };
                let [mut heading, filename] = library_grid::lines(title);
                if song.favourite {
                    paint_icon(
                        painter,
                        pos2(title.right() - 15., heading.center().y),
                        Icon::Favourited,
                        theme::ACCENT_TEXT,
                    );
                    heading = heading.with_max_x(heading.right() - 25.);
                }
                content(heading, &song.title, title_colour);
                library_grid::filename(
                    painter,
                    response,
                    filename,
                    &song.file.path,
                    catalog,
                    Some(song),
                );
                if artist {
                    let colour = if song.artist_from == Origin::Tag {
                        theme::TEXT_SECONDARY
                    } else {
                        theme::LABEL
                    };
                    content(cells[2], &song_artist(&song.artist), colour);
                }
                if album {
                    content(
                        cells[version_column - 1],
                        &album_title(&catalog.albums[song.album]),
                        theme::TEXT_SECONDARY,
                    );
                }
                let c = version_column;
                let format = &song.format;
                let badge = if let Some(rate) = format.data_rate_kbps {
                    let [badge, sub] = library_grid::lines(cells[c]);
                    content(sub, &format!("{rate} kb/s"), theme::LABEL);
                    badge
                } else {
                    cells[c]
                };
                content(badge, &codec_label(format), theme::TEXT_SECONDARY);
                if song.file.unavailable {
                    content(
                        cells[c + 1],
                        &tr::library_file_unavailable(),
                        theme::WARNING,
                    );
                } else {
                    content(cells[c + 1], &layout_text(format), theme::TEXT_SECONDARY);
                }
                let duration = format.duration_ms.map_or_else(|| "—".into(), clock);
                cell_text(
                    painter,
                    cells[c + 2],
                    false,
                    true,
                    &duration,
                    theme::LABEL,
                    true,
                );
            },
        );
        if keyboard && (focused || !ui.ctx().egui_wants_keyboard_input()) {
            if ui.input(|i| i.key_pressed(egui::Key::Escape))
                || (events.is_empty()
                    && ui.rect_contains_pointer(
                        body.with_min_y(body.top() + library_grid::FILE_HEIGHT),
                    )
                    && ui.input(|i| i.pointer.primary_clicked()))
            {
                selection.clear();
            }
            if ui
                .input(|i| (i.modifiers.command || i.modifiers.ctrl) && i.key_pressed(egui::Key::A))
            {
                selection.all(catalog, songs);
            }
            if !selection.ids.is_empty()
                && ui.input(|i| {
                    i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace)
                })
            {
                let selected = selection.ordered(catalog, songs);
                if selected.iter().any(|s| files::can_trash(s)) {
                    self.shell.pages.dialog = Some(files::Dialog::removal(
                        &selected,
                        crate::library::Removal::Trash,
                    ));
                }
            }
        }
        for event in events.into_iter().filter(|e| !e.secondary) {
            let file = &catalog.songs[songs[event.row]].file;
            if event.double {
                if !file.unavailable {
                    let media = playable(catalog, songs);
                    if let Some(start) = media.iter().position(|&m| m == file.media) {
                        requests.push(Request::Play(media, start));
                    }
                }
            } else {
                selection.select(catalog, songs, event.row, ui.input(|i| i.modifiers));
                ui.ctx().request_repaint();
            }
        }
        self.shell.pages.selection = selection;
    }

    fn songs_page(
        &mut self,
        ui: &mut egui::Ui,
        area: Rect,
        catalog: &Arc<Catalog>,
        requests: &mut Vec<Request>,
    ) {
        let (band, body) = top_band(ui, area, &tr::nav_songs());
        let tracks = Tracks::new(area);
        let [version, random, play] = tracks.tail(band);
        let options = [
            (CodecFilter::All, tr::library_filter_all_plain()),
            (CodecFilter::Codec(MediaCodec::Ac4), "AC-4".into()),
            (CodecFilter::Codec(MediaCodec::Eac3), "E-AC-3".into()),
            (CodecFilter::Codec(MediaCodec::Apac), "APAC".into()),
        ];
        let group = version.with_min_x(tracks.centre);
        let selected = self.shell.pages.codec;
        let slots = [group.with_max_x(tracks.version), version];
        for (i, (filter, name)) in options.iter().enumerate() {
            let slot = slots[i / 2];
            let inner = slot
                .with_min_x(slot.left() + if i < 2 { 10. } else { 0. })
                .with_max_x(slot.right() - if i >= 2 { 10. } else { 0. });
            let rect = super::settings_rows::part(inner, i % 2, 2);
            if segment(
                ui,
                rect,
                name,
                *filter == selected || (i == 0 && selected == CodecFilter::Demo),
                i == 0,
                i == 3,
            ) {
                self.shell.pages.codec = *filter;
                self.shell.pages.selection.clear();
            }
        }
        let state = &mut self.shell.pages;
        let (order, descending, filter) = (state.order, state.descending, state.codec);
        let songs = state
            .songs
            .get(format!("{filter:?}/{order:?}/{descending}"), || {
                let mut songs = catalog
                    .albums
                    .iter()
                    .flat_map(|a| a.songs.iter().copied())
                    .filter(|&s| {
                        filter == CodecFilter::Demo
                            || passes(filter, [catalog.songs[s].format.codec])
                    })
                    .collect::<Vec<_>>();
                order.arrange(catalog, &mut songs, descending);
                songs
            });
        let facts = song_summary(catalog, &songs);
        band_summary(ui, band.with_max_x(group.left()), &tr::nav_songs(), &facts);
        play_tools(
            ui,
            [random, play],
            &tr::library_play_all(),
            catalog,
            &songs,
            requests,
        );
        self.song_table(ui, body, catalog, &songs, true, "songs", requests);
    }

    /// Favourite songs, albums and artists, one kind at a time.
    fn favourites_page(
        &mut self,
        ui: &mut egui::Ui,
        area: Rect,
        catalog: &Arc<Catalog>,
        requests: &mut Vec<Request>,
    ) {
        let (band, body) = top_band(ui, area, &tr::nav_favourites());
        let tracks = Tracks::new(band);
        let state = &mut self.shell.pages;
        let (order, descending) = (state.order, state.descending);
        let songs = state
            .saved
            .songs
            .get(format!("{order:?}/{descending}"), || {
                let mut saved = catalog
                    .albums
                    .iter()
                    .flat_map(|a| a.songs.iter().copied())
                    .filter(|&s| catalog.songs[s].favourite)
                    .collect::<Vec<_>>();
                order.arrange(catalog, &mut saved, descending);
                saved
            });
        let albums = state.saved.albums.get("saved".into(), || {
            (0..catalog.albums.len())
                .filter(|&i| catalog.albums[i].favourite)
                .collect()
        });
        let artists = state.saved.artists.get("saved".into(), || {
            (0..catalog.artists.len())
                .filter(|&i| catalog.artists[i].favourite)
                .collect()
        });
        let tabs = [
            (FavouritesTab::Songs, tr::nav_songs(), songs.len()),
            (FavouritesTab::Albums, tr::nav_albums(), albums.len()),
            (FavouritesTab::Artists, tr::nav_artists(), artists.len()),
        ];
        let controls = inset(tracks.controls(band));
        let current = state.favourites;
        for (i, (tab, name, count)) in tabs.into_iter().enumerate() {
            let rect = super::settings_rows::part(controls, i, 3);
            if segment(
                ui,
                rect,
                &format!("{name} {count}"),
                current == tab,
                i == 0,
                i == 2,
            ) && current != tab
            {
                state.leave_page();
                state.favourites = tab;
            }
        }
        let [bookmark, random, play] = tracks.tail(band);
        let left = band.with_max_x(tracks.control_left);
        let label = tr::library_play_all();
        let empty = match state.favourites {
            FavouritesTab::Songs => {
                band_summary(
                    ui,
                    left,
                    &tr::nav_favourites(),
                    &song_summary(catalog, &songs),
                );
                play_tools(ui, [random, play], &label, catalog, &songs, requests);
                songs.is_empty()
            }
            FavouritesTab::Albums => {
                band_summary(
                    ui,
                    left,
                    &tr::nav_favourites(),
                    &tr::library_album_count(albums.len()),
                );
                let group = inset(random);
                let list = state.saved.list_view;
                for (i, title) in [tr::library_view_posters(), tr::library_view_list()]
                    .into_iter()
                    .enumerate()
                {
                    if segment(
                        ui,
                        super::settings_rows::part(group, i, 2),
                        &title,
                        list == (i == 1),
                        i == 0,
                        i == 1,
                    ) {
                        state.saved.list_view = i == 1;
                    }
                }
                if button(ui, inset(play), &label, true, !albums.is_empty()).clicked() {
                    let all = albums
                        .iter()
                        .flat_map(|&a| catalog.albums[a].songs.iter().copied())
                        .collect::<Vec<_>>();
                    requests.push(Request::Play(playable(catalog, &all), 0));
                }
                albums.is_empty()
            }
            FavouritesTab::Artists => {
                if artists.is_empty() {
                    band_summary(ui, left, &tr::nav_favourites(), &tr::library_no_artists());
                    button(
                        ui,
                        inset(bookmark),
                        &tr::library_artist_save(),
                        false,
                        false,
                    );
                    play_tools(ui, [random, play], &label, catalog, &[], requests);
                }
                artists.is_empty()
            }
        };
        if empty {
            ui.painter_at(body).text(
                body.center(),
                Align2::CENTER_CENTER,
                tr::favourites_empty(),
                FontId::proportional(12.),
                theme::LABEL,
            );
            return;
        }
        match state.favourites {
            FavouritesTab::Songs => {
                self.song_table(ui, body, catalog, &songs, true, "favourite-songs", requests);
            }
            FavouritesTab::Albums if state.saved.list_view => {
                self.album_table(ui, body, catalog, &albums, false, requests);
            }
            FavouritesTab::Albums => self.poster_wall(ui, body, catalog, &albums, false, requests),
            FavouritesTab::Artists => {
                self.artist_browser(ui, band, body, catalog, &artists, true, requests);
            }
        }
    }

    /// The playlists page (A5): the lists on the left, the chosen one right.
    fn playlists_page(&mut self, ui: &mut egui::Ui, area: Rect) {
        let column = Rect::from_min_size(area.min, vec2(BROWSER_WIDTH, area.height()));
        let painter = ui.painter().clone();
        painter.rect_filled(column, 0.0, theme::SIDE);
        vline(
            &painter,
            column.right() + 0.5,
            area.top(),
            area.bottom(),
            theme::RULE,
        );
        let head = Rect::from_min_size(column.min, vec2(column.width(), TOP_BAND));
        painter.text(
            pos2(head.left() + FIRST_COLUMN_INSET, head.center().y),
            Align2::LEFT_CENTER,
            tr::nav_playlists(),
            FontId::proportional(16.0),
            theme::TEXT,
        );
        hline(
            &painter,
            column.left(),
            column.right(),
            head.bottom(),
            theme::RULE,
        );
        // Share a single footer across both independently scrolling panes.
        let split = area.bottom() - library_grid::FOOTER_HEIGHT;
        let foot = column.with_min_y(split);
        let summaries = self.library.summaries.clone();
        painter.text(
            pos2(column.right() - 16., head.center().y),
            Align2::RIGHT_CENTER,
            summaries.len().to_string(),
            FontId::monospace(11.),
            theme::LABEL,
        );
        let mut chosen = None;
        let list_area = Rect::from_min_max(
            pos2(column.left(), head.bottom()),
            pos2(column.right(), foot.top()),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list_area));
        child.set_clip_rect(list_area);
        child.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let adjust = grid::scroll_origin_adjustment(&child, list_area.top());
        egui::ScrollArea::vertical()
            .id_salt("playlist-cells")
            .auto_shrink([false, false])
            .show_rows(&mut child, CELL, summaries.len(), |ui, range| {
                ui.add_space(adjust);
                for i in range {
                    let p = &summaries[i];
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(column.width(), CELL), Sense::click());
                    let selected =
                        !self.playlist_ui.managing() && Some(p.id) == self.library.desired_browse;
                    let painter = ui.painter();
                    painter.rect_filled(
                        rect,
                        0.0,
                        if selected {
                            theme::SURFACE
                        } else if response.hovered() {
                            theme::HOVER
                        } else {
                            theme::SIDE
                        },
                    );
                    if selected {
                        painter.rect_filled(
                            Rect::from_min_size(rect.min, vec2(3.0, rect.height())),
                            0.0,
                            theme::ACCENT,
                        );
                    }
                    let playing = self.cursor.as_ref().and_then(|c| c.playlist) == Some(p.id);
                    text(
                        painter,
                        pos2(rect.left() + FIRST_COLUMN_INSET, rect.top() + 20.0),
                        rect.width() - 80.0,
                        &p.display_name(),
                        FontId::proportional(13.0),
                        if playing {
                            theme::ACCENT_TEXT
                        } else {
                            theme::TEXT
                        },
                    );
                    if p.now_playing {
                        painter.text(
                            pos2(rect.right() - 12.0, rect.top() + 20.0),
                            Align2::RIGHT_CENTER,
                            tr::playlist_system(),
                            FontId::proportional(10.5),
                            theme::LABEL,
                        );
                    }
                    text(
                        painter,
                        pos2(rect.left() + FIRST_COLUMN_INSET, rect.top() + 40.0),
                        100.0,
                        &tr::library_song_count(p.count),
                        FontId::proportional(11.0),
                        theme::LABEL,
                    );
                    painter.text(
                        pos2(rect.right() - 12.0, rect.top() + 40.0),
                        Align2::RIGHT_CENTER,
                        super::playback_mode_label(p.mode, false),
                        FontId::proportional(10.5),
                        theme::LABEL,
                    );
                    hline(
                        painter,
                        rect.left(),
                        rect.right(),
                        rect.bottom(),
                        theme::RULE_SOFT,
                    );
                    if response.clicked() {
                        chosen = Some(p.id);
                    }
                }
            });
        if let Some(id) = chosen {
            self.switch_playlist(id);
        }
        let labels = [tr::playlist_new(), tr::playlist_manage()];
        let galleys = labels.each_ref().map(|s| {
            painter.layout_no_wrap(s.clone(), FontId::proportional(12.), theme::TEXT_SECONDARY)
        });
        // Keep the two labels centred as a pair, including their icons when
        // both fit. Longer translations get the whole cell for the text.
        let icons = galleys
            .iter()
            .all(|g| g.size().x + 34. <= foot.width() / 2.);
        for (i, label) in labels.iter().enumerate() {
            let cell = super::settings_rows::part(foot, i, 2);
            let response = ui.interact(cell, ui.id().with(("playlist-foot", i)), Sense::click());
            let active = i == 1 && self.playlist_ui.managing();
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, label)
            });
            painter.rect_filled(
                cell.shrink(0.5),
                0.,
                if active {
                    theme::ACCENT_SOFT
                } else if response.hovered() {
                    theme::HOVER
                } else {
                    theme::SIDE
                },
            );
            let ink = if active {
                theme::ACCENT_TEXT
            } else {
                theme::TEXT_SECONDARY
            };
            let galley = &galleys[i];
            let offset = if icons { 10. } else { 0. };
            let x = cell.center().x - galley.size().x / 2. + offset;
            if icons {
                paint_icon(
                    &painter,
                    pos2(x - 13., cell.center().y),
                    if i == 0 { Icon::Add } else { Icon::Albums },
                    ink,
                );
            }
            painter.galley_with_override_text_color(
                pos2(x, super::settings_rows::text_top(cell, galley)),
                Arc::clone(galley),
                ink,
            );
            if response.clicked() {
                self.playlist_ui.toggle_management(i == 0);
            }
        }
        vline(
            &painter,
            foot.center().x + 0.5,
            split,
            foot.bottom(),
            theme::RULE_SOFT,
        );
        let content = area.with_min_x(column.right());
        let tracks = Tracks::new(area);
        hline(
            ui.painter(),
            column.left(),
            content.right(),
            split,
            theme::RULE,
        );
        if self.playlist_ui.managing() {
            for action in crate::playlist_ui::management(
                ui,
                content,
                tracks,
                &summaries,
                self.library.v1_backup.as_deref(),
                &mut self.playlist_ui,
            ) {
                self.handle_playlist_action(action);
            }
            return;
        }
        let (band, body) = top_band(ui, content, "");
        let summary = summaries
            .iter()
            .find(|p| Some(p.id) == self.library.desired_browse);
        let list = self
            .library
            .browse
            .clone()
            .filter(|list| Some(list.summary.id) == self.library.desired_browse);
        if let Some(summary) = summary {
            let missing = list.as_ref().map_or(0, |l| self.library.missing_count(l));
            let info = band.with_max_x(tracks.version);
            let x = info.left() + FIRST_COLUMN_INSET;
            text(
                &painter,
                pos2(x, band.center().y - 10.),
                info.width() - 28.,
                &summary.display_name(),
                FontId::proportional(15.),
                theme::TEXT,
            );
            let facts = text(
                &painter,
                pos2(x, band.center().y + 10.),
                info.width() - 28.,
                &tr::library_song_count(summary.count),
                FontId::proportional(11.),
                theme::LABEL,
            );
            if missing > 0 {
                text(
                    &painter,
                    pos2(facts.right() + 14., band.center().y + 10.),
                    info.right() - facts.right() - 22.,
                    &tr::library_missing_count(missing),
                    FontId::proportional(11.),
                    theme::WARNING,
                );
            }
            let [mode, details, play] = tracks.tail(band);
            let mode = super::settings_rows::menu(
                ui,
                inset(mode),
                "list-mode",
                &super::playback_mode_label(summary.mode, false),
                true,
            );
            menu::show(&mode, |ui| {
                for value in super::PlaybackMode::ALL {
                    let label = super::playback_mode_label(value, false);
                    if menu::choice(ui, &label, value == summary.mode).clicked() {
                        self.handle_playlist_action(crate::playlist_ui::Action::Mutate(
                            Mutation::Mode(summary.id, value),
                        ));
                        ui.close();
                    }
                }
            });
            if button(
                ui,
                inset(details),
                &tr::stage_bitstream_details(),
                false,
                self.selected_source().is_some(),
            )
            .clicked()
            {
                self.bitstream_details_open = !self.bitstream_details_open;
            }
            let playable = list.as_ref().is_some_and(|l| l.entries.len() > missing);
            if button(ui, inset(play), &tr::transport_play(), true, playable).clicked()
                && let Some(list) = &list
            {
                let available = |entry: &&crate::playlist::Entry| !self.library.file_missing(entry);
                let focused = self
                    .browse
                    .saved
                    .focus
                    .and_then(|id| list.entry(id))
                    .filter(available);
                if let Some(entry) = focused.or_else(|| list.entries.iter().find(available)) {
                    self.play_browsed_entry(entry.id);
                }
            }
        }
        let rows = body.with_max_y(split - 1.);
        if let Some(list) = list {
            let mut child = super::settings_rows::child(ui, rows);
            for action in crate::playlist_ui::contents(
                &mut child,
                rows,
                tracks,
                &list,
                &mut self.browse,
                self.cursor.as_ref(),
                &self.library,
                &mut self.covers,
            ) {
                self.handle_playlist_action(action);
            }
        }
        self.playlist_footer(ui, content.with_min_y(split), tracks, &summaries);
    }

    fn playlist_footer(
        &mut self,
        ui: &mut egui::Ui,
        footer: Rect,
        tracks: Tracks,
        summaries: &[crate::playlist::PlaylistSummary],
    ) {
        use crate::playlist_ui::Action;
        let ready = self.library.ready;
        let selected = ready && !self.browse.selected.is_empty();
        let [add, up, down, remove, more] = tracks.playlist_buttons(footer);
        for (rect, label, enabled, action) in [
            (add, tr::playlist_add_files(), ready, Action::Add),
            (
                up,
                tr::playlist_move_up(),
                selected,
                Action::MoveSelection(true),
            ),
            (
                down,
                tr::playlist_move_down(),
                selected,
                Action::MoveSelection(false),
            ),
            (remove, tr::playlist_remove(), selected, Action::Remove),
        ] {
            if button(ui, rect, &label, false, enabled).clicked() {
                self.handle_playlist_action(action);
            }
        }
        let status = footer
            .with_min_x(more.right() + 12.)
            .with_max_x(footer.right() - 10.);
        let more = button(ui, more, "⋯", false, selected);
        menu::show(&more, |ui| {
            let Some(list) = self.library.browse.clone() else {
                return;
            };
            for (label, remove) in [
                (tr::playlist_copy_to(), false),
                (tr::playlist_move_to(), true),
            ] {
                if remove && list.summary.now_playing {
                    continue;
                }
                menu::sub(ui, &label, |ui| {
                    if let Some(action) =
                        files::destinations(ui, summaries, Some(list.summary.id), remove, || {
                            list.entries
                                .iter()
                                .filter(|e| self.browse.selected.contains(&e.id))
                                .map(|e| e.media)
                                .collect()
                        })
                    {
                        self.handle_playlist_action(action);
                    }
                });
            }
        });
        if selected && self.library.error.is_none() && self.library.relink_prompts.is_empty() {
            let count = tr::playlist_selected_count(self.browse.selected.len());
            let width = ui
                .painter()
                .layout_no_wrap(count.clone(), FontId::proportional(11.), theme::LABEL)
                .size()
                .x
                + 14.;
            let (count_cell, message) = if status.width() >= width + 150. {
                (
                    status.with_max_x(status.left() + width),
                    status.with_min_x(status.left() + width),
                )
            } else {
                (
                    status.with_max_y(status.center().y),
                    status.with_min_y(status.center().y),
                )
            };
            text(
                ui.painter(),
                count_cell.left_center(),
                count_cell.width(),
                &count,
                FontId::proportional(11.),
                theme::ACCENT_TEXT,
            );
            self.library_status(ui, message);
        } else {
            self.library_status(ui, status);
        }
    }

    /// The library's last message, or its error with a way to retry. Moved
    /// files waiting for a decision come first.
    pub(super) fn library_status(&mut self, ui: &mut egui::Ui, zone: Rect) {
        if zone.width() < 60.0 {
            return;
        }
        let painter = ui.painter_at(zone);
        if let Some(error) = self.library.error.clone() {
            let retry = tr::sidebar_retry();
            let width = button_width(ui, &retry);
            let rect =
                Rect::from_min_size(pos2(zone.left(), zone.center().y - 13.0), vec2(width, 26.0));
            if button(ui, rect, &retry, false, true).clicked() {
                self.library.retry();
            }
            text(
                &painter,
                pos2(rect.right() + 8.0, zone.center().y),
                zone.right() - rect.right() - 8.0,
                error.lines().next().unwrap_or_default(),
                FontId::proportional(11.0),
                theme::WARNING,
            );
            ui.interact(zone, ui.id().with("library-error"), Sense::hover())
                .on_hover_text(error);
            return;
        }
        let message = match self.library.relink_prompts.len() {
            0 => self.library.message(),
            waiting => tr::library_moved_waiting(waiting),
        };
        text(
            &painter,
            pos2(zone.left(), zone.center().y),
            zone.width(),
            &message,
            FontId::proportional(11.0),
            theme::LABEL,
        );
    }

    /// The settings page: the settings sections in the window's place.
    fn settings_page(&mut self, ui: &mut egui::Ui, area: Rect) {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
        self.draw_settings_page(&mut child);
    }
}

/// A small level mark for the playing row, in place of its number.
pub(super) fn paint_level(painter: &egui::Painter, cell: Rect) {
    let base = pos2(cell.right() - 22.0, cell.center().y + 6.0);
    for (i, h) in [6.0, 11.0, 8.0].iter().enumerate() {
        let x = base.x + i as f32 * 4.0;
        painter.rect_filled(
            Rect::from_min_max(pos2(x, base.y - h), pos2(x + 2.5, base.y)),
            0.0,
            theme::ACCENT,
        );
    }
}

/// Shuffle without a random number crate: a seeded xorshift is plenty for
/// the order of a playlist.
fn shuffle_in_place<T>(items: &mut [T]) {
    let mut seed = super::shuffle_seed() | 1;
    for i in (1..items.len()).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        #[allow(
            clippy::cast_possible_truncation,
            reason = "the modulus is below the slice length"
        )]
        let j = (seed % (i as u64 + 1)) as usize;
        items.swap(i, j);
    }
}

/// A click on a row.
struct RowEvent {
    row: usize,
    double: bool,
    /// A right click, for the row's menu.
    secondary: bool,
}

/// The bookmark toggle on a detail page or the playback bar.
pub(super) fn favourite_button(
    ui: &mut egui::Ui,
    at: Pos2,
    on: bool,
    enabled: bool,
) -> Option<bool> {
    let label = if !enabled {
        tr::favourite_unidentified()
    } else if on {
        tr::favourite_remove()
    } else {
        tr::favourite_add()
    };
    icon_button(
        ui,
        Rect::from_min_size(at, vec2(30.0, 30.0)),
        if on {
            Icon::Favourited
        } else {
            Icon::Favourite
        },
        enabled,
        on,
        false,
        &label,
    )
    .clicked()
    .then_some(!on)
}

#[derive(Clone, Copy)]
enum TableKind {
    Albums,
    Files { covers: bool },
}

/// A ruled table: the header on the side colour, equal-height rows, column
/// lines running to the bottom of the area even below the last row. Rows
/// are virtual: only those on screen are painted.
#[allow(
    clippy::too_many_arguments,
    reason = "shared table geometry and painting callback"
)]
fn table(
    ui: &mut egui::Ui,
    area: Rect,
    id: &str,
    columns: &[Column],
    rows: usize,
    lit: Option<usize>,
    kind: TableKind,
    mut paint: impl FnMut(&egui::Painter, usize, &[Rect], Rect, &egui::Response),
) -> Vec<RowEvent> {
    let painter = ui.painter_at(area);
    let file_rows = matches!(kind, TableKind::Files { .. });
    let header_height = if file_rows {
        library_grid::FILE_HEIGHT
    } else {
        grid::HEADER
    };
    let header = Rect::from_min_size(area.min, vec2(area.width(), header_height));
    painter.rect_filled(header, 0.0, theme::SIDE);
    let header_cells = cells(columns, header, header.top(), header_height);
    for (c, (cell, column)) in header_cells.iter().zip(columns).enumerate() {
        if let TableKind::Files { covers } = kind {
            if c == 1 {
                let title = if covers {
                    cell.with_min_x(library_grid::cover(*cell).right())
                } else {
                    *cell
                };
                library_grid::heading(
                    &painter,
                    title,
                    &column.title,
                    &tr::library_column_filename(),
                );
                continue;
            }
            if c == columns.len() - 3 {
                library_grid::heading(
                    &painter,
                    *cell,
                    &column.title,
                    &tr::library_column_bitrate(),
                );
                continue;
            }
        }
        if !column.right && cell.width() < 132. {
            let galley = painter.layout(
                column.title.clone(),
                FontId::proportional(11.),
                theme::LABEL,
                cell.width() - 16.,
            );
            painter.galley(
                pos2(
                    cell.left() + 8.,
                    super::settings_rows::text_top(*cell, &galley),
                ),
                galley,
                theme::LABEL,
            );
        } else {
            if column.menu {
                // Before the title, which stays above the digits it heads.
                let title = painter
                    .layout_no_wrap(
                        column.title.clone(),
                        FontId::proportional(12.),
                        theme::LABEL,
                    )
                    .size()
                    .x;
                let x = cell.right() - 10. - title - 10.;
                menu::arrow_down(&painter, pos2(x, cell.center().y));
            }
            cell_text(
                &painter,
                *cell,
                c == 0,
                column.right,
                &column.title,
                theme::LABEL,
                false,
            );
        }
    }
    hline(
        &painter,
        area.left(),
        area.right(),
        header.bottom(),
        theme::RULE_SOFT,
    );
    let body = Rect::from_min_max(pos2(area.left(), header.bottom()), area.max);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
    child.set_clip_rect(body.intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let mut events = Vec::new();
    egui::ScrollArea::vertical()
        .id_salt(("table", id))
        .auto_shrink([false, false])
        .show_viewport(&mut child, |ui, viewport| {
            let adjust = grid::scroll_origin_adjustment(ui, body.top());
            ui.add_space(adjust);
            let range = if file_rows {
                library_grid::visible_files(ui, viewport, rows)
            } else {
                grid::visible(ui, viewport, rows)
            };
            for i in range {
                let height = if file_rows {
                    library_grid::FILE_HEIGHT
                } else {
                    grid::height(i)
                };
                let (row, response) =
                    ui.allocate_exact_size(vec2(body.width(), height), Sense::click());
                let row = Rect::from_x_y_ranges(body.x_range(), row.y_range());
                let painter = ui.painter();
                if lit == Some(i) {
                    painter.rect_filled(row, 0.0, theme::PRESSED);
                    painter.rect_filled(row.with_max_x(row.left() + 3.), 0., theme::ACCENT);
                } else if response.hovered() {
                    painter.rect_filled(row, 0.0, theme::HOVER);
                }
                let cells = cells(columns, row, row.top(), row.height());
                paint(painter, i, &cells, row, &response);
                hline(
                    painter,
                    row.left(),
                    row.right(),
                    row.bottom(),
                    theme::RULE_SOFT,
                );
                if response.clicked() || response.double_clicked() || response.secondary_clicked() {
                    events.push(RowEvent {
                        row: i,
                        double: response.double_clicked(),
                        secondary: response.secondary_clicked(),
                    });
                }
            }
        });
    for cell in header_cells.iter().skip(1) {
        vline(
            &painter,
            cell.left() + 0.5,
            area.top(),
            area.bottom(),
            theme::RULE_SOFT,
        );
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_the_catalog_expires_all_song_indexes_together() {
        let mut pages = State::default();
        let first = Arc::new(Catalog::default());
        pages.use_catalog(&first);
        pages.selection.ids.insert(MediaId(3));
        pages.songs.get("all".into(), || vec![3, 1]);
        pages.found = Some(Arc::new(search::Results::default()));
        pages.use_catalog(&first);
        assert!(pages.selection.ids.contains(&MediaId(3)));
        assert_eq!(pages.songs.get("all".into(), || unreachable!()).len(), 2);
        drop(first);
        assert!(pages.catalog.upgrade().is_none());

        pages.use_catalog(&Arc::new(Catalog::default()));
        assert!(pages.selection.ids.is_empty());
        assert!(pages.songs.get("all".into(), Vec::new).is_empty());
        assert!(pages.found.is_none());
    }
}
