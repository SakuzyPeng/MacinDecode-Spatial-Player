use super::*;

const ENGINES: [ActiveEngine; 4] = [
    ActiveEngine::SafHrtf,
    ActiveEngine::Room,
    ActiveEngine::Speakers,
    ActiveEngine::WindowsPassthrough,
];

#[test]
fn engine_cards_align_at_narrow_and_wide_widths_in_every_language() {
    for language in Language::ALL {
        i18n::with_language(language, engine_cards_align_at_narrow_and_wide_widths);
    }
}

fn engine_cards_align_at_narrow_and_wide_widths() {
    let ctx = egui::Context::default();
    theme::install(&ctx);
    for (width, count, columns) in [
        (300., 3, 1),
        (400., 3, 2),
        (560., 3, 3),
        (560., 4, 2),
        (900., 3, 3),
    ] {
        for active in &ENGINES[..count] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 1600.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    draw_engine_cards(ui, &ENGINES[..count], Some(*active));
                },
            );
            output.textures_delta.clear();
            let cards: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Rect(r) if r.fill == theme::SURFACE && r.rect.height() > 95. => {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(cards.len(), count);
            let mut action_offset = None;
            for (i, card) in cards.iter().enumerate() {
                assert!((card.size() - cards[0].size()).length() < 1., "{cards:?}");
                assert!(card.right() <= width + 0.5);
                assert!((card.top() - cards[i / columns * columns].top()).abs() < 0.5);
                if i >= columns {
                    assert!(card.top() > cards[i - columns].bottom());
                }
                let engine = ENGINES[i];
                let offset = card_action_offset(&output, *card, engine, engine == *active);
                assert!(
                    (offset - *action_offset.get_or_insert(offset)).abs() < 1.,
                    "{engine:?}: {width}, {card:?}, {offset}, {action_offset:?}"
                );
            }
        }
    }
}

fn card_action_offset(
    output: &egui::FullOutput,
    card: egui::Rect,
    engine: ActiveEngine,
    selected: bool,
) -> f32 {
    let mut labels = Vec::new();
    for shape in &output.shapes {
        if let egui::Shape::Text(text) = &shape.shape
            && card.contains(text.visual_bounding_rect().center())
        {
            assert!(card.expand(0.5).contains_rect(text.visual_bounding_rect()));
            labels.push(text);
        }
    }
    let (description, format) = engine.overview();
    let mut bottom = card.top();
    for name in [
        active_or_standby(selected),
        engine.label(),
        description,
        format,
        if selected {
            tr::engine_configure()
        } else {
            tr::engine_select()
        },
    ] {
        let text = labels
            .iter()
            .find(|t| t.galley.job.text == name)
            .expect(&name);
        assert!(!text.galley.elided && !text.galley.job.justify, "{name}");
        let bounds = text.visual_bounding_rect();
        assert!(bounds.top() >= bottom, "{name} overlaps preceding content");
        bottom = bounds.bottom();
    }
    let button = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Rect(r)
                if card.contains_rect(r.rect)
                    && r.rect.height() > 25.
                    && r.rect.height() < 40.
                    && r.rect.width() > card.width() - 32. =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .expect("full-width card action");
    card.bottom() - button.bottom()
}

#[test]
fn output_status_does_not_move_the_scrolling_page() {
    let ctx = egui::Context::default();
    theme::install(&ctx);
    let mut page = None;
    for (error, waiting, preparing, message) in [
        (None, false, false, "Current output"),
        (None, false, true, "Preparing audio settings…"),
        (
            None,
            true,
            true,
            "Room change pending. Resume playback to apply it.",
        ),
        (
            Some("Could not open output\nAdditional details"),
            false,
            false,
            "Could not open output",
        ),
    ] {
        let mut bounds = egui::Rect::NOTHING;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(410., 500.),
                )),
                ..Default::default()
            },
            |root| {
                draw_output_status(root, Some(ActiveEngine::SafHrtf), error, waiting, preparing);
                egui::CentralPanel::default().show(root, |ui| {
                    bounds = ui.available_rect_before_wrap();
                });
            },
        );
        output.textures_delta.clear();
        assert_eq!(bounds, *page.get_or_insert(bounds));
        assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == message && t.visual_bounding_rect().top() >= bounds.bottom())));
    }
}

#[test]
fn automatic_shows_an_engine_only_if_a_playback_backend_exists() {
    let expected = if cfg!(windows_spatial_output) {
        Some(ActiveEngine::WindowsPassthrough)
    } else if cfg!(macinrender_output) {
        Some(ActiveEngine::Speakers)
    } else {
        None
    };
    assert_eq!(ActiveEngine::of(&OutputSettings::default()), expected);
}
