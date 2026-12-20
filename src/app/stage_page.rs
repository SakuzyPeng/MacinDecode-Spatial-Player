//! The stage page's left column (`docs/LIBRARY_PLAN.md`, "舞台页"): the way
//! back, a switchable panel, a five-row table of how the track is played,
//! and the playback controls at the bottom.
//!
//! The scene and the meter bank to its right are drawn by `draw_scene` and
//! `draw_meter_bank`, as before.
use super::pages::button;
use super::shell::{BOTTOM_BAND, CONTROL_WIDTH, Icon, TOP_BAND, icon_button, paint_icon, text};
use super::{DecodeMetrics, PlayerApp, StatusKind, egui, theme, tr};
use crate::decoder::TrackingSummary;
use crate::playlist_ui::codec_label;
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, pos2, vec2};

const TABLE_ROW: f32 = 30.0;
const INSET: f32 = 20.0;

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
        tracking: Option<TrackingSummary>,
    ) {
        if self.lyrics_need_space(root.available_width() - CONTROL_WIDTH) {
            self.set_cover_dock(None);
            self.draw_stage_band(root);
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
                let back = Rect::from_min_size(
                    pos2(band.left() + 14.0, band.center().y - 15.0),
                    vec2(30.0, 30.0),
                );
                let label = tr::shell_back_to_library();
                if icon_button(ui, back, Icon::Back, true, false, false, &label).clicked()
                    || ui
                        .interact(
                            Rect::from_min_max(back.right_top(), pos2(band.right(), back.bottom())),
                            ui.id().with("back-label"),
                            Sense::click(),
                        )
                        .clicked()
                {
                    self.shell.leave_stage();
                }
                painter.text(
                    pos2(back.right() + 10.0, band.center().y),
                    Align2::LEFT_CENTER,
                    &label,
                    FontId::proportional(12.5),
                    theme::TEXT,
                );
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
                // These rows stay fixed when the panel above changes.
                let status = Rect::from_min_max(
                    pos2(area.left(), controls.top() - 28.0),
                    pos2(area.left() + width, controls.top()),
                );
                self.draw_stage_status(ui, status);
                let buttons = Rect::from_min_max(
                    pos2(area.left(), status.top() - 46.0),
                    pos2(area.left() + width, status.top()),
                );
                self.draw_pane_buttons(ui, buttons);
                let table = Rect::from_min_max(
                    pos2(area.left(), buttons.top() - 5.0 * TABLE_ROW - 1.0),
                    pos2(area.left() + width, buttons.top()),
                );
                self.draw_stage_table(ui, table);
                // Only this part of the column changes height with the window.
                let head = Rect::from_min_max(
                    pos2(area.left(), band.bottom()),
                    pos2(area.left() + width, table.top()),
                );
                self.draw_stage_head(ui, head, tracking);
            });
    }

    /// The column gives way to the lyrics inspector in a narrow window: the
    /// way back and the controls stay, in a band along the bottom.
    fn draw_stage_band(&mut self, root: &mut egui::Ui) {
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
                    let stop = Rect::from_center_size(
                        pos2(area.right() - 86.0, area.center().y),
                        vec2(144.0, 30.0),
                    );
                    if button(ui, stop, &tr::stage_stop_demo(), false, true).clicked() {
                        self.activate_demo(false);
                    }
                }
            });
    }

    fn stage_cover(&mut self, ui: &mut egui::Ui, cover: Rect) {
        let painter = ui.painter_at(cover);
        let side = cover.width();
        let visible = side >= 24.0 && self.preferences.lyrics.style.cover;
        self.set_cover_dock(visible.then_some(cover));
        if visible {
            if let Some(texture) = self.docked_cover(ui.ctx()) {
                let texture_size = texture.size_vec2();
                let fitted = Rect::from_center_size(
                    cover.center(),
                    texture_size * (side / texture_size.max_elem()),
                );
                painter.rect_filled(cover, 0.0, theme::STAGE);
                painter.image(
                    texture.id(),
                    fitted,
                    Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                self.cover_zoom_button(ui, fitted);
            } else {
                painter.rect_filled(cover, 0.0, theme::STAGE);
                paint_icon(&painter, cover.center(), Icon::Stage, theme::LABEL);
            }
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
    ) {
        let (title, detail) = self.stage_track();
        let pane = self.shell.stage_pane;
        if pane != Pane::NowPlaying {
            let header = zone.with_max_y(zone.top() + super::shell::CELL);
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

        // Give wrapped credits their measured height before sizing the cover.
        // Even very long tags leave half the column head available for artwork.
        if self.preferences.lyrics.style.cover {
            let top = area.top() + 16.;
            // Keep the original 56 pt slot for short credits.
            let side = (area.bottom() - top - (height + 2. * padding).max(56.))
                .max(area.height() * 0.5)
                .min(area.width());
            let cover =
                Rect::from_min_size(pos2(area.center().x - side / 2., top), vec2(side, side));
            self.stage_cover(ui, cover);
            area.min.y = cover.bottom();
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
        let cover = Rect::from_center_size(pos2(bar.left() + 34., center), vec2(40., 40.));
        self.stage_cover(ui, cover);
        let left = if self.preferences.lyrics.style.cover {
            cover.right() + 10.
        } else {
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
                super::draw_diagnostics_sidebar(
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

    fn draw_head_source_cell(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let source = self.output.settings().head_source;
        let enabled = self.owns_head_orientation()
            && !self.output.settings_pending()
            && (self.pending_output_change.is_none() || self.waiting_for_device.is_some());
        let response =
            super::shell::choice_cell(ui, rect, "stage-head-source", &source.tag(), enabled);
        if !enabled {
            response.on_hover_text(if self.output.fixed_discrete_bed() {
                tr::settings_head_paused()
            } else if !self.owns_head_orientation() {
                tr::head_system()
            } else {
                source.name()
            });
            return;
        }
        let response = response.on_hover_text(source.name());
        egui::Popup::menu(&response).show(|ui| {
            if let Some(chosen) = super::head_puck::source_choices(ui, source) {
                self.apply_head_command(super::head_puck::Command::Source(chosen), ui.ctx());
            }
        });
    }

    /// Codec, render, output, head and loudness share the same column starts.
    fn draw_stage_table(&mut self, ui: &mut egui::Ui, zone: Rect) {
        let painter = ui.painter_at(zone.expand(1.0));
        let output = self.output.snapshot();
        let decoder = self.decoder.snapshot();
        let format = self
            .playing_info()
            .and_then(|(_, info)| info.format.clone());
        let codec = if self.demo {
            tr::shell_demo_badge()
        } else {
            format.as_ref().map_or_else(|| "—".to_owned(), codec_label)
        };
        let objects = decoder.metrics().map_or(0, DecodeMetrics::object_count);
        let layout = if objects > 0 {
            tr::shell_objects(objects)
        } else {
            format
                .as_ref()
                .and_then(|f| f.layout.clone())
                .unwrap_or_else(|| "—".to_owned())
        };
        let labels = [
            tr::stage_row_codec(),
            tr::stage_row_render(),
            tr::stage_row_output(),
            tr::stage_row_head(),
            tr::shell_loudness(),
        ];
        let label_width = labels.iter().fold(64.0_f32, |width, label| {
            let name =
                painter.layout_no_wrap(label.clone(), FontId::proportional(11.), theme::LABEL);
            width.max(INSET + name.size().x.ceil())
        });
        let mut top = zone.top() + 1.;
        hline(&painter, zone.left(), zone.right(), top, theme::RULE);
        let [codec_row, render_row, device, head, loudness] = labels.map(|label| {
            let row = Rect::from_min_size(pos2(zone.left(), top), vec2(zone.width(), TABLE_ROW));
            top = row.bottom();
            hline(&painter, row.left(), row.right(), top, theme::RULE_SOFT);
            text(
                &painter,
                pos2(row.left() + INSET, row.center().y),
                label_width - INSET,
                &label,
                FontId::proportional(11.),
                theme::LABEL,
            );
            let values = row.with_min_x(row.left() + label_width);
            [
                values.with_max_x(values.center().x),
                values.with_min_x(values.center().x),
            ]
        });
        let value = |cell: Rect, label: &str, colour| {
            text(
                &painter,
                pos2(cell.left() + 10., cell.center().y),
                cell.width() - 14.,
                label,
                FontId::proportional(11.5),
                colour,
            );
        };
        value(codec_row[0], &codec, theme::TEXT);
        value(codec_row[1], &layout, theme::TEXT_SECONDARY);
        value(
            render_row[0],
            &super::backend_mode_name(self.output.settings().mode.resolved()),
            theme::TEXT,
        );
        value(
            render_row[1],
            &super::output_phase_label(output.phase()),
            theme::TEXT_SECONDARY,
        );
        self.draw_device_cell(ui, device[0].union(device[1]));
        self.draw_head_source_cell(ui, head[0]);
        let status = self.output.head_snapshot().status.name();
        value(head[1], &status, theme::TEXT_SECONDARY);
        ui.interact(head[1], ui.id().with("stage-head-status"), Sense::hover())
            .on_hover_text(status);
        self.draw_leveling_cells(ui, loudness[0], loudness[1]);
    }

    /// A synthesised demo has no bitstream. Its button restores the parked file.
    fn draw_pane_buttons(&mut self, ui: &mut egui::Ui, zone: Rect) {
        let half = (zone.width() - 2.0 * INSET - 8.0) / 2.0;
        let cell = |x| Rect::from_min_size(pos2(x, zone.center().y - 15.0), vec2(half, 30.0));
        let left = cell(zone.left() + INSET);
        if self.demo {
            if button(ui, left, &tr::stage_stop_demo(), false, true).clicked() {
                self.activate_demo(false);
            }
        } else if button(
            ui,
            left,
            &tr::stage_bitstream_details(),
            self.shell.stage_pane == Pane::Bitstream,
            self.inspected_source().is_some(),
        )
        .clicked()
        {
            self.shell.stage_pane.toggle(Pane::Bitstream);
        }
        if button(
            ui,
            cell(left.right() + 8.0),
            &tr::stage_diagnostics(),
            self.shell.stage_pane == Pane::Diagnostics,
            true,
        )
        .clicked()
        {
            self.shell.stage_pane.toggle(Pane::Diagnostics);
        }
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
        ui.interact(zone, ui.id().with("stage-status"), Sense::hover())
            .on_hover_text(message);
    }
}
