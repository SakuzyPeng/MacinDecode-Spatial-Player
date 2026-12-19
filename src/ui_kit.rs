//! Shared sharp-corner (`0 px`) Warm Paper UI components and interactive head preview.

pub use crate::scene3d::head_preview::HeadCamera;

use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Layout, Pos2, Rect, Response, RichText, Sense,
    Stroke, StrokeKind, Ui, Vec2,
};

use crate::i18n::tr;
use crate::theme;

pub const BORDER_STRONG: Color32 = theme::RULE;
pub const SUCCESS_SOFT: Color32 = Color32::from_rgb(233, 240, 233);
pub const SUCCESS_TEXT: Color32 = Color32::from_rgb(62, 90, 64);
pub const WARNING_SOFT: Color32 = Color32::from_rgb(246, 228, 225);
pub const SECTION_BG: Color32 = Color32::from_rgb(244, 237, 225);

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
    Warning,
}

/// Match egui's `CollapsingHeader` while keeping the whole custom header clickable.
pub fn paint_disclosure_icon(ui: &mut Ui, response: &Response, center: Pos2, open: bool) {
    let (mut icon, _) = ui.spacing().icon_rectangles(response.rect);
    icon.set_center(center);
    egui::collapsing_header::paint_default_icon(
        ui,
        if open { 1.0 } else { 0.0 },
        &response.clone().with_new_rect(icon),
    );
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
        BannerTone::Warning => (WARNING_SOFT, theme::WARNING),
    };
    egui::Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke))
        .inner_margin(egui::Margin::symmetric(12, 9))
        .show(ui, contents)
        .inner
}

fn badge_colours(tone: BadgeTone) -> (Color32, Color32, Color32) {
    match tone {
        BadgeTone::Neutral => (theme::STAGE, theme::BORDER, theme::MUTED),
        BadgeTone::Accent => (theme::ACCENT_SOFT, theme::ACCENT, theme::INK),
        BadgeTone::Success => (SUCCESS_SOFT, theme::SUCCESS, SUCCESS_TEXT),
        BadgeTone::Warning => (WARNING_SOFT, theme::WARNING, theme::WARNING),
    }
}

pub const CONTROL_HEIGHT: f32 = 32.0;
pub const COMPACT_CONTROL_WIDTH: f32 = 52.0;
// Each side of the group has a one-point border and two points of padding.
pub const SEGMENT_HEIGHT: f32 = CONTROL_HEIGHT - 6.;

/// Applied locally so compact lists and toolbar popups keep their own metrics.
pub fn control_row(ui: &mut Ui) {
    ui.spacing_mut().interact_size.y = CONTROL_HEIGHT;
    ui.spacing_mut().button_padding.y = 3.0;
    disable_expansion(ui);
}

pub fn compact_controls(ui: &mut Ui) {
    control_row(ui);
    ui.spacing_mut().item_spacing = egui::vec2(6., 6.);
    ui.spacing_mut().button_padding.x = 6.;
    ui.spacing_mut().interact_size.y = 28.;
}

fn disable_expansion(ui: &mut Ui) {
    let widgets = &mut ui.visuals_mut().widgets;
    for state in [
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        state.expansion = 0.;
    }
}

/// Reserve the final height before placing the first label. A horizontal
/// layout growing to fit a later control won't recenter earlier widgets.
pub fn horizontal_controls<R>(ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), CONTROL_HEIGHT),
        Layout::left_to_right(Align::Center).with_main_wrap(true),
        |ui| {
            control_row(ui);
            contents(ui)
        },
    )
    .inner
}

/// A passive value aligned with a form control, including its painted border.
pub fn control_badge(ui: &mut Ui, text: &str, tone: BadgeTone) -> Response {
    let (fill, stroke, fg) = badge_colours(tone);
    let padding = 8.0;
    let galley = egui::WidgetText::from(RichText::new(text).size(11.5).strong().color(fg))
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            (ui.available_size_before_wrap().x - 2.0 * padding).max(1.0),
            egui::TextStyle::Body,
        );
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(
            (galley.size().x + 2.0 * padding).max(COMPACT_CONTROL_WIDTH),
            CONTROL_HEIGHT,
        ),
        Sense::hover(),
    );
    ui.painter().rect(
        rect,
        CornerRadius::ZERO,
        fill,
        Stroke::new(1., stroke),
        StrokeKind::Inside,
    );
    ui.painter().galley(
        egui::pos2(
            rect.center().x - galley.size().x / 2.,
            rect.center().y - galley.size().y / 2.,
        ),
        galley,
        fg,
    );
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), text));
    response
}

pub fn badge(ui: &mut Ui, text: &str, tone: BadgeTone) {
    let (fill, stroke, fg) = badge_colours(tone);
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
        // Reserve the same text row even when a neighbouring tile alone has a note.
        ui.add(egui::Label::new(RichText::new(sub).size(11.0).color(theme::MUTED)).truncate());
    });
}

