use super::*;
use crate::ui_kit::tests::{boxes, cut_labels, label_box, window};
use eframe::egui::{self, Pos2};

/// Panes of the smallest window, the default one and a full screen.
const WIDTHS: [f32; 3] = [636., 896., 1228.];

fn pane(width: f32) -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(width, 600.))
}

/// One pass over a pane `width` wide.
fn draw(ctx: &egui::Context, width: f32, contents: impl FnMut(&mut Ui)) -> egui::FullOutput {
    pass(ctx, width, vec![], contents)
}

fn pass(
    ctx: &egui::Context,
    width: f32,
    events: Vec<egui::Event>,
    contents: impl FnMut(&mut Ui),
) -> egui::FullOutput {
    let mut input = window(pane(width).size(), 1.);
    input.events = events;
    let mut output = ctx.run_ui(input, contents);
    output.textures_delta.clear();
    output
}

fn context() -> egui::Context {
    let ctx = egui::Context::default();
    theme::install(&ctx);
    ctx
}

fn click(ctx: &egui::Context, width: f32, pos: Pos2, mut contents: impl FnMut(&mut Ui)) {
    let press = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    pass(
        ctx,
        width,
        vec![egui::Event::PointerMoved(pos)],
        &mut contents,
    );
    pass(ctx, width, vec![press(true)], &mut contents);
    pass(ctx, width, vec![press(false)], &mut contents);
}

/// The columns of a pane and the cells of `count` settings in them, worked out
/// from the picture's own rules.
fn places(width: f32, count: usize) -> Vec<Rect> {
    let pane = pane(width);
    let middle = pane.center().x.round();
    let mut places = Vec::new();
    let mut top = 0.;
    while places.len() < count {
        let row = pane.with_max_y(top + 58.).with_min_y(top);
        top += 58.;
        if width >= 850. && count - places.len() > 1 {
            places.extend([row.with_max_x(middle), row.with_min_x(middle)]);
        } else {
            places.push(row);
        }
    }
    places
}

const LEVEL: Level<f32> = Level {
    range: -12.0..=12.,
    suffix: " dB",
    speed: 0.05,
    decimals: 1,
    neutral: Some(0.),
    enabled: true,
};

/// One of every control, seven to a pane.
fn every_control(ui: &mut Ui) {
    let [choice, dropdown, pair, single, number, level, switched] = cells(ui);
    let mut value = 0;
    let options = [(0, "One".to_owned()), (1, "Two".to_owned())];
    Setting::new("Choice", "Note").choice(ui, choice, &mut value, &options, true);
    Setting::new("Menu", "Note").dropdown(ui, dropdown, "Current", true, |_| {});
    let buttons = [Button::new("Left"), Button::primary("Right")];
    Setting::new("Pair", "Note").buttons(ui, pair, buttons);
    Setting::new("Single", "Note").buttons(ui, single, [Button::new("Alone")]);
    let mut metres = 1.5;
    let editor = egui::DragValue::new(&mut metres).suffix(" m");
    Setting::new("Number", "Note").number(ui, number, editor);
    Setting::new("Level", "Note").level(ui, level, &mut 3., None, &LEVEL);
    Setting::new("Switched", "Note").level(ui, switched, &mut 3., Some(&mut true), &LEVEL);
}

/// The control of every setting ends 10 pt before its half does and, where it
/// has the full width, starts at one place too.
#[test]
fn controls_share_both_edges_in_either_half_and_at_any_width() {
    for width in WIDTHS {
        let ctx = context();
        let output = draw(&ctx, width, every_control);
        assert_eq!(cut_labels(&output), [""; 0], "{width}");
        let mut starts = Vec::new();
        let mut numbers = Vec::new();
        for (index, cell) in places(width, 7).into_iter().enumerate() {
            let found = boxes(&output, cell, 30.);
            let (first, last) = (found[0], found[found.len() - 1]);
            assert!((last.right() - cell.right() + 10.).abs() < 0.01, "{width}");
            // Half a cell less its rule.
            assert!((first.center().y - cell.center().y).abs() < 0.01);
            // The last of seven has the pane's width where there are halves.
            let from = last.right();
            match index {
                0..=2 => starts.push(from - first.left()),
                3 => assert!((from - last.left() - (starts[0] - 10.) / 2.).abs() < 0.01),
                _ => numbers.push(from - last.left()),
            }
            if index == 2 {
                let gap = last.left() - first.right();
                assert!((gap - 10.).abs() < 0.01 && found.len() == 2, "{found:?}");
                assert!((first.width() - last.width()).abs() < 0.01, "{found:?}");
            }
        }
        for ends in [&starts, &numbers] {
            assert!(
                ends.iter().all(|w| (w - ends[0]).abs() < 0.01),
                "{width}: {ends:?}"
            );
        }
        assert!(starts[0] >= 230. && (starts[0] % 2.).abs() < 0.01);
    }
}

/// Names are level across a row whatever their letters are, and stay where
/// they are when one of the notes needs a second line.
#[test]
fn names_and_notes_stand_on_the_same_lines_in_both_halves() {
    let ctx = context();
    let long = "A note too long for one line of the room it has";
    let output = draw(&ctx, 896., |ui| {
        let [left, right, third, fourth] = cells(ui);
        Setting::new("gypsum", "ace").plain(ui, left);
        Setting::new("HRTF", "Playing").plain(ui, right);
        Setting::new("音量", "说明").plain(ui, third);
        Setting::new("Name", long).before(ui, fourth, fourth.control().left());
    });
    let top = |label: &str| label_box(&output, label).top();
    for (one, other) in [("gypsum", "HRTF"), ("ace", "Playing"), ("音量", "Name")] {
        assert!((top(one) - top(other)).abs() < 0.01, "{one} {other}");
    }
    assert!((label_box(&output, "gypsum").left() - 20.).abs() < 0.01);
    assert!((label_box(&output, "HRTF").left() - 468.).abs() < 0.01);
    let note = label_box(&output, long);
    assert!(note.top() > label_box(&output, "Name").bottom() - 3.);
    assert!(note.bottom() < 2. * 58. && note.right() <= 896. - 10. - 230. - 12.);
    assert_eq!(cut_labels(&output), [""; 0]);
}

