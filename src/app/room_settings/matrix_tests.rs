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
            width: 636.,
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
                        ui.spacing_mut().item_spacing.y = 0.;
                        ui.add_space(450.);
                        let applied = &mut RoomLevels::default();
                        draw_levels(ui, &mut self.draft, &mut self.matrix, applied);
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

    /// Move across several frames so the Reset link appears while the
    /// slider or number still owns the pointer.
    fn drag_left(&mut self, start: egui::Pos2) {
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![egui::Event::PointerMoved(start)]);
        self.frame(vec![button(start, true)]);
        let mut pos = start;
        for _ in 0..5 {
            pos.x -= 8.;
            self.frame(vec![egui::Event::PointerMoved(pos)]);
        }
        self.frame(vec![button(pos, false)]);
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
        let more = node(&closed, &label);
        assert_eq!(more.is_expanded(), Some(false));
        let rect = bounds(more);
        self.click(egui::pos2(rect.left() + 10., rect.center().y));
        self.frame(vec![]);
        let (open, _) = self.frame(vec![]);
        assert_eq!(node(&open, &label).is_expanded(), Some(true));
        open
    }

    /// What `label` names in the page as it stands.
    fn at(&mut self, label: &str) -> egui::Rect {
        let (output, _) = self.frame(vec![]);
        bounds(node(&output, label))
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

/// The switch of a speaker's early field.
fn early(code: &str) -> String {
    format!("{code} {}", tr::room_early())
}

/// Every control of one kind in the row of `code`, from the left.
fn in_row(output: &egui::FullOutput, code: &str, label: &str) -> Vec<egui::Rect> {
    let y = bounds(node(output, &early(code))).center().y;
    let nodes = &output
        .platform_output
        .accesskit_update
        .as_ref()
        .unwrap()
        .nodes;
    let mut found: Vec<_> = nodes
        .iter()
        .filter(|(_, n)| n.label() == Some(label) && n.bounds().is_some())
        .map(|(_, n)| bounds(n))
        .filter(|r| (r.center().y - y).abs() < 1.)
        .collect();
    found.sort_by(|a, b| a.left().total_cmp(&b.left()));
    found
}

fn visible_speakers(output: &egui::FullOutput) -> Vec<String> {
    output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t)
                if matches!(
                    t.galley.text().as_bytes(),
                    [
                        b'M' | b'U' | b'T' | b'B',
                        b'+' | b'-',
                        b'0'..=b'9',
                        b'0'..=b'9',
                        b'0'..=b'9'
                    ]
                ) && s.clip_rect.contains_rect(t.visual_bounding_rect()) =>
            {
                Some(t.galley.job.text.clone())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn reset_appearing_does_not_interrupt_level_drags() {
    let mut page = Page {
        width: 896.,
        ..Page::new()
    };
    let open = page.open();
    let slider = open
        .platform_output
        .accesskit_update
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == egui::accesskit::Role::Slider)
        .map(|(_, n)| bounds(n))
        .min_by(|a, b| a.left().total_cmp(&b.left()))
        .unwrap();
    // 0 dB lies five sixths of the way up the −30 to +6 dB rail.
    page.drag_left(slider.lerp_inside(egui::vec2(0.8, 0.5)));
    assert!(page.draft.early.db <= -10);
    assert_eq!(page.draft.late.db, 0);

    let (frame, _) = page.frame(vec![]);
    let minus = in_row(&frame, "M+030", "−")[0];
    let plus = in_row(&frame, "M+030", "+")[0];
    page.drag_left(minus.union(plus).center());
    for code in ["M+030", "M-030"] {
        let levels = page.draft.channel(code);
        assert_eq!(levels.early.db, -10);
        assert_eq!(levels.late.db, 0);
    }
}

#[test]
fn matrix_controls_survive_restart_without_applying_levels() {
    let dir = tempfile::tempdir().unwrap();
    let (mut store, mut prefs, warning) =
        PreferencesStore::load(dir.path(), AppPreferences::default());
    assert!(warning.is_none());

    let mut page = Page::new();
    page.open();
    let link = page.at(&tr::room_link_lr());
    page.click(link.center());
    let layout = page.at("9.1.6");
    page.click(layout.center());
    let speaker = page.at(&early("M+030"));
    page.click(speaker.center());
    let edited = page.draft.clone();
    assert_ne!(edited, RoomLevels::default());
    assert!(page.draft.channel("M-030").is_default());
    let upper = page.at(&tr::room_layer_upper());
    page.click(upper.center());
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
        node(&open, &tr::room_per_channel()).is_expanded(),
        Some(true)
    );
    assert_eq!(
        node(&open, &tr::room_link_lr()).toggled(),
        Some(egui::accesskit::Toggled::False)
    );
    assert_eq!(restarted.matrix.layout, RoomMatrixLayout::NineOneSix);
    assert_eq!(restarted.matrix.layer, RoomMatrixLayer::Upper);
    let speakers = visible_speakers(&open);
    assert!(!speakers.is_empty());
    assert!(speakers.iter().all(|speaker| speaker.starts_with('U')));
}