#[cfg(any(macinrender_output, windows_spatial_output, posebridge_input))]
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
        let title =
            egui::Label::new(RichText::new(title).size(12.5).strong().color(theme::TEXT)).wrap();
        if let Some(sub) = subtitle {
            ui.vertical(|ui| {
                ui.set_max_width(text_width);
                ui.add(title);
                ui.add(egui::Label::new(RichText::new(sub).size(11.0).color(theme::MUTED)).wrap());
            });
        } else {
            ui.allocate_ui(egui::vec2(text_width, ui.spacing().interact_size.y), |ui| {
                ui.add(title);
            });
        }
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

/// A radio button drawn as a square, the way design A draws every choice.
pub fn radio_value<T: PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    value: T,
    label: impl Into<egui::WidgetText>,
) -> Response {
    let label = label.into();
    let text = label.into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        ui.available_width() - 22.0,
        egui::TextStyle::Body,
    );
    let size = egui::vec2(22.0 + text.size().x, text.size().y.max(18.0));
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    let selected = *current == value;
    if response.clicked() && !selected {
        *current = value;
        response.mark_changed();
    }
    let selected = response.changed() || selected;
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::RadioButton,
            ui.is_enabled(),
            selected,
            text.text(),
        )
    });
    if ui.is_rect_visible(rect) {
        let mark = Rect::from_min_size(
            egui::pos2(rect.left(), rect.center().y - 7.0),
            egui::vec2(14.0, 14.0),
        );
        let painter = ui.painter();
        let border = if selected {
            theme::ACCENT_TEXT
        } else if response.hovered() || response.has_focus() {
            theme::ACCENT
        } else {
            theme::LABEL
        };
        painter.rect(
            mark,
            CornerRadius::ZERO,
            theme::SURFACE,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        if selected {
            painter.rect_filled(mark.shrink(4.0), CornerRadius::ZERO, theme::ACCENT_TEXT);
        }
        painter.galley(
            egui::pos2(mark.right() + 8.0, rect.center().y - text.size().y / 2.0),
            text,
            theme::TEXT,
        );
    }
    response
}

/// An exclusive choice with a small diagram above its label.
pub fn icon_choice<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    value: T,
    label: &str,
    width: f32,
    icon: impl FnOnce(&egui::Painter, Rect, Color32),
) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(width, 46.), Sense::click());
    if response.clicked() && *current != value {
        *current = value;
        response.mark_changed();
    }
    let selected = *current == value;
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::RadioButton,
            ui.is_enabled(),
            selected,
            label,
        )
    });
    if ui.is_rect_visible(rect) {
        let (fill, border, ink) = if selected {
            (theme::ACCENT_SOFT, theme::ACCENT, theme::INK)
        } else if response.hovered() || response.has_focus() {
            (theme::HOVER, theme::ACCENT, theme::TEXT)
        } else {
            (theme::SURFACE, BORDER_STRONG, theme::MUTED)
        };
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::ZERO,
            fill,
            Stroke::new(1., border),
            StrokeKind::Inside,
        );
        let image = Rect::from_center_size(
            rect.center_top() + egui::vec2(0., 14.),
            egui::vec2(24., 14.),
        );
        icon(painter, image, ink);
        painter.text(
            rect.center_bottom() - egui::vec2(0., 5.),
            egui::Align2::CENTER_BOTTOM,
            label,
            FontId::proportional(11.),
            ink,
        );
    }
    response
}

pub fn toggle_row(ui: &mut Ui, label: &str, subtitle: Option<&str>, on: &mut bool) -> Response {
    setting_row(ui, label, subtitle, |ui| {
        toggle_switch_with_label(ui, on, label)
    })
}

/// egui uses the inactive widget fill for the rail, which normally matches
/// the card. Keep the contrasting colours local to this slider.
pub fn slider(slider: egui::Slider<'_>) -> impl egui::Widget + '_ {
    move |ui: &mut Ui| {
        ui.scope(|ui| {
            ui.spacing_mut().slider_rail_height = 4.0;
            ui.visuals_mut().widgets.inactive.bg_fill = theme::MUTED;
            ui.visuals_mut().selection.bg_fill = theme::ACCENT;
            ui.add(slider.trailing_fill(true))
        })
        .inner
    }
}

/// Sharp `0 px` mechanical toggle switch.
#[allow(dead_code)]
pub fn toggle_switch(ui: &mut Ui, on: &mut bool) -> Response {
    toggle_switch_with_label(ui, on, "")
}

/// Sharp `0 px` mechanical toggle switch with an explicit AccessKit label.
pub fn toggle_switch_with_label(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    toggle_switch_sized(ui, on, label, egui::vec2(40.0, 22.0))
}

pub fn toggle_switch_sized(ui: &mut Ui, on: &mut bool, label: &str, desired: Vec2) -> Response {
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
        let knob_size = rect.height() - 6.0;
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
pub fn field_on_off(ui: &mut Ui, on: &mut bool) -> Response {
    let (label, fill, border, fg) = if *on {
        (tr::common_on(), SUCCESS_SOFT, theme::SUCCESS, SUCCESS_TEXT)
    } else {
        (
            tr::common_off(),
            WARNING_SOFT,
            theme::WARNING,
            theme::WARNING,
        )
    };
    let mut response = ui.add(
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
        .min_size(ui.spacing().interact_size),
    );
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response
}

/// Sharp segmented control (`STAGE` container, active button with `ACCENT` border).
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, current: &mut T, items: &[(T, &str)]) -> bool {
    segmented_sized(ui, current, items, egui::vec2(0.0, SEGMENT_HEIGHT))
}

pub fn segmented_sized<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, &str)],
    size: Vec2,
) -> bool {
    segmented_enabled(ui, current, items, size, |_| true)
}

