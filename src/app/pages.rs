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
mod search;
mod versions;
const BROWSER_WIDTH: f32 = 220.;

use super::edit_dialog::{EditDialog, Outcome};
use super::library_grid::Tracks;
use super::shell::{BOTTOM_BAND, CELL, Icon, Page, TOP_BAND, icon_button, paint_icon, text};
use super::{PlayerApp, egui, theme, tr};
use crate::library::catalog::{Album, AlbumArtist, Catalog, Name, Song, Version};
use crate::library::{Mutation, Origin};
use crate::media::MediaCodec;
use crate::media::format::Format;
use crate::playlist::MediaId;
use crate::playlist_ui::{clock, codec_label};
use crate::ui_kit::table as grid;
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

pub(super) const FIRST_COLUMN_INSET: f32 = 20.0;
const POSTER_GAP: f32 = 3.0;
/// Three navigation cells for the square cover and one for credits and the gap.
const POSTER_SIDE: f32 = 3.0 * CELL;
const POSTER_HEIGHT: f32 = 4.0 * CELL - POSTER_GAP;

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
    focus_search: bool,
    /// Leave the clicked row on screen until a second click can no longer
    /// turn the navigation into playback.
    pending_open: Option<(Page, f64)>,
    /// All indexes below refer to this one snapshot. A weak reference keeps
    /// its identity unique without keeping the old songs and artwork alive.
    catalog: Weak<Catalog>,
    selected: Option<usize>,
    versions: Option<versions::Dialog>,
    /// The song whose right-click menu is open, and where.
    song_menu: Option<(usize, Pos2)>,
    /// The open Edit info dialog.
    pub edit: Option<EditDialog>,
    favourites: FavouritesTab,
    saved: Saved,
    /// The codec to play when a song has a version in it; otherwise each
    /// song's first version.
    preferred: Option<MediaCodec>,
    songs: Cache,
    search_codec: CodecFilter,
    found: Option<Arc<search::Results>>,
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
            self.selected = None;
            if self
                .versions
                .as_ref()
                .is_some_and(|dialog| !dialog.valid(catalog))
            {
                self.versions = None;
            }
            self.song_menu = None;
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
        self.versions = None;
    }

    fn sort_headers(
        &mut self,
        ui: &mut egui::Ui,
        body: Rect,
        columns: &mut [Column],
        artist: bool,
        album: bool,
    ) {
        let headers = cells(columns, body, body.top(), grid::HEADER);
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
            columns[0].title.push_str(" ▾");
            let trigger = ui.interact(
                headers[0],
                ui.id().with("compact-song-order"),
                Sense::click(),
            );
            egui::Popup::menu(&trigger).show(|ui| {
                for key in [SongOrder::Album, SongOrder::Title, SongOrder::Artist] {
                    if ui
                        .selectable_label(self.order == key, key.label())
                        .clicked()
                    {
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
                .is_some_and(|(first, _)| *first == page)
        {
            Request::Play(defaults(catalog, songs, self.preferred), 0)
        } else {
            Request::Open(page)
        }
    }

    pub(super) fn leave_page(&mut self) {
        self.pending_open = None;
        self.versions = None;
        self.song_menu = None;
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
    Back,
    /// Play these versions, starting at the one at `start`.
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
}

fn col(title: String, width: f32) -> Column {
    Column {
        title,
        width: Some(width),
        right: false,
    }
}

fn flex(title: String) -> Column {
    Column {
        title,
        width: None,
        right: false,
    }
}

fn right(title: String, width: f32) -> Column {
    Column {
        title,
        width: Some(width),
        right: true,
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

/// A boxed text button 30 px high. `primary` is the group's one solid button.
pub(super) fn button(
    ui: &mut egui::Ui,
    rect: Rect,
    label: &str,
    primary: bool,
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
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let (fill, ink, edge) = match (enabled, primary) {
        (false, _) => (theme::SURFACE, theme::MUTED, theme::RULE),
        (true, true) => (theme::ACCENT, theme::SURFACE, theme::ACCENT),
        (true, false) if response.hovered() => (theme::HOVER, theme::TEXT, theme::RULE),
        (true, false) => (theme::SURFACE, theme::TEXT, theme::RULE),
    };
    let painter = ui.painter();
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
    painter.galley(
        pos2(
            rect.center().x,
            super::settings_rows::text_top(rect, &galley),
        ),
        galley,
        ink,
    );
    if elided {
        response.on_hover_text(label)
    } else {
        response
    }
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

fn song_summary(catalog: &Catalog, songs: &[usize], preferred: Option<MediaCodec>) -> String {
    let total = songs
        .iter()
        .filter_map(|&s| {
            preferred_version(&catalog.songs[s], preferred)
                .format
                .duration_ms
        })
        .sum();
    format!("{} · {}", tr::library_song_count(songs.len()), clock(total))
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

fn inset(cell: Rect) -> Rect {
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

/// The exact versions for one displayed list. Search can match a specific
/// file title or layout, even when several versions use the same codec.
#[derive(Clone, Copy)]
struct Picks<'a> {
    preferred: Option<MediaCodec>,
    found: Option<&'a search::Results>,
}

impl Picks<'_> {
    fn regular(preferred: Option<MediaCodec>) -> Self {
        Self {
            preferred,
            found: None,
        }
    }
    fn version(self, catalog: &Catalog, index: usize) -> &Version {
        let song = &catalog.songs[index];
        if let Some(results) = self.found {
            &song.versions[results.editions[index]]
        } else {
            preferred_version(song, self.preferred)
        }
    }
    fn media(self, catalog: &Catalog, songs: &[usize]) -> Vec<MediaId> {
        songs
            .iter()
            .map(|&s| self.version(catalog, s).file.media)
            .collect()
    }
}

fn play_tools(
    ui: &mut egui::Ui,
    slots: [Rect; 2],
    play_label: &str,
    catalog: &Catalog,
    songs: &[usize],
    picks: Picks<'_>,
    requests: &mut Vec<Request>,
) {
    let shuffle = button(
        ui,
        inset(slots[0]),
        &tr::library_shuffle_play(),
        false,
        !songs.is_empty(),
    )
    .clicked();
    let play = button(ui, inset(slots[1]), play_label, true, !songs.is_empty()).clicked();
    if shuffle || play {
        let mut media = picks.media(catalog, songs);
        if shuffle {
            shuffle_in_place(&mut media);
        }
        requests.push(Request::Play(media, 0));
    }
}

/// The displayed version's badge, and "+N" for the others.
pub(crate) fn version_text(song: &Song, version: &Version) -> String {
    let badge = codec_label(&version.format);
    match song.versions.len() {
        1 => badge,
        n => format!("{badge} +{}", n - 1),
    }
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

fn song_codecs(song: &Song) -> impl Iterator<Item = MediaCodec> + '_ {
    song.versions.iter().map(|v| v.format.codec)
}

/// The version a song plays: the preferred codec's where it has one, else
/// its first.
fn preferred_version(song: &Song, preferred: Option<MediaCodec>) -> &Version {
    preferred
        .and_then(|codec| {
            song.versions
                .iter()
                .find(|v| v.format.codec == codec && !v.file.unavailable)
        })
        .unwrap_or(&song.versions[0])
}

/// The versions to play for these songs.
fn defaults(catalog: &Catalog, songs: &[usize], preferred: Option<MediaCodec>) -> Vec<MediaId> {
    songs
        .iter()
        .map(|&s| preferred_version(&catalog.songs[s], preferred).file.media)
        .collect()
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
                    self.shell.pages.pending_open = Some((page, now + delay));
                }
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
        if let Some((page, deadline)) = self.shell.pages.pending_open.take() {
            if now >= deadline {
                let catalog = &self.library.catalog;
                if self.shell.page == Page::Favourites
                    && let Page::Album(key) = &page
                    && let Some(index) = catalog.album(key)
                    && let Some(owner) = catalog.albums[index]
                        .artist
                        .named()
                        .and_then(|name| catalog.artist(name))
                {
                    self.shell
                        .pages
                        .artists
                        .choose(owner, Some(&catalog.albums[index]));
                    self.shell.push(Page::Artist(owner.name.clone()));
                } else {
                    self.shell.push(page);
                }
                root.ctx().request_repaint();
            } else {
                self.shell.pages.pending_open = Some((page, deadline));
                root.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(deadline - now));
            }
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
        self.library
            .catalog
            .version_for(media)
            .map(|(song, _)| song)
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
            });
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
        if response.hovered() {
            painter.rect_stroke(
                cover,
                0.0,
                Stroke::new(2.0, theme::ACCENT),
                StrokeKind::Inside,
            );
        }
        let badge = match album.codecs.len() {
            0 => String::new(),
            1 => codec_name(album.codecs[0]).to_owned(),
            n => format!("{} +{}", codec_name(album.codecs[0]), n - 1),
        };
        let year = album.year.map(|y| y.to_string()).unwrap_or_default();
        let band = Rect::from_min_max(pos2(tile.left(), cover.bottom()), tile.max);
        let is_playing = playing
            .and_then(|m| catalog.version_for(m))
            .is_some_and(|(s, _)| catalog.songs[s].album == index);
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

    /// The band under a poster: a dark rule, then title and badge, then
    /// artist and the right-hand note.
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
        hline(painter, band.left(), band.right(), band.top(), theme::INK);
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
                        self.library_cover(&ctx, painter, cover, album);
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
        if button(ui, show_rect, &show, false, true).clicked() {
            requests.push(Request::OpenFolder(
                catalog.songs[album.songs[0]].versions[0].file.path.clone(),
            ));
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

        // The head: the cover cell, then the name, the facts table and actions.
        let head = Rect::from_min_size(body.min, vec2(body.width(), 181.0));
        let cover = Rect::from_min_size(head.min, vec2(180.0, 180.0));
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
        if let Some(texture) = album
            .cover
            .as_deref()
            .and_then(|k| self.covers.get(ui.ctx(), k, crate::library::COVER_SIZES[1]))
        {
            ui.painter().image(
                texture.id(),
                cover,
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            ui.painter().rect_filled(cover, 0.0, theme::STAGE);
            paint_icon(ui.painter(), cover.center(), Icon::Albums, theme::LABEL);
        }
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
            (
                tr::library_column_songs(),
                album.songs.len().to_string(),
                true,
            ),
            (
                tr::library_column_duration(),
                clock(album.duration_ms),
                true,
            ),
        ];
        let widths = [0.36, 0.12, 0.22, 0.12, 0.18];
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
        for (i, ((label, value, tagged), w)) in fact_columns.iter().zip(widths).enumerate() {
            let width = facts.width() * w;
            let cell = |top: f32| Rect::from_min_size(pos2(x, top), vec2(width, 29.0));
            cell_text(
                painter,
                cell(facts.top() + 1.0),
                i == 0,
                false,
                label,
                theme::LABEL,
                false,
            );
            cell_text(
                painter,
                cell(facts.top() + 30.0),
                i == 0,
                false,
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
        if button(ui, play_rect, &play, true, true).clicked() {
            requests.push(Request::Play(
                defaults(catalog, &album.songs, self.shell.pages.preferred),
                0,
            ));
        }
        let shuffle = tr::library_shuffle_play();
        let shuffle_rect = Rect::from_min_size(
            pos2(play_rect.right() + 8.0, y),
            vec2(button_width(ui, &shuffle), 30.0),
        );
        if button(ui, shuffle_rect, &shuffle, false, true).clicked() {
            let mut order = album.songs.clone();
            shuffle_in_place(&mut order);
            requests.push(Request::Play(
                defaults(catalog, &order, self.shell.pages.preferred),
                0,
            ));
        }
        let mut notes = Vec::new();
        if album.untitled > 0 {
            notes.push(tr::library_titles_from_file_names(album.untitled));
        }
        let versioned = album.versioned(catalog);
        if versioned > 0 {
            notes.push(tr::library_songs_with_versions(versioned));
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
        let mut note_x = shuffle_rect.right() + 8.0 + 30.0 + 16.0;
        // Which version every song plays, when the album has more than one codec.
        if album.codecs.len() > 1 {
            let choices: Vec<Option<MediaCodec>> = std::iter::once(None)
                .chain(album.codecs.iter().copied().map(Some))
                .collect();
            let labels: Vec<String> = choices
                .iter()
                .map(|c| c.map_or_else(tr::library_version_default, |c| codec_name(c).to_owned()))
                .collect();
            let chosen = choices
                .iter()
                .position(|c| *c == self.shell.pages.preferred)
                .unwrap_or(0);
            let (group, clicked) = tool_group(ui, pos2(note_x, y), &labels, chosen);
            ui.interact(group, ui.id().with("album-version"), Sense::hover())
                .on_hover_text(tr::library_version_hint());
            if let Some(index) = clicked {
                self.shell.pages.preferred = choices[index];
            }
            note_x = group.right() + 16.0;
        }
        for note in notes {
            let r = text(
                ui.painter(),
                pos2(note_x, y + 15.0),
                info.right() - note_x - 12.0,
                &note,
                FontId::proportional(11.0),
                theme::LABEL,
            );
            note_x = r.right() + 16.0;
        }

        let rest = Rect::from_min_max(pos2(body.left(), head.bottom()), body.max);
        self.song_table(
            ui,
            rest,
            catalog,
            &album.songs,
            false,
            &format!("album-{key}"),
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
    /// search. Double-click plays the listed songs from that one; the version
    /// cell offers the other versions.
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
            right(tr::library_column_number(), 56.),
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
        columns.push(col(tr::library_column_version(), version.width()));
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
        let selected = self.shell.pages.selected;
        let preferred = if self.shell.page == Page::Songs {
            self.shell.pages.codec.codec()
        } else {
            None
        }
        .or(self.shell.pages.preferred);
        let found = if self.shell.page == Page::Search {
            self.shell.pages.found.clone()
        } else {
            None
        };
        let picks = Picks {
            preferred,
            found: found.as_deref(),
        };
        let playing = self
            .playing_media()
            .and_then(|media| catalog.version_for(media))
            .filter(|&(song, version)| {
                // A different file of this song can be playing outside the
                // current results. Do not replace a matching edition with it.
                if found.is_some() {
                    picks.version(catalog, song).file.media == version.file.media
                } else {
                    self.shell.page != Page::Songs
                        || passes(self.shell.pages.codec, [version.format.codec])
                        || self.shell.pages.codec == CodecFilter::Demo
                }
            })
            .and_then(|(song, version)| {
                songs
                    .iter()
                    .position(|&s| s == song)
                    .map(|row| (row, version))
            });
        let lit = playing.map(|(row, _)| row);
        let query = found.as_ref().map_or("", |matches| matches.query.as_str());
        let ctx = ui.ctx().clone();
        let events = table(
            ui,
            body,
            id,
            &columns,
            songs.len(),
            lit,
            |painter, i, cells, row, response| {
                let song = &catalog.songs[songs[i]];
                let is_playing = lit == Some(i);
                let version = playing
                    .filter(|(row, _)| *row == i)
                    .map_or_else(|| picks.version(catalog, songs[i]), |(_, version)| version);
                if selected == Some(songs[i]) && !is_playing {
                    painter.rect_filled(row.shrink2(vec2(0.0, 0.5)), 0.0, theme::ACCENT_SOFT);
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
                let title_colour = if is_playing {
                    theme::ACCENT_TEXT
                } else if song.title_from == Origin::Tag {
                    theme::TEXT
                } else {
                    theme::TEXT_SECONDARY
                };
                let mut title = cells[1];
                if wide {
                    let cover = Rect::from_center_size(
                        pos2(title.left() + 22., title.center().y),
                        vec2(28., 28.),
                    );
                    self.library_cover(&ctx, painter, cover, &catalog.albums[song.album]);
                    title = title.with_min_x(cover.right());
                }
                let content = |rect: Rect, value: &str, ink: Color32| {
                    search::cell(painter, response, rect, value, ink, query);
                };
                content(title, &song.title, title_colour);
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
                let multi = song.multiple_files();
                let badge = if multi {
                    cells[c].with_max_x(cells[c].right() - 12.)
                } else {
                    cells[c]
                };
                content(
                    badge,
                    &version_text(song, version),
                    if multi {
                        theme::ACCENT_TEXT
                    } else {
                        theme::TEXT_SECONDARY
                    },
                );
                if multi {
                    chevron(painter, cells[c]);
                }
                content(
                    cells[c + 1],
                    &layout_text(&version.format),
                    theme::TEXT_SECONDARY,
                );
                let duration = version.format.duration_ms.map_or_else(|| "—".into(), clock);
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
        for event in events {
            let song = &catalog.songs[songs[event.row]];
            if event.secondary {
                self.shell.pages.selected = Some(songs[event.row]);
                self.shell.pages.versions = None;
                self.shell.pages.song_menu = Some((
                    songs[event.row],
                    ui.ctx().pointer_latest_pos().unwrap_or_default(),
                ));
            } else if event.column == version_column && song.multiple_files() && !event.double {
                self.shell
                    .pages
                    .manage_versions(picks.version(catalog, songs[event.row]).file.media);
            } else if event.double {
                requests.push(Request::Play(picks.media(catalog, songs), event.row));
            } else {
                self.shell.pages.selected = Some(songs[event.row]);
            }
        }
        self.song_menu(ui, catalog, songs, picks, requests);
        if let Some((current, choice)) = self.show_versions(ui.ctx(), false)
            && let Some((index, _)) = catalog.version_for(current)
            && let Some(row) = songs.iter().position(|&s| s == index)
        {
            let mut media = picks.media(catalog, songs);
            media[row] = choice;
            requests.push(Request::Play(media, row));
        }
    }

    /// A song's right-click menu: edit its info, favourite it.
    fn song_menu(
        &mut self,
        ui: &mut egui::Ui,
        catalog: &Arc<Catalog>,
        songs: &[usize],
        picks: Picks<'_>,
        requests: &mut Vec<Request>,
    ) {
        let Some((index, at)) = self.shell.pages.song_menu else {
            return;
        };
        if !songs.contains(&index) {
            self.shell.pages.song_menu = None;
            return;
        }
        let song = &catalog.songs[index];
        let identified = song.identified();
        let mut close = false;
        let area = egui::Area::new(ui.id().with("song-menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    if ui.button(tr::library_manage_versions()).clicked() {
                        self.shell
                            .pages
                            .manage_versions(picks.version(catalog, index).file.media);
                        close = true;
                    }
                    if ui.button(tr::edit_info()).clicked() {
                        self.shell.pages.edit = Some(EditDialog::song(catalog, index));
                        close = true;
                    }
                    let favourite = if song.favourite {
                        tr::favourite_remove()
                    } else {
                        tr::favourite_add()
                    };
                    let response = ui.add_enabled(identified, egui::Button::new(favourite));
                    if !identified {
                        response.on_disabled_hover_text(tr::favourite_unidentified());
                    } else if response.clicked() {
                        requests.push(Request::Mutate(Mutation::FavouriteSongs {
                            content_ids: song.content_ids().map(str::to_owned).collect(),
                            on: !song.favourite,
                        }));
                        close = true;
                    }
                });
            });
        if close
            || (ui.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer())
            || ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.shell.pages.song_menu = None;
        }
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
                            || passes(filter, song_codecs(&catalog.songs[s]))
                    })
                    .collect::<Vec<_>>();
                order.arrange(catalog, &mut songs, descending);
                songs
            });
        let preferred = filter.codec().or(state.preferred);
        let mut facts = song_summary(catalog, &songs, preferred);
        if catalog.copies > 0 {
            facts.push_str(" · ");
            facts.push_str(&tr::library_copies(catalog.copies));
        }
        band_summary(ui, band.with_max_x(group.left()), &tr::nav_songs(), &facts);
        play_tools(
            ui,
            [random, play],
            &tr::library_play_all(),
            catalog,
            &songs,
            Picks::regular(preferred),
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
        let preferred = state.preferred;
        let label = tr::library_play_all();
        let empty = match state.favourites {
            FavouritesTab::Songs => {
                band_summary(
                    ui,
                    left,
                    &tr::nav_favourites(),
                    &song_summary(catalog, &songs, preferred),
                );
                play_tools(
                    ui,
                    [random, play],
                    &label,
                    catalog,
                    &songs,
                    Picks::regular(preferred),
                    requests,
                );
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
                    requests.push(Request::Play(defaults(catalog, &all, preferred), 0));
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
                    play_tools(
                        ui,
                        [random, play],
                        &label,
                        catalog,
                        &[],
                        Picks::regular(preferred),
                        requests,
                    );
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
        // The two fixed management entries align with the playlist footer.
        let foot = Rect::from_min_max(
            pos2(column.left(), column.bottom() - BOTTOM_BAND + 1.0),
            column.max,
        );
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
        hline(
            &painter,
            column.left(),
            column.right(),
            foot.top(),
            theme::RULE,
        );
        // Both columns share this divider and the centre of the action row.
        let split = foot.center().y;
        for (i, label) in [tr::playlist_new(), tr::playlist_manage()]
            .iter()
            .enumerate()
        {
            let cell = if i == 0 {
                foot.with_max_y(split)
            } else {
                foot.with_min_y(split)
            };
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
            paint_icon(
                &painter,
                pos2(cell.left() + FIRST_COLUMN_INSET + 6., cell.center().y),
                if i == 0 { Icon::Add } else { Icon::Albums },
                ink,
            );
            let galley = painter.layout_no_wrap(label.clone(), FontId::proportional(12.), ink);
            painter.galley(
                pos2(
                    cell.left() + FIRST_COLUMN_INSET + 22.,
                    super::settings_rows::text_top(cell, &galley),
                ),
                galley,
                ink,
            );
            if response.clicked() {
                self.playlist_ui.toggle_management(i == 0);
            }
        }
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
            egui::Popup::menu(&mode).show(|ui| {
                for value in super::PlaybackMode::ALL {
                    if ui
                        .selectable_label(
                            value == summary.mode,
                            super::playback_mode_label(value, false),
                        )
                        .clicked()
                    {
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
        self.playlist_footer(ui, content.with_min_y(split), &summaries);
        if let Some((current, choice)) = self.show_versions(ui.ctx(), true)
            && let Some(list) = &self.library.browse
            && let Some(index) = list.entries.iter().position(|entry| entry.media == current)
        {
            if current == choice {
                self.play_browsed_entry(list.entries[index].id);
            } else {
                let mut media: Vec<_> = list.entries.iter().map(|entry| entry.media).collect();
                media[index] = choice;
                self.handle_playlist_action(crate::playlist_ui::Action::Mutate(
                    Mutation::PlayNow {
                        media,
                        start: index,
                    },
                ));
            }
        }
    }

    fn playlist_footer(
        &mut self,
        ui: &mut egui::Ui,
        footer: Rect,
        summaries: &[crate::playlist::PlaylistSummary],
    ) {
        use crate::playlist_ui::Action;
        let ready = self.library.ready;
        let selected = ready && !self.browse.selected.is_empty();
        let mut x = footer.left() + 10.;
        let mut next = |width: f32| {
            let cell =
                Rect::from_center_size(pos2(x + width / 2., footer.center().y), vec2(width, 28.));
            x += width + 6.;
            cell
        };
        for (width, label, enabled, action) in [
            (92., tr::playlist_add_files(), ready, Action::Add),
            (
                78.,
                tr::playlist_move_up(),
                selected,
                Action::MoveSelection(true),
            ),
            (
                88.,
                tr::playlist_move_down(),
                selected,
                Action::MoveSelection(false),
            ),
            (76., tr::playlist_remove(), selected, Action::Remove),
        ] {
            if button(ui, next(width), &label, false, enabled).clicked() {
                self.handle_playlist_action(action);
            }
        }
        let current = self.browse.playlist;
        let more = button(ui, next(32.), "⋯", false, selected);
        egui::Popup::menu(&more).show(|ui| {
            for (label, remove) in [
                (tr::playlist_copy_to(), false),
                (tr::playlist_move_to(), true),
            ] {
                ui.menu_button(label, |ui| {
                    for p in summaries.iter().filter(|p| Some(p.id) != current) {
                        if ui.button(p.display_name()).clicked() {
                            self.handle_playlist_action(Action::Transfer { to: p.id, remove });
                            ui.close();
                        }
                    }
                });
            }
        });
        let status = footer.with_min_x(x + 6.).with_max_x(footer.right() - 10.);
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

pub(crate) fn version_choice(version: &Version) -> String {
    let format = &version.format;
    let mut label = codec_label(format);
    let layout = layout_text(format);
    if layout != "—" && !label.ends_with(&layout) {
        label = format!("{label}   {layout}");
    }
    if let Some(duration) = format.duration_ms {
        label = format!("{label}   {}.{:03}", clock(duration), duration % 1000);
    }
    if let Some(rate) = format.data_rate_kbps {
        label = format!("{label}   {rate} kb/s");
    }
    format!("{label}   {}", version.title)
}

/// A small level mark for the playing row, in place of its number.
fn paint_level(painter: &egui::Painter, cell: Rect) {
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

pub(crate) fn chevron(painter: &egui::Painter, cell: Rect) {
    let c = pos2(cell.right() - 12., cell.center().y);
    painter.add(egui::Shape::convex_polygon(
        vec![c + vec2(-4., -2.), c + vec2(4., -2.), c + vec2(0., 2.)],
        theme::ACCENT_TEXT,
        Stroke::NONE,
    ));
}

/// A click on a row.
struct RowEvent {
    row: usize,
    column: usize,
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

/// A ruled table: the header on the side colour, equal-height rows, column
/// lines running to the bottom of the area even below the last row. Rows
/// are virtual: only those on screen are painted.
fn table(
    ui: &mut egui::Ui,
    area: Rect,
    id: &str,
    columns: &[Column],
    rows: usize,
    lit: Option<usize>,
    mut paint: impl FnMut(&egui::Painter, usize, &[Rect], Rect, &egui::Response),
) -> Vec<RowEvent> {
    let painter = ui.painter_at(area);
    let header = Rect::from_min_size(area.min, vec2(area.width(), grid::HEADER));
    painter.rect_filled(header, 0.0, theme::SIDE);
    let header_cells = cells(columns, header, header.top(), grid::HEADER);
    for (c, (cell, column)) in header_cells.iter().zip(columns).enumerate() {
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
            for i in grid::visible(ui, viewport, rows) {
                let (row, response) =
                    ui.allocate_exact_size(vec2(body.width(), grid::height(i)), Sense::click());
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
                    let x = response.interact_pointer_pos().map_or(row.left(), |p| p.x);
                    events.push(RowEvent {
                        row: i,
                        column: cells
                            .iter()
                            .position(|c| c.x_range().contains(x))
                            .unwrap_or(0),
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
        pages.selected = Some(3);
        pages.manage_versions(MediaId(3));
        pages.songs.get("all".into(), || vec![3, 1]);
        pages.found = Some(Arc::new(search::Results::default()));
        pages.use_catalog(&first);
        assert_eq!(pages.selected, Some(3));
        assert_eq!(pages.songs.get("all".into(), || unreachable!()).len(), 2);
        drop(first);
        assert!(pages.catalog.upgrade().is_none());

        pages.use_catalog(&Arc::new(Catalog::default()));
        assert!(pages.selected.is_none() && pages.versions.is_none());
        assert!(pages.songs.get("all".into(), Vec::new).is_empty());
        assert!(pages.found.is_none());
    }
    use crate::media::format::Container;

    fn version(media: i64, codec: MediaCodec) -> Version {
        Version {
            file: crate::library::catalog::VersionFile {
                media: MediaId(media),
                path: format!("/m/{media}").into(),
                stamp: None,
                unavailable: false,
            },
            content_id: None,
            title: "Song".into(),
            format: Format::new(codec, Container::Mp4),
            copies: Vec::new(),
        }
    }

    #[test]
    fn the_preferred_codec_picks_a_version_only_where_the_song_has_one() {
        let song = Song {
            title: "Song".into(),
            title_from: Origin::Tag,
            artist: Name::Unknown,
            artist_from: Origin::Tag,
            album: 0,
            album_artist: None,
            year: None,
            genre: None,
            disc: None,
            track: None,
            versions: vec![version(1, MediaCodec::Ac4), version(2, MediaCodec::Eac3)],
            favourite: false,
            edited: false,
        };
        assert_eq!(preferred_version(&song, None).file.media, MediaId(1));
        assert_eq!(
            preferred_version(&song, Some(MediaCodec::Eac3)).file.media,
            MediaId(2)
        );
        // No APAC version: the song keeps its first.
        assert_eq!(
            preferred_version(&song, Some(MediaCodec::Apac)).file.media,
            MediaId(1)
        );
    }
}