#[test]
fn long_profile_filters_scroll_before_the_result_count() {
    let ctx = context();
    let name = "Sennheiser HD 800 S (2020)";
    let mut query = name.to_owned();
    let count = "12 / 1234";
    let output = draw(&ctx, 636., |ui| {
        let buttons = ["Import…", "Refresh", "Folder"].map(Button::new);
        filter(ui, &mut query, "Filter…", count, buttons);
    });
    let editor = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == name => Some(shape.clip_rect),
            _ => None,
        })
        .expect("visible query");
    let counter = label_box(&output, count);
    assert!(
        editor.width() > 0. && editor.right() < counter.left(),
        "{editor:?} {counter:?}"
    );
}

/// The name turns the switch and takes nothing else with it. A greyed out one
/// cannot be turned.
#[test]
fn a_switch_is_turned_by_its_whole_cell() {
    let ctx = context();
    let (mut first, mut second, mut off) = (false, false, false);
    let mut contents = |ui: &mut Ui| {
        let [a, b, c, _] = cells(ui);
        Setting::new("First", "Note").switch(ui, a, &mut first);
        Setting::new("Second", "").switch(ui, b, &mut second);
        let greyed = Setting::new("Greyed", "Note").enabled(false);
        greyed.switch(ui, c, &mut off);
    };
    click(&ctx, 896., pos2(40., 20.), &mut contents);
    click(&ctx, 896., pos2(860., 30.), &mut contents);
    click(&ctx, 896., pos2(40., 80.), &mut contents);
    assert_eq!((first, second, off), (true, true, false));
}

/// A slider keeps its value while its switch is off, and the way back to the
/// usual value is there only for a value that has left it.
#[test]
fn a_level_keeps_its_value_when_it_is_switched_off_and_can_be_reset() {
    let ctx = context();
    let (mut value, mut on) = (3_f32, true);
    let reset = crate::i18n::tr::common_reset();
    let shown = |output: &egui::FullOutput| {
        output.shapes.iter().any(
            |clipped| matches!(&clipped.shape, egui::Shape::Text(t) if t.galley.job.text == reset),
        )
    };
    let level = |ui: &mut Ui, value: &mut f32, on: &mut bool| {
        let [cell, _] = cells(ui);
        Setting::new("Level", "Note").level(ui, cell, value, Some(on), &LEVEL);
    };
    let output = draw(&ctx, 896., |ui| level(ui, &mut value, &mut on));
    let at = label_box(&output, &reset).center();
    click(&ctx, 896., pos2(30., 40.), |ui| {
        level(ui, &mut value, &mut on);
    });
    assert_eq!((value.to_bits(), on), (3_f32.to_bits(), false));
    click(&ctx, 896., at, |ui| level(ui, &mut value, &mut on));
    assert_eq!((value.to_bits(), on), (0_f32.to_bits(), false));
    let output = draw(&ctx, 896., |ui| level(ui, &mut value, &mut on));
    assert!(!shown(&output));
}

/// Names that do not fit side by side are in a menu, never cut short.
#[test]
fn a_choice_too_long_for_its_box_is_a_menu() {
    let ctx = context();
    ctx.enable_accesskit();
    let role = |options: &[(u8, String)]| {
        let mut value = 0;
        let output = draw(&ctx, 896., |ui| {
            let [cell, _] = cells(ui);
            Setting::new("Name", "Note").choice(ui, cell, &mut value, options, true);
        });
        assert_eq!(cut_labels(&output), [""; 0]);
        let nodes = output.platform_output.accesskit_update.unwrap().nodes;
        nodes
            .iter()
            .filter(|(_, node)| node.role() == egui::accesskit::Role::ComboBox)
            .count()
    };
    let short = [(0, "Shared".into()), (1, "Separate".into())];
    let long = [
        (0, "One profile for both ears".into()),
        (1, "A profile for each ear".into()),
    ];
    assert_eq!((role(&short), role(&long)), (0, 1));
}

/// A picture is as high as the settings beside it, and stands over them in a
/// pane that has no room for both.
#[test]
fn a_picture_shares_the_line_between_the_halves() {
    let ctx = context();
    for width in WIDTHS {
        let mut found = None;
        draw(&ctx, width, |ui| {
            let (picture, mut settings) = beside(ui, 3, Beside::Above(174.));
            let cells: Vec<_> = (0..3).map(|_| settings.next().rect).collect();
            found = Some((picture, cells));
        });
        let (picture, cells) = found.unwrap();
        assert!((picture.height() - 3. * 58.).abs() < 0.01, "{picture:?}");
        let x = if width >= 850. { picture.right() } else { 0. };
        for cell in &cells {
            assert!((cell.left() - x).abs() < 0.01 && (cell.right() - width).abs() < 0.01);
        }
        let beside = (cells[0].top() - picture.top()).abs() < 0.01;
        assert_eq!(beside, width >= 850.);
    }
}