/// Preferences written while the table had a fold of its own still load.
#[test]
fn an_older_state_with_a_folded_table_opens_as_saved() {
    let state: RoomMatrixUiState = serde_json::from_value(serde_json::json!({
        "open": true, "table_open": false, "link_lr": false, "layout": "nine_one_six"
    }))
    .unwrap();
    assert!(state.open && !state.link_lr);
    assert_eq!(state.layout, RoomMatrixLayout::NineOneSix);
}

#[test]
fn matrix_pairs_the_speakers_and_uses_the_settings_columns() {
    for language in crate::i18n::Language::ALL {
        crate::i18n::with_language(language, || {
            for width in [636., 850., 897., 1228.] {
                check_matrix_columns(width);
                check_matrix_controls(width);
            }
        });
    }
}

fn check_matrix_columns(width: f32) {
    let near = |a: f32, b: f32| (a - b).abs() < 0.6;
    let mut page = Page {
        width,
        ..Page::new()
    };
    let open = page.open();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 660.));
    let paired = form::paired(screen);
    // All eleven speakers side by side, or eight rows of one each.
    let shown = visible_speakers(&open).len();
    assert_eq!(shown, if paired { 11 } else { 8 }, "{width}");
    let middle = screen.center().x.round();
    let (left, right) = if paired {
        (middle, middle)
    } else {
        (width, 0.)
    };
    // Both choices have the edges of every other control of their half.
    for (first, last, end) in [
        ("5.1".to_owned(), "22.2".to_owned(), left),
        (tr::room_layer_all(), tr::room_layer_upper(), width),
    ] {
        let start = bounds(node(&open, &first));
        let stop = bounds(node(&open, &last));
        let control = Cell::whole(screen).control();
        assert!(near(stop.right(), end - form::GAP), "{width}: {stop:?}");
        assert!(near(stop.right() - start.left(), control.width()));
        assert!(near(start.top(), stop.top()));
    }
    // A speaker and its mirror have their controls at the same places of
    // their halves, and the two fields are drawn alike.
    let rows: &[(&str, f32)] = if paired {
        &[("M+030", 0.), ("M-030", 1.)]
    } else {
        &[("M+030", 0.), ("M-030", 0.)]
    };
    for &(code, half) in rows {
        let columns = SpeakerColumns::new(if half > 0. {
            screen.with_min_x(right)
        } else {
            screen.with_max_x(left)
        });
        let fields = [tr::room_early(), tr::room_late()];
        for (field, x) in fields.iter().zip(columns.fields) {
            let switch = bounds(node(&open, &format!("{code} {field}")));
            assert!(near(switch.left() + 4., x), "{width} {code}: {switch:?}");
            let sign = |label: &str| {
                in_row(&open, code, label)
                    .into_iter()
                    .find(|r| r.left() > switch.right())
                    .unwrap()
            };
            let (minus, plus) = (sign("−"), sign("+"));
            // The narrowest halves leave a little less between the steps.
            let end = plus.right() - x;
            assert!(near(minus.left() - x, 40.) && (139.5..142.5).contains(&end));
        }
    }
}

fn check_matrix_controls(width: f32) {
    let mut page = Page {
        width,
        ..Page::new()
    };
    let open = page.open();
    let toggle = bounds(node(&open, &early("M+030")));
    let plus = in_row(&open, "M+030", "+")[0];
    page.click(plus.center());
    for code in ["M+030", "M-030"] {
        assert_eq!(page.draft.channel(code).early.db, 1);
    }
    page.click(toggle.center());
    assert!(page.draft.channel("M+030").early.muted && page.draft.channel("M-030").early.muted);
    page.click(plus.center());
    assert_eq!(
        page.draft.channel("M+030").early.db,
        1,
        "muted level must stay disabled"
    );
    let per_channel = tr::room_per_channel();
    let more = page.at(&per_channel);
    page.click(more.center());
    let closed = page.frame(vec![]).0;
    assert_eq!(node(&closed, &per_channel).is_expanded(), Some(false));
    assert!(visible_speakers(&closed).is_empty());
    assert!(page.draft.channel("M+030").early.muted);
    page.click(more.center());
    let open = page.frame(vec![]).0;
    // The way back appears with the first change, and undoes both sides.
    let reset = in_row(&open, "M+030", &tr::common_reset())[0];
    page.click(reset.center());
    assert!(page.draft.channel("M+030").is_default());
    assert!(page.draft.channel("M-030").is_default());
    let clean = page.frame(vec![]).0;
    assert!(in_row(&clean, "M+030", &tr::common_reset()).is_empty());
}

