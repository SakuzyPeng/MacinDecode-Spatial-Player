//! Shared sharp-corner (`0 px`) Warm Paper UI components and 3D F3 head widget.

use std::f32::consts::FRAC_PI_2;

use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Layout, Pos2, Rect, Response, RichText, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2,
};

use crate::theme;

pub const BORDER_STRONG: Color32 = Color32::from_rgb(217, 204, 186);
pub const SUCCESS_SOFT: Color32 = Color32::from_rgb(233, 240, 233);
pub const SUCCESS_TEXT: Color32 = Color32::from_rgb(62, 90, 64);
pub const WARNING_SOFT: Color32 = Color32::from_rgb(246, 228, 225);
pub const SECTION_BG: Color32 = Color32::from_rgb(244, 237, 225);

const AXIS_X: Color32 = Color32::from_rgb(200, 75, 62);
const AXIS_Y: Color32 = Color32::from_rgb(81, 135, 86);
const AXIS_Z: Color32 = Color32::from_rgb(62, 110, 168);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeTone {
    Neutral,
    Accent,
    Success,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerTone {
    Neutral,
    Accent,
    Warning,
}

pub fn section_title(ui: &mut Ui, title: &str) {
    ui.label(
        RichText::new(title.to_uppercase())
            .size(11.0)
            .strong()
            .color(theme::MUTED),
    );
    ui.add_space(4.0);
}

pub fn card<R>(ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::NONE
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .inner_margin(egui::Margin::same(14))
        .show(ui, contents)
        .inner
}

pub fn card_flush<R>(ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::NONE
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .show(ui, contents)
        .inner
}

pub fn stage_box<R>(ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::NONE
        .fill(theme::STAGE)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .inner_margin(egui::Margin::same(10))
        .show(ui, contents)
        .inner
}

#[allow(dead_code)]
pub fn card_header(ui: &mut Ui, title: &str, right: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE
        .fill(theme::STAGE)
        .inner_margin(egui::Margin::symmetric(12, 7))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(title.to_uppercase())
                        .size(11.0)
                        .strong()
                        .color(theme::MUTED),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), right);
            });
        });
    hairline(ui);
}

pub fn hairline(ui: &mut Ui) {
    let width = ui.available_width().max(1.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, theme::BORDER);
}

pub fn banner<R>(ui: &mut Ui, tone: BannerTone, contents: impl FnOnce(&mut Ui) -> R) -> R {
    let (fill, stroke) = match tone {
        BannerTone::Neutral => (theme::STAGE, BORDER_STRONG),
        BannerTone::Accent => (theme::ACCENT_SOFT, theme::ACCENT),
        BannerTone::Warning => (WARNING_SOFT, theme::WARNING),
    };
    egui::Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke))
        .inner_margin(egui::Margin::symmetric(12, 9))
        .show(ui, contents)
        .inner
}

pub fn badge(ui: &mut Ui, text: &str, tone: BadgeTone) {
    let (fill, stroke, fg) = match tone {
        BadgeTone::Neutral => (theme::STAGE, theme::BORDER, theme::MUTED),
        BadgeTone::Accent => (theme::ACCENT_SOFT, theme::ACCENT, theme::INK),
        BadgeTone::Success => (SUCCESS_SOFT, theme::SUCCESS, SUCCESS_TEXT),
        BadgeTone::Warning => (WARNING_SOFT, theme::WARNING, theme::WARNING),
    };
    egui::Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke))
        .inner_margin(egui::Margin::symmetric(7, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).strong().color(fg));
        });
}

pub fn kpi_tile(ui: &mut Ui, label: &str, value: &str, sub: &str) {
    stage_box(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(56.0);
        ui.label(RichText::new(label).size(11.0).color(theme::MUTED));
        ui.add(
            egui::Label::new(
                RichText::new(value)
                    .size(13.0)
                    .strong()
                    .monospace()
                    .color(theme::INK),
            )
            .truncate(),
        );
        if !sub.is_empty() {
            ui.add(egui::Label::new(RichText::new(sub).size(11.0).color(theme::MUTED)).truncate());
        }
    });
}

pub fn key_value(ui: &mut Ui, key: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(key).size(12.0).color(theme::MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(egui::Label::new(RichText::new(value).size(12.0).color(theme::TEXT)).truncate());
        });
    });
}

