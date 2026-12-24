//! The stage page's left column (`docs/LIBRARY_PLAN.md`, "舞台页"): the way
//! back, a switchable panel, a four-row table of how the track is played,
//! and the playback controls at the bottom.
//!
//! The scene and the meter bank to its right are drawn by `draw_scene` and
//! `draw_meter_bank`, as before.
use super::pages::button;
use super::shell::{
    BOTTOM_BAND, CELL, CONTROL_WIDTH, Icon, TOP_BAND, icon_button, paint_icon, text,
};
use super::{DecodeMetrics, PlayerApp, StatusKind, egui, mount, theme, tr};
use crate::decoder::TrackingSummary;
use crate::playlist_ui::codec_label;
use crate::ui_kit::menu;
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};

const INSET: f32 = 16.;
const STATUS_HEIGHT: f32 = 28.;
const TAB_WIDTH: f32 = 55.;
const VALUE_END: f32 = TAB_WIDTH * 4.;

#[allow(clippy::cast_precision_loss, reason = "only visible meter slots")]
pub(super) fn meter_pitch(height: f32, count: usize) -> f32 {
    (height / count.max(1) as f32).max(24.)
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
        use egui::emath::GuiRounding as _;
        let mut result = Self {
            table_top: body.bottom() - 124.,
            mini: CELL,
        };
        if count == 0 {
            return result;
        }
        let pitch = meter_pitch(body.height(), count);
        let origin = body.top().round_to_pixels(scale).round_ui();
        let line = |n: f32| origin + n * pitch.round_ui();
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
    // Two cells for the credits, or what a square board leaves of them.
    let spare = zone.height() - zone.width();
    let credits = credits.max(spare.min(2. * CELL));
    // Even very long tags leave the board half of the column's head.
    let room = (zone.height() - credits).max(zone.height() * 0.5);
    // The board on which the cover is as wide as the buttons above. What a
    // tall window has beyond that goes to the board and the credits alike.
    let full = (zone.width() - 2. * INSET) * (cover.y / cover.x).max(1.) + 2. * INSET;
    zone.with_max_y(zone.top() + full.min(room).midpoint(room))
}

/// An empty window is square.
fn cover_size(texture: Option<&egui::TextureHandle>) -> Vec2 {
    texture.map_or(Vec2::splat(1.), egui::TextureHandle::size_vec2)
}

fn hline(painter: &egui::Painter, left: f32, right: f32, y: f32, colour: Color32) {
    painter.line_segment(
        [pos2(left, y - 0.5), pos2(right, y - 0.5)],
        Stroke::new(1.0, colour),
    );
}

