use super::*;
use crate::app::settings_form as form;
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
            for (width, height, scale) in [(920., 700., 1.), (1180., 760., 1.5), (1512., 866., 2.)]
            {
                let size = egui::vec2(width, height);
                let frame = page(&mut app, &ctx, size, scale);
                check_words(&frame, size);
                let left = shell::RAIL_WIDTH + SIDEBAR_WIDTH;
                let pane = egui::Rect::from_min_max(
                    egui::pos2(left, shell::TOP_BAND),
                    size.to_pos2() - egui::vec2(0., shell::BOTTOM_BAND),
                );
                let middle = pane.center().x.round();
                let names = [
                    tr::output_playback_mode(),
                    tr::output_engine_section(),
                    tr::header_output_device(),
                    tr::settings_nav_head(),
                    tr::settings_nav_headphones(),
                    tr::leveling_title(),
                ];
                let sections = [
                    tr::settings_nav_output(),
                    tr::engine_saf_hrtf(),
                    tr::engine_room(),
                ];
                // By the line and not by the letters that are in it.
                let middle_of = |name: &str, edge: f32| {
                    let place = frame.shapes.iter().find_map(|shape| {
                        let egui::Shape::Text(t) = &shape.shape else {
                            return None;
                        };
                        let line = t.galley.rect.translate(t.pos.to_vec2());
                        (t.galley.job.text == name
                            && (line.left() - edge - form::INSET).abs() < 0.1)
                            .then(|| line.center().y)
                    });
                    place.unwrap_or_else(|| panic!("{name} at {width}"))
                };
                // They are read across and then down.
                for (index, name) in (0u8..).zip(&names) {
                    let (row, edge) = if form::paired(pane) {
                        (index / 2, if index % 2 == 0 { left } else { middle })
                    } else {
                        (index, left)
                    };
                    let top = pane.top() + f32::from(row) * shell::CELL;
                    let y = middle_of(name, edge);
                    assert!((y - top - 18.5).abs() < 2., "{name} at {width}: {y}");
                    // A section's name is level with the settings beside it.
                    if let Some(section) = sections.get(usize::from(row)) {
                        let beside = middle_of(section, shell::RAIL_WIDTH);
                        assert!((y - beside).abs() < 0.6, "{name} {y} {section} {beside}");
                    }
                }
                let configure = tr::engine_configure();
                let links = painted_text(&frame);
                let links = links.iter().filter(|(text, ..)| *text == configure);
                assert_eq!(links.count(), 3);
                // A group ends in a line that runs on from the sidebar's.
                let rows: u8 = if form::paired(pane) { 3 } else { 6 };
                for x in [shell::RAIL_WIDTH, left] {
                    let y = pane.top() + f32::from(rows) * shell::CELL;
                    assert!(rule(&frame, x, y), "no divider at {x}, {y} for {scale}x");
                }
            }
        });
    }
}

/// One pass over the whole window.
fn page(
    app: &mut PlayerApp,
    ctx: &egui::Context,
    size: egui::Vec2,
    scale: f32,
) -> egui::FullOutput {
    let input = crate::ui_kit::tests::window(size, scale);
    let mut frame = ctx.run_ui(input, |ui| draw_window(app, ui));
    frame.textures_delta.clear();
    frame
}

/// A horizontal line that starts at `x` and lies just above `y`.
fn rule(frame: &egui::FullOutput, x: f32, y: f32) -> bool {
    frame.shapes.iter().any(|shape| {
        matches!(&shape.shape, egui::Shape::LineSegment { points: [a, b], .. } if
            (a.x - x).abs() < 0.1 && (a.y + 0.5 - y).abs() < 0.1 && (a.y - b.y).abs() < 0.1
                && b.x - a.x > 150.)
    })
}