#[test]
fn matrix_keeps_the_explanation_and_the_layout_summary_apart() {
    let mut page = Page::new();
    page.matrix.open = true;
    for (width, layout) in [
        (920., RoomMatrixLayout::SevenOneFour),
        (760., RoomMatrixLayout::TwentyTwoTwo),
    ] {
        page.matrix.layout = layout;
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 840.));
        let mut output = page.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let applied = &mut RoomLevels::default();
                draw_levels(ui, &mut page.draft, &mut page.matrix, applied);
            },
        );
        output.textures_delta.clear();
        let visible_bounds = |label: &str| {
            let (rect, clip) = output
                .shapes
                .iter()
                .find_map(|item| match &item.shape {
                    egui::Shape::Text(text)
                        if text.galley.job.text == label && !text.galley.elided =>
                    {
                        Some((text.visual_bounding_rect(), item.clip_rect))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {label}"));
            assert!(
                clip.intersect(screen).contains_rect(rect),
                "width={width}: {label} occupies {rect:?}, visible in {clip:?}"
            );
            rect
        };
        let explanation = visible_bounds(&tr::room_overrides_note());
        let summary = visible_bounds(&layout.lfe_note());
        assert!(
            summary.bottom() <= explanation.top(),
            "width={width}: {explanation:?} overlaps {summary:?}"
        );
    }
}

#[test]
fn matrix_wheel_stops_at_both_edges_and_the_page_scrolls_outside() {
    // One speaker to a row, then the pairs of the largest layout.
    for (width, layout, last) in [
        (636., RoomMatrixLayout::SevenOneFour, "U-135"),
        (897., RoomMatrixLayout::TwentyTwoTwo, "B-045"),
    ] {
        let mut page = Page {
            width,
            ..Page::new()
        };
        page.matrix.layout = layout;
        let first = layout.speakers()[0].code;
        let open = page.open();
        let inside = bounds(node(&open, &early(first))).center();
        let outside = bounds(node(&open, &tr::room_per_channel())).center();
        let (_, outer) = page.frame(vec![]);
        assert!(outer > 0.);
        for delta in [-120., 120.] {
            for _ in 0..16 {
                assert!((page.wheel(inside, delta) - outer).abs() < 0.01);
            }
            let speakers = visible_speakers(&page.frame(vec![]).0);
            let edge = if delta < 0. { last } else { first };
            assert!(speakers.iter().any(|s| s == edge), "{edge}: {speakers:?}");
        }
        assert!(page.wheel(outside, -120.) > outer);
    }
}

#[test]
fn short_and_scrollable_speaker_layers_occupy_whole_navigation_cells() {
    use RoomMatrixLayer::{All, Bottom, Mid, Upper};
    use RoomMatrixLayout::{FiveOne, NineOneSix, SevenOneFour, TwentyTwoTwo};
    let mut page = Page::new();
    // How many speakers are in sight with one to a row, and in pairs.
    for (layout, layer, single, pairs) in [
        (FiveOne, All, 5, 5),
        (SevenOneFour, Mid, 7, 7),
        (SevenOneFour, Upper, 4, 4),
        (NineOneSix, All, 8, 15),
        (NineOneSix, Upper, 6, 6),
        (TwentyTwoTwo, All, 8, 13),
        (TwentyTwoTwo, Upper, 8, 9),
        (TwentyTwoTwo, Bottom, 3, 3),
    ] {
        page.matrix.layout = layout;
        page.matrix.layer = layer;
        for (width, visible) in [(700., single), (900., pairs)] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 600.),
                )),
                ..Default::default()
            };
            let mut output = page.ctx.run_ui(input, |ui| {
                let top = ui.cursor().top();
                draw_speaker_table(ui, &mut page.draft, page.matrix);
                let height = ui.cursor().top() - top;
                assert!(
                    (height % ui_kit::NAV_CELL_HEIGHT).abs() < 0.01,
                    "{layout:?} {layer:?}: {height}"
                );
            });
            output.textures_delta.clear();
            let shown = visible_speakers(&output).len();
            assert_eq!(shown, visible, "{layout:?} {layer:?} at {width}");
        }
    }
}