impl PlayerApp {
    pub(super) fn draw_stage_column(
        &mut self,
        root: &mut egui::Ui,
        frame: Option<&crate::scene_view::SceneViewFrame>,
    ) {
        let bank_visible = self.meter_bank_open
            && !self.lyrics_need_space(
                root.ctx().content_rect().width() - CONTROL_WIDTH - super::STAGE_BANK_WIDTH,
            );
        let count = frame.filter(|_| bank_visible).map_or(0, |f| {
            f.objects().len() + usize::from(f.hidden_objects() > 0)
        });
        let tracking = frame.map(crate::scene_view::SceneViewFrame::tracking);
        if self.lyrics_need_space(root.available_width() - CONTROL_WIDTH) {
            self.set_cover_dock(None);
            return;
        }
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
                let status = body
                    .with_min_y(table.top() - STATUS_HEIGHT)
                    .with_max_y(table.top());
                self.draw_stage_status(ui, status);
                self.draw_stage_head(ui, body.with_max_y(status.top()), tracking, rhythm.mini);
            });
    }

    fn stage_tabs(&mut self, ui: &mut egui::Ui, band: Rect) {
        let back = Rect::from_min_size(
            pos2(band.left() + INSET, band.center().y - 15.),
            vec2(30., 30.),
        );
        if icon_button(
            ui,
            back,
            Icon::Back,
            true,
            false,
            false,
            &tr::shell_back_to_library(),
        )
        .clicked()
        {
            self.shell.leave_stage();
        }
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
            if pane == Pane::Diagnostics && matches!(self.status.kind, StatusKind::Warning) {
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

    /// The column gives way to the lyrics inspector in a narrow window: the
    /// way back and the controls stay, in a band along the bottom.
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
                if icon_button(
                    ui,
                    back,
                    Icon::Back,
                    true,
                    false,
                    false,
                    &tr::shell_back_to_library(),
                )
                .clicked()
                {
                    self.shell.leave_stage();
                }
                let controls = Rect::from_center_size(
                    pos2(
                        area.center()
                            .x
                            .max(back.right() + 8.0 + CONTROL_WIDTH / 2.0),
                        area.center().y + 0.5,
                    ),
                    vec2(CONTROL_WIDTH, area.height() - 1.0),
                );
                self.draw_controls(ui, controls);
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

    /// The cover on its board, or an empty window without one. Returns where
    /// the credits begin.
    fn stage_cover(&mut self, ui: &mut egui::Ui, zone: Rect, credits: f32) -> f32 {
        let texture = self.docked_cover(ui.ctx());
        let size = cover_size(texture.as_ref());
        let board = board(zone, size, credits);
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
        let picture = mount::fit(size, sheet.shrink(INSET), ui.pixels_per_point());
        let visible = picture.width().min(picture.height()) >= 24.;
        self.set_cover_dock(visible.then_some(picture));
        if visible {
            mount::window(&painter, picture);
            self.paint_cover(ui, picture, texture.as_ref());
        }
        board.bottom()
    }

    /// The cover beside a panel's title, too small to mount: a line around it.
    fn small_cover(&mut self, ui: &mut egui::Ui, slot: Rect) {
        let texture = self.docked_cover(ui.ctx());
        let size = cover_size(texture.as_ref());
        let picture = mount::fit(size, slot.shrink(1.), ui.pixels_per_point());
        self.set_cover_dock(Some(picture));
        ui.painter().rect_stroke(
            picture,
            0.,
            Stroke::new(1., theme::RULE),
            egui::StrokeKind::Outside,
        );
        self.paint_cover(ui, picture, texture.as_ref());
    }

    fn paint_cover(&mut self, ui: &egui::Ui, picture: Rect, texture: Option<&egui::TextureHandle>) {
        if let Some(texture) = texture {
            ui.painter().image(
                texture.id(),
                picture,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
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
            (tr::shell_nothing_playing(), String::new())
        }
    }

    fn draw_stage_head(
        &mut self,
        ui: &mut egui::Ui,
        zone: Rect,
        tracking: Option<TrackingSummary>,
        header_height: f32,
    ) {
        let (title, detail) = self.stage_track();
        let pane = self.shell.stage_pane;
        if pane != Pane::NowPlaying {
            let header = zone.with_max_y(zone.top() + header_height);
            self.pane_header(ui, header, pane, &title);
            let body = zone.with_min_y(header.bottom());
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
        let detail = (!detail.is_empty()).then(|| wrap(detail, 11.5, theme::TEXT_SECONDARY));
        // Centre the visible glyphs as a group. Font line boxes can leave
        // uneven space above and below a mix of CJK and Latin characters.
        let below = vec2(0., title.size().y + 5.);
        let mut ink = title.mesh_bounds;
        if let Some(line) = &detail {
            ink = ink.union(line.mesh_bounds.translate(below));
        }
        if !ink.is_positive() {
            ink = title.rect;
        }
        let height = ink.height();
        let padding = 10.;

        // Give wrapped credits their measured height before sizing the board.
        if self.preferences.lyrics.style.cover {
            // Short credits keep a slot of 56 pt.
            area.min.y = self.stage_cover(ui, zone, (height + 2. * padding).max(56.));
        } else {
            self.set_cover_dock(None);
        }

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
            let scroll = zone.with_min_y(area.top());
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
        let left = if self.preferences.lyrics.style.cover {
            let slot = Rect::from_center_size(pos2(bar.left() + 34., center), vec2(40., 40.));
            self.small_cover(ui, slot);
            slot.right() + 10.
        } else {
            self.set_cover_dock(None);
            bar.left() + 14.
        };
        let close = Rect::from_center_size(pos2(bar.right() - 29., center), vec2(30., 30.));
        let open = close.translate(vec2(-36., 0.));
        let width = open.left() - left - 8.;
        let label = match pane {
            Pane::Queue => {
                self.library
                    .playing
                    .as_ref()
                    .map_or_else(tr::shell_queue_title, |list| {
                        format!(
                            "{} · {}",
                            tr::shell_queue_title(),
                            list.summary.display_name()
                        )
                    })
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
        let (icon, action, enabled) = if pane == Pane::Queue {
            (
                Icon::Playlists,
                tr::shell_queue_open_list(),
                self.library.playing.is_some(),
            )
        } else {
            (Icon::OpenWindow, tr::stage_open_window(), true)
        };
        if icon_button(ui, open, icon, enabled, false, false, &action).clicked() {
            match pane {
                Pane::Queue => self.show_queue(),
                Pane::Bitstream => self.bitstream_details_open = true,
                Pane::Diagnostics => self.diagnostics_open = true,
                Pane::NowPlaying => {}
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
        child.set_clip_rect(ui.clip_rect().intersect(body));
        child.painter().rect_filled(body, 0., theme::BACKGROUND);
        match pane {
            Pane::Queue => {
                if let Some(list) = self
                    .library
                    .playing
                    .clone()
                    .filter(|list| !list.entries.is_empty())
                {
                    self.draw_queue_rows(&mut child, body, &list);
                } else {
                    child.centered_and_justified(|ui| ui.label(tr::playlist_empty()));
                }
            }
            Pane::Bitstream => {
                if let Some(source) = self.inspected_source() {
                    let state = self.inspection.state(source.path());
                    let action = crate::bitstream_ui::draw_sidebar(&mut child, source, state);
                    self.handle_bitstream_action(action);
                }
            }
            Pane::Diagnostics => {
                super::diagnostics::draw_sidebar(
                    &mut child,
                    self.backend,
                    self.decoder.snapshot(),
                    self.output.snapshot(),
                    tracking,
                );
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
        let status = self.output.head_snapshot().status.name();
        value(head[1], &status, theme::TEXT_SECONDARY);
        ui.interact(head[1], ui.id().with("stage-head-status"), Sense::hover())
            .on_hover_text(status);
        let lines = menu::columns(loudness[0]);
        self.draw_leveling_cells(ui, loudness[0], lines, loudness[1]);
    }

    /// The status line: what the player is doing, or what went wrong.
    fn draw_stage_status(&mut self, ui: &mut egui::Ui, zone: Rect) {
        let painter = ui.painter_at(zone);
        let colour = if matches!(self.status.kind, StatusKind::Warning) {
            theme::WARNING
        } else {
            theme::LABEL
        };
        painter.rect_filled(
            Rect::from_center_size(
                pos2(zone.left() + INSET + 3.0, zone.center().y),
                vec2(6.0, 6.0),
            ),
            0.0,
            self.status.color(),
        );
        let message = self.status.text.get();
        text(
            &painter,
            pos2(zone.left() + INSET + 14.0, zone.center().y),
            zone.width() - 2.0 * INSET - 14.0,
            &message,
            FontId::proportional(11.0),
            colour,
        );
        let warning = matches!(self.status.kind, StatusKind::Warning);
        let status = ui
            .interact(
                zone,
                ui.id().with("stage-status"),
                if warning {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            )
            .on_hover_text(message);
        if warning
            && status
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
        {
            self.shell.stage_pane = Pane::Diagnostics;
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
