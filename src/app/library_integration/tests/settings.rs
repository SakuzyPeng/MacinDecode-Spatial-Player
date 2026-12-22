use super::*;
use crate::app::settings_window::SIDEBAR_WIDTH;
use crate::backend::{BinauralRenderer, OutputDeviceSelection, SpatialBackendKind};
use crate::head_tracking::HeadSource;
use crate::preferences::LevelingMode;

fn configure_output(app: &mut PlayerApp, ctx: &egui::Context) {
    crate::theme::install(ctx);
    settle(app, ctx);
    app.shell.page = shell::Page::Settings;
    let mut settings = app.output.settings().clone();
    settings.null_output = true;
    settings.mode = SpatialBackendKind::SafBinaural;
    settings.binaural_renderer = BinauralRenderer::Room;
    settings.head_source = HeadSource::Manual;
    app.output.install_settings(settings);
    app.preferences.volume_leveling = LevelingMode::Fast;
}

#[test]
fn settings_output_rows_align_with_the_navigation_and_fit_both_languages() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    configure_output(&mut app, &ctx);
    for lang in crate::i18n::Language::ALL {
        crate::i18n::with_language(lang, || {
            for (width, height, scale) in [(920., 620., 1.), (1180., 760., 1.5), (1512., 866., 2.)]
            {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, height),
                    )),
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(scale);
                let mut frame = ctx.run_ui(input, |ui| draw_window(&mut app, ui));
                frame.textures_delta.clear();
                let left = shell::RAIL_WIDTH + SIDEBAR_WIDTH;
                let top = shell::TOP_BAND;
                let bottom = height - shell::BOTTOM_BAND;
                let mut actions = vec![];
                let mut labels = vec![];
                for shape in &frame.shapes {
                    let egui::Shape::Text(t) = &shape.shape else {
                        continue;
                    };
                    let text = t.galley.job.text.as_str();
                    let bounds = t.visual_bounding_rect();
                    if text.is_empty()
                        || bounds.left() < left
                        || bounds.center().y < top
                        || bounds.bottom() > bottom
                    {
                        continue;
                    }
                    assert!(
                        !t.galley.elided && shape.clip_rect.expand(1.).contains_rect(bounds),
                        "{text} at {width}x{height} scale {scale} in {bounds:?} clipped by {:?}",
                        shape.clip_rect
                    );
                    if text == tr::engine_configure() {
                        actions.push(bounds.left());
                    }
                    if (t.pos.x - left - 20.).abs() < 1. {
                        labels.push(text);
                    }
                }
                assert_eq!(actions.len(), 3, "{labels:?}");
                assert!(actions.iter().all(|x| (x - actions[0]).abs() < 1.));
                assert_eq!(
                    labels[..6],
                    [
                        tr::output_playback_mode(),
                        tr::output_engine_section(),
                        tr::header_output_device(),
                        tr::settings_nav_headphones(),
                        tr::settings_nav_head(),
                        tr::output_flow_section(),
                    ]
                );
                assert_eq!(labels[6], tr::leveling_title());
                for group in 1u8..=3 {
                    let y = top + f32::from(group) * 2. * shell::CELL - 0.5;
                    for x in [shell::RAIL_WIDTH, left] {
                        assert!(frame.shapes.iter().any(|shape| matches!(&shape.shape,
                            egui::Shape::LineSegment { points: [a, b], .. } if
                            (a.x - x).abs() < 0.1 && (a.y - y).abs() < 0.1 && (a.y - b.y).abs() < 0.1
                        )), "missing divider at {x}, {y} for scale {scale}");
                    }
                }
            }
        });
    }
}

fn value(frame: &egui::FullOutput, label: &str) -> egui::Pos2 {
    painted_text(frame)
        .into_iter()
        .find(|(text, rect, clip)| {
            text == label
                && rect.left() > SIDEBAR_WIDTH + 160.
                && rect.top() > shell::TOP_BAND
                && clip.contains(rect.center())
        })
        .unwrap_or_else(|| panic!("missing {label}: {:?}", painted_text(frame)))
        .1
        .center()
}

