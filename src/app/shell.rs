//! The window around the pages: the navigation rail on the left and the
//! playback bar along the bottom (`docs/LIBRARY_PLAN.md`, "窗口结构").
//!
//! The stage page takes the whole window and draws neither.
use super::library_grid::Tracks;
use super::stage_page::Pane;
use super::{PlaybackMode, PlayerApp, TimelineInteraction, egui, theme, tr};
use crate::library::catalog::{Catalog, Song};
use crate::library::{MediaInfo, Origin};
use crate::playlist_ui::codec_label;
use crate::shortcuts::{Action, Shortcuts};
pub(super) use crate::ui_kit::NAV_CELL_HEIGHT as CELL;
use crate::ui_kit::{menu, table};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

pub(super) const RAIL_WIDTH: f32 = 84.0;
/// Every top toolbar; its line is at 56 px.
pub(super) const TOP_BAND: f32 = 57.0;
/// The playback bar and everything aligned with it, line included.
pub(super) const BOTTOM_BAND: f32 = 93.0;
/// The playback controls, here and on the stage page.
pub(super) const CONTROL_WIDTH: f32 = 330.0;
const ICON_BUTTON: f32 = 30.0;

/// Prefer explicit edits. The playlist may have fresher tags than the catalog.
pub(super) fn track_title<'a>(
    song: Option<&'a Song>,
    info: &'a MediaInfo,
    path: &'a std::path::Path,
) -> std::borrow::Cow<'a, str> {
    song.filter(|s| s.title_from == Origin::UserEdit)
        .map_or_else(
            || info.title(path).0,
            |s| std::borrow::Cow::Borrowed(&s.title),
        )
}

pub(super) fn track_artist<'a>(song: Option<&'a Song>, info: &'a MediaInfo) -> Option<&'a str> {
    song.filter(|s| s.artist_from == Origin::UserEdit)
        .and_then(|s| s.artist.named())
        .or_else(|| info.tags.performer())
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) enum Page {
    #[default]
    Albums,
    /// An album by its session key (`library::catalog::Album::key`).
    Album(String),
    Songs,
    Artists,
    /// An artist by name.
    Artist(String),
    Playlists,
    /// Favourite songs, albums and artists.
    Favourites,
    Search,
    Stage,
    Settings,
}

/// A cell of the rail: the page it opens, its icon and name, and the key that
/// opens the same page.
type RailCell = (Page, Icon, fn() -> String, Action);

/// From top to bottom. The last one stands at the foot.
static RAIL: [RailCell; 8] = [
    (
        Page::Albums,
        Icon::Albums,
        tr::nav_albums,
        Action::OpenAlbums,
    ),
    (Page::Songs, Icon::Songs, tr::nav_songs, Action::OpenSongs),
    (
        Page::Artists,
        Icon::Artists,
        tr::nav_artists,
        Action::OpenArtists,
    ),
    (
        Page::Playlists,
        Icon::Playlists,
        tr::nav_playlists,
        Action::OpenPlaylists,
    ),
    (
        Page::Search,
        Icon::Search,
        tr::nav_search,
        Action::OpenSearch,
    ),
    (
        Page::Favourites,
        Icon::Favourite,
        tr::nav_favourites,
        Action::OpenFavourites,
    ),
    (Page::Stage, Icon::Stage, tr::nav_stage, Action::OpenStage),
    (
        Page::Settings,
        Icon::Settings,
        tr::nav_settings,
        Action::OpenSettings,
    ),
];

impl Page {
    /// The page that a key opens, if it opens one.
    pub fn of(action: Action) -> Option<Self> {
        RAIL.iter()
            .find(|(.., key)| *key == action)
            .map(|(page, ..)| page.clone())
    }

    /// Renaming an album or setting its artist can change its session key.
    /// Follow the member tracks, including copies, while their IDs still match.
    fn follow_album(&mut self, old: &Catalog, new: &Catalog) {
        let Self::Album(key) = self else { return };
        if new.album(key).is_some() {
            return;
        }
        let Some(index) = old.album(key) else { return };
        let mut targets = old.albums[index]
            .songs
            .iter()
            .map(|&s| &old.songs[s])
            .filter_map(|v| {
                let id = v.content_id.as_ref()?;
                let song = new.song_for(v.file.media)?;
                let current = &new.songs[song];
                (current.content_id.as_ref() == Some(id)).then_some(new.songs[song].album)
            });
        // A revert can split an album across several folders. Avoid
        // picking one arbitrarily when there is no unique successor.
        *self = match targets.next() {
            Some(album) if targets.all(|other| other == album) => {
                Self::Album(new.albums[album].key.clone())
            }
            _ => Self::Albums,
        };
    }

    /// Whether this page belongs to the rail's cell for `page`.
    fn under(&self, page: &Self) -> bool {
        match self {
            Self::Album(_) => *page == Self::Albums,
            Self::Artist(_) => *page == Self::Artists,
            own => own == page,
        }
    }
}

#[cfg_attr(not(test), derive(Default))]
pub(super) struct Shell {
    pub page: Page,
    pub pages: super::pages::State,
    /// Pages to return to from a detail page.
    back: Vec<Page>,
    /// Where the stage page returns to.
    before_stage: Option<Page>,
    /// The queue panel beside the library pages.
    pub queue_open: bool,
    /// The stage has its own queue view, independent of the library panel.
    pub stage_pane: Pane,
    /// A click on the warning should reveal it even after scrolling the report.
    pub reveal_warning: bool,
    /// The size tests draw the settings page at.
    #[cfg(test)]
    pub settings_size: egui::Vec2,
}

#[cfg(test)]
impl Default for Shell {
    fn default() -> Self {
        Self {
            page: Page::default(),
            pages: super::pages::State::default(),
            back: Vec::new(),
            before_stage: None,
            queue_open: false,
            stage_pane: Pane::NowPlaying,
            reveal_warning: false,
            settings_size: egui::vec2(820.0, 640.0),
        }
    }
}

impl Shell {
    pub fn follow_albums(&mut self, old: &Catalog, new: &Catalog) {
        self.page.follow_album(old, new);
        for page in self.before_stage.iter_mut().chain(&mut self.back) {
            page.follow_album(old, new);
        }
    }

    /// Go to a page from the rail: detail history is dropped.
    pub fn open(&mut self, page: Page) {
        if page == Page::Stage {
            self.enter_stage();
            return;
        }
        self.pages.leave_page();
        self.back.clear();
        self.page = page;
    }
    /// Go to a page by its key. The rail is not on the stage, so there the
    /// stage's own key is the way back.
    pub fn follow_key(&mut self, page: Page) {
        if page == Page::Stage && self.page == Page::Stage {
            self.leave_stage();
        } else {
            self.open(page);
        }
    }
    /// Open a detail page that can return to this one.
    pub fn push(&mut self, page: Page) {
        if page != self.page {
            self.back.push(std::mem::replace(&mut self.page, page));
        }
    }
    #[cfg(test)]
    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }
    pub fn go_back(&mut self) {
        if let Some(page) = self.back.pop() {
            self.pages.leave_page();
            self.page = page;
        }
    }
    pub fn enter_stage(&mut self) {
        if self.page != Page::Stage {
            self.pages.leave_page();
            self.stage_pane = Pane::NowPlaying;
            self.before_stage = Some(std::mem::replace(&mut self.page, Page::Stage));
        }
    }
    pub fn leave_stage(&mut self) {
        if self.page == Page::Stage {
            self.page = self.before_stage.take().unwrap_or_default();
        }
    }
}