pub fn setting_row<R>(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    control: impl FnOnce(&mut Ui) -> R,
) -> R {
    let text_width = (ui.available_width() - 72.0).max(110.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_max_width(text_width);
            ui.add(
                egui::Label::new(RichText::new(title).size(12.5).strong().color(theme::TEXT))
                    .wrap(),
            );
            if let Some(sub) = subtitle {
                ui.add(egui::Label::new(RichText::new(sub).size(11.0).color(theme::MUTED)).wrap());
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control)
            .inner
    })
    .inner
}

pub fn secondary_button(ui: &mut Ui, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(12.0).color(theme::TEXT))
            .fill(theme::SURFACE)
            .stroke(Stroke::new(1.0, BORDER_STRONG))
            .corner_radius(CornerRadius::ZERO)
            .min_size(egui::vec2(0.0, 28.0)),
    )
}

pub fn primary_button(ui: &mut Ui, text: &str) -> Response {
    ui.add(
        egui::Button::new(
            RichText::new(text)
                .size(12.0)
                .strong()
                .color(theme::SURFACE),
        )
        .fill(theme::ACCENT)
        .stroke(Stroke::new(1.0, theme::ACCENT))
        .corner_radius(CornerRadius::ZERO)
        .min_size(egui::vec2(0.0, 28.0)),
    )
}

pub fn danger_button(ui: &mut Ui, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(12.0).color(theme::WARNING))
            .fill(theme::SURFACE)
            .stroke(Stroke::new(1.0, theme::WARNING))
            .corner_radius(CornerRadius::ZERO)
            .min_size(egui::vec2(0.0, 28.0)),
    )
}

/// Sharp `0 px` mechanical toggle switch.
#[allow(dead_code)]
pub fn toggle_switch(ui: &mut Ui, on: &mut bool) -> Response {
    toggle_switch_with_label(ui, on, "")
}

/// Sharp `0 px` mechanical toggle switch with an explicit AccessKit label.
pub fn toggle_switch_with_label(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let desired = egui::vec2(40.0, 22.0);
    let (rect, mut response) = ui.allocate_exact_size(desired, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *on, label)
    });
    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
        let fill = if *on {
            theme::ACCENT_SOFT
        } else {
            theme::STAGE
        };
        let border = if *on || response.hovered() {
            theme::ACCENT
        } else {
            BORDER_STRONG
        };
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::ZERO,
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let knob_size = 16.0;
        let x = egui::lerp(
            (rect.left() + 3.0)..=(rect.right() - 3.0 - knob_size),
            how_on,
        );
        let knob = Rect::from_min_size(Pos2::new(x, rect.top() + 3.0), Vec2::splat(knob_size));
        let knob_fill = if *on { theme::ACCENT } else { theme::MUTED };
        painter.rect_filled(knob, CornerRadius::ZERO, knob_fill);
    }
    response
}

/// Sharp `ON / OFF` rectangular button for compact per-field toggles.
#[allow(dead_code)]
pub fn field_on_off(ui: &mut Ui, enabled: bool, on: &mut bool) -> Response {
    let (label, fill, border, fg) = if *on {
        ("ON", SUCCESS_SOFT, theme::SUCCESS, SUCCESS_TEXT)
    } else {
        ("OFF", WARNING_SOFT, theme::WARNING, theme::WARNING)
    };
    let mut response = ui.add_enabled(
        enabled,
        egui::Button::new(
            RichText::new(label)
                .size(11.0)
                .monospace()
                .strong()
                .color(fg),
        )
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::ZERO)
        .min_size(egui::vec2(38.0, 22.0)),
    );
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response
}