#[test]
fn settings_output_edits_share_device_tracking_and_loudness_without_overwriting_each_other() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    configure_output(&mut app, &ctx);
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let manual = value(&frame, &HeadSource::Manual.tag());
    let device = value(&frame, &tr::device_system_default());
    click_widget(&mut app, &ctx, manual, 0.2);
    let menu = ui_frame(&mut app, &ctx, 0.3, vec![]);
    let fixed = visible_label(&menu, &HeadSource::Off.name()).center();
    click_widget(&mut app, &ctx, fixed, 0.4);
    assert_eq!(app.output.settings().head_source, HeadSource::Off);

    let mut settings = app.output.settings().clone();
    settings.stereo_device = OutputDeviceSelection::EndpointId("missing".into());
    settings.native_device = OutputDeviceSelection::EndpointId("surround".into());
    app.output.install_settings(settings);
    let _ = ui_frame(&mut app, &ctx, 0.6, vec![]);
    click_widget(&mut app, &ctx, device, 0.7);
    let menu = ui_frame(&mut app, &ctx, 0.8, vec![]);
    let default = visible_label(&menu, &tr::device_system_default()).center();
    click_widget(&mut app, &ctx, default, 0.9);
    assert_eq!(
        app.output.settings().stereo_device,
        OutputDeviceSelection::SystemDefault
    );
    let frame = ui_frame(&mut app, &ctx, 1., vec![]);
    click_widget(&mut app, &ctx, value(&frame, &tr::leveling_wait()), 1.1);
    assert_eq!(app.preferences.volume_leveling, LevelingMode::Wait);
    click_widget(&mut app, &ctx, value(&frame, &tr::engine_saf_hrtf()), 1.3);
    assert_eq!(
        app.output.settings().binaural_renderer,
        BinauralRenderer::SafHrtf
    );
    assert_eq!(app.output.settings().head_source, HeadSource::Off);
    assert_eq!(
        app.output.settings().native_device,
        OutputDeviceSelection::EndpointId("surround".into())
    );
    let frame = ui_frame(&mut app, &ctx, 1.5, vec![]);
    let old = app.output.settings().clone();
    click_widget(&mut app, &ctx, value(&frame, &tr::engine_configure()), 1.7);
    assert_eq!(app.settings_section, SettingsSection::SafHrtf);
    assert_eq!(app.output.settings(), &old);
}

#[test]
fn settings_output_narrow_mode_menu_preserves_the_binaural_renderer() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    configure_output(&mut app, &ctx);
    app.shell.settings_size = egui::vec2(600., 500.);
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    click_widget(
        &mut app,
        &ctx,
        value(&frame, &tr::mode_software_binaural()),
        0.2,
    );
    assert!(egui::Popup::is_any_open(&ctx));
    let menu = ui_frame(&mut app, &ctx, 0.3, vec![]);
    click_widget(
        &mut app,
        &ctx,
        value(&menu, &tr::mode_system_spatial()),
        0.4,
    );
    assert_eq!(
        app.output.settings().mode,
        SpatialBackendKind::SystemSpatial
    );
    assert!(!egui::Popup::is_any_open(&ctx));
    let frame = ui_frame(&mut app, &ctx, 0.6, vec![]);
    for (time, label) in [
        (0.7, tr::device_system_default()),
        (1., tr::head_tag_system()),
    ] {
        click_widget(&mut app, &ctx, value(&frame, &label), time);
        assert!(!egui::Popup::is_any_open(&ctx));
    }
    value(&frame, &tr::output_not_applicable());
    app.shell.settings_size = egui::vec2(1100., 640.);
    let _ = ui_frame(&mut app, &ctx, 1.2, vec![]);
    let frame = ui_frame(&mut app, &ctx, 1.3, vec![]);
    click_widget(
        &mut app,
        &ctx,
        value(&frame, &tr::mode_software_binaural()),
        1.4,
    );
    assert!(app.output.settings().room_selected());
}