/// Nothing in the settings pane is cut short or leaves it.
fn check_words(frame: &egui::FullOutput, size: egui::Vec2) {
    let left = shell::RAIL_WIDTH + SIDEBAR_WIDTH;
    for shape in &frame.shapes {
        let egui::Shape::Text(t) = &shape.shape else {
            continue;
        };
        let bounds = t.visual_bounding_rect();
        if !bounds.is_positive()
            || bounds.center().x <= left
            || bounds.bottom() > size.y - shell::BOTTOM_BAND
            || !shape.clip_rect.contains(bounds.center())
        {
            continue;
        }
        assert!(
            !t.galley.elided && shape.clip_rect.expand(1.).contains_rect(bounds),
            "'{}' at {size:?} in {bounds:?} clipped by {:?}",
            t.galley.job.text,
            shape.clip_rect
        );
        assert!(
            bounds.left() >= left - 1. && bounds.right() <= size.x + 1.,
            "{} {bounds:?}",
            t.galley.job.text
        );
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

/// What stands at the right end of the setting called `name`.
fn value_of(frame: &egui::FullOutput, name: &str, label: &str) -> egui::Pos2 {
    let text = painted_text(frame);
    let row = text
        .iter()
        .find(|(text, rect, _)| {
            text == name && (rect.left() - SIDEBAR_WIDTH - form::INSET).abs() < 2.
        })
        .unwrap_or_else(|| panic!("missing {name}"))
        .1;
    text.iter()
        .find(|(text, rect, _)| {
            text == label
                && rect.left() > row.right()
                && (rect.center().y - row.center().y - 10.).abs() < 12.
        })
        .unwrap_or_else(|| panic!("{name} without {label}: {text:?}"))
        .1
        .center()
}

#[test]
fn settings_output_edits_share_device_tracking_and_loudness_without_overwriting_each_other() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    ctx.enable_accesskit();
    configure_output(&mut app, &ctx);
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let manual = value(&frame, &HeadSource::Manual.tag());
    let device = value(&frame, &tr::device_system_default());
    click_widget(&mut app, &ctx, manual, 0.2);
    let menu = ui_frame(&mut app, &ctx, 0.3, vec![]);
    // The live status can still have the same text as the menu option.
    let fixed = named(&menu, &HeadSource::Off.name());
    click_widget(&mut app, &ctx, fixed, 0.4);
    assert_eq!(app.output.settings().head_source, HeadSource::Off);

    let mut settings = app.output.settings().clone();
    settings.stereo_device = OutputDeviceSelection::EndpointId("missing".into());
    settings.native_device = OutputDeviceSelection::EndpointId("surround".into());
    app.output.install_settings(settings);
    let _ = ui_frame(&mut app, &ctx, 0.6, vec![]);
    click_widget(&mut app, &ctx, device, 0.7);
    let menu = ui_frame(&mut app, &ctx, 0.8, vec![]);
    let default = named(&menu, &tr::device_system_default());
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
    let configure = visible_label(&frame, &tr::engine_configure()).center();
    click_widget(&mut app, &ctx, configure, 1.7);
    assert_eq!(app.settings_section, SettingsSection::SafHrtf);
    assert_eq!(app.output.settings(), &old);
}

#[test]
fn settings_output_modes_keep_the_binaural_renderer_and_lock_what_the_system_owns() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    configure_output(&mut app, &ctx);
    app.shell.settings_size = egui::vec2(836., 527.);
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let mode = tr::output_playback_mode();
    let system = value_of(&frame, &mode, &tr::mode_system_spatial_short());
    click_widget(&mut app, &ctx, system, 0.2);
    assert_eq!(
        app.output.settings().mode,
        SpatialBackendKind::SystemSpatial
    );
    assert!(!egui::Popup::is_any_open(&ctx));
    let frame = ui_frame(&mut app, &ctx, 0.6, vec![]);
    for (time, name, label) in [
        (0.7, tr::header_output_device(), tr::device_system_default()),
        (1., tr::settings_nav_head(), tr::head_tag_system()),
    ] {
        click_widget(&mut app, &ctx, value_of(&frame, &name, &label), time);
        assert!(!egui::Popup::is_any_open(&ctx));
    }
    value_of(
        &frame,
        &tr::settings_nav_headphones(),
        &tr::output_not_applicable(),
    );
    let binaural = value_of(&frame, &mode, &tr::mode_software_binaural_short());
    click_widget(&mut app, &ctx, binaural, 1.4);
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
            .filter(|(_, r, _)| r.left() > SIDEBAR_WIDTH + 120. && (r.center().y - y).abs() < 18.)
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

/// The one vertical line of the page is between its halves, and every row ends
/// its controls 10 pt before it or before the edge. Measured from what is
/// painted, independent of the layout code.
fn check_columns(frame: &egui::FullOutput, section: SettingsSection, pane: egui::Rect) {
    let paired = form::paired(pane);
    let middle = pane.center().x.round();
    // Curves have a grid of their own.
    let plots: Vec<_> = frame
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Rect(r) if r.fill == crate::theme::STAGE && r.rect.height() > 150. => {
                Some(r.rect.expand(1.))
            }
            _ => None,
        })
        .collect();
    let mut lines = Vec::new();
    for shape in &frame.shapes {
        let egui::Shape::LineSegment { points: [a, b], .. } = &shape.shape else {
            continue;
        };
        let inside = a.x > pane.left() + 1.
            && a.y >= pane.top() - 1.
            && a.y < pane.bottom()
            && !plots
                .iter()
                .any(|plot| plot.contains(*a) && plot.contains(*b));
        // The short rules between the parts of a choice are not dividers.
        if inside && (a.x - b.x).abs() < 0.1 && b.y - a.y > 25. {
            lines.push(a.x + 0.5);
        }
    }
    let allowed: &[f32] = match section {
        _ if paired => &[middle],
        // A list or a picture beside what belongs to it.
        SettingsSection::Head => &[pane.left() + 4. * shell::CELL],
        _ => &[],
    };
    for x in &lines {
        assert!(
            allowed.iter().any(|a| (x - a).abs() < 0.6),
            "{section:?} has a line at {x} in {pane:?}, not in {allowed:?}"
        );
    }
    // These two may have a row for each of their settings.
    let single = matches!(
        section,
        SettingsSection::SafHrtf | SettingsSection::Language
    );
    assert!(!paired || single || !lines.is_empty(), "{section:?}");
    let mut ends = 0;
    let columns = if paired {
        vec![pane.with_max_x(middle), pane.with_min_x(middle)]
    } else {
        vec![pane]
    };
    for column in columns {
        let mut top = pane.top();
        while top + shell::CELL <= pane.bottom() {
            let row = column.with_min_y(top).with_max_y(top + shell::CELL);
            top += shell::CELL;
            let mut found = crate::ui_kit::tests::boxes(frame, row, 30.);
            // A filter has the page's width, up to the buttons after it.
            found.retain(|area| column.contains_rect(*area));
            if let Some(last) = found.last() {
                // A button that has nothing to do has no frame, so one before
                // it may be the last.
                let end = column.right() - form::GAP;
                let slot = form::Cell::whole(pane).slot(0).width() + form::GAP;
                assert!(
                    [0., 1., 2.]
                        .iter()
                        .any(|n| (last.right() - end + n * slot).abs() < 0.6),
                    "{section:?}: {last:?} in {row:?}"
                );
                assert!((last.center().y - row.center().y).abs() < 0.6);
                ends += 1;
            }
        }
    }
    assert!(ends > 0, "{section:?} without a control");
}