/// Sharp segmented control (`STAGE` container, active button with `ACCENT` border).
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, current: &mut T, items: &[(T, &str)]) -> bool {
    let mut changed = false;
    egui::Frame::NONE
        .fill(theme::STAGE)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for &(value, label) in items {
                    let active = *current == value;
                    let fill = if active {
                        theme::SURFACE
                    } else {
                        Color32::TRANSPARENT
                    };
                    let stroke = if active {
                        Stroke::new(1.0, theme::ACCENT)
                    } else {
                        Stroke::NONE
                    };
                    let text = if active {
                        RichText::new(label).size(12.0).strong().color(theme::INK)
                    } else {
                        RichText::new(label).size(12.0).color(theme::MUTED)
                    };
                    let btn = ui.add(
                        egui::Button::new(text)
                            .fill(fill)
                            .stroke(stroke)
                            .corner_radius(CornerRadius::ZERO)
                            .min_size(egui::vec2(0.0, 26.0)),
                    );
                    if btn.clicked() && !active {
                        *current = value;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Sidebar navigation button with a 3 px left `ACCENT` indicator when active.
#[cfg_attr(test, allow(dead_code))]
pub fn nav_item(
    ui: &mut Ui,
    selected: bool,
    label: &str,
    tag: Option<(&str, Color32)>,
    dot: Option<Color32>,
) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 34.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let fill = if selected {
            theme::SURFACE
        } else if response.hovered() {
            theme::HOVER
        } else {
            Color32::TRANSPARENT
        };
        let stroke = if selected {
            Stroke::new(1.0, theme::BORDER)
        } else {
            Stroke::NONE
        };
        painter.rect(rect, CornerRadius::ZERO, fill, stroke, StrokeKind::Inside);
        if selected {
            let bar = Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height()));
            painter.rect_filled(bar, CornerRadius::ZERO, theme::ACCENT);
        }
        let mut x = rect.left() + 12.0;
        if let Some(dot_color) = dot {
            let dot_rect =
                Rect::from_center_size(Pos2::new(x + 3.0, rect.center().y), Vec2::splat(6.0));
            painter.rect_filled(dot_rect, CornerRadius::ZERO, dot_color);
            x += 12.0;
        }
        let font = FontId::proportional(12.5);
        let text_color = if selected { theme::INK } else { theme::TEXT };
        painter.text(
            Pos2::new(x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            font,
            text_color,
        );
        if let Some((tag_text, tag_color)) = tag {
            painter.text(
                Pos2::new(rect.right() - 10.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                tag_text,
                FontId::proportional(11.0),
                tag_color,
            );
        }
    }
    response
}

/// Single-line search input with an inline `Clear` button.
pub fn search_bar(ui: &mut Ui, query: &mut String, hint: &str, width: f32) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        changed |= ui
            .add(
                egui::TextEdit::singleline(query)
                    .hint_text(hint)
                    .desired_width(width),
            )
            .changed();
        if !query.is_empty() && ui.add(egui::Button::new("Clear").small()).clicked() {
            query.clear();
            changed = true;
        }
    });
    changed
}

// =========================================================================
// 3D Voxel Listener Head + F3-Style RGB Axes (Pure egui::Painter)
// =========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeadCamera {
    #[default]
    Iso,
    Front,
    Side,
    Top,
}