/// The line icons. Square caps and corners, no curves (visual rule 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Icon {
    Albums,
    Songs,
    Artists,
    Playlists,
    Search,
    Stage,
    Settings,
    Queue,
    Shuffle,
    Previous,
    Backward,
    Forward,
    Play,
    Pause,
    Next,
    Repeat,
    RepeatOne,
    Volume,
    Muted,
    /// The volume in percent, for a moment in the place of the speaker.
    Level(u8),
    Back,
    Add,
    OpenWindow,
    Close,
    /// A bookmark: outlined, or filled when the thing is a favourite.
    Favourite,
    Favourited,
}

/// Paint `icon` in a 16 px square around `center`.
#[allow(
    clippy::too_many_lines,
    reason = "one drawing per icon, kept side by side so they read as a set"
)]
pub(super) fn paint_icon(painter: &egui::Painter, center: Pos2, icon: Icon, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    let p = |x: f32, y: f32| pos2(center.x + x, center.y + y);
    let line = |points: &[Pos2]| {
        painter.add(egui::Shape::line(points.to_vec(), stroke));
    };
    let square = |rect: Rect| {
        painter.rect_stroke(rect, 0.0, stroke, StrokeKind::Middle);
    };
    let fill = |points: Vec<Pos2>| {
        painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
    };
    match icon {
        Icon::Albums => {
            for (x, y) in [(-7.0, -7.0), (1.0, -7.0), (-7.0, 1.0), (1.0, 1.0)] {
                square(Rect::from_min_size(p(x, y), vec2(6.0, 6.0)));
            }
        }
        Icon::Songs | Icon::Queue => {
            for y in [-5.0, 0.0, 5.0] {
                painter.rect_filled(
                    Rect::from_center_size(p(-6.0, y), vec2(2.5, 2.5)),
                    0.0,
                    color,
                );
                line(&[p(-3.0, y), p(7.0, y)]);
            }
        }
        Icon::Artists => {
            square(Rect::from_center_size(p(0.0, -3.5), vec2(6.0, 6.0)));
            line(&[p(-7.0, 7.5), p(-5.0, 2.5), p(5.0, 2.5), p(7.0, 7.5)]);
        }
        Icon::Playlists => {
            for (y, end) in [(-6.0, 7.0), (-1.5, 7.0), (3.0, 0.0), (7.0, 0.0)] {
                line(&[p(-7.0, y), p(end, y)]);
            }
            fill(vec![p(3.0, 2.0), p(8.0, 5.0), p(3.0, 8.0)]);
        }
        Icon::OpenWindow => {
            line(&[p(-1., -6.), p(-7., -6.), p(-7., 7.), p(6., 7.), p(6., 1.)]);
            line(&[p(-1., 1.), p(7., -7.)]);
            line(&[p(1., -7.), p(7., -7.), p(7., -1.)]);
        }
        Icon::Search => {
            square(Rect::from_min_size(p(-7.0, -7.0), vec2(9.0, 9.0)));
            line(&[p(2.0, 2.0), p(7.0, 7.0)]);
        }
        Icon::Stage => {
            square(Rect::from_min_size(p(-7.0, -3.0), vec2(10.0, 10.0)));
            line(&[p(-7.0, -3.0), p(-3.0, -7.0), p(7.0, -7.0), p(3.0, -3.0)]);
            line(&[p(7.0, -7.0), p(7.0, 3.0), p(3.0, 7.0)]);
        }
        Icon::Settings => {
            for (y, knob) in [(-5.0, 3.0), (0.0, -3.0), (5.0, 1.0)] {
                line(&[p(-7.0, y), p(7.0, y)]);
                painter.rect_filled(
                    Rect::from_center_size(p(knob, y), vec2(3.5, 3.5)),
                    0.0,
                    color,
                );
            }
        }
        Icon::Shuffle => {
            line(&[p(-7.0, -4.0), p(-3.0, -4.0), p(3.0, 4.0), p(6.0, 4.0)]);
            line(&[p(-7.0, 4.0), p(-3.0, 4.0), p(3.0, -4.0), p(6.0, -4.0)]);
            fill(vec![p(5.0, -7.0), p(8.5, -4.0), p(5.0, -1.0)]);
            fill(vec![p(5.0, 1.0), p(8.5, 4.0), p(5.0, 7.0)]);
        }
        Icon::Backward | Icon::Forward => {
            painter.text(
                center,
                Align2::CENTER_CENTER,
                if icon == Icon::Backward { "−5" } else { "+5" },
                FontId::monospace(13.),
                color,
            );
        }
        Icon::Previous => {
            painter.rect_filled(
                Rect::from_min_size(p(-6.0, -6.0), vec2(2.0, 12.0)),
                0.0,
                color,
            );
            fill(vec![p(6.0, -6.0), p(6.0, 6.0), p(-3.0, 0.0)]);
        }
        Icon::Next => {
            painter.rect_filled(
                Rect::from_min_size(p(4.0, -6.0), vec2(2.0, 12.0)),
                0.0,
                color,
            );
            fill(vec![p(-6.0, -6.0), p(3.0, 0.0), p(-6.0, 6.0)]);
        }
        Icon::Play => fill(vec![p(-4.0, -6.5), p(6.0, 0.0), p(-4.0, 6.5)]),
        Icon::Pause => {
            for x in [-4.5, 1.5] {
                painter.rect_filled(Rect::from_min_size(p(x, -6.0), vec2(3.0, 12.0)), 0.0, color);
            }
        }
        Icon::Repeat | Icon::RepeatOne => {
            line(&[p(-7.0, 1.0), p(-7.0, -4.0), p(5.0, -4.0)]);
            fill(vec![p(4.0, -7.0), p(8.0, -4.0), p(4.0, -1.0)]);
            line(&[p(7.0, -1.0), p(7.0, 4.0), p(-5.0, 4.0)]);
            fill(vec![p(-4.0, 1.0), p(-8.0, 4.0), p(-4.0, 7.0)]);
            if icon == Icon::RepeatOne {
                line(&[p(-1.0, -1.5), p(0.5, -2.0), p(0.5, 2.5)]);
            }
        }
        Icon::Volume | Icon::Muted => {
            painter.rect_filled(
                Rect::from_min_size(p(-8.0, -2.5), vec2(3.0, 5.0)),
                0.0,
                color,
            );
            fill(vec![p(-5.0, -2.5), p(0.0, -6.5), p(0.0, 6.5), p(-5.0, 2.5)]);
            if icon == Icon::Muted {
                line(&[p(3.0, -3.0), p(8.0, 3.0)]);
                line(&[p(8.0, -3.0), p(3.0, 3.0)]);
            } else {
                line(&[p(3.0, -3.0), p(5.0, 0.0), p(3.0, 3.0)]);
                line(&[p(5.5, -6.0), p(8.5, 0.0), p(5.5, 6.0)]);
            }
        }
        Icon::Level(percent) => {
            let size = if percent < 100 { 13. } else { 11. };
            painter.text(
                center,
                Align2::CENTER_CENTER,
                percent,
                FontId::monospace(size),
                color,
            );
        }
        Icon::Back => line(&[p(2.0, -6.0), p(-4.0, 0.0), p(2.0, 6.0)]),
        Icon::Close => {
            line(&[p(-5.0, -5.0), p(5.0, 5.0)]);
            line(&[p(5.0, -5.0), p(-5.0, 5.0)]);
        }
        Icon::Favourite => line(&[
            p(-5.0, -7.0),
            p(5.0, -7.0),
            p(5.0, 7.0),
            p(0.0, 3.0),
            p(-5.0, 7.0),
            p(-5.0, -7.0),
        ]),
        Icon::Favourited => {
            // Two convex halves; the notch makes the whole concave.
            fill(vec![
                p(-5.75, -7.75),
                p(0.0, -7.75),
                p(0.0, 3.0),
                p(-5.75, 7.75),
            ]);
            fill(vec![
                p(0.0, -7.75),
                p(5.75, -7.75),
                p(5.75, 7.75),
                p(0.0, 3.0),
            ]);
        }
        Icon::Add => {
            line(&[p(-6.0, 0.0), p(6.0, 0.0)]);
            line(&[p(0.0, -6.0), p(0.0, 6.0)]);
        }
    }
}

