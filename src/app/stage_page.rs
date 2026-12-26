//! The stage page's left column (`docs/LIBRARY_PLAN.md`, "舞台页"): the way
//! back, a switchable panel, a four-row table of how the track is played,
//! and the playback controls at the bottom.
//!
//! The scene and the meter bank to its right are drawn by `draw_scene` and
//! `draw_meter_bank`, as before.
use super::diagnostics::{Message, Report};
use super::pages::button;
use super::shell::{
    BOTTOM_BAND, CELL, CONTROL_WIDTH, Icon, TOP_BAND, icon_button, paint_icon, text,
};
use super::{DecodeMetrics, NOTICE_DELAY, PlayerApp, StatusKind, egui, mount, passage, theme, tr};
use crate::decoder::TrackingSummary;
use crate::playlist_ui::codec_label;
use crate::scene_view::SceneViewFrame;
use crate::ui_kit::{self, menu};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};

const INSET: f32 = 16.;
/// The panes begin where the small cover above them does, and end with the
/// buttons beside it.
pub(crate) const PANE_INSET: f32 = 14.;
pub(super) const TAB_WIDTH: f32 = 55.;
const VALUE_END: f32 = TAB_WIDTH * 4.;
/// Beside Back, a narrower space would cut the title to a few letters.
const BAND_TEXT: f32 = 96.;

/// Equal-height rows in the space between a pane's tools and the track table.
/// Scroll offsets stay in points, but both drawing and clicks use whole rows.
/// Their height follows from the pane alone: a list too short to fill it
/// leaves the rest empty, and one that grows never moves the rows it has.
#[derive(Clone, Copy)]
pub(crate) struct PaneRows {
    area: Rect,
    count: usize,
    /// How many rows fill the pane.
    fits: usize,
    pitch: f32,
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "visible rows and nonnegative scroll offsets in points"
)]
impl PaneRows {
    pub fn new(area: Rect, minimum: f32, count: usize) -> Self {
        let height = area.height().max(1.);
        let fits = ((height / minimum).floor() as usize).max(1);
        Self {
            area,
            count,
            fits,
            pitch: height / fits as f32,
        }
    }

    pub fn offset(self, index: usize) -> f32 {
        index
            .saturating_sub((self.fits - 1) / 2)
            .min(self.count.saturating_sub(self.fits)) as f32
            * self.pitch
    }

    pub fn visible(self, ui: &mut egui::Ui, viewport: Rect) -> std::ops::Range<usize> {
        let first = ((viewport.top() / self.pitch).round() as usize)
            .min(self.count.saturating_sub(self.fits));
        ui.set_height(self.pitch * self.count as f32);
        ui.add_space(self.area.top() - ui.cursor().top());
        ui.skip_ahead_auto_ids(first);
        first..(first + self.fits).min(self.count)
    }

    /// Compute each boundary from the origin to avoid cumulative rounding.
    pub fn height(self, ui: &egui::Ui, slot: usize) -> f32 {
        let bottom = if slot + 1 == self.fits {
            self.area.bottom()
        } else {
            self.area.top() + (slot + 1) as f32 * self.pitch
        };
        (bottom - ui.cursor().top()).max(0.)
    }
}

#[allow(clippy::cast_precision_loss, reason = "only visible meter slots")]
pub(super) fn meter_pitch(height: f32, count: usize) -> f32 {
    (height / count.max(1) as f32).max(24.)
}

/// Match the meter scroll area's pixel snapping even between publications.
fn meter_line(body: Rect, pitch: f32, row: f32, scale: f32) -> f32 {
    use egui::emath::GuiRounding as _;
    body.top().round_to_pixels(scale).round_ui() + row * pitch.round_ui()
}

/// The left column uses the stationary meter grid. Never move playback
/// controls when the meter list scrolls or the stream has very few objects.
#[derive(Clone, Copy)]
struct Rhythm {
    table_top: f32,
    mini: f32,
}

