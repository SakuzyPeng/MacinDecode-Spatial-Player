//! Exercise the matrix inside a scrolled settings page, using real widget hit boxes.
use super::*;
use crate::preferences::{AppPreferences, PreferencesStore};

struct Page {
    ctx: egui::Context,
    draft: RoomLevels,
    matrix: RoomMatrixUiState,
    width: f32,
    time: f64,
}

impl Page {
    fn new() -> Self {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        ctx.enable_accesskit();
        Self {
            ctx,
            draft: RoomLevels::default(),
            matrix: RoomMatrixUiState::default(),
            width: 366.,
            time: 0.0,
        }
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> (egui::FullOutput, f32) {
        self.time += 0.1;
        let mut offset = 0.;
        let mut output = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(self.width, 660.),
                )),
                time: Some(self.time),
                events,
                ..Default::default()
            },
            |ui| {
                let mut outer = egui::ScrollArea::vertical().id_salt("matrix-test-page");
                if self.time <= 0.1 {
                    outer = outer.vertical_scroll_offset(444.);
                }
                offset = outer
                    .show(ui, |ui| {
                        ui.add_space(450.);
                        let row = rows::band(ui, 39.);
                        draw_per_channel_matrix(
                            ui,
                            row,
                            &mut self.draft,
                            &mut self.matrix,
                            &mut RoomLevels::default(),
                        );
                        ui.add_space(1000.);
                    })
                    .state
                    .offset
                    .y;
            },
        );
        output.textures_delta.clear();
        (output, offset)
    }

    fn click(&mut self, pos: egui::Pos2) {
        for pressed in [true, false] {
            self.frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
    }

    fn wheel(&mut self, pos: egui::Pos2, delta: f32) -> f32 {
        self.frame(vec![
            egui::Event::PointerMoved(pos),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., delta),
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
            },
        ])
        .1
    }

    fn open(&mut self) -> egui::FullOutput {
        let label = tr::room_per_channel();
        let (closed, _) = self.frame(vec![]);
        let checkbox = node(&closed, &label);
        assert_eq!(checkbox.toggled(), Some(egui::accesskit::Toggled::False));
        let rect = bounds(checkbox);
        self.click(egui::pos2(rect.left() + 10., rect.center().y));
        self.frame(vec![]);
        let (open, _) = self.frame(vec![]);
        assert_eq!(
            node(&open, &label).toggled(),
            Some(egui::accesskit::Toggled::True)
        );
        open
    }
}

fn node<'a>(output: &'a egui::FullOutput, label: &str) -> &'a egui::accesskit::Node {
    &output
        .platform_output
        .accesskit_update
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some(label))
        .unwrap_or_else(|| panic!("missing {label}"))
        .1
}

#[allow(clippy::cast_possible_truncation)]
fn bounds(node: &egui::accesskit::Node) -> egui::Rect {
    let b = node.bounds().unwrap();
    egui::Rect::from_min_max(
        egui::pos2(b.x0 as f32, b.y0 as f32),
        egui::pos2(b.x1 as f32, b.y1 as f32),
    )
}

fn first_toggle(output: &egui::FullOutput) -> egui::Rect {
    let on = tr::common_on();
    output
        .platform_output
        .accesskit_update
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .filter(|(_, n)| n.label() == Some(on.as_str()))
        .map(|(_, n)| bounds(n))
        .min_by(|a, b| {
            a.top()
                .total_cmp(&b.top())
                .then_with(|| a.left().total_cmp(&b.left()))
        })
        .unwrap()
}