#[test]
fn settings_output_flow_includes_only_applied_headphone_compensation() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    configure_output(&mut app, &ctx);
    let profile = dir.path().join("test.txt");
    std::fs::write(&profile, "Preamp: -1 dB\n").unwrap();
    let mut settings = app.output.settings().clone();
    settings.sofa = crate::backend::TEST_SOFA.into();
    settings.binaural_renderer = BinauralRenderer::SafHrtf;
    settings.headphones.shared.profile = profile.to_str().unwrap().to_owned();
    app.output.install_settings(settings.clone());
    let flow = |app: &mut PlayerApp, time| {
        let frame = ui_frame(app, &ctx, time, vec![]);
        let y = visible_label(&frame, &tr::output_flow_section()).center().y;
        let steps = painted_text(&frame)
            .into_iter()
            .filter(|(_, r, _)| r.left() > SIDEBAR_WIDTH + 160. && (r.center().y - y).abs() < 18.)
            .map(|(name, ..)| name)
            .collect::<Vec<_>>();
        assert!(steps.contains(&tr::flow_decoder()) && steps.contains(&tr::flow_stereo_out()));
        steps
    };
    assert!(!flow(&mut app, 0.).contains(&tr::settings_nav_headphones()));
    app.activate_demo(true);
    until(&mut app, &ctx, |app| {
        app.output.hptf_is_applied(app.output.settings())
    });
    app.shell.page = shell::Page::Settings;
    assert!(flow(&mut app, 0.2).contains(&tr::settings_nav_headphones()));
    settings.headphones.bypassed = true;
    app.change_output_settings(settings, &ctx);
    until(&mut app, &ctx, |app| {
        !app.output.settings_pending() && app.output.active_hptf().is_none()
    });
    assert!(!flow(&mut app, 0.4).contains(&tr::settings_nav_headphones()));
}

#[test]
fn flow_links_open_the_running_renderer_without_switching_modes() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    configure_output(&mut app, &ctx);
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let y = visible_label(&frame, &tr::output_flow_section()).center().y;
    let pos = painted_text(&frame)
        .into_iter()
        .find(|(name, r, _)| name == &tr::engine_room() && (r.center().y - y).abs() < 10.)
        .unwrap()
        .1
        .center();
    let old = app.output.settings().clone();
    click_widget(&mut app, &ctx, pos, 0.2);
    assert_eq!(app.settings_section, SettingsSection::Room);
    assert_eq!(app.output.settings(), &old);
}

/// Check the actual painted dividers (including nested slider and preview
/// panes) against the five design positions, independent of the layout code.
fn check_column_rules(
    frame: &egui::FullOutput,
    section: SettingsSection,
    width: f32,
    (m, r): (f32, f32),
) {
    use SettingsSection::{
        About, Head, Headphones, Language, Library, Output, Room, SafHrtf, Speakers, Visual,
        WindowsPassthrough,
    };
    let left = shell::RAIL_WIDTH + SIDEBAR_WIDTH;
    let name = left + 160.;
    let (half, main) = (name + m / 2., name + m);
    let (right, last) = (width - r, width - r / 2.);
    let at = |y: f32, x: f32| {
        assert!(
            frame.shapes.iter().any(
                |s| matches!(&s.shape,egui::Shape::LineSegment{points:[a,b],..}
            if (a.x-x+0.5).abs()<0.1 && (a.x-b.x).abs()<0.1 && a.y<=y && b.y>=y)
            ),
            "{section:?} missing divider at ({x}, {y}) in a {width} pt window"
        );
    };
    for x in [name, right] {
        at(22., x);
    }
    let line = |offset: f32, xs: &[f32]| {
        for &x in xs {
            at(shell::TOP_BAND + offset, x);
        }
    };
    line(19., &[name]);
    match section {
        Output => {
            line(19., &[main]);
            line(58., &[half, main, last]);
            line(251., &[main]);
        }
        SafHrtf => {
            line(19., &[last]);
            line(97., &[last]);
        }
        Room => {
            for y in [19., 58.] {
                line(y, &[right, last]);
            }
            for y in [97., 251.] {
                line(y, &[half, main]);
            }
            for y in [135., 174.] {
                line(y, &[half, right, last]);
            }
            line(251., &[right, last]);
            line(290., &[last]);
            line(329., &[half]);
        }
        Speakers => {
            line(19., &[main]);
            line(58., &[main]);
            line(97., &[half]);
        }
        Headphones => {
            line(19., &[half, main]);
            line(58., &[half, main, right, last]);
            line(97., &[right]);
            line(251., &[half]);
            line(290., &[right, last]);
            line(329., &[right, last]);
            line(367., &[name]);
        }
        Head => {
            line(19., &[main]);
            line(58., &[main]);
            line(97., &[last]);
            for y in [135., 174., 213.] {
                line(y, &[left + 232., half, last]);
            }
        }
        Visual => {
            line(19., &[half, right, last]);
            line(58., &[half, main]);
            line(135., &[half]);
        }
        Language => line(19., &[main]),
        Library => {
            line(19., &[half, main]);
            line(58., &[right, last]);
        }
        About => {
            line(19., &[right]);
            line(97., &[main, right]);
        }
        WindowsPassthrough => {}
    }
}