impl Rhythm {
    #[allow(clippy::cast_precision_loss, reason = "only visible meter slots")]
    fn new(body: Rect, count: usize, scale: f32) -> Self {
        let mut result = Self {
            table_top: body.bottom() - 124.,
            mini: CELL,
        };
        if count == 0 {
            return result;
        }
        let pitch = meter_pitch(body.height(), count);
        let line = |n: f32| meter_line(body, pitch, n, scale);
        let header = if pitch >= 46. { line(1.) } else { line(2.) } - body.top();
        if (47.5..=96.5).contains(&header) {
            result.mini = header;
        }
        let count = count as f32;
        if pitch * count <= body.height() + 0.5 {
            let span = if (28.0..=39.).contains(&pitch) {
                4.
            } else {
                (124. / pitch).round().max((108. / pitch).ceil())
            };
            let top = line(count - span);
            if span >= 1. && (108.0..=157.).contains(&(body.bottom() - top)) {
                result.table_top = top;
            }
        }
        result
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Pane {
    #[default]
    NowPlaying,
    Queue,
    Bitstream,
    Diagnostics,
}

impl Pane {
    pub(super) fn toggle(&mut self, requested: Self) {
        *self = if *self == requested {
            Self::NowPlaying
        } else {
            requested
        };
    }
}

/// The board a cover of this size is mounted on, above credits of this height.
/// Covers up to a square share one height, so that the rule below stays where
/// it is from track to track. A taller one gets more board to grow into.
fn board(zone: Rect, cover: Vec2, credits: f32) -> Rect {
    // Two cells and a message's row for the credits, or what a square board
    // leaves of them.
    let spare = zone.height() - zone.width();
    let credits = credits.max(spare.min(2.5 * CELL));
    // Even very long tags leave the board half of the column's head.
    let room = (zone.height() - credits).max(zone.height() * 0.5);
    // The board on which the cover is as wide as the buttons above. What a
    // tall window has beyond that goes to the board and the credits alike.
    let full = (zone.width() - 2. * INSET) * (cover.y / cover.x).max(1.) + 2. * INSET;
    zone.with_max_y(zone.top() + full.min(room).midpoint(room))
}

/// The band under a pane's title: its state or its filter, and the place of
/// [`pane_copy`], which is the same in every pane.
pub(crate) fn pane_band(ui: &mut egui::Ui) -> (Rect, Rect) {
    let band = super::settings_rows::band(ui, 45.);
    let row = band.with_max_y(band.bottom() - 1.);
    let row = row.shrink2(vec2(PANE_INSET, 7.));
    let button = row.with_min_x(row.right() - 102.);
    (row.with_max_x(button.left() - 6.), button)
}

/// The band's button: it copies the whole of what the pane shows.
pub(crate) fn pane_copy(
    ui: &mut egui::Ui,
    place: Rect,
    id: egui::Id,
    report: impl FnOnce() -> String,
) {
    let label = if ui_kit::copied(ui, id) {
        tr::stage_copied()
    } else {
        tr::bitstream_copy_report()
    };
    if button(ui, place, &label, false, true).clicked() {
        ui_kit::copy(ui, id, report());
    }
}

fn hline(painter: &egui::Painter, left: f32, right: f32, y: f32, colour: Color32) {
    painter.line_segment(
        [pos2(left, y - 0.5), pos2(right, y - 0.5)],
        Stroke::new(1.0, colour),
    );
}

impl PlayerApp {
    pub(super) fn stage_column_hidden(&self, ctx: &egui::Context) -> bool {
        self.shell.stage_collapsed
            || self.lyrics_need_space(ctx.content_rect().width() - CONTROL_WIDTH)
    }

    pub(super) fn stage_bank_fits(&self, ctx: &egui::Context) -> bool {
        let reserved = if self.shell.stage_collapsed {
            0.
        } else {
            CONTROL_WIDTH
        };
        !self.lyrics_need_space(ctx.content_rect().width() - reserved - super::STAGE_BANK_WIDTH)
    }

    pub(super) fn expand_stage_column(&mut self, ctx: &egui::Context) {
        self.shell.stage_collapsed = false;
        if self.lyrics_need_space(ctx.content_rect().width() - CONTROL_WIDTH) {
            self.lyrics.open = false;
        }
        ctx.request_repaint();
    }

    /// Draw last so the handle straddles the column rule. Next to a scrolling
    /// pane, keep it on the scene's inset, clear of the scrollbar.
    pub(super) fn stage_column_handle(&mut self, ui: &mut egui::Ui, area: Rect, collapsed: bool) {
        let body = area.with_min_y(area.top() + TOP_BAND);
        if body.height() < 32. || body.width() < 20. {
            return;
        }
        let on_rule = !collapsed && self.shell.stage_handle_y.is_some();
        let x = area.left() + if on_rule { -0.5 } else { 9. };
        let y = self
            .shell
            .stage_handle_y
            .unwrap_or(body.center().y)
            .clamp(body.top() + 16., body.bottom() - 16.);
        let rect = Rect::from_center_size(pos2(x, y), vec2(18., 28.));
        let (icon, label) = if collapsed {
            (Icon::Expand, tr::stage_expand_column())
        } else {
            (Icon::Back, tr::stage_collapse_column())
        };
        let mut handle = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        handle.set_clip_rect(rect.intersect(ui.ctx().content_rect()));
        if icon_button(&mut handle, rect, icon, true, false, false, &label).clicked() {
            if collapsed {
                self.expand_stage_column(ui.ctx());
            } else {
                self.shell.stage_collapsed = true;
                ui.ctx().request_repaint();
            }
        }
    }

    pub(super) fn draw_stage_column(
        &mut self,
        root: &mut egui::Ui,
        frame: Option<&SceneViewFrame>,
    ) {
        if self.stage_column_hidden(root.ctx()) {
            self.set_cover_dock(None);
            return;
        }
        self.shell.stage_handle_y = None;
        let bank_visible = self.meter_bank_open && self.stage_bank_fits(root.ctx());
        let count = if bank_visible {
            self.meter_grid.rows(frame)
        } else {
            0
        };
        let tracking = frame.map(crate::scene_view::SceneViewFrame::tracking);
        if (self.shell.stage_pane == Pane::Bitstream && self.inspected_source().is_none())
            || (self.shell.stage_pane != Pane::NowPlaying
                && !egui::Popup::is_any_open(root.ctx())
                && root.memory(|m| m.top_modal_layer().is_none())
                && root.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))
        {
            self.shell.stage_pane = Pane::NowPlaying;
        }
        egui::Panel::left("stage-column")
            .exact_size(CONTROL_WIDTH)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(theme::PANEL))
            .show(root, |ui| {
                let area = ui.max_rect();
                let painter = ui.painter().clone();
                painter.line_segment(
                    [
                        pos2(area.right() - 0.5, area.top()),
                        pos2(area.right() - 0.5, area.bottom()),
                    ],
                    Stroke::new(1.0, theme::RULE),
                );
                let width = area.width() - 1.0;
                // The way back.
                let band = Rect::from_min_size(area.min, vec2(width, TOP_BAND));
                hline(
                    &painter,
                    band.left(),
                    band.right(),
                    band.bottom(),
                    theme::RULE,
                );
                self.stage_tabs(ui, band);
                // The controls along the bottom band.
                let controls = Rect::from_min_max(
                    pos2(area.left(), area.bottom() - BOTTOM_BAND),
                    pos2(area.left() + width, area.bottom()),
                );
                hline(
                    &painter,
                    controls.left(),
                    controls.right(),
                    controls.top() + 1.0,
                    theme::RULE,
                );
                self.draw_controls(ui, controls.with_min_y(controls.top() + 1.0));
                let body = band.with_min_y(band.bottom()).with_max_y(controls.top());
                let rhythm = Rhythm::new(body, count, ui.pixels_per_point());
                let table = body.with_min_y(rhythm.table_top);
                self.draw_stage_table(ui, table);
                // A message takes one more row of the table while it stands.
                // What ends above either of them leaves its upper line alone.
                let head = body.with_max_y(table.top() - 1.);
                let row = table.translate(vec2(0., -table.height() / 4.));
                let row = row.with_max_y(table.top());
                let free = if self.draw_stage_message(ui, row) {
                    row.top() - 1.
                } else {
                    head.bottom()
                };
                self.draw_stage_head(ui, head, free, tracking, rhythm.mini);
            });
    }

