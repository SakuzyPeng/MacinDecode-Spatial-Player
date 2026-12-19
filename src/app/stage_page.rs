//! The stage page's left column (`docs/LIBRARY_PLAN.md`, "舞台页"): the way
//! back, what is playing, a five-row table of how it is played, the two
//! detail windows, and the playback controls at the bottom.
//!
//! The scene and the meter bank to its right are drawn by `draw_scene` and
//! `draw_meter_bank`, as before.
#![allow(
    clippy::cast_precision_loss,
    reason = "row and button indexes below ten"
)]
use super::shell::{BOTTOM_BAND, CONTROL_WIDTH, Icon, TOP_BAND, icon_button, paint_icon, text};
use super::{DecodeMetrics, PlayerApp, StatusKind, egui, theme, tr};
use crate::playlist_ui::codec_label;
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, pos2, vec2};

const TABLE_ROW: f32 = 30.0;
const INSET: f32 = 20.0;

fn hline(painter: &egui::Painter, left: f32, right: f32, y: f32, colour: Color32) {
    painter.line_segment(
        [pos2(left, y - 0.5), pos2(right, y - 0.5)],
        Stroke::new(1.0, colour),
    );
}

impl PlayerApp {
    pub(super) fn draw_stage_column(&mut self, root: &mut egui::Ui) {
        if self.lyrics_need_space(root.available_width() - CONTROL_WIDTH) {
            self.draw_stage_band(root);
            return;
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
                // From the bottom up: the status line, the two windows, the table.
                let status = Rect::from_min_max(
                    pos2(area.left(), controls.top() - 28.0),
                    pos2(area.left() + width, controls.top()),
                );
                self.draw_stage_status(ui, status);
                let buttons = Rect::from_min_max(
                    pos2(area.left(), status.top() - 46.0),
                    pos2(area.left() + width, status.top()),
                );
                self.draw_window_buttons(ui, buttons);
                let table = Rect::from_min_max(
                    pos2(area.left(), buttons.top() - 5.0 * TABLE_ROW - 1.0),
                    pos2(area.left() + width, buttons.top()),
                );
                self.draw_stage_table(ui, table);
                // What is playing takes what is left.
                let head = Rect::from_min_max(
                    pos2(area.left(), band.bottom()),
                    pos2(area.left() + width, table.top()),
                );
                self.draw_stage_head(ui, head);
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
            });
    }

    /// The cover, as large as the column allows, over the title and
    /// "artist — album · year".
    fn draw_stage_head(&mut self, ui: &mut egui::Ui, zone: Rect) {
        let painter = ui.painter_at(zone);
        let side = (zone.width() - 2.0 * INSET)
            .min(zone.height() - 72.0)
            .max(0.0);
        let cover = Rect::from_min_size(
            pos2(zone.center().x - side / 2.0, zone.top() + 16.0),
            vec2(side, side),
        );
        let info = self.playing_info();
        self.set_cover_dock((side >= 24.0).then_some(cover));
        if side >= 24.0 {
            // The track's artwork; the library thumbnail until it loads.
            let texture = self.docked_cover(ui.ctx()).or_else(|| {
                info.as_ref()
                    .and_then(|(_, info)| info.cover.as_deref())
                    .and_then(|key| {
                        self.covers
                            .get(ui.ctx(), key, crate::library::COVER_SIZES[2])
                    })
            });
            if let Some(texture) = texture.filter(|_| !self.cover_on_stage()) {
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
            } else {
                painter.rect_filled(cover, 0.0, theme::STAGE);
                paint_icon(&painter, cover.center(), Icon::Stage, theme::LABEL);
            }
        }
        let (title, detail) = if self.demo {
            (tr::shell_demo_title(), tr::shell_demo_artist())
        } else if let Some((path, info)) = &info {
            let mut detail = info.tags.performer().unwrap_or_default().to_owned();
            if let Some((album, _)) = info.album(path) {
                detail = if detail.is_empty() {
                    album.into_owned()
                } else {
                    format!("{detail} — {album}")
                };
            }
            if let Some(year) = info.tags.year {
                detail = format!("{detail} · {year}");
            }
            (info.title(path).0.into_owned(), detail)
        } else {
            (tr::shell_nothing_playing(), String::new())
        };
        let y = cover.bottom() + 22.0;
        text(
            &painter,
            pos2(zone.left() + INSET, y),
            zone.width() - 2.0 * INSET,
            &title,
            FontId::proportional(15.0),
            theme::TEXT,
        );
        text(
            &painter,
            pos2(zone.left() + INSET, y + 22.0),
            zone.width() - 2.0 * INSET,
            &detail,
            FontId::proportional(11.5),
            theme::TEXT_SECONDARY,
        );
    }

    /// Codec, render, output, head and leveling: a label and two values each.
    #[allow(
        clippy::too_many_lines,
        reason = "five rows gathered from five controllers, drawn in one place"
    )]
    fn draw_stage_table(&mut self, ui: &mut egui::Ui, zone: Rect) {
        let painter = ui.painter_at(zone.expand(1.0));
        let label_width = 64.0;
        let value_width = (zone.width() - label_width) / 2.0;
        let output = self.output.snapshot().clone();
        let decoder = self.decoder.snapshot().clone();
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
        let settings = self.output.settings().clone();
        let head = self.output.head_snapshot();
        // The mode, then the measured loudness of APAC with loudness
        // metadata, else what measuring is doing.
        #[cfg(macinrender_output)]
        let leveling = (
            super::leveling::mode_label(self.preferences.volume_leveling),
            self.apac_loudness(ui.ctx()).unwrap_or_else(|| {
                if self.preferences.volume_leveling == crate::preferences::LevelingMode::Off {
                    "—".to_owned()
                } else {
                    self.leveling_status()
                }
            }),
        );
        #[cfg(not(macinrender_output))]
        let leveling = ("—".to_owned(), "—".to_owned());
        let rows = [
            (tr::stage_row_codec(), codec, layout),
            (
                tr::stage_row_render(),
                super::backend_mode_name(settings.mode.resolved()),
                super::output_phase_label(output.phase()),
            ),
            (tr::stage_row_output(), String::new(), String::new()),
            (
                tr::stage_row_head(),
                settings.head_source.name(),
                head.status.name(),
            ),
            (tr::stage_row_leveling(), leveling.0, leveling.1),
        ];
        hline(
            &painter,
            zone.left(),
            zone.right(),
            zone.top() + 1.0,
            theme::RULE,
        );
        for (i, (label, first, second)) in rows.iter().enumerate() {
            let top = zone.top() + 1.0 + i as f32 * TABLE_ROW;
            let row = Rect::from_min_size(pos2(zone.left(), top), vec2(zone.width(), TABLE_ROW));
            hline(
                &painter,
                row.left(),
                row.right(),
                row.bottom(),
                theme::RULE_SOFT,
            );
            text(
                &painter,
                pos2(row.left() + INSET, row.center().y),
                label_width - INSET,
                label,
                FontId::proportional(11.0),
                theme::LABEL,
            );
            if i == 2 {
                // The device: a chooser across both value cells.
                let cell = Rect::from_min_max(
                    pos2(row.left() + label_width, row.top() + 3.0),
                    pos2(row.right() - 10.0, row.bottom() - 3.0),
                );
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(cell)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                super::ui_kit::control_row(&mut child);
                child.spacing_mut().interact_size.y = cell.height();
                self.device_combo(&mut child, cell.width());
                continue;
            }
            for (j, value) in [first, second].into_iter().enumerate() {
                let left = row.left() + label_width + j as f32 * value_width;
                text(
                    &painter,
                    pos2(left + 8.0, row.center().y),
                    value_width - 12.0,
                    value,
                    FontId::proportional(11.5),
                    if j == 0 {
                        theme::TEXT
                    } else {
                        theme::TEXT_SECONDARY
                    },
                );
            }
        }
    }

    /// The bitstream and diagnostics windows.
    fn draw_window_buttons(&mut self, ui: &mut egui::Ui, zone: Rect) {
        let half = (zone.width() - 2.0 * INSET - 8.0) / 2.0;
        let labels = [tr::stage_bitstream_details(), tr::stage_diagnostics()];
        for (i, label) in labels.iter().enumerate() {
            let rect = Rect::from_min_size(
                pos2(
                    zone.left() + INSET + i as f32 * (half + 8.0),
                    zone.center().y - 15.0,
                ),
                vec2(half, 30.0),
            );
            let response = ui
                .interact(rect, ui.id().with(("stage-window", i)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let painter = ui.painter();
            painter.rect(
                rect,
                0.0,
                if response.hovered() {
                    theme::HOVER
                } else {
                    theme::SURFACE
                },
                Stroke::new(1.0, theme::RULE),
                egui::StrokeKind::Inside,
            );
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(12.0),
                theme::TEXT,
            );
            if response.clicked() {
                if i == 0 {
                    self.bitstream_details_open = !self.bitstream_details_open;
                } else {
                    self.diagnostics_open = !self.diagnostics_open;
                }
            }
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