#[test]
fn all_settings_pages_keep_the_first_grid_boundary_below_the_fixed_toolbar() {
    use SettingsSection::{
        About, Head, Headphones, Language, Library, Output, Room, SafHrtf, Speakers, Visual,
    };
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    configure_output(&mut app, &ctx);
    let mut settings = app.output.settings().clone();
    settings.headphones.separate_ears = true;
    settings.room_scale = crate::backend::RoomScale::Fixed;
    app.output.install_settings(settings);
    app.library.roots.push(crate::library::Root {
        id: crate::playlist::RootId(1),
        path: "/Users/Listener/Music".into(),
    });
    for lang in crate::i18n::Language::ALL {
        crate::i18n::with_language(lang, || {
            for (w, h, scale, widths) in [
                (920., 620., 1., (246., 164.)),
                (1024., 680., 1.25, (300., 200.)),
                (1181., 760., 1.5, (300., 200.)),
                (1512., 866., 2., (300., 200.)),
            ] {
                let left = shell::RAIL_WIDTH + SIDEBAR_WIDTH;
                let top = shell::TOP_BAND;
                let bottom = h - shell::BOTTOM_BAND;
                for section in [
                    Output, SafHrtf, Room, Speakers, Headphones, Head, Visual, Language, Library,
                    About,
                ] {
                    app.settings_section = section;
                    let mut raw = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(w, h),
                        )),
                        ..Default::default()
                    };
                    raw.viewports
                        .get_mut(&egui::ViewportId::ROOT)
                        .unwrap()
                        .native_pixels_per_point = Some(scale);
                    let mut frame = ctx.run_ui(raw, |ui| draw_window(&mut app, ui));
                    frame.textures_delta.clear();
                    check_column_rules(&frame, section, w, widths);
                    let mut rules = Vec::new();
                    for s in &frame.shapes {
                        if let egui::Shape::LineSegment { points: [a, b], .. } = &s.shape
                            && (a.x - left).abs() < 0.1
                            && (b.x - w).abs() < 1.
                            && (a.y - b.y).abs() < 0.1
                        {
                            rules.push(a.y + 0.5 - top);
                        }
                        let egui::Shape::Text(t) = &s.shape else {
                            continue;
                        };
                        let r = t.visual_bounding_rect();
                        if !r.is_positive() || r.center().x <= left || r.bottom() > bottom {
                            continue;
                        }
                        if s.clip_rect.contains(r.center()) {
                            assert!(
                                !t.galley.elided && s.clip_rect.expand(1.).contains_rect(r),
                                "{lang:?} {section:?} {w} clipped '{}' {r:?} in {:?}",
                                t.galley.job.text,
                                s.clip_rect
                            );
                        }
                        assert!(
                            r.left() >= left - 1. && r.right() <= w + 1.,
                            "{section:?} {} {r:?}",
                            t.galley.job.text
                        );
                    }
                    let boundary = if section == Library {
                        crate::ui_kit::table::HEADER
                    } else {
                        2. * shell::CELL
                    };
                    assert!(
                        rules.iter().any(|y| (y - boundary).abs() < 0.1),
                        "{lang:?} {section:?} {w} {rules:?}"
                    );
                }
            }
        });
    }
}

#[cfg(all(posebridge_input, macinrender_output))]
#[test]
fn magnetic_coverage_edges_match_the_settings_sidebar() {
    for (w, h, scale) in [
        (1512., 866., 2.),
        (1181., 760., 1.5),
        (1024., 680., 1.25),
        (920., 620., 1.),
        (1512., 1000., 2.),
        (1512., 1060., 2.),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, ctx) = open(dir.path());
        configure_output(&mut app, &ctx);
        app.settings_section = SettingsSection::Head;
        let mut settings = app.output.settings().clone();
        settings.head_source = HeadSource::PoseBridge;
        settings.posebridge.device.transport = crate::posebridge::Transport::Usb;
        settings.posebridge.device.id = "test-port".into();
        settings.posebridge.device.mounting = [-2, 1, 3];
        app.output.install_settings(settings.clone());
        let frame = |app: &mut PlayerApp, t: f64, events: Vec<egui::Event>| {
            let mut raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(w, h),
                )),
                time: Some(t),
                events,
                focused: true,
                ..Default::default()
            };
            raw.viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let mut frame = ctx.run_ui(raw, |ui| draw_window(app, ui));
            frame.textures_delta.clear();
            frame
        };
        let _ = frame(&mut app, 0., vec![]);
        let initial = frame(&mut app, 0.1, vec![]);
        let pos = visible_label(&initial, &tr::pb_tab_magnetic()).center();
        for (time, pressed) in [(0.2, true), (0.3, false)] {
            frame(
                &mut app,
                time,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        for t in [0.4, 0.6, 0.9] {
            frame(&mut app, t, vec![]);
        }
        for configured in [true, false] {
            if !configured {
                settings.posebridge.device = crate::posebridge::Device::default();
                app.output.install_settings(settings.clone());
            }
            let output = frame(&mut app, if configured { 1. } else { 1.2 }, vec![]);
            check_coverage_edges(&output);
            assert_eq!(app.output.posebridge().view().request, 0);
        }
    }
}