    fn stage_tabs(&mut self, ui: &mut egui::Ui, band: Rect) {
        let back = Rect::from_min_size(
            pos2(band.left() + INSET, band.center().y - 15.),
            vec2(30., 30.),
        );
        self.stage_back_button(ui, back);
        let stream = if self.demo {
            tr::stage_stop_demo()
        } else {
            tr::stage_tab_stream()
        };
        let tabs = [
            (
                Pane::NowPlaying,
                tr::stage_tab_track(),
                tr::stage_tab_track(),
            ),
            (Pane::Queue, tr::stage_tab_queue(), tr::shell_queue_title()),
            (
                Pane::Bitstream,
                stream,
                if self.demo {
                    tr::stage_stop_demo()
                } else {
                    tr::stage_bitstream_details()
                },
            ),
            (
                Pane::Diagnostics,
                tr::stage_tab_diagnostics(),
                tr::stage_diagnostics(),
            ),
        ];
        let mut x = band.left() + TAB_WIDTH;
        for (pane, caption, name) in tabs {
            let cell = band.with_min_x(x).with_max_x(x + TAB_WIDTH);
            let enabled = pane != Pane::Bitstream || self.demo || self.inspected_source().is_some();
            let response = super::panel::tab(
                ui,
                cell,
                &caption,
                &name,
                self.shell.stage_pane == pane,
                enabled,
            );
            if pane == Pane::Diagnostics && self.status.kind == StatusKind::Warning {
                ui.painter().rect_filled(
                    Rect::from_center_size(
                        pos2(cell.right() - 5., cell.center().y - 10.),
                        vec2(4., 4.),
                    ),
                    0.,
                    theme::WARNING,
                );
            }
            if response.clicked() {
                if self.demo && pane == Pane::Bitstream {
                    self.activate_demo(false);
                } else {
                    self.shell.stage_pane.toggle(pane);
                }
            }
            x += TAB_WIDTH;
        }
        let song = self.playing_song().map(|i| &self.library.catalog.songs[i]);
        if let Some(on) = super::pages::favourite_button(
            ui,
            pos2(band.right() - INSET - 30., back.top()),
            song.is_some_and(|s| s.favourite),
            song.is_some_and(crate::library::catalog::Song::identified),
        ) && let Some(song) = song
        {
            self.library.mutate(super::Mutation::FavouriteSongs {
                content_ids: song.content_ids().map(str::to_owned).collect(),
                on,
            });
        }
    }