fn visible_speakers(output: &egui::FullOutput) -> Vec<String> {
    output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t)
                if (t.galley.job.text.starts_with("M+")
                    || t.galley.job.text.starts_with("M-")
                    || t.galley.job.text.starts_with("U+")
                    || t.galley.job.text.starts_with("U-"))
                    && s.clip_rect.contains_rect(t.visual_bounding_rect()) =>
            {
                Some(t.galley.job.text.clone())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn matrix_controls_survive_restart_without_applying_levels() {
    let dir = tempfile::tempdir().unwrap();
    let (mut store, mut prefs, warning) =
        PreferencesStore::load(dir.path(), AppPreferences::default());
    assert!(warning.is_none());

    let mut page = Page::new();
    let open = page.open();
    page.click(bounds(node(&open, "Link L/R pairs")).center());
    page.click(bounds(node(&open, "9.1.6 (15 ch)")).center());
    let open = page.frame(vec![]).0;
    page.click(first_toggle(&open).center());
    let edited = page.draft.clone();
    assert_ne!(edited, RoomLevels::default());
    page.click(bounds(node(&open, "Speaker table")).center());
    let (folded, _) = page.frame(vec![]);
    assert_eq!(node(&folded, "Speaker table").is_expanded(), Some(false));
    assert!(visible_speakers(&folded).is_empty());
    page.click(bounds(node(&folded, "Upper")).center());
    assert_eq!(page.draft, edited);
    prefs.room_matrix = page.matrix;
    store.save(&prefs).unwrap();

    let (_, prefs, warning) = PreferencesStore::load(dir.path(), AppPreferences::default());
    assert!(warning.is_none());
    assert_eq!(prefs.output.room_levels, RoomLevels::default());
    let mut restarted = Page::new();
    restarted.matrix = prefs.room_matrix;
    let (open, _) = restarted.frame(vec![]);
    assert_eq!(
        node(&open, "Per-channel Early / Late").toggled(),
        Some(egui::accesskit::Toggled::True)
    );
    assert_eq!(
        node(&open, "Link L/R pairs").toggled(),
        Some(egui::accesskit::Toggled::False)
    );
    assert_eq!(restarted.matrix.layout, RoomMatrixLayout::NineOneSix);
    assert_eq!(restarted.matrix.layer, RoomMatrixLayer::Upper);
    assert!(visible_speakers(&open).is_empty());
    restarted.click(bounds(node(&open, "Speaker table")).center());
    let speakers = visible_speakers(&restarted.frame(vec![]).0);
    assert!(!speakers.is_empty());
    assert!(speakers.iter().all(|speaker| speaker.starts_with('U')));
}

#[test]
fn matrix_shows_eight_rows_and_has_consistent_control_sizes() {
    for language in crate::i18n::Language::ALL {
        crate::i18n::with_language(language, || {
            check_matrix_controls(366.);
            // A 460-point settings page leaves 430 points inside the card.
            check_matrix_controls(430.);
        });
    }
}

fn check_matrix_controls(width: f32) {
    let mut page = Page {
        width,
        ..Page::new()
    };
    let open = page.open();
    assert!(
        visible_speakers(&open).len() >= 8,
        "{:?}",
        visible_speakers(&open)
    );
    let tab_size = bounds(node(&open, &tr::room_layer_all())).size();
    let first = bounds(node(&open, &tr::room_layout_tab(5, "5.1")));
    assert_eq!(first.size(), tab_size);
    for name in [
        tr::room_layout_tab(11, "7.1.4"),
        tr::room_layout_tab(15, "9.1.6"),
        tr::room_layout_tab(22, "22.2"),
    ] {
        let tab = bounds(node(&open, &name));
        assert_eq!(tab.size(), tab_size, "{name}");
        if width >= 430. {
            assert!((tab.top() - first.top()).abs() < 0.5, "{name} wrapped");
        }
    }
    for name in [tr::room_layer_mid(), tr::room_layer_upper()] {
        assert_eq!(bounds(node(&open, &name)).size(), tab_size);
    }
    let toggle = first_toggle(&open);
    let (_, trim) = open
        .platform_output
        .accesskit_update
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|(_, n)| n.role() == egui::accesskit::Role::SpinButton)
        .unwrap();
    assert_eq!(bounds(trim).size(), toggle.size());
    let painted = crate::ui_kit::tests::painted_frame_at(&open, toggle.center());
    let reset = tr::room_reset();
    let mut peers = 0;
    let mut row_reset = None;
    for (_, widget) in &open
        .platform_output
        .accesskit_update
        .as_ref()
        .unwrap()
        .nodes
    {
        let rect = widget.bounds().map(|_| bounds(widget));
        if let Some(rect) = rect
            && (rect.center().y - toggle.center().y).abs() < 0.5
            && (widget.role() == egui::accesskit::Role::SpinButton
                || (widget.role() == egui::accesskit::Role::Button
                    && widget.label() == Some(reset.as_str())))
        {
            let frame = crate::ui_kit::tests::painted_frame_at(&open, rect.center());
            assert_eq!(frame.size(), painted.size());
            assert!((frame.top() - painted.top()).abs() <= 0.5);
            if widget.label() == Some(reset.as_str()) {
                assert!(widget.is_disabled());
                row_reset = Some(rect.center());
            }
            peers += 1;
        }
    }
    assert_eq!(peers, 3);
    page.click(toggle.center());
    assert_eq!(
        bounds(node(&page.frame(vec![]).0, &tr::common_off())).size(),
        toggle.size()
    );
    assert!(page.draft.channel("M+030").early.muted && page.draft.channel("M-030").early.muted);
    let per_channel = tr::room_per_channel();
    page.click(bounds(node(&open, &per_channel)).center());
    let closed = page.frame(vec![]).0;
    assert_eq!(
        node(&closed, &per_channel).toggled(),
        Some(egui::accesskit::Toggled::False)
    );
    assert!(visible_speakers(&closed).is_empty());
    assert!(page.draft.channel("M+030").early.muted);
    page.click(bounds(node(&closed, &per_channel)).center());
    page.frame(vec![]);
    page.click(row_reset.expect("first speaker's Reset button"));
    assert!(page.draft.channel("M+030").is_default());
    assert!(page.draft.channel("M-030").is_default());
}