#[test]
fn all_settings_pages_keep_to_the_navigation_grid_and_one_divider() {
    use SettingsSection::{
        About, Head, Headphones, Language, Library, Output, Room, SafHrtf, Shortcuts, Speakers,
        Visual,
    };
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    configure_output(&mut app, &ctx);
    let mut settings = app.output.settings().clone();
    settings.headphones.separate_ears = true;
    settings.room_scale = crate::backend::RoomScale::Fixed;
    // Whatever has left its usual value has a way back after its name.
    settings.headphones.pair.tuning.bass_db = 1.5;
    settings.room_metres_per_unit = 2.1;
    let away = crate::backend::RoomFieldLevel {
        db: -3,
        muted: false,
    };
    settings.room_levels.early = away;
    settings.room_levels.late = away;
    app.output.install_settings(settings);
    for (id, path) in [(1, "/Users/Listener/Music"), (2, "/Volumes/Atmos/Albums")] {
        app.library.roots.push(crate::library::Root {
            id: crate::playlist::RootId(id),
            path: path.into(),
        });
    }
    for lang in crate::i18n::Language::ALL {
        crate::i18n::with_language(lang, || {
            for (w, h, scale) in [
                (920., 620., 1.),
                (1024., 680., 1.25),
                // The narrowest window with two settings to a row.
                (1134., 720., 1.),
                (1181., 760., 1.5),
                (1512., 866., 2.),
            ] {
                let left = shell::RAIL_WIDTH + SIDEBAR_WIDTH;
                let top = shell::TOP_BAND;
                let pane = egui::Rect::from_min_max(
                    egui::pos2(left, top),
                    egui::pos2(w, h - shell::BOTTOM_BAND),
                );
                for section in [
                    Output, SafHrtf, Room, Speakers, Headphones, Head, Visual, Shortcuts, Library,
                    Language, About,
                ] {
                    app.settings_section = section;
                    let frame = page(&mut app, &ctx, egui::vec2(w, h), scale);
                    check_words(&frame, egui::vec2(w, h));
                    check_columns(&frame, section, pane);
                    let mut rules = Vec::new();
                    for shape in &frame.shapes {
                        if let egui::Shape::LineSegment { points: [a, b], .. } = &shape.shape
                            && (a.x - left).abs() < 0.1
                            && (b.x - w).abs() < 1.
                            && (a.y - b.y).abs() < 0.1
                            && a.y + 0.5 > top
                            && a.y < pane.bottom()
                        {
                            rules.push(a.y + 0.5 - top);
                        }
                    }
                    // Rows end with a cell of the sidebar. Only a table has
                    // rows of half a cell, and a list three to two cells.
                    for y in &rules {
                        let within = y.rem_euclid(shell::CELL);
                        assert!(
                            [0., 19., 29., 39., shell::CELL]
                                .iter()
                                .any(|part| (within - part).abs() < 0.1),
                            "{lang:?} {section:?} {w}: a line at {y}"
                        );
                    }
                    let first = if matches!(section, Visual | About) {
                        2. * shell::CELL
                    } else {
                        shell::CELL
                    };
                    assert!(
                        rules.iter().any(|y| (y - first).abs() < 0.1),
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
        let pane = egui::Rect::from_min_max(
            egui::pos2(shell::RAIL_WIDTH + SIDEBAR_WIDTH, shell::TOP_BAND),
            egui::pos2(w, h - shell::BOTTOM_BAND),
        );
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
        // In a low window the tools begin below the fold. Wait for the wheel
        // to come to rest before taking aim.
        let mut time = 0.1;
        let mut last = None;
        let pos = loop {
            let shown = frame(&mut app, time, vec![]);
            let tab = tr::pb_tab_magnetic();
            let found = painted_text(&shown)
                .into_iter()
                .find(|(text, r, clip)| *text == tab && clip.contains_rect(*r))
                .map(|(_, r, _)| r.center());
            time += 0.2;
            assert!(time < 20.);
            if let Some(tab) = found
                && found == last
            {
                break tab;
            }
            last = found;
            if found.is_none() {
                let pointer = egui::pos2(w - 60., 300.);
                frame(&mut app, time, scroll_at(pointer, -60.));
                time += 0.2;
            }
        };
        for (step, pressed) in [(0.1, true), (0.2, false)] {
            frame(
                &mut app,
                time + step,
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
        for step in [0.3, 0.5, 0.8] {
            frame(&mut app, time + step, vec![]);
        }
        for configured in [true, false] {
            if !configured {
                settings.posebridge.device = crate::posebridge::Device::default();
                app.output.install_settings(settings.clone());
            }
            let step = if configured { 1. } else { 1.2 };
            let output = frame(&mut app, time + step, vec![]);
            check_coverage_edges(&output, pane);
            assert_eq!(app.output.posebridge().view().request, 0);
        }
    }
}

#[cfg(all(posebridge_input, macinrender_output))]
fn check_coverage_edges(output: &egui::FullOutput, pane: egui::Rect) {
    let label = visible_label(output, &tr::pb_mag_directions());
    // The name is the first line of its cell.
    let row = (label.center().y - shell::TOP_BAND - 18.5) / shell::CELL;
    assert!(
        (row - row.round()).abs() < 0.05,
        "a cell off the grid: {row}"
    );
    let top = shell::TOP_BAND + row.round() * shell::CELL;
    let split = if form::paired(pane) {
        pane.center().x.round()
    } else {
        pane.left() + 330.
    };
    // The grid is as high as three cells, whose lines run from it to the edge.
    for (y, x) in [
        (top, pane.left()),
        (top + shell::CELL, split),
        (top + 2. * shell::CELL, split),
        (top + 3. * shell::CELL, pane.left()),
    ] {
        assert!(rule(output, x, y), "missing coverage divider at {x}, {y}");
    }
    // The first two edges are beside actual sidebar entries, including after
    // automatic scrolling.
    for y in [top, top + shell::CELL] {
        assert!(
            rule(output, shell::RAIL_WIDTH, y),
            "no sidebar divider at {y}"
        );
    }
}

#[test]
fn expanded_speaker_table_rules_meet_the_sidebar_and_what_follows() {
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
                let size = egui::vec2(width, 1200.);
                let frame = page(&mut app, &ctx, size, scale);
                check_words(&frame, size);
                let pane = egui::Rect::from_min_max(
                    egui::pos2(left, shell::TOP_BAND),
                    egui::pos2(width, 1200.),
                );
                let paired = form::paired(pane);
                // Six rows of two settings stand over the table, or twelve of
                // one. It has a header, then a row for a pair or a speaker.
                let above: u8 = if paired { 6 } else { 12 };
                let rows: u8 = if paired { 6 } else { 8 };
                let top = pane.top() + f32::from(above) * shell::CELL;
                for step in 0..=rows + 1 {
                    let y = top + f32::from(step) * form::HALF;
                    assert!(rule(&frame, left, y), "no table rule at {y}, {width}");
                    // Every other one runs on from the sidebar, as far as
                    // that has sections.
                    if step % 2 == 0 && y < pane.top() + 9. * shell::CELL {
                        assert!(
                            rule(&frame, shell::RAIL_WIDTH, y),
                            "missing sidebar rule at {y}, {width} {scale}x"
                        );
                    }
                }
                let middle = if paired {
                    pane.center().x.round()
                } else {
                    left
                };
                for (name, edge) in [
                    ("M+030".to_owned(), left),
                    ("M-030".to_owned(), middle),
                    (tr::room_levels_applied(), left),
                ] {
                    let at = crate::ui_kit::tests::label_box(&frame, &name).left();
                    assert!(
                        (at - edge - form::INSET).abs() < 0.1,
                        "misaligned {name} at {at}, {width}, {scale}x"
                    );
                }
                // The note under the table fills up its last cell.
                let applied = visible_label(&frame, &tr::room_levels_applied());
                let cells = (applied.center().y - 18.5 - pane.top()) / shell::CELL;
                assert!((cells - cells.round()).abs() < 0.05, "{cells} at {width}");
            }
        });
    }
}