    /// While the column is hidden, keep Back, the track and the transport at
    /// the bottom.
    pub(super) fn draw_stage_band(&mut self, root: &mut egui::Ui) {
        egui::Panel::bottom("stage-band")
            .exact_size(BOTTOM_BAND)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(theme::PANEL))
            .show(root, |ui| {
                let area = ui.max_rect();
                hline(
                    ui.painter(),
                    area.left(),
                    area.right(),
                    area.top() + 1.0,
                    theme::RULE,
                );
                let back = Rect::from_min_size(
                    pos2(area.left() + 14.0, area.center().y - 15.0),
                    vec2(30.0, 30.0),
                );
                self.stage_back_button(ui, back);
                // With both side panels on the right, the demo's Stop button
                // needs the compact transport even on a wide window.
                let width = if self.demo {
                    CONTROL_WIDTH.min(area.width() - 2. * (64. + 20.))
                } else {
                    CONTROL_WIDTH
                };
                let controls = Rect::from_center_size(
                    pos2(
                        area.center().x.max(back.right() + 8.0 + width / 2.0),
                        area.center().y + 0.5,
                    ),
                    vec2(width, area.height() - 1.0),
                );
                self.draw_controls(ui, controls);
                let track = Rect::from_x_y_ranges(
                    back.right() + 14.0..=controls.left() - 16.0,
                    back.y_range().expand(5.0),
                );
                self.draw_band_track(ui, track);
                if self.demo {
                    let width = (area.right() - controls.right() - 20.).clamp(64., 144.);
                    let stop = Rect::from_center_size(
                        pos2(area.right() - 10. - width / 2., area.center().y),
                        vec2(width, 30.),
                    );
                    if button(ui, stop, &tr::stage_stop_demo(), false, true).clicked() {
                        self.activate_demo(false);
                    }
                }
            });
    }

    /// The title over the artist and album, level with Back. What the column
    /// says in a row of its own takes the place of the second line. Where the
    /// scene is too narrow for either, the mark of a message still stands.
    fn draw_band_track(&mut self, ui: &mut egui::Ui, zone: Rect) {
        let message = self.stage_message();
        let center = zone.center().y;
        let wide = zone.width() >= BAND_TEXT;
        if wide {
            let (title, detail) = self.stage_track();
            let draw = |y: f32, line: &str, size: f32, ink: Color32| {
                let font = FontId::proportional(size);
                text(
                    ui.painter(),
                    pos2(zone.left(), y),
                    zone.width(),
                    line,
                    font,
                    ink,
                );
            };
            let alone = message.is_none() && detail.is_empty();
            let above = if alone { 0. } else { 10. };
            draw(center - above, &title, 13.5, theme::TEXT);
            if message.is_none() {
                draw(center + 10., &detail, 11.5, theme::TEXT_SECONDARY);
            }
            let hint = format!("{title}\n{detail}");
            ui.interact(zone, ui.id().with("stage-band-track"), Sense::hover())
                .on_hover_text(hint.trim_end());
        }
        if let Some(message) = message {
            // The mark begins where the title does.
            let mark = pos2(zone.left() + 3., center + if wide { 10. } else { 0. });
            let line = mark + vec2(11., 0.);
            let (row, width) = if wide {
                (zone.with_min_y(center), zone.right() - line.x)
            } else {
                // Clear of the buttons on both sides in any window.
                (Rect::from_center_size(mark, vec2(14., 30.)), 0.)
            };
            self.message_line(ui, row, mark, line, width, &message);
        }
    }

    /// The cover on its board, or an empty window without one. Returns where
    /// the credits begin.
    fn stage_cover(&mut self, ui: &mut egui::Ui, zone: Rect, credits: f32) -> f32 {
        let size = self.cover_size();
        let board = board(zone, size, credits);
        self.shell.stage_handle_y = Some(board.bottom() - 0.5);
        let painter = ui.painter_at(board);
        hline(
            &painter,
            board.left(),
            board.right(),
            board.bottom(),
            theme::RULE,
        );
        let sheet = board.with_max_y(board.bottom() - 1.);
        self.board.paint(&painter, sheet);
        let slot = sheet.shrink(INSET);
        let picture = mount::fit(size, slot, ui.pixels_per_point());
        let visible = slot.size().min_elem() >= 24.;
        self.set_cover_dock(visible.then_some(picture));
        if visible {
            mount::window(&painter, picture);
            self.paint_cover(ui, picture);
        }
        board.bottom()
    }

    /// The cover beside a panel's title, too small to mount: a line around it.
    fn small_cover(&mut self, ui: &mut egui::Ui, slot: Rect) {
        let size = self.cover_size();
        let picture = mount::fit(size, slot.shrink(1.), ui.pixels_per_point());
        self.set_cover_dock(Some(picture));
        ui.painter().rect_stroke(
            picture,
            0.,
            Stroke::new(1., theme::RULE),
            egui::StrokeKind::Outside,
        );
        self.paint_cover(ui, picture);
    }

    fn paint_cover(&mut self, ui: &egui::Ui, picture: Rect) {
        if let Some(texture) = self.docked_cover(ui.ctx(), picture.size()) {
            let start = passage::here(ui.ctx());
            ui.painter().image(
                texture.id(),
                picture,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
            let end = passage::here(ui.ctx());
            self.passage.parts.mounted = Some(passage::Cover {
                at: picture,
                picture: start..end,
                trim: end..end,
            });
            self.cover_zoom_button(ui, picture);
        } else {
            ui.painter().rect_filled(picture, 0., theme::STAGE);
            paint_icon(ui.painter(), picture.center(), Icon::Stage, theme::LABEL);
        }
    }

    fn stage_track(&self) -> (String, String) {
        if self.demo {
            (tr::shell_demo_title(), tr::shell_demo_artist())
        } else if let Some((path, info)) = &self.playing_info() {
            let catalog = &self.library.catalog;
            let song = self.playing_song().map(|i| &catalog.songs[i]);
            let title = super::shell::track_title(song, info, path);
            let mut detail = super::shell::track_artist(song, info)
                .unwrap_or_default()
                .to_owned();
            let album = song
                .map(|s| &catalog.albums[s.album])
                .filter(|a| a.title_from == crate::library::Origin::UserEdit)
                .and_then(|a| a.title.named())
                .map(std::borrow::Cow::Borrowed)
                .or_else(|| info.album(path).map(|(name, _)| name));
            if let Some(album) = album {
                detail = if detail.is_empty() {
                    album.into_owned()
                } else {
                    format!("{detail} — {album}")
                };
            }
            if let Some(year) = song.and_then(|s| s.year).or(info.tags.year) {
                detail = format!("{detail} · {year}");
            }
            (title.into_owned(), detail)
        } else {
            (tr::shell_nothing_playing(), tr::status_add_or_drop())
        }
    }

    /// `free` is where a message begins, or the end of the zone without one.
    fn draw_stage_head(
        &mut self,
        ui: &mut egui::Ui,
        zone: Rect,
        free: f32,
        tracking: Option<TrackingSummary>,
        header_height: f32,
    ) {
        let (title, detail) = self.stage_track();
        let pane = self.shell.stage_pane;
        if pane != Pane::NowPlaying {
            let header = zone.with_max_y(zone.top() + header_height);
            self.pane_header(ui, header, pane, &title);
            // The last row shares its bottom rule with the table or notice.
            let body = zone.with_min_y(header.bottom()).with_max_y(free + 1.);
            if body.height() > 0. {
                self.pane_content(ui, body, pane, tracking);
            }
            return;
        }

        let mut area = zone.shrink2(vec2(INSET, 0.));
        let wrap = |text, size, colour| {
            let mut job = egui::text::LayoutJob::simple(
                text,
                FontId::proportional(size),
                colour,
                area.width(),
            );
            job.halign = egui::Align::Center;
            ui.painter().layout_job(job)
        };
        let title = wrap(title, 15., theme::TEXT);
        let mut detail = (!detail.is_empty()).then(|| wrap(detail, 11.5, theme::TEXT_SECONDARY));
        // Centre the visible glyphs as a group. Font line boxes can leave
        // uneven space above and below a mix of CJK and Latin characters.
        let below = vec2(0., title.size().y + 5.);
        let glyphs = |detail: Option<&std::sync::Arc<egui::Galley>>| {
            let mut ink = title.mesh_bounds;
            if let Some(line) = detail {
                ink = ink.union(line.mesh_bounds.translate(below));
            }
            if ink.is_positive() { ink } else { title.rect }
        };
        let mut ink = glyphs(detail.as_ref());
        let padding = 10.;

        // Give wrapped credits their measured height before sizing the board.
        if self.preferences.lyrics.style.sidebar_cover() {
            // Short credits keep a slot of 56 pt.
            let slot = (ink.height() + 2. * padding).max(56.);
            area.min.y = self.stage_cover(ui, zone, slot);
        } else {
            self.set_cover_dock(None);
        }
        // A message moves the credits only where the two would touch, and the
        // cover never. A short artist line can give way to the message in a
        // small window. Keep wrapped credits together in the scrolling area.
        if free < zone.bottom() && area.center().y + ink.height() / 2. + padding > free {
            area.max.y = free;
            if ink.height() > area.height()
                && title.rows.len() == 1
                && detail.as_ref().is_some_and(|line| line.rows.len() == 1)
            {
                detail = None;
                ink = glyphs(None);
            }
        }
        let height = ink.height();

        let paint = |painter: &egui::Painter, top: f32| {
            let origin = pos2(area.center().x, top - ink.top());
            painter.galley(origin, title, theme::TEXT);
            if let Some(detail) = detail {
                painter.galley(origin + below, detail, theme::TEXT_SECONDARY);
            }
        };
        if height <= area.height() {
            paint(&ui.painter_at(zone), area.center().y - height / 2.);
        } else {
            // Keep the table and controls fixed while the whole tag remains readable.
            let scroll = Rect::from_x_y_ranges(zone.x_range(), area.y_range());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(scroll));
            child.set_clip_rect(scroll.intersect(ui.clip_rect()));
            egui::ScrollArea::vertical()
                .id_salt(("stage-credits", self.cursor.as_ref().map(|c| c.entry.id)))
                .auto_shrink([false, false])
                .show(&mut child, |ui| {
                    let (rect, _) = ui.allocate_exact_size(
                        vec2(ui.available_width(), height + 2. * padding),
                        Sense::hover(),
                    );
                    paint(ui.painter(), rect.top() + padding);
                });
        }
    }

    fn pane_header(&mut self, ui: &mut egui::Ui, bar: Rect, pane: Pane, title: &str) {
        let painter = ui.painter_at(bar);
        hline(&painter, bar.left(), bar.right(), bar.bottom(), theme::RULE);
        let center = bar.center().y;
        let left = if self.preferences.lyrics.style.sidebar_cover() {
            let slot = pos2(bar.left() + PANE_INSET + 20., center);
            let slot = Rect::from_center_size(slot, vec2(40., 40.));
            self.small_cover(ui, slot);
            slot.right() + 10.
        } else {
            self.set_cover_dock(None);
            bar.left() + PANE_INSET
        };
        let close =
            Rect::from_center_size(pos2(bar.right() - PANE_INSET - 15., center), vec2(30., 30.));
        let open = close.translate(vec2(-36., 0.));
        let action = match pane {
            Pane::Queue => Some((
                Icon::Playlists,
                tr::shell_queue_open_list(),
                self.library.playing.is_some(),
            )),
            Pane::Bitstream => Some((Icon::OpenWindow, tr::stage_open_window(), true)),
            Pane::Diagnostics | Pane::NowPlaying => None,
        };
        let end = if action.is_some() { open } else { close };
        let width = end.left() - left - 8.;
        let label = match pane {
            Pane::Queue => {
                let title = tr::shell_queue_title();
                match &self.library.playing {
                    Some(list) if !list.summary.now_playing => {
                        let source = tr::queue_following(list.summary.display_name());
                        format!("{title} · {source}")
                    }
                    _ => title,
                }
            }
            Pane::Bitstream => tr::stage_bitstream_details(),
            Pane::Diagnostics => tr::diag_title(),
            Pane::NowPlaying => return,
        };
        text(
            &painter,
            pos2(left, center - 10.),
            width,
            &label,
            FontId::proportional(11.),
            theme::ACCENT_TEXT,
        );
        text(
            &painter,
            pos2(left, center + 9.),
            width,
            title,
            FontId::proportional(13.),
            theme::TEXT,
        );
        ui.interact(
            Rect::from_min_size(pos2(left, bar.top()), vec2(width, bar.height())),
            ui.id().with("stage-pane-title"),
            Sense::hover(),
        )
        .on_hover_text(format!("{label}\n{title}"));
        if let Some((icon, name, enabled)) = action
            && icon_button(ui, open, icon, enabled, false, false, &name).clicked()
        {
            if pane == Pane::Queue {
                self.show_queue();
            } else {
                self.bitstream_details_open = true;
            }
        }
        if icon_button(
            ui,
            close,
            Icon::Close,
            true,
            false,
            false,
            &tr::stage_back_to_track(),
        )
        .clicked()
        {
            self.shell.stage_pane = Pane::NowPlaying;
        }
    }

    fn pane_content(
        &mut self,
        ui: &mut egui::Ui,
        body: Rect,
        pane: Pane,
        tracking: Option<TrackingSummary>,
    ) {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("stage-pane", pane))
                .max_rect(body)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.set_clip_rect(
            ui.clip_rect()
                .intersect(body.with_max_y(body.bottom() - 1.)),
        );
        child.painter().rect_filled(body, 0., theme::BACKGROUND);
        match pane {
            Pane::Queue => self.queue_pane(&mut child, body),
            Pane::Bitstream => {
                if let Some(source) = self.inspected_source() {
                    let state = self.inspection.state(source.path());
                    let action = crate::bitstream_ui::draw_sidebar(&mut child, source, state);
                    self.handle_bitstream_action(action);
                }
            }
            Pane::Diagnostics => {
                let report = Report::new(
                    self.backend,
                    self.decoder.snapshot(),
                    self.output.snapshot(),
                    tracking,
                    self.stage_message(),
                );
                let reveal = std::mem::take(&mut self.shell.reveal_warning);
                super::diagnostics::draw(&mut child, &report, reveal);
            }
            Pane::NowPlaying => {}
        }
    }

    /// The tab group's left edge and last divider continue through the table.
    fn draw_stage_table(&mut self, ui: &mut egui::Ui, zone: Rect) {
        let painter = ui.painter_at(zone.expand(1.));
        let format = self
            .playing_info()
            .and_then(|(_, info)| info.format.clone());
        let codec = if self.demo {
            tr::shell_demo_badge()
        } else {
            format.as_ref().map_or_else(|| "—".into(), codec_label)
        };
        let objects = self
            .decoder
            .snapshot()
            .metrics()
            .map_or(0, DecodeMetrics::object_count);
        let layout = if objects > 0 {
            tr::shell_objects(objects)
        } else {
            format
                .as_ref()
                .map_or_else(|| "—".into(), super::layout_text)
        };
        let [codec_row, device, head, loudness] = table_cells(&painter, zone);
        let value = |cell: Rect, label: &str, ink| {
            text(
                &painter,
                pos2(cell.left() + 10., cell.center().y),
                cell.width() - 16.,
                label,
                FontId::proportional(11.),
                ink,
            );
        };
        let mut primary = codec_row[0];
        if let Some(rate) = format.as_ref().and_then(|f| f.data_rate_kbps) {
            let rate = format!("{rate} kb/s");
            let width = painter
                .layout_no_wrap(rate.clone(), FontId::proportional(10.5), theme::LABEL)
                .size()
                .x;
            painter.text(
                pos2(primary.right() - 8., primary.center().y),
                Align2::RIGHT_CENTER,
                &rate,
                FontId::proportional(10.5),
                theme::LABEL,
            );
            primary.max.x -= width + 6.;
        }
        value(primary, &codec, theme::TEXT);
        value(codec_row[1], &layout, theme::TEXT_SECONDARY);
        ui.interact(
            codec_row[0].union(codec_row[1]),
            ui.id().with("stage-codec"),
            Sense::hover(),
        )
        .on_hover_text(format!("{codec} · {layout}"));
        self.draw_device_cell(ui, device[0], menu::columns(device[0]));
        let engine = super::backend_mode_name(self.output.settings().mode.resolved());
        let phase = super::output_phase_label(self.output.snapshot().phase());
        value(device[1], &engine, theme::TEXT_SECONDARY);
        ui.interact(device[1], ui.id().with("stage-render"), Sense::hover())
            .on_hover_text(format!("{} · {engine} · {phase}", tr::stage_row_render()));
        let lines = menu::columns(head[0]);
        if let Some(source) = self.head_source_choice(ui, head[0], lines) {
            self.apply_head_command(super::head_puck::Command::Source(source), ui.ctx());
        }
        let status = self.output.head_snapshot().status;
        let status = super::head_puck::status_text(status, &self.preferences.shortcuts);
        value(head[1], &status, theme::TEXT_SECONDARY);
        ui.interact(head[1], ui.id().with("stage-head-status"), Sense::hover())
            .on_hover_text(status);
        let lines = menu::columns(loudness[0]);
        self.draw_leveling_cells(ui, loudness[0], lines, loudness[1]);
    }

    /// The silent preview is a property of the current output. Its snapshot
    /// can stay still while decoder updates replace the transient status.
    pub(super) fn stage_message(&self) -> Option<Message> {
        let stands = match self.status.kind {
            StatusKind::Quiet => false,
            StatusKind::Notice => self
                .notice_since
                .is_some_and(|since| since.elapsed() >= NOTICE_DELAY),
            StatusKind::Warning => true,
        };
        let warning = self.status.kind == StatusKind::Warning;
        let preview = self.output.snapshot().is_preview() && !warning;
        let text = match (preview, stands) {
            (false, false) => return None,
            (false, true) => self.status.text.get(),
            (true, false) => tr::preview_silent(),
            (true, true) => format!("{} · {}", tr::preview_silent(), self.status.text.get()),
        };
        Some(Message { text, warning })
    }

    /// Open the diagnostics. In a narrow window the lyrics inspector gives the
    /// column its space back.
    pub(super) fn show_diagnostics(&mut self, ctx: &egui::Context) {
        self.expand_stage_column(ctx);
        self.shell.stage_pane = Pane::Diagnostics;
    }

    /// A message in the table's columns, on a row of its own above it. The
    /// diagnostics show it themselves, in full.
    fn draw_stage_message(&mut self, ui: &mut egui::Ui, row: Rect) -> bool {
        if self.shell.stage_pane == Pane::Diagnostics {
            return false;
        }
        let Some(message) = self.stage_message() else {
            return false;
        };
        hline(
            ui.painter(),
            row.left(),
            row.right(),
            row.top(),
            theme::RULE,
        );
        let [name, cell] = super::settings_rows::cut(ui, row, TAB_WIDTH + 0.5);
        let line = pos2(cell.left() + 9.5, cell.center().y);
        let width = cell.width() - 16.;
        self.message_line(ui, row, name.center(), line, width, &message);
        true
    }

    /// The mark of a message and as much of it as `width` holds. The rest is
    /// shown on hover, and a press on a warning opens the diagnostics at it.
    fn message_line(
        &mut self,
        ui: &mut egui::Ui,
        row: Rect,
        mark: Pos2,
        line: Pos2,
        width: f32,
        message: &Message,
    ) {
        use egui::{WidgetInfo, WidgetType};
        let (colour, ink, sense, kind) = if message.warning {
            let red = theme::WARNING;
            (red, red, Sense::click(), WidgetType::Button)
        } else {
            let grey = theme::TEXT_SECONDARY;
            (theme::MUTED, grey, Sense::hover(), WidgetType::Label)
        };
        let mut mark = Rect::from_center_size(mark, vec2(6., 6.));
        if width > 0. {
            let font = FontId::proportional(11.);
            text(ui.painter(), line, width, &message.text, font, ink);
            // Letters stand a point below the middle of their line.
            mark = mark.translate(vec2(0., 1.));
        }
        ui.painter().rect_filled(mark, 0., colour);
        let response = ui.interact(row, ui.id().with("stage-message"), sense);
        response.widget_info(|| WidgetInfo::labeled(kind, true, &message.text));
        let response = response.on_hover_text(&message.text);
        if message.warning
            && response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
        {
            self.show_diagnostics(ui.ctx());
            self.shell.reveal_warning = true;
        }
    }
}