#[cfg(all(posebridge_input, macinrender_output))]
fn check_coverage_edges(output: &egui::FullOutput) {
    let label = tr::pb_mag_directions();
    let top = painted_text(output)
        .into_iter()
        .find(|(text, _, _)| *text == label)
        .expect("coverage label")
        .2
        .top();
    let left = shell::RAIL_WIDTH + SIDEBAR_WIDTH;
    let has_rule = |x: f32, y: f32| {
        output.shapes.iter().any(|shape| {
            matches!(&shape.shape,egui::Shape::LineSegment{points:[a,b],..}
            if (a.x-x).abs()<0.1 && (a.y-b.y).abs()<0.1 && b.x-a.x>150.
                && (a.y+0.5-y).abs()<0.1)
        })
    };
    // The first two edges are beside actual sidebar entries, including
    // after automatic scrolling. The whole plot spans three rail cells.
    for y in [top, top + shell::CELL] {
        assert!(has_rule(shell::RAIL_WIDTH, y), "no sidebar divider at {y}");
    }
    for i in 0u8..=3 {
        let y = top + f32::from(i) * shell::CELL;
        assert!(has_rule(left, y), "missing coverage divider at {y}");
    }
}

#[test]
fn expanded_speaker_table_rules_meet_the_sidebar_and_scene_controls() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    configure_output(&mut app, &ctx);
    app.settings_section = SettingsSection::Room;
    app.preferences.room_matrix =
        serde_json::from_value(serde_json::json!({"open": true})).unwrap();
    let left = shell::RAIL_WIDTH + SIDEBAR_WIDTH;
    for lang in crate::i18n::Language::ALL {
        crate::i18n::with_language(lang, || {
            for (width, scale) in [(920., 1.), (1024., 1.25), (1181., 1.5), (1512., 2.)] {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 870.),
                    )),
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(scale);
                let mut frame = ctx.run_ui(input, |ui| draw_window(&mut app, ui));
                frame.textures_delta.clear();
                let rule = |x: f32, y: f32| {
                    frame.shapes.iter().any(|s| {
                        let egui::Shape::LineSegment { points: [a, b], .. } = &s.shape else {
                            return false;
                        };
                        (a.x - x).abs() < 0.1
                            && (a.y - b.y).abs() < 0.1
                            && b.x - a.x > 150.
                            && (a.y + 0.5 - y).abs() < 0.1
                            && s.clip_rect.expand(0.5).contains(*a)
                    })
                };
                // Six navigation cells precede the table. Its header, four
                // pairs of speakers, and the fixed About entry share the grid.
                let top = shell::TOP_BAND + 6. * shell::CELL;
                for step in 0u8..=5 {
                    let y = top + f32::from(step) * shell::CELL;
                    assert!(rule(left, y), "missing table rule at {y}, {width} {scale}x");
                    if step <= 3 || step == 5 {
                        assert!(
                            rule(shell::RAIL_WIDTH, y),
                            "missing sidebar rule at {y}, {width} {scale}x"
                        );
                    }
                }
                for name in [
                    tr::room_column_speaker(),
                    "M+030".into(),
                    "M-030".into(),
                    tr::room_scene_unit(),
                ] {
                    assert!(frame.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                        if t.galley.text() == name && !t.galley.elided
                            && (t.pos.x-left-crate::app::pages::FIRST_COLUMN_INSET).abs()<0.1
                    )), "misaligned {name} at {width}, {scale}x");
                }
                let scene = painted_text(&frame)
                    .into_iter()
                    .find(|(name, ..)| name == &tr::room_scene_unit())
                    .unwrap();
                assert!(
                    (scene.2.top() - top - 5. * shell::CELL).abs() < 0.1,
                    "{scene:?}"
                );
            }
        });
    }
}
