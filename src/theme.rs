use eframe::egui::{
    self, Color32, CornerRadius, Stroke,
    epaint::text::{FontInsert, FontPriority, InsertFontFamily},
};

pub(crate) const NOTO_SANS_CJK_SC: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/NotoSansCJKsc-Regular.otf"));

// Warm, paper-like tokens adapted to the visual language of shannon-player.
pub const BACKGROUND: Color32 = Color32::from_rgb(251, 247, 240);
pub const SURFACE: Color32 = Color32::from_rgb(255, 254, 250);
pub const STAGE: Color32 = Color32::from_rgb(248, 243, 234);
pub const HOVER: Color32 = Color32::from_rgb(241, 233, 220);
pub const BORDER: Color32 = Color32::from_rgb(236, 227, 212);
pub const TEXT: Color32 = Color32::from_rgb(55, 44, 32);
pub const MUTED: Color32 = Color32::from_rgb(154, 139, 118);
pub const ACCENT: Color32 = Color32::from_rgb(206, 122, 59);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(244, 226, 209);
pub const INK: Color32 = Color32::from_rgb(51, 42, 31);
pub const SUCCESS: Color32 = Color32::from_rgb(102, 137, 105);
pub const WARNING: Color32 = Color32::from_rgb(176, 72, 58);

// Design A's ruled layout (docs/LIBRARY_PLAN.md, "颜色"): regions are split by
// lines, not floated on shadows, and every value comes from a token here.
/// The line between regions.
pub const RULE: Color32 = Color32::from_rgb(217, 204, 186);
/// Row and column lines inside a region.
pub const RULE_SOFT: Color32 = Color32::from_rgb(228, 216, 196);
/// Secondary text: an artist under a title, a value inferred from a path.
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(92, 78, 60);
/// Labels. `MUTED` is too light to label with.
pub const LABEL: Color32 = Color32::from_rgb(119, 104, 82);
/// Ink for what is playing or chosen.
pub const ACCENT_TEXT: Color32 = Color32::from_rgb(156, 82, 29);
/// Side columns and table headers.
pub const SIDE: Color32 = Color32::from_rgb(246, 240, 230);
/// The stage's left column and the playback bar's controls.
pub const PANEL: Color32 = Color32::from_rgb(244, 237, 226);
/// The sheet of board a cover is mounted on, a step darker than `PANEL`.
pub const BOARD: Color32 = Color32::from_rgb(232, 222, 208);
/// The faces of the cut around the window in that board, lit from above:
/// top, right, bottom, left.
pub const BOARD_CUT: [Color32; 4] = [
    Color32::from_rgb(171, 166, 158),
    Color32::from_rgb(227, 225, 219),
    Color32::from_rgb(251, 250, 246),
    Color32::from_rgb(203, 199, 193),
];
/// A pressed toggle; its text is `ACCENT_TEXT`.
pub const PRESSED: Color32 = Color32::from_rgb(239, 227, 209);

pub fn install(context: &egui::Context) {
    install_ui_font(context);

    let mut visuals = egui::Visuals::light();
    visuals.override_text_color = Some(TEXT);
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = SURFACE;
    visuals.faint_bg_color = HOVER;
    visuals.extreme_bg_color = STAGE;
    visuals.selection.bg_fill = ACCENT_SOFT;
    visuals.selection.stroke = Stroke::new(1.0, INK);
    visuals.hyperlink_color = ACCENT;
    // Square slider handles: no circles anywhere in the interface.
    visuals.handle_shape = egui::style::HandleShape::Rect { aspect_ratio: 0.5 };
    visuals.window_corner_radius = CornerRadius::ZERO;
    visuals.menu_corner_radius = CornerRadius::ZERO;
    // Menus, tips, dialogs and windows take their frame from these three:
    // no shadow, and the rule between regions as the border.
    visuals.popup_shadow = egui::Shadow::NONE;
    visuals.window_shadow = egui::Shadow::NONE;
    visuals.window_stroke = Stroke::new(1.0, RULE);
    visuals.widgets.noninteractive.bg_fill = SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, MUTED);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::ZERO;
    visuals.widgets.inactive.bg_fill = SURFACE;
    visuals.widgets.inactive.weak_bg_fill = SURFACE;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.inactive.corner_radius = CornerRadius::ZERO;
    visuals.widgets.hovered.bg_fill = HOVER;
    visuals.widgets.hovered.weak_bg_fill = HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.hovered.corner_radius = CornerRadius::ZERO;
    visuals.widgets.active.bg_fill = ACCENT_SOFT;
    visuals.widgets.active.weak_bg_fill = ACCENT_SOFT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, INK);
    visuals.widgets.active.corner_radius = CornerRadius::ZERO;
    visuals.widgets.open.bg_fill = STAGE;
    visuals.widgets.open.weak_bg_fill = STAGE;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.open.corner_radius = CornerRadius::ZERO;

    // egui omits the frame of an idle, unselected choice. Match expansion
    // to the border width so that hiding the frame retains the same padding.
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.expansion = widget.bg_stroke.width;
    }

    context.all_styles_mut(|style| {
        style.visuals = visuals.clone();
        style.spacing.item_spacing = egui::vec2(10.0, 9.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.interact_size.y = 28.0;
        style.spacing.slider_width = 220.0;
    });
}