/// A 30 px boxed icon button (visual rule 7). `pressed` draws a toggle that
/// is on; `primary` the one solid button of a group.
pub(super) fn icon_button(
    ui: &mut egui::Ui,
    rect: Rect,
    icon: Icon,
    enabled: bool,
    pressed: bool,
    primary: bool,
    label: &str,
) -> egui::Response {
    bare_icon_button(ui, rect, icon, enabled, pressed, primary, label).on_hover_text(label)
}

/// The same without its tooltip, for one that has more to say.
fn bare_icon_button(
    ui: &mut egui::Ui,
    rect: Rect,
    icon: Icon,
    enabled: bool,
    pressed: bool,
    primary: bool,
    label: &str,
) -> egui::Response {
    let response = ui.interact(
        rect,
        ui.id()
            .with(("icon-button", rect.min.x.to_bits(), rect.min.y.to_bits())),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let painter = ui.painter();
    let (fill, ink) = match (enabled, primary, pressed) {
        (false, _, _) => (theme::SURFACE, theme::MUTED),
        (true, true, _) => (theme::ACCENT, theme::SURFACE),
        (true, false, true) => (theme::PRESSED, theme::ACCENT_TEXT),
        (true, false, false) if response.hovered() => (theme::HOVER, theme::TEXT),
        (true, false, false) => (theme::SURFACE, theme::TEXT),
    };
    painter.rect(
        rect,
        0.0,
        fill,
        Stroke::new(
            1.0,
            if primary && enabled {
                theme::ACCENT
            } else {
                theme::RULE
            },
        ),
        StrokeKind::Inside,
    );
    paint_icon(painter, rect.center(), icon, ink);
    // The name screen readers (and tests) find it by.
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, pressed, label)
    });
    response
}

/// Tell screen readers the key that does the same as a control.
fn announce_key(control: &egui::Response, keys: &Shortcuts, action: Action) {
    if let Some(key) = keys.label(action) {
        control.ctx.accesskit_node_builder(control.id, |node| {
            node.set_keyboard_shortcut(key);
        });
    }
}

fn hline(painter: &egui::Painter, left: f32, right: f32, y: f32, colour: Color32) {
    painter.line_segment(
        [pos2(left, y - 0.5), pos2(right, y - 0.5)],
        Stroke::new(1.0, colour),
    );
}

fn vline(painter: &egui::Painter, x: f32, top: f32, bottom: f32, colour: Color32) {
    painter.line_segment(
        [pos2(x - 0.5, top), pos2(x - 0.5, bottom)],
        Stroke::new(1.0, colour),
    );
}

/// Text cut to `width`, left aligned at `pos`'s vertical center.
pub(super) fn text(
    painter: &egui::Painter,
    pos: Pos2,
    width: f32,
    text: &str,
    font: FontId,
    colour: Color32,
) -> Rect {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat::simple(font, colour),
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
    let galley = painter.layout_job(job);
    let rect = Align2::LEFT_CENTER.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley, colour);
    rect
}

/// Flat menu trigger shared by the output, tracking and loudness rows.
pub(super) fn choice_cell(
    ui: &mut egui::Ui,
    rect: Rect,
    id: &'static str,
    label: &str,
    enabled: bool,
) -> egui::Response {
    let mut response = ui.interact(
        rect,
        ui.id().with(id),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, enabled, label));
    let painter = ui.painter_at(rect);
    if enabled {
        if response.hovered() {
            painter.rect_filled(rect.shrink(1.), 0., theme::HOVER);
        }
        response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    let bar = rect.height() > 40.;
    let inset = if bar && rect.width() < 75. { 3. } else { 10. };
    let arrow = enabled;
    if arrow {
        let centre = pos2(rect.right() - 11., rect.center().y);
        menu::arrow_down(&painter, centre);
    }
    let width = rect.width() - inset - if arrow { 20. } else { 4. };
    let x = if bar && arrow && id == "leveling-mode" {
        (rect.right()
            - 20.
            - painter
                .layout_no_wrap(label.to_owned(), FontId::proportional(11.5), theme::TEXT)
                .size()
                .x)
            .max(rect.left() + inset)
    } else {
        rect.left() + inset
    };
    text(
        &painter,
        pos2(x, rect.center().y),
        width,
        label,
        FontId::proportional(11.5),
        if enabled { theme::TEXT } else { theme::LABEL },
    );
    response
}

