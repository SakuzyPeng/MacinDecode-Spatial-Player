//! Shared sharp-corner (`0 px`) Warm Paper UI components and interactive head preview.

pub use crate::scene3d::head_preview::HeadCamera;

use eframe::egui::{
    self, Color32, CornerRadius, FontId, Pos2, Rect, Response, RichText, Sense, Stroke, StrokeKind,
    Ui, Vec2,
};

use crate::theme;
#[cfg(any(video_export, windows_spatial_output))]
use eframe::egui::{Align, Layout};

pub mod menu;

/// Two-line cells in the navigation rail, playlists and settings.
pub const NAV_CELL_HEIGHT: f32 = 58.0;

/// Round the three boundaries of two rail cells once. The header is 39 pt,
/// followed by 38, 39, 39, ... in the body. The scroll area can then round
/// its origin to pixels without shifting every subsequent divider.
pub mod table {
    use super::{NAV_CELL_HEIGHT, Rect, Response, Ui, egui};
    use std::ops::Range;

    const GROUP: f32 = 2. * NAV_CELL_HEIGHT;
    pub const HEADER: f32 = (GROUP / 3.).round();
    const FIRST: f32 = GROUP - 2. * HEADER;

    /// The whole row owns clicks and drags. Use its hover position to give
    /// the elided cell priority over any general information about the row.
    pub fn cell_tooltip(row: &Response, cell: Rect, galley: &egui::Galley) -> bool {
        if galley.elided && row.hover_pos().is_some_and(|pos| cell.contains(pos)) {
            row.clone().on_hover_text_at_pointer(galley.text());
            true
        } else {
            false
        }
    }

    /// A vertical scroll area snaps its starting position to a physical pixel.
    /// Undo that initial displacement so its dividers meet the fixed rail.
    pub fn scroll_origin_adjustment(ui: &Ui, top: f32) -> f32 {
        use eframe::egui::emath::GuiRounding as _;
        top - top.round_to_pixels(ui.pixels_per_point()).round_ui()
    }

    /// egui keeps the wheel from a list while one of its rows is dragged. It
    /// moves on by itself as long as the pointer is near its upper or lower
    /// edge, faster the nearer that is. To be called inside the scroll area.
    pub fn scroll_at_edges(ui: &Ui) {
        const EDGE: f32 = 40.;
        const POINTS_PER_SECOND: f32 = 600.;
        let list = ui.clip_rect();
        let (pointer, passed) =
            ui.input(|input| (input.pointer.latest_pos(), input.stable_dt.min(0.1)));
        let Some(pointer) = pointer.filter(|at| list.x_range().contains(at.x)) else {
            return;
        };
        let near = |distance: f32| (1. - distance / EDGE).clamp(0., 1.);
        let pull = near(pointer.y - list.top()) - near(list.bottom() - pointer.y);
        if pull.abs() > 0. {
            let step = egui::vec2(0., pull * POINTS_PER_SECOND * passed);
            ui.scroll_with_delta_animation(step, egui::style::ScrollAnimation::none());
            ui.ctx().request_repaint();
        }
    }

    pub const fn height(index: usize) -> f32 {
        if index.is_multiple_of(3) {
            FIRST
        } else {
            HEADER
        }
    }

    #[allow(
        clippy::cast_precision_loss,
        reason = "egui uses point coordinates for scrolling"
    )]
    pub fn top(index: usize) -> f32 {
        (index / 3) as f32 * GROUP + [0., FIRST, FIRST + HEADER][index % 3]
    }

    #[allow(
        clippy::cast_sign_loss,
        clippy::cast_possible_truncation,
        reason = "non-negative viewport offset in whole groups"
    )]
    pub fn index_at(offset: f32) -> usize {
        let y = offset.max(0.);
        let within = y % GROUP;
        (y / GROUP) as usize * 3
            + usize::from(within >= FIRST)
            + usize::from(within >= FIRST + HEADER)
    }

    /// Virtualize only the visible body rows, preserving stable widget IDs.
    pub fn visible(ui: &mut Ui, viewport: Rect, count: usize) -> Range<usize> {
        let first = index_at(viewport.top()).min(count);
        let end = (index_at(viewport.bottom()) + 1).min(count);
        ui.set_height(top(count));
        ui.add_space(top(first));
        ui.skip_ahead_auto_ids(first);
        first..end
    }

    #[test]
    fn scroll_offsets_find_the_same_row_at_both_ends_of_a_large_table() {
        for index in [0, 1, 2, 3, 99_997, 99_998, 99_999] {
            assert_eq!(index_at(top(index)), index);
            assert_eq!(index_at(top(index) + height(index) - 0.5), index);
            assert_eq!(index_at(top(index) + height(index)), index + 1);
            assert!((top(index + 3) - top(index) - 2. * NAV_CELL_HEIGHT).abs() < 0.01);
        }
    }
}