impl HeadCamera {
    pub const ALL: [(Self, &'static str); 4] = [
        (Self::Iso, "3/4 View"),
        (Self::Front, "Front"),
        (Self::Side, "Side"),
        (Self::Top, "Top"),
    ];
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Head3dOutput {
    pub changed: bool,
    pub recenter: bool,
}

#[derive(Clone, Copy)]
struct Quad3 {
    verts: [[f32; 3]; 4],
    color: Color32,
    stroke: Option<Color32>,
    is_decal: bool,
}

enum DrawItem {
    Poly {
        pts: [Pos2; 4],
        depth: f32,
        fill: Color32,
        stroke: Option<Color32>,
    },
    Axis {
        p0: Pos2,
        p1: Pos2,
        depth: f32,
        color: Color32,
        label: &'static str,
    },
}

/// Renders an interactive 8×8×8 voxel listener head matching `scene3d::figure`
/// with F3-style RGB local head axes and a fixed `WORLD` reference triad.
///
/// Drag adjusts yaw & pitch; `Shift + drag` adjusts roll; double-click recenters.
#[allow(
    clippy::too_many_lines,
    reason = "3D projection, face culling, and F3 triad painting belong together"
)]
pub fn draw_head_3d(
    ui: &mut Ui,
    size: Vec2,
    angles_deg: &mut [f32; 3],
    interactive: bool,
    camera: HeadCamera,
    show_world_ref: bool,
) -> Head3dOutput {
    let sense = if interactive {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let mut output = Head3dOutput::default();

    if interactive {
        if response.double_clicked() {
            output.recenter = true;
        } else if response.dragged() {
            let delta = response.drag_delta();
            let shift = ui.input(|i| i.modifiers.shift);
            if shift {
                angles_deg[2] = (angles_deg[2] + delta.x * 0.75).clamp(-180.0, 180.0);
            } else {
                angles_deg[0] = (angles_deg[0] + delta.x * 0.75).clamp(-180.0, 180.0);
                angles_deg[1] = (angles_deg[1] - delta.y * 0.55).clamp(-85.0, 85.0);
            }
            output.changed = true;
        }
    }

    if !ui.is_rect_visible(rect) {
        return output;
    }

    let painter = ui.painter_at(rect);
    painter.rect(
        rect,
        CornerRadius::ZERO,
        theme::STAGE,
        Stroke::new(1.0, theme::BORDER),
        StrokeKind::Inside,
    );

    // Subtle architectural grid dots
    let dot_color = Color32::from_rgb(228, 217, 199);
    let mut gx = rect.left() + 14.0;
    while gx < rect.right() - 6.0 {
        let mut gy = rect.top() + 14.0;
        while gy < rect.bottom() - 6.0 {
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(gx, gy), Vec2::splat(1.5)),
                CornerRadius::ZERO,
                dot_color,
            );
            gy += 18.0;
        }
        gx += 18.0;
    }

    let cx = rect.center().x;
    let cy = rect.center().y + size.y * 0.02;
    let scale = size.x.min(size.y) * 0.215;
    let [yaw, pitch, roll] = *angles_deg;

    // 8×8×8 voxel head matching `scene3d::figure` default proportions
    let mut quads = Vec::with_capacity(24);
    push_box(
        &mut quads,
        [0.0, 0.04, 0.0],
        [1.24, 1.24, 1.24],
        [
            Color32::from_rgb(239, 229, 214), // front
            Color32::from_rgb(228, 216, 197), // back
            Color32::from_rgb(233, 222, 201), // right
            Color32::from_rgb(233, 222, 201), // left
            Color32::from_rgb(244, 236, 224), // top
            Color32::from_rgb(220, 208, 188), // bottom
        ],
        Some(theme::TEXT),
    );

    // Eyes + terracotta facing wedge (matches `scene3d::figure`)
    let fz = 0.625;
    let u = 1.24 / 8.0;
    let px = |ix: f32, iy: f32, iw: f32, ih: f32, color: Color32| Quad3 {
        verts: [
            [-0.62 + ix * u, 0.66 - (iy + ih) * u, fz],
            [-0.62 + (ix + iw) * u, 0.66 - (iy + ih) * u, fz],
            [-0.62 + (ix + iw) * u, 0.66 - iy * u, fz],
            [-0.62 + ix * u, 0.66 - iy * u, fz],
        ],
        color,
        stroke: None,
        is_decal: true,
    };
    quads.push(px(1.6, 3.3, 1.3, 1.3, theme::TEXT));
    quads.push(px(5.1, 3.3, 1.3, 1.3, theme::TEXT));
    push_box(
        &mut quads,
        [0.0, 0.02, 0.66],
        [0.22, 0.14, 0.10],
        [
            theme::ACCENT,
            theme::ACCENT,
            Color32::from_rgb(184, 105, 47),
            Color32::from_rgb(184, 105, 47),
            Color32::from_rgb(223, 140, 78),
            Color32::from_rgb(168, 92, 40),
        ],
        Some(theme::TEXT),
    );

    let light = norm3([0.45, 0.78, 0.65]);
    let mut items = Vec::with_capacity(quads.len() + 3);

    for quad in quads {
        let vv = quad
            .verts
            .map(|v| apply_cam(apply_head_pose(v, yaw, pitch, roll), camera));
        let e1 = sub3(vv[1], vv[0]);
        let e2 = sub3(vv[2], vv[0]);
        let normal = norm3(cross3(e1, e2));
        let center = [
            (vv[0][0] + vv[1][0] + vv[2][0] + vv[3][0]) * 0.25,
            (vv[0][1] + vv[1][1] + vv[2][1] + vv[3][1]) * 0.25,
            (vv[0][2] + vv[1][2] + vv[2][2] + vv[3][2]) * 0.25,
        ];
        let to_cam = norm3([-center[0], -center[1], 5.4 - center[2]]);
        if dot3(normal, to_cam) <= 0.01 {
            continue;
        }
        let shade = 0.72 + dot3(normal, light).max(0.0) * 0.34;
        let pts = vv.map(|v| project3(v, cx, cy, scale));
        items.push(DrawItem::Poly {
            pts,
            depth: center[2] + if quad.is_decal { 0.015 } else { 0.0 },
            fill: shade_color(quad.color, shade),
            stroke: quad.stroke,
        });
    }

    // F3-style RGB local head axes emerging from the cube faces
    for (from, to, color, label) in [
        ([0.62, 0.04, 0.0], [1.44, 0.04, 0.0], AXIS_X, "+X"),
        ([0.0, 0.66, 0.0], [0.0, 1.48, 0.0], AXIS_Y, "+Y"),
        ([0.0, 0.04, 0.62], [0.0, 0.04, 1.54], AXIS_Z, "+Z"),
    ] {
        let v0 = apply_cam(apply_head_pose(from, yaw, pitch, roll), camera);
        let v1 = apply_cam(apply_head_pose(to, yaw, pitch, roll), camera);
        items.push(DrawItem::Axis {
            p0: project3(v0, cx, cy, scale),
            p1: project3(v1, cx, cy, scale),
            depth: f32::midpoint(v0[2], v1[2]),
            color,
            label,
        });
    }

    items.sort_by(|a, b| {
        let da = match a {
            DrawItem::Poly { depth, .. } | DrawItem::Axis { depth, .. } => *depth,
        };
        let db = match b {
            DrawItem::Poly { depth, .. } | DrawItem::Axis { depth, .. } => *depth,
        };
        da.total_cmp(&db)
    });

    for item in items {
        match item {
            DrawItem::Poly {
                pts, fill, stroke, ..
            } => {
                let stroke = stroke.map_or(Stroke::NONE, |c| Stroke::new(1.0, c));
                painter.add(Shape::convex_polygon(pts.to_vec(), fill, stroke));
            }
            DrawItem::Axis {
                p0,
                p1,
                color,
                label,
                ..
            } => {
                painter.line_segment([p0, p1], Stroke::new(3.6, theme::INK));
                painter.line_segment([p0, p1], Stroke::new(2.0, color));
                painter.rect_filled(
                    Rect::from_center_size(p1, Vec2::splat(5.0)),
                    CornerRadius::ZERO,
                    color,
                );
                let dir = (p1 - p0).normalized();
                painter.text(
                    p1 + dir * 11.0,
                    egui::Align2::CENTER_CENTER,
                    label,
                    FontId::monospace(10.5),
                    color,
                );
            }
        }
    }

    if show_world_ref && size.x >= 180.0 && size.y >= 150.0 {
        draw_world_triad(&painter, rect, camera);
    }

    // Top-left compact HUD readout
    let hud_text = format!("Y {yaw:+.0}° · P {pitch:+.0}° · R {roll:+.0}°");
    let hud_rect = Rect::from_min_size(rect.min + egui::vec2(6.0, 6.0), egui::vec2(142.0, 20.0));
    painter.rect(
        hud_rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(255, 254, 250, 232),
        Stroke::new(1.0, theme::BORDER),
        StrokeKind::Inside,
    );
    painter.text(
        hud_rect.center(),
        egui::Align2::CENTER_CENTER,
        hud_text,
        FontId::monospace(10.5),
        theme::MUTED,
    );

    output
}