impl PlayerApp {
    /// The navigation rail. Its cells line up with the top band, the
    /// 58 px list cells and, at the bottom, the playback bar.
    pub(super) fn draw_rail(&mut self, root: &mut egui::Ui) {
        let playing = self.demo || self.cursor.is_some();
        let keys = self.preferences.shortcuts;
        let mut chosen = None;
        egui::Panel::left("rail")
            .exact_size(RAIL_WIDTH)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(theme::SIDE))
            .show(root, |ui| {
                let area = ui.max_rect();
                let painter = ui.painter().clone();
                vline(
                    &painter,
                    area.right(),
                    area.top(),
                    area.bottom(),
                    theme::RULE,
                );
                let width = area.width() - 1.0;
                let header = Rect::from_min_size(area.min, vec2(width, TOP_BAND - 1.0));
                crate::app_icon::paint(&painter, header.center(), 16.);
                let mut top = area.top() + TOP_BAND;
                hline(&painter, area.left(), area.right() - 1.0, top, theme::RULE);
                let foot = Rect::from_min_max(
                    pos2(area.left(), area.bottom() - BOTTOM_BAND + 1.0),
                    pos2(area.left() + width, area.bottom()),
                );
                hline(
                    &painter,
                    area.left(),
                    area.right() - 1.0,
                    foot.top(),
                    theme::RULE,
                );
                for (page, icon, name, key) in &RAIL {
                    let rect = if *page == Page::Settings {
                        foot
                    } else {
                        Rect::from_min_size(pos2(area.left(), top), vec2(width, CELL))
                    };
                    top += CELL;
                    let name = name();
                    let selected = self.shell.page.under(page);
                    let dot = *page == Page::Stage && playing;
                    let cell = rail_cell(ui, rect, *icon, &name, selected, dot);
                    announce_key(&cell, &keys, *key);
                    // The name is there to read, and only a key adds to it.
                    if keys.label(*key).is_some() {
                        // Beside the rail, not over the next cell.
                        let mut tip = egui::Tooltip::for_enabled(&cell);
                        tip.popup = tip.popup.align(egui::RectAlign::RIGHT);
                        tip.show(|ui| ui.label(keys.hint(&name, [*key])));
                    }
                    if cell.clicked() {
                        chosen = Some(page);
                    }
                }
            });
        if let Some(page) = chosen {
            self.shell.open(page.clone());
        }
    }

    /// The way back from the stage, for which its own key does as well.
    pub(super) fn stage_back_button(&mut self, ui: &mut egui::Ui, place: Rect) {
        let name = tr::shell_back_to_library();
        let keys = self.preferences.shortcuts;
        let button = bare_icon_button(ui, place, Icon::Back, true, false, false, &name);
        announce_key(&button, &keys, Action::OpenStage);
        let hint = keys.hint(&name, [Action::OpenStage]);
        if button.on_hover_text(hint).clicked() {
            self.shell.leave_stage();
        }
    }

    /// The playback bar: what is playing, the controls, and the output.
    pub(super) fn draw_playback_bar(
        &mut self,
        root: &mut egui::Ui,
        mirror_frame: Option<&crate::scene_view::SceneViewFrame>,
    ) {
        egui::Panel::bottom("playback-bar")
            .exact_size(BOTTOM_BAND)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(theme::BACKGROUND))
            .show(root, |ui| {
                let area = ui.max_rect();
                let painter = ui.painter().clone();
                hline(
                    &painter,
                    area.left(),
                    area.right(),
                    area.top() + 1.0,
                    theme::RULE,
                );
                let body = Rect::from_min_max(pos2(area.left(), area.top() + 1.0), area.max);
                let tracks = Tracks::new(body);
                let controls = tracks.controls(body);
                let left = Rect::from_min_max(body.min, pos2(controls.left(), body.bottom()));
                let right = Rect::from_min_max(pos2(controls.right(), body.top()), body.max);
                painter.rect_filled(controls, 0.0, theme::PANEL);
                vline(
                    &painter,
                    controls.left() + 0.5,
                    body.top(),
                    body.bottom(),
                    theme::RULE,
                );
                vline(
                    &painter,
                    controls.right() + 0.5,
                    body.top(),
                    body.bottom(),
                    theme::RULE,
                );
                self.draw_now_playing(ui, left, mirror_frame);
                self.draw_controls(ui, controls);
                self.draw_output_table(ui, right, tracks.layout);
            });
    }

    #[allow(
        clippy::too_many_lines,
        reason = "the zone's four lines are laid out in one place"
    )]
    /// Thumbnail, title, artist and format of the current source.
    fn draw_now_playing(
        &mut self,
        ui: &mut egui::Ui,
        zone: Rect,
        mirror_frame: Option<&crate::scene_view::SceneViewFrame>,
    ) {
        let painter = ui.painter_at(zone);
        let side = crate::scene3d::thumbnail::SIDE;
        let thumb = Rect::from_min_size(
            pos2(zone.left() + 20.0, zone.center().y - side / 2.0),
            vec2(side, side),
        );
        let info = self.playing_info();
        painter.rect_filled(thumb, 0.0, theme::STAGE);
        // Pausing and reaching the end both retain the source and the last
        // mirrored frame. Only a running output makes that frame live.
        if !self.output.snapshot().is_playing()
            || !self.draw_stage_thumbnail(&painter, thumb, mirror_frame)
        {
            let texture = info
                .as_ref()
                .and_then(|(_, info)| info.cover.as_deref())
                .and_then(|key| {
                    self.covers
                        .get(ui.ctx(), key, crate::library::COVER_SIZES[0])
                });
            if let Some(texture) = texture {
                painter.image(
                    texture.id(),
                    thumb,
                    Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                paint_icon(&painter, thumb.center(), Icon::Stage, theme::LABEL);
            }
        }
        painter.rect_stroke(
            thumb,
            0.0,
            Stroke::new(1.0, theme::RULE),
            StrokeKind::Inside,
        );
        if ui
            .interact(thumb, ui.id().with("open-stage"), Sense::click())
            .on_hover_text(
                self.preferences
                    .shortcuts
                    .hint(&tr::shell_open_stage(), [Action::OpenStage]),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            self.shell.enter_stage();
        }
        let left = thumb.right() + 12.0;
        let mut width = zone.right() - left - 12.0;
        // The playing song's bookmark, at the zone's right edge.
        let catalog = std::sync::Arc::clone(&self.library.catalog);
        let playing = self.playing_song().map(|index| &catalog.songs[index]);
        if let Some(song) = playing {
            let at = pos2(zone.right() - 12.0 - ICON_BUTTON, zone.center().y - 15.0);
            if zone.width() >= 300. && at.x > left + 80.0 {
                width = at.x - left - 12.0;
                if let Some(on) =
                    super::pages::favourite_button(ui, at, song.favourite, song.identified())
                {
                    self.library
                        .mutate(crate::library::Mutation::FavouriteSongs {
                            content_ids: song.content_ids().map(str::to_owned).collect(),
                            on,
                        });
                }
            }
        }
        let (title, artist, badge) = if self.demo {
            (
                tr::shell_demo_title(),
                Some(tr::shell_demo_artist()),
                Some(tr::shell_demo_badge()),
            )
        } else if let Some((path, info)) = &info {
            (
                track_title(playing, info, path).into_owned(),
                track_artist(playing, info).map(str::to_owned),
                info.format.as_ref().map(codec_label),
            )
        } else {
            (tr::shell_nothing_playing(), None, None)
        };
        let colour = if info.is_some() || self.demo {
            theme::TEXT
        } else {
            theme::LABEL
        };
        text(
            &painter,
            pos2(left, zone.center().y - 18.0),
            width,
            &title,
            FontId::proportional(13.5),
            colour,
        );
        // A library that cannot save outranks the artist.
        let library_error = self
            .library
            .error
            .as_deref()
            .map(|e| e.lines().next().unwrap_or_default().to_owned());
        if let Some(error) = &library_error {
            let line = Rect::from_min_size(pos2(left, zone.center().y - 8.0), vec2(width, 16.0));
            text(
                &painter,
                line.left_center(),
                width,
                error,
                FontId::proportional(11.0),
                theme::WARNING,
            );
            if ui
                .interact(line, ui.id().with("library-error"), Sense::click())
                .on_hover_text(self.library.error.clone().unwrap_or_default())
                .clicked()
            {
                self.shell.open(Page::Playlists);
            }
        } else if self.status.kind == super::StatusKind::Warning {
            // What went wrong with playback, wherever the user is.
            let message = self.status.text.get();
            let line = Rect::from_min_size(pos2(left, zone.center().y - 8.0), vec2(width, 16.0));
            text(
                &painter,
                line.left_center(),
                width,
                &message,
                FontId::proportional(11.0),
                theme::WARNING,
            );
            ui.interact(line, ui.id().with("status-warning"), Sense::hover())
                .on_hover_text(message);
        } else if let Some(artist) = artist {
            text(
                &painter,
                pos2(left, zone.center().y),
                width,
                &artist,
                FontId::proportional(11.5),
                theme::TEXT_SECONDARY,
            );
        }
        let mut x = left;
        if let Some(badge) = badge {
            let galley =
                painter.layout_no_wrap(badge, FontId::proportional(10.5), theme::ACCENT_TEXT);
            let rect = Rect::from_min_size(
                pos2(x, zone.center().y + 11.0),
                galley.size() + vec2(10.0, 4.0),
            );
            if rect.right() <= zone.right() - 8.0 {
                painter.rect_filled(rect, 0.0, theme::ACCENT_SOFT);
                painter.galley(rect.min + vec2(5.0, 2.0), galley, theme::ACCENT_TEXT);
                x = rect.right() + 8.0;
            }
        }
        let objects = self
            .decoder
            .snapshot()
            .metrics()
            .map_or(0, crate::decoder::DecodeMetrics::object_count);
        if objects > 0 {
            text(
                &painter,
                pos2(x, zone.center().y + 20.0),
                zone.right() - x - 8.0,
                &tr::shell_objects(objects),
                FontId::proportional(10.5),
                theme::LABEL,
            );
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "the progress row and the buttons share one layout"
    )]
    /// The progress row over nine boxed buttons, play/pause in the middle.
    /// The stage page's control block is this same control.
    pub(super) fn draw_controls(&mut self, ui: &mut egui::Ui, zone: Rect) {
        let state = self.transport_state();
        let mut selected_mode = self.effective_playback_mode();
        let mut action = None;
        let on_stage = self.shell.page == Page::Stage;
        let compact = zone.width() < CONTROL_WIDTH;
        let button_size = if compact { 26. } else { ICON_BUTTON };
        let gap = if compact { 3. } else { 4. };
        let span = 9. * button_size + 8. * gap;
        let row =
            Rect::from_center_size(pos2(zone.center().x, zone.top() + 22.0), vec2(span, 16.0));
        let timeline = progress_row(
            ui,
            row,
            &mut self.timeline_preview,
            state.duration_frames.unwrap_or(0),
            state.sample_rate,
            state.seekable,
        );

        // Nine buttons, play/pause centred.
        let y = zone.top() + if on_stage { 56. } else { 62. };
        let at = |i: f32| {
            Rect::from_center_size(
                pos2(zone.center().x + (i - 4.0) * (button_size + gap), y),
                vec2(button_size, button_size),
            )
        };
        let modes_enabled = self
            .cursor
            .as_ref()
            .is_none_or(|cursor| cursor.playlist.is_some());
        let collapsed =
            on_stage && self.lyrics_need_space(ui.ctx().content_rect().width() - CONTROL_WIDTH);
        let queue_visible = if on_stage {
            !collapsed && self.shell.stage_pane == Pane::Queue
        } else {
            self.shell.queue_open
        };
        if icon_button(
            ui,
            at(0.0),
            Icon::Queue,
            true,
            queue_visible,
            false,
            &tr::shell_queue(),
        )
        .clicked()
        {
            if collapsed {
                // Give the column back the space borrowed by the lyrics inspector.
                self.lyrics.open = false;
                self.shell.stage_pane = Pane::Queue;
            } else if on_stage {
                self.shell.stage_pane.toggle(Pane::Queue);
            } else {
                self.shell.queue_open = !self.shell.queue_open;
            }
        }
        let shuffle = selected_mode == PlaybackMode::Shuffle;
        let keys = self.preferences.shortcuts;
        if icon_button(
            ui,
            at(1.0),
            Icon::Shuffle,
            modes_enabled && !self.demo,
            shuffle,
            false,
            &super::playback_mode_label(PlaybackMode::Shuffle, false),
        )
        .clicked()
        {
            selected_mode = if shuffle {
                PlaybackMode::Sequential
            } else {
                PlaybackMode::Shuffle
            };
        }
        let (toggle, toggle_name) = if state.playing {
            (Icon::Pause, tr::transport_pause())
        } else {
            (Icon::Play, tr::transport_play())
        };
        let (back, forth) = (tr::transport_backward(), tr::transport_forward());
        let (previous, next) = (tr::transport_previous(), tr::transport_next());
        for (slot, shortcut, icon, name, enabled) in [
            (
                2.0,
                Action::Previous,
                Icon::Previous,
                previous,
                state.can_previous,
            ),
            (3.0, Action::Backward, Icon::Backward, back, state.seekable),
            (
                4.0,
                Action::PlayPause,
                toggle,
                toggle_name,
                state.can_toggle,
            ),
            (5.0, Action::Forward, Icon::Forward, forth, state.seekable),
            (6.0, Action::Next, Icon::Next, next, state.can_next),
        ] {
            let primary = shortcut == Action::PlayPause;
            let button = bare_icon_button(ui, at(slot), icon, enabled, false, primary, &name);
            announce_key(&button, &keys, shortcut);
            if button.on_hover_text(keys.hint(&name, [shortcut])).clicked() {
                action = super::transport::command(shortcut);
            }
        }
        let (repeat_icon, repeating) = match selected_mode {
            PlaybackMode::RepeatOne => (Icon::RepeatOne, true),
            PlaybackMode::RepeatAll => (Icon::Repeat, true),
            _ => (Icon::Repeat, false),
        };
        if icon_button(
            ui,
            at(7.0),
            repeat_icon,
            modes_enabled,
            repeating,
            false,
            &super::playback_mode_label(selected_mode, self.demo),
        )
        .clicked()
        {
            selected_mode = next_repeat(selected_mode, self.demo);
        }
        let level = tr::transport_volume(format!("{:.0}", self.volume * 100.0));
        let icon = self.volume_icon(ui.ctx());
        let volume = bare_icon_button(ui, at(8.0), icon, true, false, false, &level)
            .on_hover_text(super::volume_hint(self.volume, &keys));
        // As high as the timeline's half of the bar, so that the upper border
        // lies on the bar's own line and the lower one on the button's.
        let size = vec2(200., volume.rect.top() - zone.top());
        menu::panel(&volume, size.x, |ui| {
            let (row, _) = ui.allocate_exact_size(size, Sense::hover());
            let rect = Rect::from_center_size(row.center(), vec2(180., 28.));
            super::volume_control(ui, rect, &mut self.volume, &mut self.muted, &keys);
        });
        self.apply_transport(action, &timeline, selected_mode);
    }

    /// A speaker or, right after a key has changed the volume, its number.
    /// There is nothing else to see it by while the slider is closed.
    fn volume_icon(&mut self, ctx: &egui::Context) -> Icon {
        if self.muted || self.volume <= f32::EPSILON {
            return Icon::Muted;
        }
        let left = self.volume_shown.map(|end| end - ctx.input(|i| i.time));
        let Some(left) = left.filter(|left| *left > 0.) else {
            self.volume_shown = None;
            return Icon::Volume;
        };
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "from nothing to a hundred percent"
        )]
        Icon::Level((self.volume * 100.).round() as u8)
    }

    /// Both rows share the version column. The tail has room for long device names.
    fn draw_output_table(&mut self, ui: &mut egui::Ui, zone: Rect, divider: f32) {
        let painter = ui.painter_at(zone);
        let middle = zone.center().y;
        hline(
            &painter,
            zone.left(),
            zone.right(),
            middle + 0.5,
            theme::RULE_SOFT,
        );
        vline(
            &painter,
            divider + 0.5,
            zone.top(),
            zone.bottom(),
            theme::RULE_SOFT,
        );
        let top = zone.with_max_y(middle);
        let bottom = zone.with_min_y(middle + 1.);
        let label = |row: Rect, name: String| {
            let r = text(
                &painter,
                pos2(row.left() + 10., row.center().y),
                75.,
                &name,
                FontId::proportional(11.),
                theme::LABEL,
            );
            row.with_min_x(r.right() + 1.).with_max_x(divider)
        };
        let name = super::backend_mode_name(self.output.settings().mode.resolved());
        let output = tr::shell_output();
        let width = divider - zone.left();
        let name_width = painter
            .layout_no_wrap(name.clone(), FontId::proportional(11.5), theme::TEXT)
            .size()
            .x;
        let output_width = painter
            .layout_no_wrap(output.clone(), FontId::proportional(11.), theme::LABEL)
            .size()
            .x;
        let backend = top.with_max_x(divider);
        if name_width + output_width + 24. <= width {
            label(top, output);
            painter.text(
                pos2(divider - 9., top.center().y),
                Align2::RIGHT_CENTER,
                &name,
                FontId::proportional(11.5),
                theme::TEXT,
            );
        } else {
            let label_height = 16.;
            label(top.with_max_y(top.top() + label_height), output);
            let text_area = backend.with_min_y(top.top() + label_height);
            let g = painter.layout(
                name.clone(),
                FontId::proportional(10.5),
                theme::TEXT,
                width - 14.,
            );
            painter.galley(
                pos2(
                    top.left() + 8.,
                    super::settings_rows::text_top(text_area, &g),
                ),
                g,
                theme::TEXT,
            );
        }
        ui.interact(backend, ui.id().with("library-output-mode"), Sense::hover())
            .on_hover_text(name);
        // What the two menus open between: the columns' lines, the bar's upper
        // one and the one that halves it.
        let device = Rect::from_min_max(
            pos2(divider - 0.5, zone.top() - 1.),
            pos2(zone.right(), middle + 0.5),
        );
        let leveling = Rect::from_min_max(
            pos2(zone.left() - 0.5, middle - 0.5),
            pos2(divider + 0.5, zone.bottom()),
        );
        self.draw_device_cell(ui, top.with_min_x(divider), device);
        self.draw_leveling_cells(
            ui,
            label(bottom, tr::shell_loudness()),
            leveling,
            bottom.with_min_x(divider),
        );
    }

    #[cfg(macinrender_output)]
    pub(super) fn draw_leveling_cells(
        &mut self,
        ui: &mut egui::Ui,
        mode: Rect,
        lines: Rect,
        state: Rect,
    ) {
        let label = super::leveling::mode_label(self.preferences.volume_leveling);
        let response = choice_cell(ui, mode, "leveling-mode", &label, true);
        let painter = ui.painter_at(state);
        menu::show_in(&response, lines, |ui| {
            let current = &mut self.preferences.volume_leveling;
            menu::values(ui, current, super::leveling::modes());
        });
        let reading = self.loudness_cell(ui.ctx());
        ui.interact(state, ui.id().with("leveling-status"), Sense::hover())
            .on_hover_text(reading.hint);
        let bounds = text(
            &painter,
            pos2(state.left() + 10.0, state.center().y),
            state.width() - 16.0,
            &reading.label,
            FontId::proportional(11.0),
            theme::TEXT_SECONDARY,
        );
        if self.shell.page != Page::Stage
            && let Some(gain) = self.library_gain()
        {
            let galley = painter.layout_no_wrap(gain, FontId::proportional(11.), theme::LABEL);
            let x = state.right() - galley.size().x - 10.;
            if x > bounds.right() + 8. {
                painter.galley(
                    pos2(x, state.center().y - galley.size().y / 2.),
                    galley,
                    theme::LABEL,
                );
            }
        }
    }

    #[cfg(not(macinrender_output))]
    #[allow(
        clippy::unused_self,
        reason = "the same call as the build with leveling"
    )]
    pub(super) fn draw_leveling_cells(
        &mut self,
        ui: &mut egui::Ui,
        mode: Rect,
        _lines: Rect,
        state: Rect,
    ) {
        let painter = ui.painter_at(mode.union(state));
        for rect in [mode, state] {
            text(
                &painter,
                pos2(rect.left() + 10.0, rect.center().y),
                rect.width() - 14.0,
                "—",
                FontId::proportional(11.5),
                theme::MUTED,
            );
        }
    }

    /// The path and probe result of what is playing.
    pub(super) fn playing_info(
        &self,
    ) -> Option<(
        std::path::PathBuf,
        std::sync::Arc<crate::library::MediaInfo>,
    )> {
        if self.demo {
            return None;
        }
        let cursor = self.cursor.as_ref()?;
        let info = self
            .library
            .media_info
            .get(&cursor.entry.media)
            .cloned()
            .or_else(|| {
                self.library
                    .playing
                    .as_ref()
                    .and_then(|list| list.entry(cursor.entry.id))
                    .and_then(|entry| entry.info.clone())
            })
            .or_else(|| cursor.entry.info.clone())
            .unwrap_or_default();
        Some((cursor.entry.source.path().to_owned(), info))
    }

    /// The queue panel: the list playback follows, the playing row lit, a
    /// double-click to jump to another, and the way to the whole list.
    #[allow(
        clippy::too_many_lines,
        reason = "the panel's band, rows and foot are laid out in one place"
    )]
    pub(super) fn draw_queue(&mut self, root: &mut egui::Ui) {
        if !self.shell.queue_open || self.shell.page == Page::Stage {
            return;
        }
        let mut open_list = false;
        // Keep at least as much page width as the smallest supported window.
        // When a side column won't fit, put three rows above the transport.
        let spare = root.available_width() - (crate::MIN_WINDOW_WIDTH - RAIL_WIDTH);
        let below = spare < 240.0;
        let panel = if below {
            egui::Panel::bottom("queue-bottom").exact_size(table::HEADER + table::top(3))
        } else {
            egui::Panel::right("queue").exact_size(spare.min(300.0))
        };
        panel
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(theme::SIDE))
            .show(root, |ui| {
                let area = ui.max_rect();
                let painter = ui.painter_at(area);
                if below {
                    hline(
                        &painter,
                        area.left(),
                        area.right(),
                        area.top() + 1.0,
                        theme::RULE,
                    );
                } else {
                    vline(
                        &painter,
                        area.left() + 1.0,
                        area.top(),
                        area.bottom(),
                        theme::RULE,
                    );
                }
                let band = Rect::from_min_size(
                    area.min,
                    vec2(area.width(), if below { table::HEADER } else { TOP_BAND }),
                );
                hline(
                    &painter,
                    area.left(),
                    area.right(),
                    band.bottom(),
                    theme::RULE,
                );
                let list = self.library.playing.clone();
                let name = list
                    .as_ref()
                    .map_or_else(tr::shell_queue_title, |l| l.summary.display_name());
                let (open, bottom) = if below {
                    let open = Rect::from_min_size(
                        pos2(band.right() - 244.0, band.center().y - 15.0),
                        vec2(190.0, 30.0),
                    );
                    (open, area.bottom())
                } else {
                    let foot = area.with_min_y(area.bottom() - CELL);
                    hline(
                        &painter,
                        area.left(),
                        area.right(),
                        foot.top() + 1.0,
                        theme::RULE,
                    );
                    (
                        Rect::from_center_size(foot.center(), vec2(foot.width() - 40.0, 30.0)),
                        foot.top(),
                    )
                };
                text(
                    &painter,
                    pos2(band.left() + 20.0, band.center().y),
                    if below {
                        open.left() - band.left() - 32.0
                    } else {
                        band.width() - 70.0
                    },
                    &name,
                    FontId::proportional(14.0),
                    theme::TEXT,
                );
                let close = Rect::from_min_size(
                    pos2(band.right() - 44.0, band.center().y - 15.0),
                    vec2(ICON_BUTTON, ICON_BUTTON),
                );
                if icon_button(
                    ui,
                    close,
                    Icon::Close,
                    true,
                    false,
                    false,
                    &tr::shell_queue_close(),
                )
                .clicked()
                {
                    self.shell.queue_open = false;
                }
                let Some(list) = list else {
                    painter.text(
                        area.center(),
                        Align2::CENTER_CENTER,
                        tr::shell_nothing_playing(),
                        FontId::proportional(12.0),
                        theme::LABEL,
                    );
                    return;
                };
                open_list =
                    super::pages::button(ui, open, &tr::shell_queue_open_list(), false, true)
                        .clicked();
                let rows = Rect::from_min_max(
                    pos2(area.left() + 1.0, band.bottom()),
                    pos2(area.right(), bottom),
                );
                self.draw_queue_rows(ui, rows, &list);
            });
        if open_list {
            self.show_queue();
        }
    }

    /// Virtualized rows shared by the library queue and stage sidebar.
    pub(super) fn draw_queue_rows(
        &mut self,
        ui: &mut egui::Ui,
        rows: Rect,
        list: &crate::playlist::PlaylistSnapshot,
    ) {
        let mut jump = None;
        let current = self
            .cursor
            .as_ref()
            .filter(|c| c.attached)
            .map(|c| c.entry.id);
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt("queue-body").max_rect(rows));
        child.set_clip_rect(rows.intersect(ui.clip_rect()));
        child.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let scroll = queue_scroll(&child, list, current, rows.height());
        scroll.show_viewport(&mut child, |ui, viewport| {
            for index in table::visible(ui, viewport, list.entries.len()) {
                let entry = &list.entries[index];
                let (rect, response) = ui
                    .allocate_exact_size(vec2(rows.width(), table::height(index)), Sense::click());
                let playing = current == Some(entry.id);
                let painter = ui.painter();
                let fill = if playing {
                    theme::PRESSED
                } else if response.hovered() {
                    theme::HOVER
                } else {
                    theme::SIDE
                };
                painter.rect_filled(rect, 0.0, fill);
                hline(
                    painter,
                    rect.left(),
                    rect.right(),
                    rect.bottom(),
                    theme::RULE_SOFT,
                );
                let info = self
                    .library
                    .media_info
                    .get(&entry.media)
                    .or(entry.info.as_ref())
                    .cloned()
                    .unwrap_or_default();
                let catalog = &self.library.catalog;
                let song = catalog.track(entry.media);
                painter.text(
                    pos2(rect.left() + 36.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    (index + 1).to_string(),
                    FontId::monospace(11.0),
                    theme::LABEL,
                );
                let duration = info
                    .format
                    .as_ref()
                    .and_then(|f| f.duration_ms)
                    .map(crate::playlist_ui::clock)
                    .unwrap_or_default();
                painter.text(
                    pos2(rect.right() - 14.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    &duration,
                    FontId::monospace(11.0),
                    theme::LABEL,
                );
                text(
                    painter,
                    pos2(rect.left() + 48.0, rect.center().y),
                    rect.width() - 48.0 - 70.0,
                    &track_title(song, &info, entry.source.path()),
                    FontId::proportional(12.5),
                    if playing {
                        theme::ACCENT_TEXT
                    } else {
                        theme::TEXT
                    },
                );
                if queue_double_click(&response, list.summary.id, entry.id) {
                    jump = Some((list.summary.id, entry.clone()));
                }
            }
        });
        if let Some((list, entry)) = jump {
            self.activate_entry(list, entry, true, false);
        }
    }

    /// The queue is the list playback follows: open it on the playlists page.
    pub(super) fn show_queue(&mut self) {
        // The demo parks the cursor, but the queue still shows the watched
        // list. Fall back to the cursor while a new snapshot is in flight.
        if let Some(list) = self
            .library
            .playing
            .as_ref()
            .map(|list| list.summary.id)
            .or_else(|| self.cursor.as_ref().and_then(|c| c.playlist))
        {
            self.switch_playlist(list);
        }
        self.shell.queue_open = false;
        self.shell.open(Page::Playlists);
    }
}