pub const BORDER_STRONG: Color32 = theme::RULE;
pub const SUCCESS_SOFT: Color32 = Color32::from_rgb(233, 240, 233);
pub const SUCCESS_TEXT: Color32 = Color32::from_rgb(62, 90, 64);
pub const WARNING_SOFT: Color32 = Color32::from_rgb(246, 228, 225);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeTone {
    Neutral,
    Accent,
    Success,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerTone {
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

/// Put `text` on the clipboard and let [`copied`] say so of `id`.
pub fn copy(ui: &Ui, id: egui::Id, text: String) {
    ui.ctx().copy_text(text);
    let until = ui.input(|input| input.time) + 1.5;
    ui.data_mut(|data| data.insert_temp(egui::Id::new("copied"), (id, until)));
    ui.ctx().request_repaint();
}

/// Whether `id` is what was copied last, a moment ago.
pub fn copied(ui: &Ui, id: egui::Id) -> bool {
    let last = ui.data(|data| data.get_temp::<(egui::Id, f64)>(egui::Id::new("copied")));
    let Some((last, until)) = last else {
        return false;
    };
    let rest = until - ui.input(|input| input.time);
    if last != id || rest <= 0. {
        return false;
    }
    ui.request_repaint_after(std::time::Duration::from_secs_f64(rest));
    true
}

#[cfg(video_export)]
thread_local! {
    static RULED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Draw `contents` with cards as ruled regions (design A, rule 2: regions
/// are divided by lines, not raised as boxes). The export inspector uses it;
/// what is drawn outside keeps its cards. UI-thread only, like the interface
/// language.
#[cfg(video_export)]
pub fn ruled<R>(contents: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            RULED.with(|ruled| ruled.set(self.0));
        }
    }
    let _restore = Restore(RULED.with(|ruled| ruled.replace(true)));
    contents()
}

#[cfg(video_export)]
fn is_ruled() -> bool {
    RULED.with(std::cell::Cell::get)
}

/// A ruled region: no fill or frame of its own, and one rule under it across
/// the whole visible width.
#[cfg(video_export)]
fn region<R>(ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> R {
    let shown = egui::Frame::NONE.show(ui, contents);
    let y = shown.response.rect.bottom() - 0.5;
    let clip = ui.clip_rect();
    ui.painter().line_segment(
        [Pos2::new(clip.left(), y), Pos2::new(clip.right(), y)],
        Stroke::new(1.0, theme::RULE),
    );
    shown.inner
}

#[cfg(video_export)]
pub fn card_flush<R>(ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> R {
    if is_ruled() {
        return region(ui, contents);
    }
    egui::Frame::NONE
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .show(ui, contents)
        .inner
}

#[cfg(video_export)]
pub fn hairline(ui: &mut Ui) {
    let width = ui.available_width().max(1.0);
    let (mut rect, _) = ui.allocate_exact_size(egui::vec2(width, 1.0), Sense::hover());
    if is_ruled() {
        // A ruled page's lines run edge to edge of the column.
        rect = Rect::from_x_y_ranges(ui.clip_rect().x_range(), rect.y_range());
    }
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, theme::BORDER);
}

pub fn banner<R>(ui: &mut Ui, tone: BannerTone, contents: impl FnOnce(&mut Ui) -> R) -> R {
    let (fill, stroke) = match tone {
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
// Each side of the group has a one-point border and two points of padding.
#[cfg(video_export)]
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
#[cfg(video_export)]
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

/// A sharp sliding switch: a square knob in a frame, at its right end when on.
/// `response` is whatever turns it, which may be larger than what is drawn.
pub fn paint_switch(ui: &Ui, rect: Rect, on: bool, response: &Response) {
    let how_on = ui.ctx().animate_bool_responsive(response.id, on);
    if !ui.is_rect_visible(rect) {
        return;
    }
    let (fill, knob) = if on {
        (theme::ACCENT_SOFT, theme::ACCENT)
    } else {
        (theme::STAGE, theme::MUTED)
    };
    let border = if on || response.hovered() || response.has_focus() {
        theme::ACCENT
    } else {
        BORDER_STRONG
    };
    let edge = Stroke::new(1.0, border);
    let painter = ui.painter();
    painter.rect(rect, CornerRadius::ZERO, fill, edge, StrokeKind::Inside);
    let track = rect.shrink(3.0);
    let side = track.height();
    let x = egui::lerp(track.left()..=track.right() - side, how_on);
    let place = Rect::from_min_size(Pos2::new(x, track.top()), Vec2::splat(side));
    painter.rect_filled(place, CornerRadius::ZERO, knob);
}

/// Sharp segmented control (`STAGE` container, active button with `ACCENT` border).
#[cfg(video_export)]
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, current: &mut T, items: &[(T, &str)]) -> bool {
    segmented_sized(ui, current, items, egui::vec2(0.0, SEGMENT_HEIGHT))
}

#[cfg(video_export)]
pub fn segmented_sized<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, &str)],
    size: Vec2,
) -> bool {
    segmented_enabled(ui, current, items, size, |_| true)
}

/// Preserve a fixed position for choices unavailable in the current context.
#[cfg(video_export)]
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

#[derive(Debug, Clone, Copy, Default)]
pub struct Head3dOutput {
    pub changed: bool,
    pub recenter: bool,
}

/// Drag to turn the selected listener, shift-drag to roll, or double-click to
/// recenter. No pose reaches the lowest `caption` points.
pub fn draw_head_3d(
    ui: &mut Ui,
    size: Vec2,
    caption: f32,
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
    painter.rect_filled(rect, CornerRadius::ZERO, theme::STAGE);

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

    let room = rect.with_max_y(rect.bottom() - caption);
    crate::scene3d::head_preview::paint(
        &painter,
        room.center(),
        room.size().min_elem() / 16.,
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

    /// The bordered frames of a band that are `height` high, left to right.
    pub(crate) fn boxes(output: &egui::FullOutput, band: Rect, height: f32) -> Vec<Rect> {
        let mut found: Vec<Rect> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(shape)
                    if shape.stroke.width > 0.0
                        && (shape.rect.height() - height).abs() < 0.01
                        && band.contains(shape.rect.center()) =>
                {
                    Some(shape.rect)
                }
                _ => None,
            })
            .collect();
        found.sort_by(|a, b| a.left().total_cmp(&b.left()));
        found
    }

    /// The right edges of the vertical rules that cross `y`, left to right.
    pub(crate) fn rules_at(output: &egui::FullOutput, y: f32) -> Vec<f32> {
        let mut found: Vec<f32> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::LineSegment {
                    points: [top, bottom],
                    ..
                } if (top.x - bottom.x).abs() < 0.01 && top.y < y && bottom.y > y => {
                    Some(top.x + 0.5)
                }
                _ => None,
            })
            .collect();
        found.sort_by(f32::total_cmp);
        found.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        found
    }

    /// Painted text as it was written, without what keeps words together where
    /// a line breaks.
    pub(crate) fn plain(text: &str) -> String {
        text.replace('\u{a0}', " ")
    }

    /// The box a painted label was laid out in, the last one of its text.
    pub(crate) fn label_box(output: &egui::FullOutput, label: &str) -> Rect {
        output
            .shapes
            .iter()
            .rev()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if plain(&text.galley.job.text) == label => {
                    Some(text.galley.rect.translate(text.pos.to_vec2()))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("{label:?} is not on screen"))
    }

    /// The labels that lost their end to the room they were given.
    pub(crate) fn cut_labels(output: &egui::FullOutput) -> Vec<&str> {
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.elided => {
                    Some(text.galley.job.text.as_str())
                }
                _ => None,
            })
            .collect()
    }

    /// Input of one pass over a window at a pixel density.
    pub(crate) fn window(size: egui::Vec2, density: f32) -> egui::RawInput {
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .expect("root viewport")
            .native_pixels_per_point = Some(density);
        input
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
                        0.,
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