/// Preserve a fixed position for choices unavailable in the current context.
pub fn segmented_enabled<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, &str)],
    size: Vec2,
    enabled: impl Fn(T) -> bool,
) -> bool {
    let mut changed = false;
    egui::Frame::NONE
        .fill(theme::STAGE)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            // The parent row height includes the frame. Only the interior
            // belongs to the buttons, including when nested in a control row.
            disable_expansion(ui);
            ui.spacing_mut().interact_size.y = size.y;
            ui.spacing_mut().button_padding.y = 1.;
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
                        Stroke::new(1.0, Color32::TRANSPARENT)
                    };
                    let text = if active {
                        RichText::new(label).size(12.0).strong().color(theme::INK)
                    } else {
                        RichText::new(label).size(12.0).color(theme::MUTED)
                    };
                    let btn = ui.add_enabled(
                        enabled(value),
                        egui::Button::new(text)
                            .fill(fill)
                            .stroke(stroke)
                            .corner_radius(CornerRadius::ZERO)
                            .min_size(size),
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
            // Keep the status dot in the left inset, clear of the selection bar.
            let dot_rect =
                Rect::from_center_size(Pos2::new(x - 3.0, rect.center().y), Vec2::splat(6.0));
            painter.rect_filled(dot_rect, CornerRadius::ZERO, dot_color);
            x += 4.0;
        }
        let font = FontId::proportional(12.5);
        let text_color = if selected { theme::INK } else { theme::TEXT };
        let title = painter.text(
            Pos2::new(x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            font,
            text_color,
        );
        if let Some((tag_text, tag_color)) = tag {
            let right = rect.right() - 10.0;
            let available = (right - title.right() - 4.0).max(0.0);
            let mut job = egui::text::LayoutJob::simple_singleline(
                tag_text.to_owned(),
                FontId::proportional(11.0),
                tag_color,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(available);
            let galley = painter.layout_job(job);
            let elided = galley.elided;
            // Even the ellipsis can be wider than the remaining space.
            if galley.size().x <= available {
                let pos = Pos2::new(right, rect.center().y);
                let bounds = egui::Align2::RIGHT_CENTER.anchor_size(pos, galley.size());
                painter.galley(bounds.min, galley, tag_color);
            }
            if elided {
                return response.on_hover_text(tag_text);
            }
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
        if !query.is_empty() && ui.small_button(tr::common_clear()).clicked() {
            query.clear();
            changed = true;
        }
    });
    changed
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Head3dOutput {
    pub changed: bool,
    pub recenter: bool,
}

/// Drag to turn the selected listener, shift-drag to roll, or double-click to recenter.
pub fn draw_head_3d(
    ui: &mut Ui,
    size: Vec2,
    angles_deg: &mut [f32; 3],
    interactive: bool,
    camera: HeadCamera,
    skin: Option<&crate::scene3d::skin::Skin>,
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

    crate::scene3d::head_preview::paint(
        &painter,
        rect.center(),
        rect.size().min_elem() / 16.,
        *angles_deg,
        camera,
        skin,
    );
    output
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn painted_frame_at(output: &egui::FullOutput, point: Pos2) -> Rect {
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(shape)
                    if shape.stroke.width > 0.0
                        && shape.rect.contains(point)
                        && clipped.clip_rect.contains(point) =>
                {
                    Some(shape.rect)
                }
                _ => None,
            })
            .min_by(|a, b| a.area().total_cmp(&b.area()))
            .expect("visible control frame")
    }

    #[test]
    fn sidebar_status_respects_the_space_after_the_title() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        for (width, density, elided) in [(189., 1., false), (189., 2., false), (175., 1., true)] {
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let mut output = ctx.run_ui(input, |ui| {
                ui.set_width(width);
                nav_item(
                    ui,
                    false,
                    "Object Passthrough",
                    Some(("Standby", theme::MUTED)),
                    Some(BORDER_STRONG),
                );
            });
            output.textures_delta.clear();
            let mut text = output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text),
                _ => None,
            });
            let title = text.next().unwrap().visual_bounding_rect();
            let status = text.next().unwrap();
            let bounds = status.visual_bounding_rect();
            assert_eq!(
                status.galley.elided, elided,
                "{width}: {title:?} {bounds:?}"
            );
            assert!(title.right() < bounds.left() && bounds.right() <= width);
        }
    }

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
                        None,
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