fn install_ui_font(context: &egui::Context) {
    context.add_font(FontInsert::new(
        "noto-sans-cjk-sc",
        egui::FontData::from_static(NOTO_SANS_CJK_SC),
        vec![
            InsertFontFamily {
                family: egui::FontFamily::Proportional,
                priority: FontPriority::Highest,
            },
            InsertFontFamily {
                family: egui::FontFamily::Monospace,
                priority: FontPriority::Lowest,
            },
        ],
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloaded_ui_font_supports_latin_chinese_and_japanese() {
        let context = egui::Context::default();
        install_ui_font(&context);
        context.begin_pass(egui::RawInput::default());
        let (is_primary_ui_font, supports_proportional_text, supports_monospace_cjk) = context
            .fonts_mut(|fonts| {
                let is_primary_ui_font = fonts
                    .definitions()
                    .families
                    .get(&egui::FontFamily::Proportional)
                    .and_then(|family| family.first())
                    .is_some_and(|name| name == "noto-sans-cjk-sc");
                let supports_proportional_text = fonts.has_glyphs(
                    &egui::FontId::proportional(12.0),
                    "MacinDecode 中文日本語テスト",
                );
                let supports_monospace_cjk =
                    fonts.has_glyphs(&egui::FontId::monospace(12.0), "中文日本語テスト");
                (
                    is_primary_ui_font,
                    supports_proportional_text,
                    supports_monospace_cjk,
                )
            });
        let mut output = context.end_pass();
        output.textures_delta.clear();

        assert!(is_primary_ui_font);
        assert!(supports_proportional_text);
        assert!(supports_monospace_cjk);
    }

    /// egui frames these itself, so only the theme can keep them flat. Look at
    /// what is painted: a frame with a shadow nests both in one shape.
    #[test]
    fn menus_tips_dialogs_and_windows_are_flat_and_bordered_by_a_rule() {
        fn visit(
            shape: &egui::Shape,
            frames: &mut Vec<egui::epaint::RectShape>,
            labels: &mut Vec<(String, egui::Pos2)>,
        ) {
            match shape {
                egui::Shape::Rect(rect) => frames.push(rect.clone()),
                egui::Shape::Text(text) => labels.push((
                    text.galley.text().to_owned(),
                    text.visual_bounding_rect().center(),
                )),
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        visit(shape, frames, labels);
                    }
                }
                _ => {}
            }
        }

        let context = egui::Context::default();
        install(&context);
        // A frame that is still fading in has other colours.
        context.all_styles_mut(|style| style.animation_time = 0.0);
        let (mut frames, mut labels) = (Vec::new(), Vec::new());
        // The first pass only measures a new popup.
        for _ in 0..3 {
            let mut output = context.run_ui(egui::RawInput::default(), |ui| {
                let anchor = ui.label("anchor");
                egui::Popup::from_response(&anchor)
                    .open(true)
                    .show(|ui| ui.label("menu"));
                egui::Tooltip::always_open(
                    ui.ctx().clone(),
                    ui.layer_id(),
                    egui::Id::new("tip"),
                    &anchor,
                )
                .show(|ui| ui.label("tip"));
                egui::Window::new("title").show(ui.ctx(), |ui| ui.label("window"));
                egui::Modal::new(egui::Id::new("dialog")).show(ui.ctx(), |ui| ui.label("dialog"));
            });
            output.textures_delta.clear();
            (frames, labels) = (Vec::new(), Vec::new());
            for clipped in &output.shapes {
                visit(&clipped.shape, &mut frames, &mut labels);
            }
        }
        assert!(
            frames.iter().all(|frame| frame.blur_width <= 0.0),
            "{frames:?}"
        );
        for name in ["menu", "tip", "window", "dialog"] {
            let at = labels
                .iter()
                .find(|(text, _)| text == name)
                .unwrap_or_else(|| panic!("{name} was not painted: {labels:?}"))
                .1;
            assert!(
                frames.iter().any(|frame| frame.rect.contains(at)
                    && frame.fill == SURFACE
                    && frame.stroke == Stroke::new(1.0, RULE)),
                "{name} has no rule around it: {frames:?}"
            );
        }
    }
}