#[test]
fn matrix_footer_keeps_the_explanation_and_layout_summary_separate() {
    let mut page = Page::new();
    page.matrix.open = true;
    for (width, layout) in [
        (560., RoomMatrixLayout::SevenOneFour),
        (366., RoomMatrixLayout::TwentyTwoTwo),
    ] {
        page.matrix.layout = layout;
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 740.));
        let mut output = page.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let row = rows::band(ui, 39.);
                draw_per_channel_matrix(
                    ui,
                    row,
                    &mut page.draft,
                    &mut page.matrix,
                    &mut RoomLevels::default(),
                );
            },
        );
        output.textures_delta.clear();
        let visible_bounds = |prefix: &str| {
            let (rect, clip) = output
                .shapes
                .iter()
                .find_map(|item| match &item.shape {
                    egui::Shape::Text(text) if text.galley.job.text.starts_with(prefix) => {
                        Some((text.visual_bounding_rect(), item.clip_rect))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {prefix}"));
            assert!(
                clip.intersect(screen).contains_rect(rect),
                "width={width}: {prefix} occupies {rect:?}, visible in {clip:?}"
            );
            rect
        };
        let explanation = visible_bounds("Overrides are keyed by BS.2051");
        let summary = visible_bounds(&layout.lfe_note());
        assert!(
            explanation.bottom() <= summary.top(),
            "width={width}: {explanation:?} overlaps {summary:?}"
        );
    }
}

#[test]
fn matrix_wheel_stops_at_both_edges_and_the_page_scrolls_outside() {
    let mut page = Page::new();
    let open = page.open();
    let inside = first_toggle(&open).center();
    let outside = bounds(node(&open, "Per-channel Early / Late")).center();
    let (_, outer) = page.frame(vec![]);
    assert!(outer > 0.);
    for delta in [-120., 120.] {
        for _ in 0..16 {
            assert!((page.wheel(inside, delta) - outer).abs() < 0.01);
        }
        let speakers = visible_speakers(&page.frame(vec![]).0);
        assert!(
            speakers
                .iter()
                .any(|s| s == if delta < 0. { "U-135" } else { "M+030" }),
            "{speakers:?}"
        );
    }
    assert!(page.wheel(outside, -120.) > outer);
}