fn table_cells(painter: &egui::Painter, zone: Rect) -> [[Rect; 2]; 4] {
    let x = zone.left() + TAB_WIDTH;
    let end = zone.left() + VALUE_END;
    let mut y = zone.top();
    let cells = [
        tr::stage_row_codec(),
        tr::stage_row_output(),
        tr::stage_row_head(),
        tr::shell_loudness(),
    ]
    .map(|label| {
        hline(
            painter,
            zone.left(),
            zone.right(),
            y,
            if y <= zone.top() {
                theme::RULE
            } else {
                theme::RULE_SOFT
            },
        );
        let row = zone.with_min_y(y).with_max_y(y + zone.height() / 4.);
        y = row.bottom();
        let mut font = FontId::proportional(11.);
        if painter
            .layout_no_wrap(label.clone(), font.clone(), theme::LABEL)
            .size()
            .x
            > TAB_WIDTH - 6.
        {
            font.size = 10.;
        }
        painter.text(
            pos2(zone.left() + TAB_WIDTH / 2., row.center().y),
            Align2::CENTER_CENTER,
            label,
            font,
            theme::LABEL,
        );
        [row.with_min_x(x).with_max_x(end), row.with_min_x(end)]
    });
    for edge in [x, end] {
        super::pages::vline(
            painter,
            edge + 0.5,
            zone.top(),
            zone.bottom(),
            theme::RULE_SOFT,
        );
    }
    cells
}