fn draw_world_triad(painter: &egui::Painter, rect: Rect, camera: HeadCamera) {
    let box_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 8.0, rect.bottom() - 56.0),
        egui::vec2(58.0, 48.0),
    );
    painter.rect(
        box_rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(255, 254, 250, 228),
        Stroke::new(1.0, theme::BORDER),
        StrokeKind::Inside,
    );
    painter.text(
        Pos2::new(box_rect.left() + 5.0, box_rect.top() + 8.0),
        egui::Align2::LEFT_CENTER,
        "WORLD",
        FontId::monospace(8.5),
        theme::MUTED,
    );
    let origin = Pos2::new(box_rect.center().x, box_rect.bottom() - 18.0);
    let r = 14.0;
    let mut axes = [
        ([1.0, 0.0, 0.0], AXIS_X),
        ([0.0, 1.0, 0.0], AXIS_Y),
        ([0.0, 0.0, 1.0], AXIS_Z),
    ]
    .map(|(v, c)| (apply_cam(v, camera), c));
    axes.sort_by(|a, b| a.0[2].total_cmp(&b.0[2]));
    for (tv, color) in axes {
        let tip = Pos2::new(origin.x + tv[0] * r, origin.y - tv[1] * r);
        painter.line_segment([origin, tip], Stroke::new(2.6, theme::INK));
        painter.line_segment([origin, tip], Stroke::new(1.4, color));
    }
    painter.rect_filled(
        Rect::from_center_size(origin, Vec2::splat(3.0)),
        CornerRadius::ZERO,
        theme::INK,
    );
}