fn queue_scroll(
    ui: &egui::Ui,
    list: &crate::playlist::PlaylistSnapshot,
    current: Option<super::EntryId>,
    height: f32,
) -> egui::ScrollArea {
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(("queue-rows", list.summary.id))
        .auto_shrink([false, false]);
    // Follow track changes, but leave manual scrolling alone between them.
    let index = current.and_then(|id| list.positions.get(&id).copied());
    let anchor = ui.make_persistent_id("queue-anchor");
    let shown = egui::Id::new((list.summary.id, current, index));
    let changed = ui.data_mut(|d| {
        let previous = d.get_temp::<egui::Id>(anchor);
        d.insert_temp(anchor, shown);
        previous != Some(shown)
    });
    if changed && let Some(index) = index {
        let center = table::top(index) + table::height(index) * 0.5;
        scroll = scroll.vertical_scroll_offset((center - height / 2.).max(0.));
    }
    scroll
}

/// egui can count the queue button and the two immediately following row
/// clicks as a triple click. Require the last pair to hit the same entry,
/// and consume the pair so a third click cannot restart playback.
fn queue_double_click(
    response: &egui::Response,
    list: super::PlaylistId,
    entry: super::EntryId,
) -> bool {
    if !response.clicked() {
        return false;
    }
    let now = response.ctx.input(|i| i.time);
    let delay = response
        .ctx
        .options(|o| o.input_options.max_double_click_delay);
    let key = egui::Id::new("queue-last-click");
    let row = egui::Id::new((list, entry));
    let multiple = response.double_clicked() || response.triple_clicked();
    response.ctx.data_mut(|d| {
        if multiple
            && d.get_temp::<(egui::Id, f64)>(key)
                .is_some_and(|(id, at)| id == row && now - at < delay)
        {
            d.remove::<(egui::Id, f64)>(key);
            true
        } else {
            d.insert_temp(key, (row, now));
            false
        }
    })
}

