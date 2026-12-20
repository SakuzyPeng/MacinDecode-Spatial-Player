use super::*;

#[test]
fn language_navigation_scrolls_into_view_and_accepts_clicks() {
    for language in Language::ALL {
        i18n::with_language(language, || {
            // Include the Windows row and the wrapped Windows signal chain on every host.
            for count in [3, 4] {
                for height in [500., 580., 640.] {
                    click_language_row(&ENGINES[..count], height);
                }
            }
        });
    }
}

fn click_language_row(engines: &[ActiveEngine], height: f32) {
    let ctx = egui::Context::default();
    theme::install(&ctx);
    let mut section = SettingsSection::Output;
    let settings = OutputSettings::default();
    let mut frame = |time, events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(660., height),
                )),
                time: Some(time),
                events,
                ..Default::default()
            },
            |root| {
                if let Some(clicked) = draw_sidebar(
                    root,
                    section,
                    &settings,
                    engines.last().copied(),
                    false,
                    engines,
                    &mut NavExtras {
                        library_folders: 0,
                        projection: "PERSP",
                        speaker_layout: "7.1.4",
                        about: false,
                    },
                ) {
                    section = clicked;
                }
            },
        );
        output.textures_delta.clear();
        output
    };
    let _ = frame(0., vec![]);
    // At the default height the entire navigation should fit without scrolling.
    if height < 640. {
        let _ = frame(
            0.1,
            vec![
                egui::Event::PointerMoved(egui::pos2(100., 200.)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0., -500.),
                    modifiers: egui::Modifiers::NONE,
                    phase: egui::TouchPhase::Move,
                },
            ],
        );
    }
    let output = frame(0.3, vec![]);
    let label = tr::language_nav();
    let (bounds, clip) = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(t) if t.galley.job.text == label => {
                Some((t.visual_bounding_rect(), shape.clip_rect))
            }
            _ => None,
        })
        .expect("visible language entry");
    assert!(
        clip.contains_rect(bounds) && bounds.bottom() <= height,
        "{height}: {bounds:?} clipped by {clip:?}"
    );
    let pos = bounds.center();
    let click = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = frame(0.4, vec![egui::Event::PointerMoved(pos), click(true)]);
    let _ = frame(0.45, vec![click(false)]);
    assert_eq!(section, SettingsSection::Language);
}

#[test]
fn navigation_shows_the_configuration_and_only_one_hptf_label() {
    let ctx = egui::Context::default();
    theme::install(&ctx);
    for language in Language::ALL {
        i18n::with_language(language, || {
            let settings = OutputSettings {
                sofa: "/audio/Listener.sofa".into(),
                room: "/audio/Studio/room.json".into(),
                mode: SpatialBackendKind::SafBinaural,
                binaural_renderer: BinauralRenderer::Room,
                ..Default::default()
            };
            let mut frame = ctx.run_ui(egui::RawInput::default(), |root| {
                draw_sidebar(
                    root,
                    SettingsSection::Headphones,
                    &settings,
                    ActiveEngine::of(&settings),
                    false,
                    &ENGINES,
                    &mut NavExtras {
                        library_folders: 2,
                        projection: "ORTHO",
                        speaker_layout: "9.1.6",
                        about: false,
                    },
                );
            });
            frame.textures_delta.clear();
            let labels: Vec<_> = frame
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                    _ => None,
                })
                .collect();
            for expected in [
                "Listener.sofa",
                "Studio",
                "9.1.6",
                "ORTHO",
                &tr::settings_nav_folders(2),
            ] {
                assert!(
                    labels.contains(&expected),
                    "{expected} missing from {labels:?}"
                );
            }
            assert!(!labels.contains(&tr::common_standby().as_str()));
            let title = tr::settings_nav_headphones();
            assert!(!title.contains("HpTF"));
            assert!(
                labels
                    .windows(2)
                    .any(|pair| pair == [title.as_str(), "HpTF"])
            );
            assert_eq!(labels.iter().filter(|s| s.contains("HpTF")).count(), 1);
            assert_eq!(
                frame
                    .shapes
                    .iter()
                    .filter(|s| matches!(&s.shape,
                        egui::Shape::Rect(r) if r.fill == theme::SUCCESS
                    ))
                    .count(),
                1
            );
        });
    }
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
                draw_settings_band(
                    root,
                    SettingsSection::Output,
                    &mut String::new(),
                    Some(ActiveEngine::SafHrtf),
                    error,
                    waiting,
                    preparing,
                    true,
                );
                egui::CentralPanel::default().show(root, |ui| {
                    bounds = ui.available_rect_before_wrap();
                });
            },
        );
        output.textures_delta.clear();
        assert_eq!(bounds, *page.get_or_insert(bounds));
        // The status sits in the band above the page, never over it.
        assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == message && t.visual_bounding_rect().bottom() <= bounds.top())));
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