fn push_box(
    out: &mut Vec<Quad3>,
    center: [f32; 3],
    size: [f32; 3],
    colors: [Color32; 6],
    stroke: Option<Color32>,
) {
    let [cx, cy, cz] = center;
    let [hx, hy, hz] = [size[0] * 0.5, size[1] * 0.5, size[2] * 0.5];
    let p = [
        [cx - hx, cy - hy, cz + hz],
        [cx + hx, cy - hy, cz + hz],
        [cx + hx, cy + hy, cz + hz],
        [cx - hx, cy + hy, cz + hz],
        [cx - hx, cy - hy, cz - hz],
        [cx + hx, cy - hy, cz - hz],
        [cx + hx, cy + hy, cz - hz],
        [cx - hx, cy + hy, cz - hz],
    ];
    let faces = [
        ([p[0], p[1], p[2], p[3]], colors[0]),
        ([p[5], p[4], p[7], p[6]], colors[1]),
        ([p[1], p[5], p[6], p[2]], colors[2]),
        ([p[4], p[0], p[3], p[7]], colors[3]),
        ([p[3], p[2], p[6], p[7]], colors[4]),
        ([p[4], p[5], p[1], p[0]], colors[5]),
    ];
    for (verts, color) in faces {
        out.push(Quad3 {
            verts,
            color,
            stroke,
            is_decal: false,
        });
    }
}

fn apply_head_pose(v: [f32; 3], yaw_deg: f32, pitch_deg: f32, roll_deg: f32) -> [f32; 3] {
    let p = rot_z(v, -roll_deg.to_radians());
    let p = rot_x(p, -pitch_deg.to_radians());
    rot_y(p, yaw_deg.to_radians())
}

fn apply_cam(v: [f32; 3], camera: HeadCamera) -> [f32; 3] {
    match camera {
        HeadCamera::Iso => rot_x(rot_y(v, -0.52), 0.36),
        HeadCamera::Front => rot_x(v, 0.12),
        HeadCamera::Side => rot_x(rot_y(v, -FRAC_PI_2), 0.10),
        HeadCamera::Top => rot_x(v, FRAC_PI_2 - 0.08),
    }
}

fn rot_x(v: [f32; 3], a: f32) -> [f32; 3] {
    let (s, c) = a.sin_cos();
    [v[0], v[1] * c - v[2] * s, v[1] * s + v[2] * c]
}

fn rot_y(v: [f32; 3], a: f32) -> [f32; 3] {
    let (s, c) = a.sin_cos();
    [v[0] * c + v[2] * s, v[1], -v[0] * s + v[2] * c]
}

fn rot_z(v: [f32; 3], a: f32) -> [f32; 3] {
    let (s, c) = a.sin_cos();
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c, v[2]]
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norm3(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
    [v[0] / len, v[1] / len, v[2] / len]
}

fn project3(v: [f32; 3], cx: f32, cy: f32, scale: f32) -> Pos2 {
    let cam_dist = 5.4;
    let z = (cam_dist - v[2]).max(0.6);
    let f = (cam_dist / z) * scale;
    Pos2::new(cx + v[0] * f, cy - v[1] * f)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn shade_color(c: Color32, factor: f32) -> Color32 {
    let f = factor.clamp(0.0, 1.5);
    let ch = |v: u8| (f32::from(v) * f).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(ch(c.r()), ch(c.g()), ch(c.b()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_click_recenters_without_requesting_a_manual_pose() {
        let ctx = egui::Context::default();
        let pos = egui::pos2(60.0, 60.0);
        let mut angles = [15.0, 5.0, -3.0];
        let mut recentered = false;
        for frame in 0..5 {
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if frame > 0 {
                events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: frame % 2 == 1,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let mut output = ctx.run_ui(
                egui::RawInput {
                    time: Some(f64::from(frame) * 0.04),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let gesture = draw_head_3d(
                        ui,
                        egui::vec2(180.0, 160.0),
                        &mut angles,
                        true,
                        HeadCamera::Front,
                        false,
                    );
                    assert!(!gesture.changed);
                    recentered |= gesture.recenter;
                },
            );
            output.textures_delta.clear();
        }
        assert!(recentered);
    }
}