/// Time, a flat 4 px track with its filled part, and the duration. The
/// track takes clicks and drags when the stream can seek; `preview` follows
/// the pointer and the seek lands when the drag ends.
pub(super) fn progress_row(
    ui: &mut egui::Ui,
    row: Rect,
    preview: &mut f32,
    duration: u64,
    sample_rate: u32,
    seekable: bool,
) -> TimelineInteraction {
    let painter = ui.painter_at(row.expand(8.0));
    let at = super::normalized_frame(*preview, duration);
    painter.text(
        pos2(row.left(), row.center().y),
        Align2::LEFT_CENTER,
        super::format_timestamp(at, sample_rate),
        FontId::monospace(10.5),
        theme::LABEL,
    );
    painter.text(
        pos2(row.right(), row.center().y),
        Align2::RIGHT_CENTER,
        if duration > 0 {
            super::format_timestamp(duration, sample_rate)
        } else {
            "--:--".to_owned()
        },
        FontId::monospace(10.5),
        theme::LABEL,
    );
    let track = Rect::from_min_max(
        pos2(row.left() + 46.0, row.center().y - 2.0),
        pos2(row.right() - 46.0, row.center().y + 2.0),
    );
    let can_seek = seekable && duration > 0;
    let response = ui.interact(
        track.expand2(vec2(0.0, 6.0)),
        ui.id().with("progress"),
        if can_seek {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let mut timeline = TimelineInteraction::default();
    if let Some(pointer) = response.interact_pointer_pos()
        && can_seek
    {
        *preview = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
    }
    timeline.dragging = response.dragged() || response.is_pointer_button_down_on();
    if can_seek && (response.drag_stopped() || response.clicked()) {
        timeline.seek_target = Some(super::normalized_frame(*preview, duration));
    }
    painter.rect_filled(track, 0.0, theme::RULE_SOFT);
    let done = track.left() + track.width() * preview.clamp(0.0, 1.0);
    painter.rect_filled(
        Rect::from_min_max(track.min, pos2(done, track.bottom())),
        0.0,
        if can_seek {
            theme::ACCENT
        } else {
            theme::MUTED
        },
    );
    if can_seek && (response.hovered() || timeline.dragging) {
        painter.rect_filled(
            Rect::from_center_size(pos2(done, track.center().y), vec2(8.0, 12.0)),
            0.0,
            theme::ACCENT,
        );
    }

    timeline
}

/// Repeat cycles off → all → one → off. The demo has no "all".
fn next_repeat(mode: PlaybackMode, demo: bool) -> PlaybackMode {
    match mode {
        PlaybackMode::RepeatOne => PlaybackMode::Sequential,
        PlaybackMode::RepeatAll => PlaybackMode::RepeatOne,
        PlaybackMode::Sequential | PlaybackMode::Shuffle if demo => PlaybackMode::RepeatOne,
        PlaybackMode::Sequential | PlaybackMode::Shuffle => PlaybackMode::RepeatAll,
    }
}

fn rail_cell(
    ui: &mut egui::Ui,
    rect: Rect,
    icon: Icon,
    label: &str,
    selected: bool,
    dot: bool,
) -> egui::Response {
    let response = ui
        .interact(rect, ui.id().with(("rail", label)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, label)
    });
    let painter = ui.painter();
    let fill = if selected {
        theme::SURFACE
    } else if response.hovered() {
        theme::HOVER
    } else {
        theme::SIDE
    };
    painter.rect_filled(rect, 0.0, fill);
    if selected {
        painter.rect_filled(
            Rect::from_min_size(rect.min, vec2(3.0, rect.height())),
            0.0,
            theme::ACCENT,
        );
    }
    let ink = if selected {
        theme::ACCENT_TEXT
    } else {
        theme::TEXT_SECONDARY
    };
    // Settings occupies the taller playback band. Centre the pair in
    // whichever cell it occupies, keeping the same gap throughout the rail.
    let icon_center = rect.center() - vec2(0., 10.);
    paint_icon(painter, icon_center, icon, ink);
    if dot {
        painter.rect_filled(
            Rect::from_center_size(icon_center + vec2(12.0, -8.0), vec2(6.0, 6.0)),
            0.0,
            theme::ACCENT,
        );
    }
    painter.text(
        rect.center() + vec2(0., 10.),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.0),
        ink,
    );
    hline(
        painter,
        rect.left(),
        rect.right(),
        rect.bottom(),
        theme::RULE_SOFT,
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stage_returns_to_the_page_it_was_entered_from() {
        let mut shell = Shell::default();
        shell.open(Page::Songs);
        shell.open(Page::Stage);
        assert_eq!(shell.page, Page::Stage);
        shell.leave_stage();
        assert_eq!(shell.page, Page::Songs);
    }

    #[test]
    fn detail_pages_go_back_and_the_rail_forgets_them() {
        let mut shell = Shell::default();
        shell.push(Page::Album("a".into()));
        assert!(shell.can_go_back());
        shell.push(Page::Artist("x".into()));
        shell.go_back();
        assert_eq!(shell.page, Page::Album("a".into()));
        shell.open(Page::Artists);
        assert!(!shell.can_go_back());
    }

    #[test]
    fn repeat_cycles_and_the_demo_skips_repeat_all() {
        let mut mode = PlaybackMode::Sequential;
        let mut seen = Vec::new();
        for _ in 0..3 {
            mode = next_repeat(mode, false);
            seen.push(mode);
        }
        assert_eq!(
            seen,
            [
                PlaybackMode::RepeatAll,
                PlaybackMode::RepeatOne,
                PlaybackMode::Sequential
            ]
        );
        assert_eq!(
            next_repeat(PlaybackMode::Sequential, true),
            PlaybackMode::RepeatOne
        );
        assert_eq!(
            next_repeat(PlaybackMode::RepeatOne, true),
            PlaybackMode::Sequential
        );
    }
}
