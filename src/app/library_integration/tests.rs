use super::*;
use crate::app::settings_window::SettingsSection;
use crate::app::shell;
use crate::preferences::DataDirectory;

mod demo;
#[cfg(video_export)]
mod export_layout;
#[cfg(macinrender_output)]
mod head_hold;
mod library_scan;
mod listener_view;
mod page_keys;
mod passages;
mod queue;
mod screens;
#[cfg(macinrender_output)]
mod settings;
mod shortcuts;
mod stage_panes;
#[cfg(macinrender_output)]
mod virtual_speakers;

fn open(path: &Path) -> (PlayerApp, egui::Context) {
    let context = egui::Context::default();
    let mut app = PlayerApp::from_storage(
        &context,
        None,
        false,
        DataDirectory::at(path.into()).unwrap(),
    );
    // Most of these tests act on a playlist; they start on its page.
    app.shell.page = shell::Page::Playlists;
    (app, context)
}

/// Draw the window as `ui` does for the current page; the scene only when a
/// renderer exists. Every turn of a page is a cut here.
fn draw_window(app: &mut PlayerApp, ui: &mut egui::Ui) {
    app.passage.parts = crate::app::passage::Parts::default();
    if app.shell.page == shell::Page::Stage {
        app.draw_stage_column(ui, None);
        app.draw_meter_bank(ui, None);
        if app.scene_renderer_ready {
            app.draw_scene(ui, None);
        }
        app.file_dialog(ui.ctx());
    } else {
        app.draw_rail(ui);
        app.draw_playback_bar(ui, None);
        app.draw_queue(ui);
        app.draw_page(ui);
    }
    app.shell.turn();
}
fn until(app: &mut PlayerApp, context: &egui::Context, predicate: impl Fn(&PlayerApp) -> bool) {
    until_with_timeout(app, context, Duration::from_secs(20), predicate);
}

fn until_with_timeout(
    app: &mut PlayerApp,
    context: &egui::Context,
    timeout: Duration,
    predicate: impl Fn(&PlayerApp) -> bool,
) {
    let deadline = Instant::now() + timeout;
    loop {
        app.tick(context, false);
        if predicate(app) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "timeout: {} / {:?}, output: {:?}",
            app.library.message(),
            app.library.error,
            app.output.snapshot()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn settle(app: &mut PlayerApp, context: &egui::Context) {
    until(app, context, |app| app.library.ready && !app.library.busy());
    assert!(app.library.error.is_none(), "{:?}", app.library.error);
}

#[cfg(posebridge_input)]
#[test]
fn logic_only_updates_finish_a_deferred_device_quit() {
    let directory = tempfile::tempdir().unwrap();
    let (mut app, context) = open(directory.path());
    let mut input = egui::RawInput::default();
    let viewport = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
    viewport.minimized = Some(true);
    viewport.events.push(egui::ViewportEvent::Close);
    let view = crate::posebridge::service::View {
        phase: crate::posebridge::service::Phase::Operating,
        ..Default::default()
    };
    let output = context.run_logic(&input, |ctx| app.bridge_ui.guard_close(ctx, &view));
    assert!(
        output.viewport_commands[&egui::ViewportId::ROOT]
            .contains(&egui::ViewportCommand::CancelClose)
    );

    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .events
        .clear();
    let mut frame = eframe::Frame::_new_kittest();
    let output = context.run_logic(&input, |ctx| eframe::App::logic(&mut app, ctx, &mut frame));
    assert!(
        output.viewport_commands[&egui::ViewportId::ROOT].contains(&egui::ViewportCommand::Close)
    );
}

fn painted_text(output: &egui::FullOutput) -> Vec<(String, egui::Rect, egui::Rect)> {
    fn visit(
        shape: &egui::Shape,
        clip: egui::Rect,
        text: &mut Vec<(String, egui::Rect, egui::Rect)>,
    ) {
        match shape {
            egui::Shape::Text(value) => text.push((
                crate::ui_kit::tests::plain(&value.galley.job.text),
                value.visual_bounding_rect(),
                clip,
            )),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    visit(shape, clip, text);
                }
            }
            _ => {}
        }
    }
    let mut text = Vec::new();
    for clipped in &output.shapes {
        visit(&clipped.shape, clipped.clip_rect, &mut text);
    }
    text
}

#[cfg(feature = "openjoc")]
#[test]
fn empty_playlist_displays_the_eac3_drop_hint_inside_the_sidebar() {
    let directory = tempfile::tempdir().unwrap();
    let (mut app, context) = open(directory.path());
    settle(&mut app, &context);
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let labels = painted_text(&ui_frame(&mut app, &context, 0.1, vec![]));
    let (_, _, sidebar) = labels
        .iter()
        .find(|(s, _, _)| s == "Playlist is empty")
        .unwrap();
    assert!(labels.iter().any(|(s, bounds, clip)| {
        clip == sidebar && s.contains("E-AC-3") && sidebar.expand(1.0).contains_rect(*bounds)
    }));
}

fn ui_frame(
    app: &mut PlayerApp,
    context: &egui::Context,
    time: f64,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    viewport_frame(app, context, time, events, None)
}

fn viewport_frame(
    app: &mut PlayerApp,
    context: &egui::Context,
    time: f64,
    mut events: Vec<egui::Event>,
    resized: Option<egui::Vec2>,
) -> egui::FullOutput {
    let modifiers = events
        .iter()
        .rev()
        .find_map(|event| match event {
            egui::Event::PointerButton { modifiers, .. } | egui::Event::Key { modifiers, .. } => {
                Some(*modifiers)
            }
            _ => None,
        })
        .unwrap_or_default();
    events.insert(0, egui::Event::ModifiersChanged(modifiers));
    // The settings page is drawn on its own, at the size the settings
    // window used to have, so its layout tests keep their geometry.
    if app.shell.page == shell::Page::Settings {
        let size = resized.unwrap_or(app.shell.settings_size);
        let mut output = context.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                time: Some(time),
                events,
                focused: true,
                ..Default::default()
            },
            |ui| {
                app.draw_settings_page(ui);
            },
        );
        output.textures_delta.clear();
        return output;
    }
    let mut output = context.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                resized.unwrap_or_else(|| egui::vec2(1180.0, 760.0)),
            )),
            time: Some(time),
            events,
            focused: true,
            ..Default::default()
        },
        |ui| {
            draw_window(app, ui);
            app.cover_dialog(context);
        },
    );
    output.textures_delta.clear();
    output
}

/// A button by its accessible name, for buttons drawn as icons.
fn named(output: &egui::FullOutput, label: &str) -> egui::Pos2 {
    named_area(output, label).center()
}

/// The area in which it answers.
#[allow(clippy::cast_possible_truncation, reason = "screen coordinates")]
fn named_area(output: &egui::FullOutput, label: &str) -> egui::Rect {
    let bounds = output
        .platform_output
        .accesskit_update
        .as_ref()
        .expect("accesskit enabled")
        .nodes
        .iter()
        // The empty playlist also has a disabled Play button.
        .find(|(_, node)| node.label() == Some(label) && !node.is_disabled())
        .unwrap_or_else(|| panic!("missing button {label}"))
        .1
        .bounds()
        .unwrap();
    let corner = |x: f64, y: f64| egui::pos2(x as f32, y as f32);
    egui::Rect::from_min_max(corner(bounds.x0, bounds.y0), corner(bounds.x1, bounds.y1))
}

fn click_widget(
    app: &mut PlayerApp,
    context: &egui::Context,
    pos: egui::Pos2,
    time: f64,
) -> egui::FullOutput {
    click_with_modifiers(app, context, pos, time, egui::Modifiers::NONE)
}

fn click_with_modifiers(
    app: &mut PlayerApp,
    context: &egui::Context,
    pos: egui::Pos2,
    time: f64,
    modifiers: egui::Modifiers,
) -> egui::FullOutput {
    let _ = ui_frame(
        app,
        context,
        time,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers,
            },
        ],
    );
    ui_frame(
        app,
        context,
        time + 0.04,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers,
        }],
    )
}

#[test]
fn first_library_snapshot_preserves_an_early_restore_warning() {
    use crate::i18n::{self, Language};

    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    // Leave the first snapshot queued. Session restoration can finish after
    // Boot but before the worker has read a large playlist.
    assert_eq!(app.library.message(), tr::library_loading());
    app.library.set_message(tr::status_media_changed);
    settle(&mut app, &ctx);
    assert_eq!(app.library.message(), tr::status_media_changed());
    i18n::with_language(Language::SimplifiedChinese, || {
        assert_eq!(app.library.message(), tr::status_media_changed());
    });
}

#[test]
fn changing_language_before_boot_survives_loading_and_the_next_launch() {
    use crate::i18n::{self, Language, LanguagePreference, tr};

    for (saved, chosen) in [
        (
            LanguagePreference::System,
            LanguagePreference::Fixed(Language::SimplifiedChinese),
        ),
        (
            LanguagePreference::Fixed(Language::SimplifiedChinese),
            LanguagePreference::System,
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let document = serde_json::json!({
            "version": 3, "preferences": { "language": saved, "muted": true }
        });
        std::fs::write(&path, document.to_string()).unwrap();
        let (mut app, ctx) = open(dir.path());
        crate::theme::install(&ctx);
        assert_eq!(app.preferences.language, saved);
        assert_eq!(i18n::language(), saved.resolve());

        // Drive only the UI until the click, leaving Boot queued regardless
        // of how quickly the library thread started up.
        app.shell.page = shell::Page::Settings;
        app.settings_section = SettingsSection::Language;
        let label = match chosen {
            LanguagePreference::Fixed(language) => language.native_name().to_owned(),
            LanguagePreference::System => tr::language_system_short(),
        };
        let _ = ui_frame(&mut app, &ctx, 0., vec![]);
        let output = ui_frame(&mut app, &ctx, 0.1, vec![]);
        let (_, button, _) = painted_text(&output)
            .into_iter()
            .find(|(text, bounds, _)| text == &label && bounds.left() > 216.)
            .expect("language choice");
        click_widget(&mut app, &ctx, button.center(), 0.2);
        assert!(!app.library.ready);
        assert_eq!(i18n::language(), chosen.resolve());
        assert_eq!(app.library.message(), tr::library_loading());

        settle(&mut app, &ctx);
        assert_eq!(app.library.message(), tr::library_ready());
        assert!(app.muted, "the rest of the saved preferences must load");
        assert_eq!(app.preferences.language, chosen);
        assert_eq!(i18n::language(), chosen.resolve());
        // Exercise the debounced save without a forced flush on exit.
        if let Some(at) = &mut app.preferences_dirty_at {
            *at -= Duration::from_secs(1);
        }
        app.persist_state(&ctx, false);
        app.library.shutdown();
        drop(app);
        let (mut reopened, ctx) = open(dir.path());
        assert_eq!(reopened.preferences.language, chosen);
        settle(&mut reopened, &ctx);
        assert_eq!(reopened.preferences.language, chosen);
        assert!(reopened.muted);
    }
}

#[test]
fn the_selected_settings_section_survives_an_automatic_backend() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    app.shell.page = shell::Page::Settings;
    app.settings_section = SettingsSection::Headphones;
    for time in [0.0, 0.1] {
        let _ = ui_frame(&mut app, &context, time, vec![]);
    }
    assert_eq!(app.settings_section, SettingsSection::Headphones);
}

#[test]
fn head_tracking_source_fits_beside_the_settings_sidebar_title() {
    use crate::head_tracking::HeadSource;

    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    crate::theme::install(&context);
    app.shell.page = shell::Page::Settings;
    app.settings_section = SettingsSection::Head;
    app.shell.settings_size = egui::vec2(660.0, 500.0);
    for (frame, source) in (0..).zip(HeadSource::ALL) {
        if !source.available() {
            continue;
        }
        let mut settings = app.output.settings().clone();
        settings.head_source = source;
        app.output.install_settings(settings);
        let output = ui_frame(&mut app, &context, f64::from(frame), vec![]);
        let text = painted_text(&output);
        // The section cell: the name, and the source under it, inside the column.
        let (_, title, _) = text.iter().find(|(s, ..)| s == "Head Tracking").unwrap();
        let tag = source.tag();
        let (_, bounds, _) = text
            .iter()
            .find(|(s, rect, _)| {
                *s == tag
                    && (rect.left() - title.left()).abs() < 4.0
                    && rect.top() >= title.bottom()
            })
            .expect("head source under its section name");
        assert!(
            bounds.top() - title.bottom() < 24.0
                && bounds.right() <= crate::app::settings_window::SIDEBAR_WIDTH,
            "{source:?}: {title:?} and {tag} {bounds:?}"
        );
    }
}

#[test]
fn head_preview_only_offers_gestures_when_interactive() {
    use crate::backend::{OutputSettings, SpatialBackendKind};
    use crate::head_tracking::{HeadSnapshot, HeadSource};

    let context = egui::Context::default();
    crate::theme::install(&context);
    for language in crate::i18n::Language::ALL {
        crate::i18n::with_language(language, || {
            for head_source in [HeadSource::Manual, HeadSource::PoseBridge, HeadSource::Osc] {
                let mut settings = OutputSettings {
                    head_source,
                    ..Default::default()
                };
                let mut output = context.run_ui(egui::RawInput::default(), |ui| {
                    crate::app::draw_head_page(
                        ui,
                        &mut settings,
                        SpatialBackendKind::SafBinaural,
                        &HeadSnapshot::default(),
                        &mut crate::ui_kit::HeadCamera::default(),
                        None,
                        &crate::shortcuts::Shortcuts::default(),
                    );
                });
                output.textures_delta.clear();
                let text = painted_text(&output);
                let shown = |label: &str| text.iter().any(|(s, ..)| s == label);
                assert_eq!(
                    shown(&tr::head_drag_hint()),
                    head_source == HeadSource::Manual
                );
                let osc = head_source == HeadSource::Osc;
                assert_eq!(shown(&tr::head_osc_port()), osc);
                assert_eq!(shown(&tr::head_osc_network()), osc);
                assert_eq!(shown("127.0.0.1:8000"), osc);
                assert!(shown(&tr::head_recenter()));
            }
        });
    }
}

#[cfg(all(posebridge_input, macinrender_output))]
#[test]
fn posebridge_tools_follow_the_interface_language() {
    use crate::backend::{OutputSettings, SpatialBackendKind};
    use crate::head_tracking::{HeadSource, HeadStatus};
    use crate::i18n::{Language, with_language};

    let directory = tempfile::tempdir().unwrap();
    let (mut app, context) = open(directory.path());
    crate::theme::install(&context);
    settle(&mut app, &context);
    let mut settings = OutputSettings {
        null_output: true,
        mode: SpatialBackendKind::SafBinaural,
        head_source: HeadSource::PoseBridge,
        ..Default::default()
    };
    app.output.install_settings(settings.clone());
    until(&mut app, &context, |app| {
        app.output.head_snapshot().status == HeadStatus::BridgeWaiting
    });
    app.shell.page = shell::Page::Settings;
    app.settings_section = SettingsSection::Head;
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);

    with_language(Language::SimplifiedChinese, || {
        let text = painted_text(&ui_frame(&mut app, &context, 0.1, vec![]));
        let shown = |label: &str| text.iter().any(|(s, ..)| s == label);
        assert!(shown("请连接 PoseBridge 传感器"));
        assert!(!shown("Connect a PoseBridge sensor"));
        assert!(shown("PoseBridge 工具"));
        assert!(shown("安装检查"));
        assert!(shown(&tr::head_recenter()));

        settings.mode = SpatialBackendKind::SystemSpatial;
        app.output.install_settings(settings);
        let text = painted_text(&ui_frame(&mut app, &context, 0.2, vec![]));
        assert!(
            text.iter().any(|(s, ..)| {
                s.contains("软件双耳") && s.contains("Windows 对象直通")
            })
        );
    });
    let text = painted_text(&ui_frame(&mut app, &context, 0.3, vec![]));
    assert!(text.iter().any(|(s, ..)| s == "PoseBridge tools"));
    assert_eq!(app.output.posebridge().view().request, 0);
}

#[cfg(all(posebridge_input, macinrender_output))]
#[test]
fn posebridge_inline_tools_follow_the_selected_head_source() {
    use crate::backend::{OutputSettings, SpatialBackendKind};
    use crate::head_tracking::HeadSource;
    use crate::posebridge::Transport;

    let directory = tempfile::tempdir().unwrap();
    let (mut app, context) = open(directory.path());
    context.enable_accesskit();
    let mut settings = OutputSettings {
        null_output: true,
        mode: SpatialBackendKind::SafBinaural,
        head_source: HeadSource::PoseBridge,
        ..Default::default()
    };
    // A valid selection enables Connect, but this test never accesses a device.
    settings.posebridge.device.transport = Transport::Usb;
    settings.posebridge.device.id = "unused-test-port".into();
    settings.posebridge.device.mounting = [1, 2, 3];
    app.output.install_settings(settings.clone());
    app.shell.page = shell::Page::Settings;
    app.settings_section = SettingsSection::Head;
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let output = ui_frame(&mut app, &context, 0.1, vec![]);
    assert_eq!(output.viewport_output.len(), 1);
    let connect_enabled = |output: &egui::FullOutput| {
        output
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == egui::accesskit::Role::Button && n.label() == Some("Connect")
            })
            .is_some_and(|(_, n)| !n.is_disabled())
    };
    assert!(connect_enabled(&output));
    app.shell.page = shell::Page::Albums;
    let away = ui_frame(&mut app, &context, 0.3, vec![]);
    assert!(!connect_enabled(&away));
    app.shell.page = shell::Page::Settings;
    for (index, source) in (1..).zip([
        HeadSource::Manual,
        HeadSource::AirPods,
        HeadSource::Off,
        HeadSource::Automatic,
        HeadSource::PoseBridge,
    ]) {
        settings.head_source = source;
        app.change_output_settings(settings.clone(), &context);
        let output = ui_frame(&mut app, &context, f64::from(index), vec![]);
        assert_eq!(
            connect_enabled(&output),
            source == HeadSource::PoseBridge,
            "Connect must follow the selected source: {source:?}"
        );
        assert_eq!(
            painted_text(&output)
                .iter()
                .any(|(name, _, _)| name == "PoseBridge tools"),
            source == HeadSource::PoseBridge
        );
    }
    settings.mode = SpatialBackendKind::SystemSpatial;
    app.change_output_settings(settings, &context);
    let output = ui_frame(&mut app, &context, 6.0, vec![]);
    assert!(!connect_enabled(&output));
    assert_eq!(app.output.posebridge().view().request, 0);
}

#[cfg(all(posebridge_input, macinrender_output))]
#[test]
fn posebridge_inline_tabs_fit_the_minimum_window_and_only_select_tools() {
    use crate::backend::{OutputSettings, SpatialBackendKind};
    use crate::head_tracking::HeadSource;
    for lang in crate::i18n::Language::ALL {
        crate::i18n::with_language(lang, || {
            let directory = tempfile::tempdir().unwrap();
            let (mut app, context) = open(directory.path());
            crate::theme::install(&context);
            app.output.install_settings(OutputSettings {
                null_output: true,
                mode: SpatialBackendKind::SafBinaural,
                head_source: HeadSource::PoseBridge,
                ..Default::default()
            });
            app.shell.page = shell::Page::Settings;
            app.settings_section = SettingsSection::Head;
            app.shell.settings_size = egui::vec2(836., 527.);
            let _ = ui_frame(&mut app, &context, 0., vec![]);
            // The smallest window has one setting to a row, and the tools
            // begin under the preview.
            let mut t = 0.1;
            for _ in 0..4 {
                let events = scroll_at(egui::pos2(600., 300.), -200.);
                let _ = ui_frame(&mut app, &context, t, events);
                t += 0.1;
            }
            for (tab, expected) in [
                (tr::pb_tab_device(), tr::pb_connection()),
                (tr::pb_tab_maintenance(), tr::pb_calibration_reference()),
                (tr::pb_tab_magnetic(), tr::pb_mag_check_mounting()),
                (tr::pb_tab_diagnostics(), tr::pb_link_data()),
                (tr::pb_mounting_check(), tr::pb_motion_nod()),
            ] {
                let frame = ui_frame(&mut app, &context, t, vec![]);
                let target = visible_label(&frame, &tab);
                let _ = click_widget(&mut app, &context, target.center(), t + 0.1);
                let _ = ui_frame(&mut app, &context, t + 0.35, vec![]);
                let next = ui_frame(&mut app, &context, t + 0.55, vec![]);
                let tabs = visible_label(&next, &tr::pb_tools());
                let selected = visible_label(&next, &expected);
                assert!(selected.top() > tabs.bottom(), "{tab}");
                assert_eq!(next.viewport_output.len(), 1);
                assert_eq!(app.output.posebridge().view().request, 0);
                t += 0.8;
            }
        });
    }
}

// The main chart spans the page. A comparison tooltip has a separate, narrower grid.
fn main_response_zero_line(output: &egui::FullOutput) -> Option<[egui::Pos2; 2]> {
    output
        .shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::LineSegment { points, stroke }
                if stroke.color == crate::theme::MUTED && points[1].x - points[0].x > 300. =>
            {
                Some(*points)
            }
            _ => None,
        })
}

#[test]
fn hovering_headphone_choices_keeps_rows_and_following_controls_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    crate::theme::install(&context);
    settle(&mut app, &context);
    for (name, gain) in [
        ("profile-a.txt", -2),
        ("profile-b.txt", -24),
        ("Sony MDR-MV1 ParametricEq.txt", 8),
    ] {
        std::fs::write(app.hptf.root.join(name), format!("Preamp: {gain} dB\n")).unwrap();
    }
    app.hptf.refresh(Vec::new(), &context);
    settle_file_catalogs(&mut app, &context);

    let mut settings = app.output.settings().clone();
    let mut time = 0.;
    for (separate, selected) in [(true, false), (true, true), (false, true)] {
        settings.headphones.separate_ears = separate;
        if selected {
            let path = app
                .hptf
                .root
                .join("profile-a.txt")
                .to_str()
                .unwrap()
                .to_owned();
            settings.headphones.pair.left.clone_from(&path);
            settings.headphones.shared.profile = path;
        }
        let mut initial_scroll = true;
        let mut frame = |pointer: egui::Pos2| {
            time += 0.2;
            let mut scroll_offset = egui::Vec2::ZERO;
            let mut output = context.run_ui(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(500., 1200.),
                    )),
                    events: vec![egui::Event::PointerMoved(pointer)],
                    ..Default::default()
                },
                |ui| {
                    let mut scroll = egui::ScrollArea::vertical().max_height(900.);
                    if initial_scroll {
                        scroll = scroll.vertical_scroll_offset(24.);
                        initial_scroll = false;
                    }
                    scroll_offset = scroll
                        .show(ui, |ui| {
                            app.draw_headphones_page(ui, &mut settings, &context, true);
                            ui.label("After response");
                            ui.add_space(900.);
                        })
                        .state
                        .offset;
                },
            );
            output.textures_delta.clear();
            let text = painted_text(&output);
            let bounds = [
                if separate { "Right ear" } else { "Import…" },
                "profile-b.txt",
                "Sony MDR-MV1 ParametricEq.txt",
                "After response",
            ]
            .map(|label| text.iter().find(|(name, ..)| name == label).unwrap().1);
            let grid = main_response_zero_line(&output);
            assert_eq!(grid.is_some(), selected);
            let preview = app
                .hptf_ghost
                .as_ref()
                .map(|drawing| crate::app::profile_name(&drawing.path));
            (bounds, grid, scroll_offset, preview)
        };
        let away = egui::pos2(499., 1199.);
        frame(away);
        let (idle, idle_grid, idle_scroll, _) = frame(away);
        assert!(idle_scroll.y > 0.);
        for (pointer, expected) in [
            (idle[0].center(), None),
            (idle[1].center(), Some("profile-b.txt")),
            (idle[2].center(), Some("Sony MDR-MV1 ParametricEq.txt")),
            (away, None),
        ] {
            for _ in 0..3 {
                let (bounds, grid, offset, preview) = frame(pointer);
                assert_eq!(grid, idle_grid);
                assert_eq!(offset, idle_scroll);
                assert_eq!(preview.as_deref(), expected);
                assert_eq!(bounds, idle, "selected={selected}, pointer={pointer:?}");
            }
        }
    }
}

#[test]
fn sofa_filter_clear_button_follows_the_interface_language() {
    use crate::i18n::{Language, with_language};

    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    crate::theme::install(&context);
    let mut settings = app.output.settings().clone();
    app.sofa_filter = "D1".into();
    context.enable_accesskit();
    for (language, clear) in [
        (Language::English, "Clear"),
        (Language::SimplifiedChinese, "清除"),
    ] {
        let mut frame = with_language(language, || {
            context.run_ui(egui::RawInput::default(), |ui| {
                app.draw_hrtf_page(ui, &mut settings, &context);
            })
        });
        frame.textures_delta.clear();
        // The button is a cross, so its name is what follows the language.
        named(&frame, clear);
        assert_eq!(app.sofa_filter, "D1");
    }
}

#[test]
fn headphone_profiles_and_folder_buttons_keep_the_columns_of_the_page() {
    use crate::app::settings_form as form;
    use crate::ui_kit::tests::{boxes, label_box, window};
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    crate::theme::install(&context);
    let mut settings = app.output.settings().clone();
    settings.headphones.separate_ears = true;
    settings.headphones.pair.left = "peq10.txt".into();
    settings.headphones.pair.right = "peq32.txt".into();
    for width in [560., 896., 1228.] {
        let mut output = context.run_ui(window(egui::vec2(width, 600.), 1.), |ui| {
            app.draw_hptf_chooser(ui, &mut settings, &context);
        });
        output.textures_delta.clear();
        let pane = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 600.));
        let right = if form::paired(pane) {
            pane.center().x.round()
        } else {
            0.
        };
        // Each ear over its profile, in its own half where there are two.
        for (ear, profile, left) in [
            ("Left ear", "peq10.txt", 0.),
            ("Right ear", "peq32.txt", right),
        ] {
            for label in [ear, profile] {
                let at = label_box(&output, label).left();
                assert!(
                    (at - left - form::INSET).abs() < 0.1,
                    "{width} {label}: {at}"
                );
            }
        }
        // The three buttons are alike, end where every control does and are
        // as far from each other as from the edge.
        let folder = label_box(&output, "Folder").center().y;
        let band = pane.with_min_y(folder - 20.).with_max_y(folder + 20.);
        let found = boxes(&output, band, 30.);
        let [field, import, refresh, folder] = found[..] else {
            panic!("{width}: {found:?}");
        };
        assert!((folder.right() - width + form::GAP).abs() < 0.1);
        for (before, after) in [(field, import), (import, refresh), (refresh, folder)] {
            assert!((after.left() - before.right() - form::GAP).abs() < 0.1);
            assert!((after.top() - before.top()).abs() < 0.1);
        }
        assert!((import.width() - folder.width()).abs() < 0.1);
        assert!((refresh.width() - folder.width()).abs() < 0.1);
        assert!((field.left() - form::INSET).abs() < 0.1);
    }
}

#[test]
fn hptf_legend_keeps_profiles_and_state_in_the_plot_strip() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    let mut settings = app.output.settings().clone();
    let names = ["peq32-left.txt", "peq32-right.txt"];
    let [left, right] = names.map(|name| {
        let file = dir.path().join(name);
        std::fs::write(&file, "Preamp: -2 dB\n").unwrap();
        file.to_str().unwrap().to_owned()
    });
    settings.headphones.shared.profile.clone_from(&left);
    settings.headphones.pair.left = left;
    settings.headphones.pair.right = right;
    for language in crate::i18n::Language::ALL {
        crate::i18n::with_language(language, || {
            for width in [560., 636., 850., 1200.] {
                for separate in [true, false] {
                    settings.headphones.separate_ears = separate;
                    settings.headphones.tuning_mut().auto_trim = true;
                    settings.headphones.tuning_mut().bass_db = 1.;
                    let mut height = 0.;
                    let size = egui::vec2(width, 600.);
                    let mut frame = ctx.run_ui(crate::ui_kit::tests::window(size, 1.), |ui| {
                        app.draw_hptf_response(ui, &settings, None, false, &ctx);
                        height = ui.cursor().top();
                    });
                    frame.textures_delta.clear();
                    let band = 3. * shell::CELL;
                    assert!((height - band).abs() < 0.1, "unexpected footer: {height}");
                    let cut = crate::ui_kit::tests::cut_labels(&frame);
                    assert!(cut.is_empty(), "{language:?} {width}: {cut:?}");
                    // The key stands over the curves, never across them.
                    let axis = visible_label(&frame, "0 dBFS");
                    let title = visible_label(&frame, &tr::hptf_response());
                    let state = visible_label(&frame, &tr::hptf_status_selected_trim());
                    assert!((title.center().y - state.center().y).abs() < 2.);
                    assert!((state.right() - width + 10.).abs() < 1.5, "{state:?}");
                    let mut before = title;
                    let ears = [tr::hptf_ear_left(), tr::hptf_ear_right()];
                    let mut keys: Vec<_> = ears
                        .into_iter()
                        .zip(["peq32-left", "peq32-right"])
                        .map(|(ear, name)| {
                            if separate {
                                tr::hptf_ear_line(ear, name)
                            } else {
                                name.to_owned()
                            }
                        })
                        .collect();
                    keys.truncate(if separate { 2 } else { 1 });
                    keys.push(tr::hptf_dashed());
                    for key in keys {
                        let bounds = visible_label(&frame, &key);
                        assert!(
                            bounds.bottom() <= axis.top()
                                && bounds.right() <= width - 10.
                                && !bounds.intersects(state)
                                && (bounds.left() > before.right() || bounds.top() > before.top()),
                            "{language:?} {key} at {width}: {bounds:?} after {before:?}"
                        );
                        before = bounds;
                    }
                }
            }
        });
    }
}

#[test]
fn hptf_mode_filter_and_tuning_keep_the_controls_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    crate::theme::install(&context);
    settle(&mut app, &context);
    let long = format!("{}.txt", "long-headphone-name-".repeat(5));
    for name in ["one.txt", "two.txt", "three.txt", "four.txt", long.as_str()] {
        std::fs::write(app.hptf.root.join(name), "Preamp: -2 dB\n").unwrap();
    }
    app.hptf.refresh(Vec::new(), &context);
    settle_file_catalogs(&mut app, &context);
    let mut settings = app.output.settings().clone();
    let profile = app.hptf.root.join(long).to_str().unwrap().to_owned();
    let mut previous = None;
    for (separate, right, filter, gain, bypass) in [
        (false, false, "", 0., false),
        (true, false, "", 0., false),
        (true, true, "two", -1.5, false),
        (true, true, "no matches", 1.5, true),
        (false, false, "", 0., true),
    ] {
        settings.headphones.shared.profile.clone_from(&profile);
        settings.headphones.pair.left.clone_from(&profile);
        if right {
            settings.headphones.pair.right.clone_from(&profile);
        }
        settings.headphones.separate_ears = separate;
        settings.headphones.bypassed = bypass;
        settings.headphones.tuning_mut().bass_db = gain;
        settings.headphones.tuning_mut().tilt_db = gain;
        filter.clone_into(&mut app.hptf_filter);
        let mut output = context.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(398., 1400.),
                )),
                ..Default::default()
            },
            |ui| {
                app.draw_headphones_page(ui, &mut settings, &context, true);
                ui.label("After response");
            },
        );
        output.textures_delta.clear();
        let text = painted_text(&output);
        let anchors = [
            "Import…",
            "Trim further if the curve still peaks above 0 dB",
            "Bass",
            "Tilt",
            "Profile response",
            "After response",
        ]
        .map(|label| {
            text.iter()
                .find(|(name, ..)| name == label)
                .unwrap_or_else(|| panic!("missing {label}"))
                .1
                .min
        });
        // Two ears have a row of their own over the folder. Nothing else
        // moves what follows, by the filter or by the values.
        let ears = if separate { 2. * shell::CELL } else { 0. };
        let anchors = anchors.map(|at| at - egui::vec2(0., ears));
        if let Some(before) = previous {
            assert_eq!(
                anchors, before,
                "separate={separate}, filter={filter}, gain={gain}"
            );
        }
        previous = Some(anchors);
    }
}

#[test]
#[cfg(macinrender_output)]
fn headphone_mode_switches_and_bypass_preserve_all_three_profile_choices() {
    use crate::backend::SpatialBackendKind;

    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    crate::theme::install(&context);
    context.enable_accesskit();
    let root = app.hptf.root.clone();
    for name in ["both.txt", "left.txt", "right.txt"] {
        std::fs::write(root.join(name), "Preamp: -2 dB\n").unwrap();
    }
    settle(&mut app, &context);
    app.hptf.refresh(Vec::new(), &context);
    settle_file_catalogs(&mut app, &context);
    let mut settings = app.output.settings().clone();
    settings.mode = SpatialBackendKind::SafBinaural;
    app.output.install_settings(settings);
    app.shell.page = shell::Page::Settings;
    app.settings_section = SettingsSection::Headphones;
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let mut time = 0.2;
    let mut click = |app: &mut PlayerApp, label: &str| {
        let output = ui_frame(app, &context, time, vec![]);
        let pos = if matches!(label, "Bypass HpTF" | "Apply HpTF") {
            let bounds = output
                .platform_output
                .accesskit_update
                .as_ref()
                .unwrap()
                .nodes
                .iter()
                .find(|(_, node)| node.label() == Some(label))
                .unwrap()
                .1
                .bounds()
                .unwrap();
            #[allow(clippy::cast_possible_truncation)]
            egui::pos2(
                bounds.x0.midpoint(bounds.x1) as f32,
                bounds.y0.midpoint(bounds.y1) as f32,
            )
        } else {
            painted_text(&output)
                .into_iter()
                .find(|(text, rect, clip)| text == label && clip.contains(rect.center()))
                .unwrap_or_else(|| panic!("missing {label}: {:?}", painted_text(&output)))
                .1
                .center()
        };
        click_widget(app, &context, pos, time + 0.1);
        time += 0.4;
    };
    click(&mut app, "both.txt");
    click(&mut app, "Separate ears");
    assert_eq!(app.output.settings().headphones.ears(), ["", ""]);
    click(&mut app, "left.txt");
    assert!(app.output.settings().hptf_request().settings.is_off());
    click(&mut app, "Right ear");
    click(&mut app, "right.txt");
    let selected = app.output.settings().headphones.clone();
    assert_eq!(Path::new(&selected.pair.left), root.join("left.txt"));
    assert_eq!(Path::new(&selected.pair.right), root.join("right.txt"));
    click(&mut app, "Bypass HpTF");
    assert!(app.output.settings().hptf_request().settings.is_off());
    click(&mut app, "Apply HpTF");
    assert_eq!(app.output.settings().headphones, selected);
    click(&mut app, "Shared");
    assert_eq!(
        Path::new(app.output.settings().headphones.ears()[0]),
        root.join("both.txt")
    );
    click(&mut app, "Separate ears");
    assert_eq!(app.output.settings().headphones, selected);
}

#[cfg(all(macinrender_output, feature = "openjoc"))]
#[test]
fn ordinary_media_keeps_its_output_error_until_the_user_reconfigures() {
    use crate::backend::{OutputPhase, SpatialBackendKind, SpeakerRenderer};
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let list = app.library.desired_browse.unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/audio/atmos-assist-source.m4a");
    app.library.mutate(Mutation::Add(list, vec![path]));
    settle(&mut app, &ctx);
    let entry = app.library.browse.as_ref().unwrap().entries[0].id;
    let mut settings = app.output.settings().clone();
    settings.null_output = true;
    settings.mode = SpatialBackendKind::SafBinaural;
    settings.sofa = dir.path().join("missing.sofa").to_str().unwrap().into();
    app.output.install_settings(settings.clone());
    app.play_browsed_entry(entry);
    until(&mut app, &ctx, |a| {
        a.output.snapshot().phase() == OutputPhase::Failed
    });
    let error = app.output.snapshot().error().unwrap().to_owned();
    for _ in 0..3 {
        app.decoder_revision = app.decoder.revision().wrapping_sub(1);
        app.tick(&ctx, true);
        assert!(
            app.status.text.get().contains(&error),
            "{}",
            app.status.text.get()
        );
        assert!(!app.status.text.get().contains("Metadata compatibility"));
    }
    settings.mode = SpatialBackendKind::SystemSpatial;
    settings.speaker_renderer = SpeakerRenderer::TripleBalance;
    app.change_output_settings(settings, &ctx);
    until(&mut app, &ctx, |a| {
        a.output.snapshot().playhead_frames() > 2048
    });
    assert!(!app.status.text.get().contains(&error));
    assert!(!app.output.settings().triple_balance_metadata_compatibility);
}

#[cfg(macinrender_output)]
#[test]
fn live_hptf_updates_keep_the_page_enabled_and_accept_the_next_edit() {
    use crate::backend::SpatialBackendKind;

    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    crate::theme::install(&context);
    context.enable_accesskit();
    settle(&mut app, &context);
    let profile = app.hptf.root.join("headphone.txt");
    std::fs::write(&profile, "Preamp: 2 dB\n").unwrap();
    app.hptf.refresh(Vec::new(), &context);
    settle_file_catalogs(&mut app, &context);
    let mut settings = app.output.settings().clone();
    settings.null_output = true;
    settings.mode = SpatialBackendKind::SafBinaural;
    settings.sofa = crate::backend::TEST_SOFA.into();
    settings.headphones.shared.profile = profile.to_str().unwrap().into();
    settings.headphones.shared.tuning.auto_trim = true;
    app.output.install_settings(settings.clone());
    app.activate_demo(true);
    until(&mut app, &context, |a| {
        a.output.hptf_is_applied(a.output.settings())
    });
    app.shell.page = shell::Page::Settings;
    app.settings_section = SettingsSection::Headphones;
    app.shell.settings_size = egui::vec2(820., 1000.);
    let _ = ui_frame(&mut app, &context, 0., vec![]);

    let bounds = |page: &egui::FullOutput, label: &str| {
        painted_text(page)
            .into_iter()
            .find(|(name, r, clip)| name == label && clip.contains(r.center()))
            .unwrap_or_else(|| panic!("missing {label}"))
            .1
    };
    let start = ui_frame(&mut app, &context, 0.2, vec![]);
    let peak_y = |page: &egui::FullOutput| {
        page.shapes
            .iter()
            .find_map(|item| match &item.shape {
                egui::Shape::Rect(mark)
                    if mark.fill == crate::theme::ACCENT
                        && mark.rect.size() == egui::vec2(5.0, 5.0) =>
                {
                    Some(mark.rect.center().y)
                }
                _ => None,
            })
            .expect("selected profile peak")
    };
    let plot_title = bounds(&start, "Profile response");
    let trim = "Automatic trim";
    let trim_box = bounds(&start, trim);
    settings.headphones.shared.tuning.bass_db = 4.;
    app.change_output_settings(settings, &context);
    assert!(app.output.settings_pending() && !app.output.renderer_change_pending());
    let pending = ui_frame(&mut app, &context, 0.4, vec![]);
    assert_eq!(bounds(&pending, trim), trim_box);
    assert!((peak_y(&pending) - peak_y(&start)).abs() < 1.0);
    assert_eq!(bounds(&pending, "Profile response"), plot_title);
    let disabled = |page: &egui::FullOutput, label: &str| {
        page.platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(label))
            .unwrap_or_else(|| panic!("missing {label}"))
            .1
            .is_disabled()
    };
    for label in [trim, "Import…", "Reset"] {
        assert!(
            !disabled(&pending, label),
            "{label} disabled during a filter update"
        );
    }
    let reset = bounds(&pending, "Reset").center();
    click_widget(&mut app, &context, reset, 0.6);
    assert_eq!(
        app.output.settings().headphones.tuning().bass_db.to_bits(),
        0_f32.to_bits()
    );
    until(&mut app, &context, |a| {
        !a.output.settings_pending() && a.output.hptf_is_applied(a.output.settings())
    });
    assert_eq!(
        bounds(
            &ui_frame(&mut app, &context, 1., vec![]),
            "Profile response"
        ),
        plot_title
    );

    app.hptf.refresh(Vec::new(), &context);
    let scanning = ui_frame(&mut app, &context, 1.2, vec![]);
    assert!(!disabled(&scanning, trim));
    assert!(disabled(&scanning, "Refresh"));
}

#[test]
#[cfg(macinrender_output)]
fn the_pair_applies_both_profiles_and_their_common_trim_together() {
    use crate::backend::{OutputSettings, SpatialBackendKind};
    use crate::head_tracking::HeadSource;

    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    crate::theme::install(&context);
    let left = dir.path().join("left.txt");
    std::fs::write(
        &left,
        "Preamp: 0 dB\nFilter 1: ON PK Fc 1000 Hz Gain 6 dB Q 1\n",
    )
    .unwrap();
    let left = left.to_str().unwrap();
    let right = dir.path().join("flat.txt");
    std::fs::write(&right, "Preamp: 0 dB\n").unwrap();
    let right = right.to_str().unwrap();
    let mut settings = OutputSettings {
        null_output: true,
        mode: SpatialBackendKind::SafBinaural,
        sofa: crate::backend::TEST_SOFA.into(),
        head_source: HeadSource::Off,
        ..Default::default()
    };
    settings.headphones.separate_ears = true;
    settings.headphones.pair.left = left.into();
    settings.headphones.pair.tuning.bass_db = 3.0;
    settings.headphones.pair.tuning.auto_trim = true;
    app.output.install_settings(settings.clone());
    app.activate_demo(true);
    until(&mut app, &context, |app| app.output.snapshot().is_playing());
    assert!(app.output.hptf_readout().iter().all(|ear| !ear.enabled));
    settings.headphones.pair.right = right.into();
    app.change_output_settings(settings, &context);
    until(&mut app, &context, |app| {
        app.output.active_hptf() == Some([left, right])
    });
    app.shell.page = shell::Page::Settings;
    app.settings_section = SettingsSection::Headphones;
    app.shell.settings_size = egui::vec2(1096., 760.);
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let frame = ui_frame(&mut app, &context, 0.1, vec![]);
    let axis = visible_label(&frame, "0 dBFS");
    let readouts = app.output.hptf_readout();
    // Both ears and their common trim, in that order at the end of the key.
    let mut previous = visible_label(&frame, &tr::hptf_response());
    for label in [
        tr::hptf_ear_line(
            tr::hptf_ear_left(),
            tr::hptf_preamp(format!("{:+.1}", readouts[0].preamp_db)),
        ),
        tr::hptf_ear_line(
            tr::hptf_ear_right(),
            tr::hptf_preamp(format!("{:+.1}", readouts[1].preamp_db)),
        ),
        tr::hptf_trimmed(format!("{:+.1}", readouts[0].auto_trim_db)),
    ] {
        let r = visible_label(&frame, &label);
        assert!(
            r.left() > previous.right()
                && (r.center().y - previous.center().y).abs() < 3.
                && r.bottom() < axis.top(),
            "{label}: {r:?} after {previous:?}"
        );
        previous = r;
    }

    let right = readouts[1];
    assert_eq!(right.bands, 1);
    assert!(right.auto_trim_db < 0.0);
    let drawn = app
        .hptf_drawing_right
        .as_ref()
        .unwrap()
        .running()
        .as_ref()
        .unwrap();
    assert_eq!(
        crate::app::hptf_disagreement(&drawn.with_output_trim(right.auto_trim_db), &right),
        None
    );
}

#[test]
#[cfg(macinrender_output)]
fn audio_page_round_trips_preserve_choices_until_a_tab_is_clicked() {
    use crate::backend::{OutputSettings, SpatialBackendKind};

    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    crate::theme::install(&context);
    app.shell.page = shell::Page::Settings;
    let mut settings = OutputSettings {
        null_output: true,
        mode: SpatialBackendKind::SafBinaural,
        head_source: crate::head_tracking::HeadSource::Manual,
        ..Default::default()
    };
    app.output.install_settings(settings.clone());
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let output = ui_frame(&mut app, &context, 0.1, vec![]);
    let widget = |output: &egui::FullOutput, label: &str| {
        painted_text(output)
            .into_iter()
            .find(|(text, _, _)| text == label)
            .unwrap_or_else(|| panic!("missing widget {label}"))
            .1
            .center()
    };
    let _ = click_widget(&mut app, &context, widget(&output, "Headphones"), 1.0);
    assert_eq!(app.settings_section, SettingsSection::Headphones);

    settings.mode = SpatialBackendKind::SystemSpatial;
    app.output.install_settings(settings.clone());
    let output = ui_frame(&mut app, &context, 2.0, vec![]);
    let _ = widget(&output, "Import…");
    assert_eq!(app.settings_section, SettingsSection::Headphones);

    settings.mode = SpatialBackendKind::SafBinaural;
    app.output.install_settings(settings.clone());
    let output = ui_frame(&mut app, &context, 3.0, vec![]);
    let _ = widget(&output, "Import…");
    assert_eq!(app.settings_section, SettingsSection::Headphones);

    // Inspecting another engine must preserve the active playback route.
    settings.mode = SpatialBackendKind::SystemSpatial;
    app.output.install_settings(settings.clone());
    let _ = ui_frame(&mut app, &context, 4.0, vec![]);
    let output = ui_frame(&mut app, &context, 4.1, vec![]);
    let _ = click_widget(
        &mut app,
        &context,
        widget(&output, "Speakers / System"),
        5.0,
    );
    assert_eq!(app.settings_section, SettingsSection::Speakers);

    settings.mode = SpatialBackendKind::SafBinaural;
    app.output.install_settings(settings);
    let output = ui_frame(&mut app, &context, 6.0, vec![]);
    let _ = widget(&output, "Speaker layout");
    assert_eq!(app.settings_section, SettingsSection::Speakers);
}

#[test]
fn actual_widgets_select_on_single_click_play_on_double_click_and_create_lists() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    crate::theme::install(&context);
    settle(&mut app, &context);
    let id = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(
        id,
        vec![dir.path().join("first.ac4"), dir.path().join("second.ac4")],
    ));
    settle(&mut app, &context);
    let second = app.library.browse.as_ref().unwrap().entries[1].id;
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let output = ui_frame(&mut app, &context, 0.1, vec![]);
    let position = painted_text(&output)
        .iter()
        // Untagged rows show the file name without its extension.
        .find(|(text, _, _)| text == "second")
        .unwrap()
        .1
        .center();
    let _ = click_widget(&mut app, &context, position, 1.0);
    assert_eq!(app.browse.saved.focus, Some(second));
    assert!(
        app.cursor.is_none(),
        "single click must not open the decoder"
    );
    let output = click_widget(&mut app, &context, position, 1.15);
    assert_eq!(app.cursor.as_ref().unwrap().entry.id, second);
    let add = painted_text(&output)
        .iter()
        .find(|(text, _, _)| text == "New playlist")
        .unwrap()
        .1
        .center();
    let _ = click_widget(&mut app, &context, add, 2.0);
    let output = ui_frame(&mut app, &context, 2.1, vec![]);
    let create = painted_text(&output)
        .iter()
        .find(|(text, _, _)| text == "Create")
        .unwrap()
        .1
        .center();
    let _ = click_widget(&mut app, &context, create, 3.0);
    settle(&mut app, &context);
    assert_eq!(app.library.summaries.len(), 2);
    assert_eq!(
        app.library.browse.as_ref().unwrap().summary.name,
        "New playlist"
    );
    assert_eq!(app.cursor.as_ref().unwrap().entry.id, second);
}

#[test]
fn chinese_playlist_buttons_distinguish_create_reset_and_rename() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    crate::i18n::set_language(crate::i18n::Language::SimplifiedChinese);
    let original = app.library.summaries[0].name.clone();
    // The editor and the list name are both visible in management.
    let position = |frame: &egui::FullOutput, label: &str| {
        painted_text(frame)
            .into_iter()
            .rev()
            .find(|(s, rect, clip)| s == label && clip.contains(rect.center()))
            .unwrap_or_else(|| panic!("missing {label}"))
            .1
            .center()
    };
    let _ = ui_frame(&mut app, &ctx, 0.0, vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    click_widget(&mut app, &ctx, position(&frame, "新建播放列表"), 0.2);
    let frame = ui_frame(&mut app, &ctx, 0.4, vec![]);
    click_widget(&mut app, &ctx, position(&frame, "新建播放列表"), 0.5);
    let frame = ui_frame(&mut app, &ctx, 0.6, vec![egui::Event::Text("草稿".into())]);
    assert!(
        painted_text(&frame)
            .iter()
            .any(|(s, ..)| s.contains("草稿"))
    );
    click_widget(&mut app, &ctx, position(&frame, "重置名称"), 0.7);
    settle(&mut app, &ctx);
    let frame = ui_frame(&mut app, &ctx, 0.9, vec![]);
    assert_eq!(app.library.summaries.len(), 1);
    assert!(
        !painted_text(&frame)
            .iter()
            .any(|(s, ..)| s.contains("草稿"))
    );

    click_widget(&mut app, &ctx, position(&frame, &original), 1.0);
    let frame = ui_frame(&mut app, &ctx, 1.2, vec![]);
    position(&frame, "重命名");
    click_widget(&mut app, &ctx, position(&frame, "新建"), 1.3);
    let frame = ui_frame(&mut app, &ctx, 1.5, vec![]);
    click_widget(&mut app, &ctx, position(&frame, "创建"), 1.6);
    settle(&mut app, &ctx);
    assert_eq!(app.library.summaries.len(), 2);
    assert_eq!(
        app.library.browse.as_ref().unwrap().summary.name,
        "新建播放列表"
    );
}

#[test]
fn open_containing_folder_targets_the_right_clicked_item_in_a_multiselection() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    let id = app.library.desired_browse.unwrap();
    // An absent directory exercises the failure message without opening a
    // desktop window during the test.
    let paths = ["first.ac4", "右, side.ec3"].map(|file| dir.path().join("offline").join(file));
    app.library.mutate(Mutation::Add(id, paths.to_vec()));
    settle(&mut app, &context);
    let list = app.library.browse.clone().unwrap();
    let (first, second) = (list.entries[0].id, list.entries[1].id);
    app.browse.select(&list, second, false, false);
    app.browse.select(&list, first, true, false);
    let selected = app.browse.selected.clone();
    assert_eq!(selected.len(), 2);
    assert_eq!(app.browse.saved.focus, Some(first));

    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let page = ui_frame(&mut app, &context, 0.1, vec![]);
    let position = |page: &egui::FullOutput, label: &str| {
        painted_text(page)
            .into_iter()
            .find(|(text, rect, clip)| text.contains(label) && clip.contains(rect.center()))
            .unwrap_or_else(|| panic!("missing {label}"))
            .1
            .center()
    };
    let pos = position(&page, "右, side");
    for (time, pressed) in [(0.2, true), (0.3, false)] {
        ui_frame(
            &mut app,
            &context,
            time,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    let menu = ui_frame(&mut app, &context, 0.4, vec![]);
    click_widget(
        &mut app,
        &context,
        position(&menu, "Open containing folder"),
        0.5,
    );
    until(&mut app, &context, |app| {
        app.library.message().contains("Cannot open the folder for")
    });
    assert!(app.library.message().contains("右, side.ec3"));
    assert_eq!(app.browse.selected, selected);
    assert_eq!(app.browse.saved.focus, Some(first));
    assert!(app.cursor.is_none());
}

#[test]
fn enter_plays_the_focused_song_after_pointer_leaves_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    crate::theme::install(&context);
    settle(&mut app, &context);
    let id = app.library.desired_browse.unwrap();
    app.library
        .mutate(Mutation::Add(id, vec![dir.path().join("keyboard.ac4")]));
    settle(&mut app, &context);
    let entry = app.library.browse.as_ref().unwrap().entries[0].id;
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let output = ui_frame(&mut app, &context, 0.1, vec![]);
    let pos = painted_text(&output)
        .iter()
        .find(|(text, _, _)| text == "keyboard")
        .unwrap()
        .1
        .center();
    let _ = click_widget(&mut app, &context, pos, 1.0);
    assert!(app.cursor.is_none());
    let _ = ui_frame(
        &mut app,
        &context,
        2.0,
        vec![
            egui::Event::PointerMoved(egui::pos2(800.0, 300.0)),
            egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    assert_eq!(
        app.cursor.as_ref().map(|cursor| cursor.entry.id),
        Some(entry)
    );
}

fn drag_row(
    app: &mut PlayerApp,
    context: &egui::Context,
    from: egui::Pos2,
    to: egui::Pos2,
    time: f64,
) {
    let mouse = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = ui_frame(
        app,
        context,
        time,
        vec![egui::Event::PointerMoved(from), mouse(from, true)],
    );
    let _ = ui_frame(
        app,
        context,
        time + 0.1,
        vec![egui::Event::PointerMoved(to)],
    );
    let _ = ui_frame(app, context, time + 0.2, vec![mouse(to, false)]);
    settle(app, context);
}

#[test]
fn modifier_selection_select_all_and_group_drag_use_actual_row_events() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    crate::theme::install(&context);
    settle(&mut app, &context);
    let id = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(
        id,
        (0..4)
            .map(|i| dir.path().join(format!("group-{i}.ac4")))
            .collect(),
    ));
    settle(&mut app, &context);
    let ids: Vec<_> = app
        .library
        .browse
        .as_ref()
        .unwrap()
        .entries
        .iter()
        .map(|entry| entry.id)
        .collect();
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let output = ui_frame(&mut app, &context, 0.1, vec![]);
    let text = painted_text(&output);
    let points: Vec<_> = (0..4)
        .map(|i| {
            text.iter()
                .find(|(text, _, _)| *text == format!("group-{i}"))
                .unwrap()
                .1
                .center()
        })
        .collect();
    let command = egui::Modifiers {
        command: true,
        ctrl: true,
        ..Default::default()
    };
    let shift = egui::Modifiers {
        shift: true,
        ..Default::default()
    };
    let _ = click_widget(&mut app, &context, points[0], 1.0);
    let _ = click_with_modifiers(&mut app, &context, points[2], 2.0, command);
    assert_eq!(
        app.browse
            .ordered_selection(app.library.browse.as_ref().unwrap()),
        [ids[0], ids[2]]
    );
    let _ = click_with_modifiers(&mut app, &context, points[3], 3.0, shift);
    assert_eq!(
        app.browse
            .ordered_selection(app.library.browse.as_ref().unwrap()),
        [ids[2], ids[3]]
    );
    let _ = ui_frame(
        &mut app,
        &context,
        4.0,
        vec![egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: command,
        }],
    );
    assert_eq!(app.browse.selected.len(), 4);
    let _ = click_widget(&mut app, &context, points[0], 5.0);
    let _ = click_with_modifiers(&mut app, &context, points[2], 6.0, command);
    let order = |app: &PlayerApp| {
        app.library
            .browse
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .map(|entry| entry.id)
            .collect::<Vec<_>>()
    };
    let header = text
        .iter()
        .find(|(s, ..)| s == &tr::library_column_title())
        .unwrap()
        .1
        .center();
    drag_row(&mut app, &context, points[0], header, 7.0);
    assert_eq!(order(&app), ids, "dropping on the header must not reorder");
    // The title sits on the upper baseline, so drop on the file name below it.
    let target = points[3] + egui::vec2(0., 21.);
    drag_row(&mut app, &context, points[0], target, 8.0);
    assert_eq!(order(&app), [ids[1], ids[3], ids[0], ids[2]]);
    // Let egui register the new row positions after the reorder.
    let _ = ui_frame(&mut app, &context, 8.5, vec![]);
    let blank = points[3] + egui::vec2(0.0, 60.0);
    drag_row(&mut app, &context, points[0], blank, 9.0);
    assert_eq!(order(&app), [ids[3], ids[0], ids[2], ids[1]]);
    assert!(app.cursor.is_none(), "dragging must not start playback");
}

#[test]
#[ignore = "50,000-row UI capacity benchmark including an all-selected playlist"]
fn large_library_ui_render_capacity() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    crate::theme::install(&context);
    settle(&mut app, &context);
    let id = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(
        id,
        (0..50_000)
            .map(|i| dir.path().join(format!("track-{i:05}.ac4")))
            .collect(),
    ));
    settle(&mut app, &context);
    let list = app.library.browse.clone().unwrap();
    app.browse.selected = list.entries.iter().map(|entry| entry.id).collect();
    let mut times = Vec::new();
    let mut maximum_rows = 0;
    for frame in 0..204 {
        app.browse.saved.scroll_entry = Some(list.entries[(frame * 157) % list.entries.len()].id);
        app.browse.restore_scroll = true;
        let start = Instant::now();
        app.tick(&context, true);
        let output = ui_frame(
            &mut app,
            &context,
            f64::from(u32::try_from(frame).unwrap()) / 60.0,
            vec![],
        );
        let elapsed = start.elapsed();
        let rows = painted_text(&output)
            .iter()
            .filter(|(text, _, _)| text.contains("track-"))
            .count();
        maximum_rows = maximum_rows.max(rows);
        if frame >= 4 {
            times.push(elapsed);
        }
    }
    times.sort_unstable();
    assert!(
        maximum_rows < 20,
        "offscreen rows were drawn: {maximum_rows}"
    );
    assert_eq!(app.browse.selected.len(), 50_000);
    eprintln!(
        "UI 50k/all selected: median={:?}, p95={:?}, max visible row texts={maximum_rows}",
        times[times.len() / 2],
        times[times.len() * 95 / 100]
    );
}

#[test]
fn playlist_management_shows_the_backup_chosen_on_retry_in_both_languages() {
    use crate::i18n::{self, Language};
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    drop(crate::library::v1_fixture(
        &dir.path().join("library.sqlite3"),
    ));
    let partial = dir.path().join("library.sqlite3.v1-backup.partial");
    fs::create_dir(&partial).unwrap();
    fs::write(dir.path().join("library.sqlite3.v1-backup"), b"older").unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    until(&mut app, &ctx, |app| app.library.error.is_some());
    assert!(app.library.v1_backup.is_none());
    fs::remove_dir(partial).unwrap();
    app.library.retry();
    settle(&mut app, &ctx);
    let name = "library.sqlite3.v1-backup.2";
    assert_eq!(app.library.v1_backup, Some(dir.path().join(name)));

    let _ = ui_frame(&mut app, &ctx, 0.0, vec![]);
    let header = painted_text(&ui_frame(&mut app, &ctx, 0.1, vec![]));
    let button = header
        .iter()
        .find(|(s, ..)| s == "Manage playlists")
        .unwrap()
        .1
        .center();
    click_widget(&mut app, &ctx, button, 0.2);
    for (time, language) in [(0.5, Language::English), (0.8, Language::SimplifiedChinese)] {
        i18n::with_language(language, || {
            let frame = ui_frame(&mut app, &ctx, time, vec![]);
            let text = painted_text(&frame);
            for label in [tr::playlist_v1_backup(name), tr::playlist_open_folder()] {
                assert!(
                    text.iter()
                        .any(|(s, rect, clip)| s == &label && clip.contains_rect(*rect)),
                    "{label}"
                );
            }
        });
    }
}

#[test]
fn playlist_page_buttons_toggle_inline_management() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let _ = ui_frame(&mut app, &ctx, 0.0, vec![]);
    let header = painted_text(&ui_frame(&mut app, &ctx, 0.1, vec![]));
    let button = |label| header.iter().find(|(s, ..)| s == label).unwrap().1.center();
    let (new, manage) = ("New playlist", "Manage playlists");
    for (index, (label, open)) in [
        (new, true),
        (new, false),
        (manage, true),
        (manage, false),
        (manage, true),
        (new, true),
        (new, false),
    ]
    .into_iter()
    .enumerate()
    {
        let time = f64::from(u32::try_from(index).unwrap()) + 1.0;
        click_widget(&mut app, &ctx, button(label), time);
        let frame = ui_frame(&mut app, &ctx, time + 0.5, vec![]);
        // The sidebar entry and the in-page header when managing.
        let titles = painted_text(&frame)
            .iter()
            .filter(|(s, ..)| s == manage)
            .count();
        assert_eq!(titles == 2, open, "{index}: {label}");
    }
}

#[cfg(feature = "openjoc")]
#[test]
fn bitstream_details_button_toggles_the_details_window() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let list = app.library.desired_browse.unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/audio/atmos-assist-source.m4a");
    app.library.mutate(Mutation::Add(list, vec![path]));
    settle(&mut app, &ctx);
    app.browse.saved.focus = Some(app.library.browse.as_ref().unwrap().entries[0].id);
    // Inspection is keyed by the library's canonical path, including the
    // verbatim prefix on Windows.
    let inspected = app.inspected_path().unwrap().to_owned();
    until(&mut app, &ctx, |a| {
        matches!(
            a.inspection.state(&inspected),
            Some(crate::inspection::InspectionState::Ready(_))
        )
    });
    let _ = ui_frame(&mut app, &ctx, 0.0, vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let details = painted_text(&frame)
        .into_iter()
        .find(|(s, ..)| s == "Bitstream details")
        .unwrap()
        .1
        .center();
    for (time, open) in [(1.0, true), (2.0, false)] {
        click_widget(&mut app, &ctx, details, time);
        assert_eq!(app.bitstream_details_open, open);
    }
}

#[test]
fn playlist_tooltip_follows_the_elided_cell_instead_of_the_file_path() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    app.library.mutate(Mutation::Add(
        app.library.desired_browse.unwrap(),
        vec![dir.path().join("local-file.m4a")],
    ));
    settle(&mut app, &ctx);
    let entry = &app.library.browse.as_ref().unwrap().entries[0];
    let path = entry.source.path().display().to_string();
    let title = "Night Signal (extended instrumental edition with orchestral accompaniment)";
    let artist = "The Orchestra and the Guest Performers";
    let album = "Night Signals Original Soundtrack Anniversary Box Disc 2";
    let mut info = crate::library::MediaInfo::default();
    info.tags.title = Some(title.into());
    info.tags.artist = Some(artist.into());
    info.tags.album = Some(album.into());
    app.library.media_info.insert(entry.media, info.into());

    let mut time = 0.;
    let mut frame = |events| {
        time += 0.75;
        viewport_frame(&mut app, &ctx, time, events, Some(egui::vec2(1380., 760.)))
    };
    frame(vec![]);
    let page = frame(vec![]);
    let clipped = |label: &str| {
        page.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label && t.galley.elided => {
                    Some(t.visual_bounding_rect())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing truncated {label}"))
    };
    let cover = clipped(title).left_center() - egui::vec2(22., 0.);
    for (pos, expected) in [
        (cover, path.as_str()),
        (clipped(album).center(), album),
        (clipped(artist).center(), artist),
        (clipped(title).center(), title),
        (cover, path.as_str()),
    ] {
        frame(vec![egui::Event::PointerMoved(pos)]);
        frame(vec![]);
        let hovered = frame(vec![]);
        let tips: Vec<_> = hovered
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t)
                    if !t.galley.elided
                        && [title, artist, album, &path].contains(&t.galley.text()) =>
                {
                    Some(t.galley.text())
                }
                _ => None,
            })
            .collect();
        assert_eq!(tips, [expected]);
    }
}

#[test]
fn playlist_rows_expose_the_title_and_selection_to_screen_readers() {
    use egui::accesskit::{Role, Toggled};

    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    context.enable_accesskit();
    settle(&mut app, &context);
    app.library.mutate(Mutation::Add(
        app.library.desired_browse.unwrap(),
        vec![dir.path().join("first.ac4"), dir.path().join("second.ac4")],
    ));
    settle(&mut app, &context);
    let list = app.library.browse.as_ref().unwrap();
    app.browse.select(list, list.entries[1].id, false, false);
    let mut info = crate::library::MediaInfo::default();
    info.tags.title = Some("Night Signal".into());
    app.library
        .media_info
        .insert(list.entries[1].media, info.into());
    let page = ui_frame(&mut app, &context, 0.1, vec![]);
    let tree = page.platform_output.accesskit_update.unwrap();
    for (label, selected) in [("01  first.ac4", false), ("02  Night Signal", true)] {
        let (_, node) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(label))
            .unwrap();
        assert_eq!(node.role(), Role::Button);
        assert_eq!(node.toggled(), Some(Toggled::from(selected)));
    }
}

#[test]
fn the_playlists_page_fits_its_rows_actions_and_status_at_default_and_minimum_sizes() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    crate::theme::install(&context);
    settle(&mut app, &context);
    let list = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(
        list,
        (0..30)
            .map(|i| dir.path().join(format!("song-{i}.ac4")))
            .collect(),
    ));
    settle(&mut app, &context);
    app.library.set_message(tr::library_ready);
    for size in [egui::vec2(1180.0, 760.0), egui::vec2(920.0, 620.0)] {
        for error in [
            None,
            Some("Not saved: a long storage error that must stay on one line".to_owned()),
        ] {
            app.library.error = error;
            let mut output = egui::FullOutput::default();
            for _ in 0..2 {
                output = context.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |ui| draw_window(&mut app, ui),
                );
                output.textures_delta.clear();
            }
            let text = painted_text(&output);
            let status = text
                .iter()
                .find(|(value, _, _)| value == "Library ready" || value.starts_with("Not saved:"))
                .expect("library status");
            assert!(
                status.2.expand(0.5).contains_rect(status.1),
                "status clipped at {size:?}: {status:?}"
            );
            for label in ["Add files", "Remove", "⋯"] {
                let (_, rect, clip) = text.iter().rev().find(|(s, ..)| s == label).unwrap();
                let frame = crate::ui_kit::tests::painted_frame_at(&output, rect.center());
                assert!(
                    clip.contains_rect(frame),
                    "{label} clipped at {size:?}: {frame:?} in {clip:?}"
                );
            }
            assert!(
                text.iter().any(|(label, rect, clip)| {
                    label == "song-0"
                        && clip.contains_rect(*rect)
                        && clip.height() >= crate::ui_kit::table::height(0)
                }),
                "no complete playlist row at {size:?}"
            );
            assert!(
                text.iter()
                    .filter(|(value, _, _)| value.contains("song-"))
                    .count()
                    < 25,
                "virtual rows painted offscreen songs"
            );
        }
    }
}

#[test]
fn browsing_removal_and_reordering_do_not_reopen_the_playback_source() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    let a = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(
        a,
        (0..3)
            .map(|i| dir.path().join(format!("{i}.ac4")))
            .collect(),
    ));
    settle(&mut app, &context);
    let entries = app.library.browse.as_ref().unwrap().entries.clone();
    app.play_browsed_entry(entries[0].id);
    settle(&mut app, &context);
    let request = app.decoder.request_id();
    app.library.mutate(Mutation::Create("B".into()));
    settle(&mut app, &context);
    let b = app.library.desired_browse.unwrap();
    assert_ne!(a, b);
    assert_eq!(app.cursor.as_ref().unwrap().entry.id, entries[0].id);
    assert_eq!(app.decoder.request_id(), request);
    app.library.mutate(Mutation::Remove(a, vec![entries[0].id]));
    settle(&mut app, &context);
    let cursor = app.cursor.as_ref().unwrap();
    assert!(!cursor.attached);
    assert_eq!(cursor.next_anchor, Some(entries[1].id));
    app.library.mutate(Mutation::Remove(a, vec![entries[1].id]));
    settle(&mut app, &context);
    assert_eq!(
        app.cursor.as_ref().unwrap().next_anchor,
        Some(entries[2].id)
    );
    app.library.mutate(Mutation::Delete(a));
    settle(&mut app, &context);
    assert_eq!(app.cursor.as_ref().unwrap().playlist, None);
    assert_eq!(app.decoder.request_id(), request);
    app.flush_persistence();
    app.library.shutdown();
    drop(app);
    let (mut restored, context) = open(dir.path());
    settle(&mut restored, &context);
    assert_eq!(restored.library.desired_browse, Some(b));
    assert_eq!(restored.cursor.as_ref().unwrap().entry.id, entries[0].id);
    assert_eq!(restored.cursor.as_ref().unwrap().playlist, None);
    assert!(!restored.playback_intent);
}

#[test]
fn late_list_queries_and_a_pending_resume_cannot_override_an_explicit_play() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    let a = app.library.desired_browse.unwrap();
    app.library
        .mutate(Mutation::Add(a, vec![dir.path().join("a.ac4")]));
    settle(&mut app, &context);
    let entry = app.library.browse.as_ref().unwrap().entries[0].clone();
    app.library.mutate(Mutation::Create("B".into()));
    settle(&mut app, &context);
    let b = app.library.desired_browse.unwrap();
    app.switch_playlist(a);
    app.switch_playlist(b);
    app.switch_playlist(a);
    settle(&mut app, &context);
    assert_eq!(app.browse.playlist, Some(a));
    assert_eq!(app.library.browse.as_ref().unwrap().summary.id, a);
    app.resume = Some(SessionState {
        frame: 999_999,
        cursor: Some(PlaybackCursor::new(a, entry.clone())),
        ..Default::default()
    });
    app.play_browsed_entry(entry.id);
    assert!(app.resume.is_none());
    assert_eq!(app.checkpoint.frame, 0);
    settle(&mut app, &context);
}

#[test]
#[cfg(feature = "decode")]
fn inspection_and_playback_share_the_open_media_and_explicit_retry_opens_fresh() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shared.ac4");
    std::fs::write(&path, [0xac, 0x40, 0, 0, 0, 0]).unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    let list = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(list, vec![path]));
    settle(&mut app, &context);
    let inspected = app.inspected_media().unwrap().open().unwrap();
    let entry = app.library.browse.as_ref().unwrap().entries[0].id;
    app.play_browsed_entry(entry);
    let playing = app.playback_media().unwrap().open().unwrap();
    assert!(Arc::ptr_eq(&inspected, &playing));
    app.retry_playback();
    let retried = app.playback_media().unwrap().open().unwrap();
    assert!(!Arc::ptr_eq(&playing, &retried));
}

#[test]
#[cfg(not(feature = "decode"))]
fn inspection_only_releases_the_open_file_when_a_report_is_finished() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inspection.ac4");
    std::fs::write(&path, [0xac, 0x40, 0, 0]).unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    let id = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(id, vec![path]));
    settle(&mut app, &context);
    until(&mut app, &context, |app| !app.inspection.has_pending());
    let source = app.inspected_media().unwrap();
    let opened = source.open().unwrap();
    let weak = Arc::downgrade(&opened);
    drop(opened);
    drop(source);
    assert!(
        weak.upgrade().is_none(),
        "the inspection-only UI must not retain an open file"
    );
}

#[test]
fn pending_restore_keeps_async_settings_dialogs_moving() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    let polled = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&polled);
    app.sofa_picker = Some(Box::pin(async move {
        signal.store(true, Ordering::SeqCst);
        None
    }));
    app.resume = Some(SessionState::default());
    app.tick(&context, false);
    assert!(polled.load(Ordering::SeqCst));
    assert!(app.sofa_picker.is_none());
}

#[cfg(macinrender_output)]
#[test]
fn a_room_hrir_picker_applies_to_the_selected_room() {
    use crate::app::room_settings::{RoomPackage, RoomPicker};
    use crate::backend::{BinauralRenderer, SpatialBackendKind};
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    let mut settings = app.output.settings().clone();
    settings.mode = SpatialBackendKind::SafBinaural;
    settings.binaural_renderer = BinauralRenderer::Room;
    app.output.install_settings(settings.clone());

    let fixtures = Path::new(env!("MACINRENDER_CORE_SOURCE")).join("tests/fixtures");
    for name in ["room/synthetic/hrir.json", "sofa/distance/multi.sofa"] {
        let path = fixtures.join(name);
        settings.room_hrir = path.to_str().unwrap().into();
        app.room_picker = Some(RoomPicker {
            package: RoomPackage::Hrir,
            future: Box::pin(async move { Some(path) }),
        });
        until(&mut app, &context, |app| {
            app.room_picker.is_none() && !app.rooms.busy()
        });
        assert_eq!(app.output.settings(), &settings);
    }
    macindecode_macinrender::probe_player_renderer(&app.output.settings().renderer(), 48_000)
        .unwrap();
}

#[cfg(macinrender_output)]
#[test]
fn invalid_hrirs_leave_the_working_binding_and_rooms_folder_intact() {
    use crate::app::room_settings::{RoomPackage, RoomPicker};
    use crate::backend::{BinauralRenderer, SpatialBackendKind};
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    let mut settings = app.output.settings().clone();
    settings.mode = SpatialBackendKind::SafBinaural;
    settings.binaural_renderer = BinauralRenderer::Room;
    settings.room_hrir = crate::backend::TEST_SOFA.to_owned();
    app.output.install_settings(settings.clone());
    let fixture = Path::new(env!("MACINRENDER_CORE_SOURCE")).join("tests/fixtures/sofa/distance");
    let source = tempfile::tempdir().unwrap();
    for file in ["near.sofa", "far.sofa"] {
        std::fs::copy(fixture.join(file), source.path().join(file)).unwrap();
    }
    let index = std::fs::read(fixture.join("distance_index.json")).unwrap();
    let mut invalid_geometry: serde_json::Value = serde_json::from_slice(&index).unwrap();
    invalid_geometry["layers"][0]["radius_m"] = serde_json::json!(5);
    let mut oversized = index;
    oversized.resize((1 << 20) + 1, b' ');
    for bytes in [
        oversized,
        crate::room_package::BUILTIN_MANIFEST.as_bytes().to_vec(),
        br#"{"schema":"mradm.hrtf-collection","layers":[]}"#.to_vec(),
        serde_json::to_vec(&invalid_geometry).unwrap(),
        br#"{"schema":"mradm.hrir"}"#.to_vec(),
        b"\x89HDF\r\n\x1a\n".to_vec(),
    ] {
        let path = source.path().join("selection");
        std::fs::write(&path, bytes).unwrap();
        app.room_picker = Some(RoomPicker {
            package: RoomPackage::Hrir,
            future: Box::pin(async move { Some(path) }),
        });
        until(&mut app, &context, |a| {
            a.room_picker.is_none() && !a.rooms.busy()
        });
        assert!(app.audio_settings_error.is_some());
        assert_eq!(app.output.settings(), &settings);
        assert_eq!(
            std::fs::read_dir(dir.path().join("rooms")).unwrap().count(),
            0
        );
    }
}

#[cfg(macinrender_output)]
#[test]
fn the_room_uses_managed_distance_collections_after_the_original_is_removed() {
    use crate::app::room_settings::{RoomPackage, RoomPicker};
    use crate::backend::{BinauralRenderer, SpatialBackendKind};

    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    let mut settings = app.output.settings().clone();
    settings.mode = SpatialBackendKind::SafBinaural;
    settings.binaural_renderer = BinauralRenderer::Room;
    app.output.install_settings(settings);
    let managed_root = dir.path().join("rooms");
    let choose = |app: &mut PlayerApp, source: PathBuf| {
        app.room_picker = Some(RoomPicker {
            package: RoomPackage::Hrir,
            future: Box::pin(async move { Some(source) }),
        });
        until(app, &context, |app| {
            app.room_picker.is_none() && !app.rooms.busy()
        });
    };

    for (fixture, folders) in [("distance", 1), ("distance-96", 2)] {
        let fixture = Path::new(env!("MACINRENDER_CORE_SOURCE"))
            .join("tests/fixtures/sofa")
            .join(fixture);
        let source = tempfile::tempdir().unwrap();
        let index = source.path().join("distance_index.json");
        let near = source.path().join("near.sofa");
        for name in ["distance_index.json", "near.sofa", "far.sofa"] {
            std::fs::copy(fixture.join(name), source.path().join(name)).unwrap();
        }
        std::fs::write(source.path().join("unrelated.sofa"), b"unrelated").unwrap();

        let before = app.output.settings().room_hrir.clone();
        std::fs::write(&near, b"damaged").unwrap();
        choose(&mut app, index.clone());
        assert!(app.audio_settings_error.is_some());
        assert_eq!(app.output.settings().room_hrir, before);
        assert_eq!(
            std::fs::read_dir(&managed_root).unwrap().count(),
            folders - 1
        );
        std::fs::copy(fixture.join("near.sofa"), near).unwrap();

        choose(&mut app, index.clone());
        assert!(
            app.audio_settings_error.is_none(),
            "{:?}",
            app.audio_settings_error
        );
        let managed = PathBuf::from(&app.output.settings().room_hrir);
        assert_eq!(
            managed.parent().unwrap().parent(),
            Some(managed_root.as_path())
        );
        choose(&mut app, index);
        assert_eq!(Path::new(&app.output.settings().room_hrir), managed);
        assert_eq!(std::fs::read_dir(&managed_root).unwrap().count(), folders);
        source.close().unwrap();
        assert!(!managed.with_file_name("unrelated.sofa").exists());
        macindecode_macinrender::probe_player_renderer(&app.output.settings().renderer(), 48_000)
            .unwrap();
    }
}

#[cfg(macinrender_output)]
#[test]
fn hrtf_page_imports_a_playable_room_without_switching_renderers() {
    use crate::app::room_settings::{RoomPackage, RoomPicker};
    use crate::backend::{BinauralRenderer, OutputSettings, SpatialBackendKind};
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    let before = app.output.settings().clone();
    let source =
        Path::new(env!("MACINRENDER_CORE_SOURCE")).join("tests/fixtures/room/synthetic/room.json");
    app.room_picker = Some(RoomPicker {
        package: RoomPackage::Room,
        future: Box::pin(async move { Some(source) }),
    });
    until(&mut app, &context, |app| {
        app.room_picker.is_none() && !app.rooms.busy()
    });
    assert!(
        app.audio_settings_error.is_none(),
        "{:?}",
        app.audio_settings_error
    );
    assert_eq!(app.output.settings(), &before);
    let folders: Vec<_> = std::fs::read_dir(dir.path().join("rooms"))
        .unwrap()
        .collect();
    assert_eq!(folders.len(), 1);
    let copied = folders[0].as_ref().unwrap().path().join("room.json");
    let room = OutputSettings {
        mode: SpatialBackendKind::SafBinaural,
        binaural_renderer: BinauralRenderer::Room,
        room: copied.to_str().unwrap().into(),
        ..Default::default()
    };
    macindecode_macinrender::probe_player_renderer(&room.renderer(), 48_000).unwrap();
}

#[test]
fn screen_edits_reach_the_settings_only_when_applied_and_valid() {
    use crate::backend::{OutputSettings, ScreenSettings};

    // The section alone, so the test runs where no binaural mode is available.
    fn frame(
        app: &mut PlayerApp,
        context: &egui::Context,
        settings: &mut OutputSettings,
        time: f64,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let mut output = context.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600.0, 760.0),
                )),
                time: Some(time),
                events,
                focused: true,
                ..Default::default()
            },
            |ui| app.draw_room_screens(ui, settings),
        );
        output.textures_delta.clear();
        output
    }
    fn click(
        app: &mut PlayerApp,
        context: &egui::Context,
        settings: &mut OutputSettings,
        output: &egui::FullOutput,
        label: &str,
        time: f64,
    ) {
        let pos = painted_text(output)
            .into_iter()
            .find(|(text, _, _)| text == label)
            .unwrap_or_else(|| panic!("{label} is drawn"))
            .1
            .center();
        let press = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(
            app,
            context,
            settings,
            time,
            vec![egui::Event::PointerMoved(pos), press(true)],
        );
        let _ = frame(app, context, settings, time + 0.04, vec![press(false)]);
    }
    let drawn = |output: &egui::FullOutput, wanted: &str| {
        painted_text(output)
            .iter()
            .any(|(text, _, _)| text.starts_with(wanted))
    };

    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    let mut settings = OutputSettings::default();
    let mut draft = ScreenSettings {
        reproduction_enabled: true,
        ..ScreenSettings::default()
    };
    draft.reproduction.width = 90.0;
    app.room_screen_draft = Some(draft);
    let output = frame(&mut app, &context, &mut settings, 0.0, vec![]);
    assert!(drawn(&output, "Not applied yet"));
    assert!(drawn(&output, "Spans azimuth -45.0° to +45.0°"));
    assert_eq!(settings.room_screen, ScreenSettings::default());
    click(&mut app, &context, &mut settings, &output, "Apply", 0.5);
    assert_eq!(settings.room_screen, draft);
    assert_eq!(app.room_screen_draft, None);

    // A screen the renderer would refuse is named, and cannot be applied.
    let mut broken = draft;
    broken.reproduction.centre = [180.0, 0.0, 1.0];
    app.room_screen_draft = Some(broken);
    let output = frame(&mut app, &context, &mut settings, 1.0, vec![]);
    assert!(drawn(&output, "Reproduction screen: "));
    click(&mut app, &context, &mut settings, &output, "Apply", 1.5);
    assert_eq!(settings.room_screen, draft);
    assert_eq!(app.room_screen_draft, Some(broken));

    // Revert drops the draft and keeps what was applied.
    let output = frame(&mut app, &context, &mut settings, 2.0, vec![]);
    click(&mut app, &context, &mut settings, &output, "Revert", 2.5);
    assert_eq!(app.room_screen_draft, None);
    assert_eq!(settings.room_screen, draft);
}

#[test]
fn room_controls_share_their_edges_down_the_page() {
    use crate::app::settings_form as form;
    use crate::backend::ObjectInput;
    use crate::ui_kit::tests::{boxes, cut_labels, window};
    let directory = tempfile::tempdir().unwrap();
    let (mut app, context) = open(directory.path());
    crate::theme::install(&context);
    let mut settings = crate::backend::OutputSettings {
        // With one chosen, both of its buttons have something to do.
        room_hrir: "ears.sofa".into(),
        ..Default::default()
    };
    let inputs = [ObjectInput::Direct, ObjectInput::Speakers];
    for (language, input) in crate::i18n::Language::ALL
        .into_iter()
        .flat_map(|language| inputs.map(|input| (language, input)))
    {
        settings.room_objects = input;
        crate::i18n::with_language(language, || {
            for width in [560., 636., 850., 896., 1228.] {
                let size = egui::vec2(width, 1600.);
                let mut output = context.run_ui(window(size, 1.), |ui| {
                    app.draw_room_controls(ui, &mut settings, &context);
                });
                output.textures_delta.clear();
                assert!(cut_labels(&output).is_empty(), "{:?}", cut_labels(&output));
                let pane = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
                let paired = form::paired(pane);
                let halves = if paired {
                    let middle = pane.center().x.round();
                    vec![pane.with_max_x(middle), pane.with_min_x(middle)]
                } else {
                    vec![pane]
                };
                // The object input and its speakers, the package and its HRIR,
                // the quality and the scene unit or what the stage shows, then
                // both fields: four rows of two, or eight of one.
                let rows = 8 / halves.len();
                let mut edges: Vec<(f32, f32)> = Vec::new();
                let mut waiting = 0;
                for half in &halves {
                    for row in 0u8..u8::try_from(rows).unwrap() {
                        let top = f32::from(row) * shell::CELL;
                        let row = half.with_min_y(top).with_max_y(top + shell::CELL);
                        let found = boxes(&output, row, 30.);
                        // The speakers wait: their layout is only named, in
                        // line with the right edge of the boxes.
                        if found.is_empty() {
                            assert_eq!(input, ObjectInput::Direct);
                            waiting += 1;
                            let name = settings.room_speakers.label();
                            let named = painted_text(&output).into_iter().any(|(text, rect, _)| {
                                text == name
                                    && row.contains_rect(rect)
                                    && (rect.right() - row.right() + form::GAP).abs() < 1.
                            });
                            assert!(named, "{language:?} {width}");
                            continue;
                        }
                        let (first, last) = (found[0], found[found.len() - 1]);
                        assert!((last.right() - half.right() + form::GAP).abs() < 0.1);
                        assert!((row.center().y - first.center().y).abs() < 0.1);
                        // A level's slider starts where the boxes of the other
                        // rows do; its own box is the number.
                        if found.len() > 1 || first.width() > 200. {
                            edges.push((first.left() - half.left(), last.right() - half.left()));
                        }
                    }
                }
                assert_eq!(waiting, u8::from(input == ObjectInput::Direct));
                assert!(edges.len() >= 5, "{edges:?}");
                let (left, right) = edges[0];
                assert!(
                    edges
                        .iter()
                        .all(|(l, r)| (l - left).abs() < 1. && (r - right).abs() < 1.),
                    "{language:?} {width}: {edges:?}"
                );
            }
        });
    }
}

#[test]
fn room_and_hrir_names_have_separate_space_from_their_actions() {
    let directory = tempfile::tempdir().unwrap();
    let (mut app, context) = open(directory.path());
    crate::theme::install(&context);
    context.enable_accesskit();
    let mut settings = crate::backend::OutputSettings::default();
    let long_room = format!("{}/room.json", "wide-room-name-".repeat(8));
    let long_hrir = format!("sofa/{}.sofa", "HRIR_7w_48k_".repeat(10));
    settings.room_hrir.clone_from(&long_hrir);
    for custom in [false, true] {
        if custom {
            settings.room.clone_from(&long_room);
        }
        for width in [368., 560., 900.] {
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 1200.),
                    )),
                    ..Default::default()
                },
                |ui| app.draw_room_controls(ui, &mut settings, &context),
            );
            output.textures_delta.clear();
            let text = painted_text(&output);
            let label = |name: &str| {
                text.iter()
                    .find(|(s, ..)| s == name)
                    .unwrap_or_else(|| panic!("missing {name}"))
                    .1
            };
            let nodes = &output
                .platform_output
                .accesskit_update
                .as_ref()
                .unwrap()
                .nodes;
            let button = |name: &str| {
                let b = nodes
                    .iter()
                    .find(|(_, n)| {
                        n.label() == Some(name) && n.role() == egui::accesskit::Role::Button
                    })
                    .unwrap_or_else(|| panic!("missing button {name}"))
                    .1
                    .bounds()
                    .unwrap();
                #[allow(clippy::cast_possible_truncation)]
                egui::Rect::from_min_max(
                    egui::pos2(b.x0 as f32, b.y0 as f32),
                    egui::pos2(b.x1 as f32, b.y1 as f32),
                )
            };
            if custom {
                // The way back follows the name, before both buttons.
                let back = label("Use built-in");
                assert!(back.left() >= 20. && back.right() < button("Import…").left());
            }
            for (name, buttons) in [
                (
                    if custom {
                        long_room.as_str()
                    } else {
                        "Balanced reference listening room v1"
                    },
                    vec![button("Import…"), button("Open folder")],
                ),
                (
                    long_hrir.as_str(),
                    vec![button("Choose…"), button("Room default")],
                ),
            ] {
                let bounds = label(name);
                assert!(bounds.left() >= 0. && bounds.right() <= width, "{bounds:?}");
                for (index, action) in buttons.iter().enumerate() {
                    assert!(
                        bounds.right() < action.left(),
                        "{width}: {name} {bounds:?} / {action:?}"
                    );
                    assert!(action.left() >= 0. && action.right() <= width);
                    assert!(
                        buttons[..index]
                            .iter()
                            .all(|other| !action.intersect(*other).is_positive())
                    );
                }
            }
        }
    }
}

fn visible_disclosure(
    output: &egui::FullOutput,
    label: &str,
    open: bool,
) -> Option<(egui::Pos2, egui::Vec2)> {
    let (_, title, _) = painted_text(output)
        .into_iter()
        .find(|(text, rect, clip)| text == label && clip.contains(rect.center()))?;
    output.shapes.iter().find_map(|shape| {
        let egui::Shape::Path(path) = &shape.shape else {
            return None;
        };
        let [a, b, tip] = path.points.as_slice() else {
            return None;
        };
        let rect = egui::Rect::from_points(&path.points);
        let center = rect.center();
        let direction_matches = if open {
            (a.y - b.y).abs() < 0.01 && tip.y > a.y
        } else {
            (a.x - b.x).abs() < 0.01 && tip.x > a.x
        };
        (direction_matches
            && shape.clip_rect.contains(center)
            && (center.y - title.center().y).abs() < 4.0
            && (0.0..24.0).contains(&(title.left() - center.x)))
        .then_some((center, rect.size()))
    })
}

#[test]
fn screen_mapping_matches_the_painted_room_geometry_triangle() {
    let directory = tempfile::tempdir().unwrap();
    let (mut app, context) = open(directory.path());
    crate::theme::install(&context);
    let mut settings = crate::backend::OutputSettings::default();
    for open in [false, true] {
        context.data_mut(|d| d.insert_temp(egui::Id::new("room-screen-mapping-open"), open));
        let mut page = context.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(660., 4000.),
                )),
                ..Default::default()
            },
            |ui| app.draw_room_controls(ui, &mut settings, &context),
        );
        page.textures_delta.clear();
        let (_, native) =
            visible_disclosure(&page, "Room geometry", false).expect("geometry disclosure");
        let (_, mapping) =
            visible_disclosure(&page, "Screen mapping", open).expect("screen disclosure");
        assert!(
            (mapping - native).length() < 0.01,
            "{mapping:?} vs {native:?}"
        );
    }
}

fn scroll_at(pos: egui::Pos2, delta_y: f32) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, delta_y),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
        },
    ]
}

#[cfg(macinrender_output)]
#[test]
fn the_room_settings_can_scroll_to_apply_at_the_default_window_size() {
    use crate::backend::{BinauralRenderer, SpatialBackendKind};

    let directory = tempfile::tempdir().unwrap();
    let (mut app, context) = open(directory.path());
    settle(&mut app, &context);
    crate::theme::install(&context);
    let mut settings = app.output.settings().clone();
    settings.mode = SpatialBackendKind::SafBinaural;
    settings.binaural_renderer = BinauralRenderer::Room;
    settings.room = Path::new(env!("MACINRENDER_CORE_SOURCE"))
        .join("tests/fixtures/room/synthetic/room.json")
        .to_str()
        .unwrap()
        .to_owned();
    let mut draft = settings.room_screen;
    draft.reference_custom = true;
    draft.reproduction_enabled = true;
    draft.reproduction.width = 90.0;
    app.room_screen_draft = Some(draft);
    app.output.install_settings(settings);
    app.settings_section = SettingsSection::Room;
    app.shell.page = shell::Page::Settings;

    let visible = |output: &egui::FullOutput, label: &str| {
        painted_text(output)
            .into_iter()
            .find(|(text, rect, clip)| text == label && clip.contains(rect.center()))
            .map(|(_, rect, _)| rect.center())
    };
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let output = ui_frame(&mut app, &context, 0.2, vec![]);
    let navigation = visible(&output, "Headphones").unwrap();
    let pointer = visible(&output, "Room package").unwrap();
    let scroll = |pos| scroll_at(pos, -550.0);
    let mut time = 0.3;
    let arrow = loop {
        let _ = ui_frame(&mut app, &context, time, scroll(pointer));
        time += 0.2;
        let frame = ui_frame(&mut app, &context, time, vec![]);
        if let Some((pos, _)) = visible_disclosure(&frame, "Screen mapping", false) {
            break pos;
        }
        time += 0.1;
        assert!(time < 4.0);
    };
    click_widget(&mut app, &context, arrow, time + 0.1);
    let expanded = ui_frame(&mut app, &context, time + 0.3, vec![]);
    let (arrow, _) = visible_disclosure(&expanded, "Screen mapping", true)
        .expect("arrow click expands screen mapping");
    click_widget(&mut app, &context, arrow, time + 0.5);
    let collapsed = ui_frame(&mut app, &context, time + 0.7, vec![]);
    assert!(
        visible_disclosure(&collapsed, "Screen mapping", false).is_some(),
        "arrow click collapses screen mapping"
    );
    let screen = visible(&collapsed, "Screen mapping").unwrap();
    time += 0.8;
    click_widget(&mut app, &context, screen, time + 0.1);
    time += 0.3;
    let apply = loop {
        let _ = ui_frame(&mut app, &context, time, scroll(screen));
        time += 0.2;
        let frame = ui_frame(&mut app, &context, time, vec![]);
        if let Some(pos) = visible(&frame, "Apply") {
            break pos;
        }
        time += 0.1;
        assert!(time < 8.0);
    };
    click_widget(&mut app, &context, apply, time + 0.1);
    assert_eq!(app.output.settings().room_screen, draft);
    let scrolled = ui_frame(&mut app, &context, time + 0.3, vec![]);
    assert_eq!(visible(&scrolled, "Headphones"), Some(navigation));
    click_widget(&mut app, &context, navigation, time + 0.5);
    assert_eq!(app.settings_section, SettingsSection::Headphones);
}

fn room_card(
    app: &mut PlayerApp,
    context: &egui::Context,
    settings: &crate::backend::OutputSettings,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let mut output = context.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(600.0, 900.0),
            )),
            events,
            ..Default::default()
        },
        |ui| app.draw_room_geometry(ui, settings),
    );
    output.textures_delta.clear();
    output
}

fn room_card_text(
    app: &mut PlayerApp,
    context: &egui::Context,
    settings: &crate::backend::OutputSettings,
) -> Vec<String> {
    painted_text(&room_card(app, context, settings, vec![]))
        .into_iter()
        .map(|(text, _, _)| text)
        .collect()
}

/// What the button beside the package puts on the clipboard.
fn copied_hash(
    app: &mut PlayerApp,
    context: &egui::Context,
    settings: &crate::backend::OutputSettings,
) -> String {
    let shown = room_card(app, context, settings, vec![]);
    let pos = visible_label(&shown, &tr::room_copy()).center();
    let press = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    room_card(
        app,
        context,
        settings,
        vec![egui::Event::PointerMoved(pos), press(true)],
    );
    let output = room_card(app, context, settings, vec![press(false)]);
    let commands = output.platform_output.commands;
    commands
        .into_iter()
        .find_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text),
            _ => None,
        })
        .expect("a copied hash")
}

#[test]
fn the_room_card_reads_the_chosen_manifest_and_follows_the_scene_unit() {
    use crate::backend::{OutputSettings, RoomScale};

    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    let manifest = dir.path().join("reference").join("room.json");
    std::fs::create_dir_all(manifest.parent().unwrap()).unwrap();
    std::fs::write(
        &manifest,
        r#"{"schema": "mradm.room", "version": 1, "id": "reference-7x6x3.2-corrected-v1",
            "name": "Corrected reference listening room",
            "dimensions": [7.0, 6.0, 3.2], "listener": [3.4, 3.0, 1.2],
            "reference_distance": 2.1, "minimum_distance": 0.25,
            "boundary_clearance": 0.15,
            "absorption": [[0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94],
                           [0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94],
                           [0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94],
                           [0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94],
                           [0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94],
                           [0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94]]}"#,
    )
    .unwrap();
    let mut settings = OutputSettings {
        room: manifest.to_str().unwrap().into(),
        ..OutputSettings::default()
    };

    let text = room_card_text(&mut app, &context, &settings);
    let has = |text: &[String], wanted: &str| text.iter().any(|line| line.starts_with(wanted));
    assert!(has(&text, "Corrected reference listening room"));
    // Same geometry as the published preset, but not its bytes.
    assert!(has(&text, "Not a published preset"));
    assert!(has(&text, "7.00 × 6.00 × 3.20 m · 42.0 m² · 134.4 m³"));
    assert!(has(&text, "0.276 s"));
    assert!(has(&text, "0.94 on every surface and band"));
    assert_eq!(text.iter().filter(|line| *line == "✓").count(), 6);
    // The renderer's default maps each direction to its own wall.
    assert!(has(
        &text,
        "Automatic: unit distance reaches each wall, 0.15 m short of it"
    ));
    assert!(has(
        &text,
        "Front 3.45 m · Back 3.25 m · Left 2.85 m · Right 2.85 m · Up 1.85 m · Down 1.05 m"
    ));
    assert!(has(&text, "Unit distance plays -4.3 to +6.0 dB"));

    settings.room_scale = RoomScale::Fixed;
    let text = room_card_text(&mut app, &context, &settings);
    assert_eq!(text.iter().filter(|line| *line == "✓").count(), 6);
    assert!(has(&text, "At 1.50 m, unit distance clears every wall"));
    assert!(has(&text, "Unit distance plays +2.9 dB"));

    // At the room's own reference distance, the ceiling is nearer than that.
    settings.room_metres_per_unit = 2.1;
    let text = room_card_text(&mut app, &context, &settings);
    assert!(has(
        &text,
        "At 2.10 m, the walls pull in unit distance at overhead"
    ));
    assert!(has(&text, "×"));

    // The published manifest itself is recognised.
    std::fs::write(&manifest, crate::room_package::BUILTIN_MANIFEST).unwrap();
    app.room_geometry = None;
    let text = room_card_text(&mut app, &context, &settings);
    assert!(has(
        &text,
        "✓ Published preset reference-7x6x3.2-v1-audition-48000"
    ));
    let hash = copied_hash(&mut app, &context, &settings);
    assert!(hash.starts_with("f727c031ff5f33c0") && hash.len() == 64);

    settings.room.clear();
    let text = room_card_text(&mut app, &context, &settings);
    assert!(has(&text, "Balanced reference listening room v1"));
    assert_eq!(copied_hash(&mut app, &context, &settings), hash);

    // A file that is not a room says so instead of drawing a card.
    let other = dir.path().join("hrir.json");
    std::fs::write(&other, r#"{"schema": "mradm.hrir", "version": 1}"#).unwrap();
    settings.room = other.to_str().unwrap().into();
    let text = room_card_text(&mut app, &context, &settings);
    assert!(has(&text, "This is not a room manifest"));
    assert!(!text.iter().any(|line| line == "Room"));
}

#[test]
fn pending_audio_settings_do_not_replace_committed_preferences() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    let old = app.preferences.output.clone();
    let mut candidate = old.clone();
    candidate.layout = crate::backend::SpeakerLayout::TwentyTwoTwo;
    app.output.install_settings(candidate);
    app.pending_output_change = Some(old.clone());
    app.volume = 0.42;
    app.muted = true;
    app.flush_persistence();
    app.library.shutdown();
    drop(app);
    let (mut restored, context) = open(dir.path());
    settle(&mut restored, &context);
    assert_eq!(restored.preferences.output, old);
    assert!((restored.volume - 0.42).abs() < f32::EPSILON);
    assert!(restored.muted);
}

#[test]
fn releasing_a_small_scene_drag_preserves_the_dragged_angles() {
    let directory = tempfile::tempdir().unwrap();
    let (mut app, context) = open(directory.path());
    settle(&mut app, &context);
    app.shell.page = shell::Page::Stage;
    app.scene_renderer_ready = true;
    let start = egui::pos2(700., 350.);
    let end = start + egui::vec2(10., 10.);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let mut expected = app.camera;
    expected.orbit([end.x - start.x, end.y - start.y]);
    let _ = ui_frame(
        &mut app,
        &context,
        0.1,
        vec![egui::Event::PointerMoved(start), button(start, true)],
    );
    let _ = ui_frame(
        &mut app,
        &context,
        0.2,
        vec![egui::Event::PointerMoved(end)],
    );
    assert_eq!(app.camera, expected);
    let _ = ui_frame(&mut app, &context, 0.3, vec![button(end, false)]);
    let _ = ui_frame(&mut app, &context, 0.6, vec![]);
    assert_eq!(app.camera, expected);
}

#[test]
fn the_scene_button_seats_and_stands_the_idle_listener() {
    let directory = tempfile::tempdir().unwrap();
    let (mut app, context) = open(directory.path());
    settle(&mut app, &context);
    app.shell.page = shell::Page::Stage;
    app.scene_renderer_ready = true;
    let settings = app.output.settings().clone();
    let button = |output: &egui::FullOutput, label: &str| {
        painted_text(output)
            .into_iter()
            .find(|(text, rect, clip)| text == label && clip.contains(rect.center()))
            .unwrap_or_else(|| panic!("missing scene button {label}"))
            .1
            .center()
    };
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let first = ui_frame(&mut app, &context, 0.1, vec![]);
    let standing = bytemuck::cast_slice::<_, u8>(&app.scene_mesh.solid).to_owned();
    assert!(!standing.is_empty());
    let _ = click_widget(&mut app, &context, button(&first, "Sit down"), 0.2);
    let _ = ui_frame(&mut app, &context, 0.4, vec![]);
    let mid = bytemuck::cast_slice::<_, u8>(&app.scene_mesh.solid).to_owned();
    for step in 5..=16 {
        let _ = ui_frame(&mut app, &context, f64::from(step) / 10.0, vec![]);
    }
    let settled = ui_frame(&mut app, &context, 1.7, vec![]);
    let seated = bytemuck::cast_slice::<_, u8>(&app.scene_mesh.solid);
    assert!(
        seated.len() > standing.len(),
        "the seated listener needs a chair"
    );
    // The chair is drawn before the figure. Its growth alone must not pass
    // for an animation of the listener's limbs.
    assert!(!seated.ends_with(&standing));
    assert!(
        mid != standing && mid != seated,
        "sitting must have an intermediate pose"
    );
    let _ = click_widget(&mut app, &context, button(&settled, "Stand up"), 1.8);
    for step in 19..=31 {
        let _ = ui_frame(&mut app, &context, f64::from(step) / 10.0, vec![]);
    }
    assert_eq!(
        bytemuck::cast_slice::<_, u8>(&app.scene_mesh.solid),
        standing
    );
    assert!(!app.listener_seated);
    assert!(app.room_view().is_none());
    assert_eq!(app.output.settings(), &settings);
}

#[test]
fn the_object_visual_switches_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    // Every one of them has to be moved off its default for the assertions
    // below to mean that a value made the round trip rather than that a default
    // happened to agree with it.
    assert!(app.object_numbers_visible);
    assert!(app.preferences.dynamic_footprints);
    assert!(!app.preferences.level_nameplates);
    assert!(app.fade_silent_objects);
    assert!(!app.meter_bank_open);
    assert!(app.room_view_enabled);
    assert_eq!(app.meter_readout, crate::app::MeterReadout::Fast);
    app.room_view_enabled = false;
    app.object_numbers_visible = false;
    app.shell.page = shell::Page::Settings;
    app.settings_section = SettingsSection::Visual;
    crate::theme::install(&context);
    let _ = ui_frame(&mut app, &context, 0., vec![]);
    let frame = ui_frame(&mut app, &context, 0.1, vec![]);
    let names = visible_label(&frame, &tr::visual_level_nameplates()).center();
    let footprints = visible_label(&frame, &tr::visual_dynamic_footprints()).center();
    let _ = click_widget(&mut app, &context, names, 0.3);
    assert!(app.preferences.dynamic_footprints && app.preferences.level_nameplates);
    let _ = click_widget(&mut app, &context, footprints, 0.6);
    assert!(!app.preferences.dynamic_footprints && app.preferences.level_nameplates);
    app.fade_silent_objects = false;
    app.meter_bank_open = true;
    app.meter_readout = crate::app::MeterReadout::Momentary;
    app.flush_persistence();
    app.library.shutdown();
    drop(app);

    let (mut restored, context) = open(dir.path());
    settle(&mut restored, &context);
    assert!(!restored.object_numbers_visible);
    assert!(!restored.preferences.dynamic_footprints);
    assert!(restored.preferences.level_nameplates);
    assert!(!restored.fade_silent_objects);
    assert!(restored.meter_bank_open);
    assert!(!restored.room_view_enabled);
    assert_eq!(
        restored.meter_readout,
        crate::app::MeterReadout::Momentary,
        "the bank's unit is a preference, not a per-session mode"
    );
}

#[test]
fn a_nameplate_follows_its_cube_into_the_room_and_the_lfe_has_none_there() {
    use crate::scene3d::{params, room::RoomView, scene::SceneObject, switch::InRoom};

    let room =
        crate::room_package::RoomGeometry::parse(crate::room_package::BUILTIN_MANIFEST).unwrap();
    let room = RoomView::new(&room, Some(1.5));
    let object = SceneObject {
        position: [0.5, -1.0, 0.5],
        active: true,
        ..SceneObject::default()
    };
    assert_eq!(
        crate::app::nameplate_anchor(&object, Some(InRoom::settled(&room)), 0.0),
        Some((
            room.place(object.position, object.head_locked, object.screen_reference),
            params::OBJECT_EDGE
        ))
    );
    assert_eq!(
        crate::app::nameplate_anchor(&object, None, 0.0),
        Some((
            crate::scene3d::scene::object_world_position(object.position),
            params::OBJECT_EDGE
        ))
    );
    for (index, count, expected_x) in [(0, 1, 0.0), (0, 2, -0.4), (1, 2, 0.4)] {
        let lfe = SceneObject {
            lfe_slot: Some((index, count)),
            active: true,
            ..SceneObject::default()
        };
        let anchor = |progress| {
            crate::app::nameplate_anchor(
                &lfe,
                Some(InRoom {
                    view: &room,
                    progress,
                }),
                0.0,
            )
        };
        assert_eq!(anchor(0.0), crate::app::nameplate_anchor(&lfe, None, 0.0));
        let ([x, y, _], height) = anchor(0.2).expect("half-size cabinet still has a plate");
        assert!((x - expected_x).abs() < 1e-6);
        assert!((height - params::LFE_SLAB_HEIGHT / 2.0).abs() < 1e-6);
        let floor = f32::midpoint(params::ROOM_FLOOR_Y, room.floor_y());
        assert!((y - height / 2.0 - floor).abs() < 1e-6);
        assert_eq!(anchor(0.4), None);
        assert_eq!(anchor(1.0), None);
    }
}

#[test]
fn skin_import_switch_override_and_restore_use_the_visual_settings_widgets() {
    use crate::scene3d::skin::{
        BodyType,
        tests::{png, sample_image},
    };
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    crate::theme::install(&context);
    settle(&mut app, &context);
    for model in [BodyType::Steve, BodyType::Alex] {
        let path = dir.path().join(format!("{model:?} test.png"));
        std::fs::write(&path, png(&sample_image(model, false))).unwrap();
        app.skins.import(path.clone(), &context);
        until(&mut app, &context, |app| !app.skins.busy());
        assert_eq!(app.skins.active.as_ref().unwrap().model, model);
        std::fs::remove_file(path).unwrap();
    }
    assert_eq!(app.preferences.skins.entries.len(), 2);
    let selected = app.preferences.skins.selected.clone();
    app.skins.import(dir.path().join("missing.png"), &context);
    until(&mut app, &context, |app| !app.skins.busy());
    assert!(app.skins.error.is_some());
    assert_eq!(app.preferences.skins.selected, selected);
    assert_eq!(app.skins.active.as_ref().unwrap().model, BodyType::Alex);

    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let output = ui_frame(&mut app, &context, 0.1, vec![]);
    let widget = |output: &egui::FullOutput, label: &str| {
        painted_text(output)
            .into_iter()
            .find(|(text, _, _)| text == label)
            .unwrap_or_else(|| panic!("missing widget {label}: {:?}", painted_text(output)))
            .1
            .center()
    };
    // The rail's Settings cell, then the visual section.
    let rail = painted_text(&output)
        .into_iter()
        .find(|(text, _, _)| text == "Settings")
        .unwrap()
        .1
        .center();
    let _ = click_widget(&mut app, &context, rail, 0.5);
    assert_eq!(app.shell.page, shell::Page::Settings);
    let output = ui_frame(&mut app, &context, 0.7, vec![]);
    let _ = click_widget(&mut app, &context, widget(&output, "Visual & Stage"), 1.0);
    assert_eq!(app.settings_section, SettingsSection::Visual);
    let output = ui_frame(&mut app, &context, 1.2, vec![]);
    assert!(
        painted_text(&output)
            .iter()
            .any(|(text, _, _)| text == "Import PNG…")
    );
    let _ = click_widget(
        &mut app,
        &context,
        widget(&output, "Alex test.png (64×64)"),
        2.0,
    );
    let output = ui_frame(&mut app, &context, 2.2, vec![]);
    let _ = click_widget(&mut app, &context, widget(&output, "Steve test"), 3.0);
    until(&mut app, &context, |app| !app.skins.busy());
    assert_eq!(app.skins.active.as_ref().unwrap().model, BodyType::Steve);
    assert!(app.skins.error.is_none());
    let output = ui_frame(&mut app, &context, 3.2, vec![]);
    let (_, meter_label, clip) = painted_text(&output)
        .into_iter()
        .find(|(text, _, _)| text == "Meter bank (side panel)")
        .unwrap_or_else(|| panic!("missing meter switch: {:?}", painted_text(&output)));
    assert!(
        clip.contains_rect(meter_label),
        "the last visual switch must fit at the default window size"
    );
    let _ = widget(&output, "Detected: Steve");
    let _ = click_widget(&mut app, &context, widget(&output, "Alex"), 4.0);
    assert_eq!(app.skins.active.as_ref().unwrap().model, BodyType::Alex);
    app.flush_persistence();
    app.library.shutdown();
    drop(app);

    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    until(&mut app, &context, |app| !app.skins.busy());
    let skin = app.skins.active.as_ref().unwrap();
    assert_eq!(skin.detected, BodyType::Steve);
    assert_eq!(skin.model, BodyType::Alex);
    assert_eq!(app.preferences.skins.entries.len(), 2);
    app.shell.page = shell::Page::Settings;
    app.settings_section = SettingsSection::Visual;
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let output = ui_frame(&mut app, &context, 0.1, vec![]);
    let _ = click_widget(
        &mut app,
        &context,
        widget(&output, "Steve test.png (64×64)"),
        1.0,
    );
    let output = ui_frame(&mut app, &context, 1.2, vec![]);
    let _ = click_widget(&mut app, &context, widget(&output, "Default figure"), 2.0);
    assert!(app.skins.active.is_none());
    assert!(app.preferences.skins.selected.is_none());
    assert_eq!(app.preferences.skins.entries.len(), 2);
}

#[test]
fn avatar_card_and_selector_keep_their_bounds_through_skin_changes() {
    for language in crate::i18n::Language::ALL {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, context) = open(dir.path());
        crate::theme::install(&context);
        settle(&mut app, &context);
        crate::i18n::with_language(language, || {
            check_avatar_layout(&mut app, &context, dir.path());
        });
    }
}

fn check_avatar_layout(app: &mut PlayerApp, context: &egui::Context, dir: &Path) {
    use crate::scene3d::skin::{
        BodyType,
        tests::{png, sample_image},
    };

    let remove = tr::visual_remove();
    let import = tr::visual_import_png();
    let layout = |app: &mut PlayerApp, width: f32, selected: &str, status: &str| {
        let mut frame = context.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 1000.),
                )),
                ..Default::default()
            },
            |ui| app.draw_visual_settings_contents(ui, context),
        );
        frame.textures_delta.clear();
        let text = painted_text(&frame);
        let at = |name: &str| {
            text.iter()
                .find(|(t, ..)| t == name)
                .unwrap_or_else(|| panic!("missing {name}"))
                .1
                .center()
        };
        for name in [selected, status, &remove, &import] {
            at(name);
        }
        // The portrait, the file and the body model, whatever the names in
        // them are. A button that has nothing to do is only its name, which
        // stays where it is.
        let block = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 232.));
        let mut boxes = crate::ui_kit::tests::boxes(&frame, block, 30.);
        boxes.retain(|area| {
            [&remove, &import]
                .iter()
                .all(|name| !area.contains(at(name)))
        });
        assert_eq!(boxes.len(), 2, "{width}: {boxes:?}");
        boxes.extend(crate::ui_kit::tests::boxes(&frame, block, 96.));
        assert_eq!(boxes.len(), 3, "{width}: {boxes:?}");
        // The same name is painted a fraction of a point apart in its frame
        // and without one.
        let names = [&import, &remove].map(|name| (at(name).x / 2.).round());
        (boxes, names)
    };
    let hint = tr::visual_skin_format();
    let loading = tr::visual_loading_skin();
    let widths = [560., 636., 896.];
    let mut selected = tr::visual_default_figure();
    let expected = widths.map(|w| layout(app, w, &selected, &hint));
    let check = |app: &mut PlayerApp, selected: &str, status: &str| {
        assert_eq!(
            widths.map(|w| layout(app, w, selected, status)),
            expected,
            "{:?} {selected} {status}",
            crate::i18n::language()
        );
    };
    let long = "很长的皮肤文件名".repeat(7);
    for (name, model, legacy) in [
        ("s", BodyType::Steve, false),
        (long.as_str(), BodyType::Alex, false),
        ("old", BodyType::Steve, true),
    ] {
        let path = dir.join(format!("{name}.png"));
        std::fs::write(&path, png(&sample_image(model, legacy))).unwrap();
        app.skins.import(path, context);
        check(app, &selected, &loading);
        until(app, context, |a| !a.skins.busy());
        selected = format!("{name}.png (64×{})", if legacy { 32 } else { 64 });
        check(app, &selected, &hint);
    }
    app.skins.import(dir.join("missing.png"), context);
    until(app, context, |a| !a.skins.busy());
    let error = app
        .skins
        .error
        .clone()
        .expect("missing skin reports an error");
    check(app, &selected, &error);
}

#[test]
fn removing_the_selected_skin_keeps_the_original_png_and_restores_the_default() {
    use crate::scene3d::skin::{
        BodyType,
        tests::{png, sample_image},
    };
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    let path = dir.path().join("legacy.png");
    let bytes = png(&sample_image(BodyType::Steve, true));
    std::fs::write(&path, &bytes).unwrap();
    app.skins.import(path.clone(), &context);
    until(&mut app, &context, |app| !app.skins.busy());
    let managed = app.skins.root.join(format!(
        "{}.png",
        app.preferences.skins.selected.as_ref().unwrap()
    ));
    app.shell.page = shell::Page::Settings;
    app.settings_section = SettingsSection::Visual;
    let _ = ui_frame(&mut app, &context, 0., vec![]);
    let output = ui_frame(&mut app, &context, 0.2, vec![]);
    let text = painted_text(&output);
    assert!(text.iter().any(|(text, ..)| text == "legacy.png (64×32)"));
    let remove = text
        .iter()
        .find(|(text, ..)| text == "Remove")
        .unwrap()
        .1
        .center();
    let _ = click_widget(&mut app, &context, remove, 1.);
    assert!(app.skins.active.is_none());
    assert!(app.preferences.skins.selected.is_none());
    assert!(app.preferences.skins.entries.is_empty());
    assert!(!managed.exists());
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    app.flush_persistence();
    app.library.shutdown();
    drop(app);
    let (mut restored, context) = open(dir.path());
    settle(&mut restored, &context);
    assert!(restored.preferences.skins.entries.is_empty());
    assert!(restored.preferences.skins.selected.is_none());
}

#[test]
fn diagnostics_follow_the_interface_language() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    app.shell.enter_stage();
    app.shell.stage_pane = super::super::stage_page::Pane::Diagnostics;
    let mut shown = || {
        let mut frame = context.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1180., 1200.),
                )),
                ..Default::default()
            },
            |ui| app.draw_stage_column(ui, None),
        );
        frame.textures_delta.clear();
        painted_text(&frame)
            .into_iter()
            .map(|(text, ..)| text)
            .collect::<Vec<_>>()
    };
    let has = |texts: &[String], expected: &str| {
        assert!(
            texts.iter().any(|t| t.contains(expected)),
            "{expected}: {texts:?}"
        );
    };
    let english = shown();
    for expected in [
        "Playback diagnostics",
        "Copy report",
        "DECODER",
        "Not connected",
        "OUTPUT",
        "Playback clock",
    ] {
        has(&english, expected);
    }
    crate::i18n::with_language(crate::i18n::Language::SimplifiedChinese, || {
        let chinese = shown();
        for expected in ["播放诊断", "复制报告", "解码", "未连接", "输出", "播放时钟"]
        {
            has(&chinese, expected);
        }
    });
}

#[test]
fn a_saved_skin_missing_from_the_list_is_reported_in_the_current_language() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    app.preferences.skins.selected = Some("gone".into());
    app.restore_skin(&context);
    // The page derives the message from the saved selection, so it is not
    // frozen in the language that was current when the app started.
    assert!(app.skins.error.is_none());
    app.shell.page = shell::Page::Settings;
    app.settings_section = SettingsSection::Visual;
    let shown = |app: &mut PlayerApp, time| {
        let _ = ui_frame(app, &context, time, vec![]);
        painted_text(&ui_frame(app, &context, time + 0.1, vec![]))
            .into_iter()
            .map(|(text, ..)| text)
            .collect::<Vec<_>>()
    };
    let english = shown(&mut app, 0.);
    for expected in [
        "Missing skin",
        "The saved skin is missing from the import list",
    ] {
        assert!(
            english.iter().any(|t| t == expected),
            "{expected}: {english:?}"
        );
    }
    crate::i18n::with_language(crate::i18n::Language::SimplifiedChinese, || {
        let chinese = shown(&mut app, 1.);
        for expected in ["皮肤缺失", "保存的皮肤不在导入列表中"] {
            assert!(
                chinese.iter().any(|t| t == expected),
                "{expected}: {chinese:?}"
            );
        }
    });
}

#[test]
fn meter_unit_switches_lfe_and_object_rows_and_scene_readouts() {
    use super::super::MeterReadout;
    use crate::scene_view::ObjectView;
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    crate::theme::install(&context);
    settle(&mut app, &context);
    app.meter_bank_open = true;
    let key = app.decoder.playback_key();
    // A loud 370 ms followed by a quiet 30 ms distinguishes the actual
    // averaging windows as well as their numeric unit offsets.
    for bin in 0..40 {
        let lfe = measured_lfe(if bin < 37 { 0.5 } else { 0.05 }, 480);
        app.output.scene_view().write_with_lfe(
            key,
            [ObjectView {
                element_id: 7,
                channel_label: Some("Mono"),
                active: true,
                gain: 1.0,
                position: [0.3, 0.4, -0.2],
                energy: lfe.energy,
                ..Default::default()
            }],
            Some(lfe),
            i64::from(bin * 480),
            48_000,
        );
    }
    let frame = app.output.scene_view().read(key).unwrap();
    let start = Instant::now();
    for step in 0..3 {
        app.object_meters
            .advance(&frame, key, 48_000, start + Duration::from_secs(step));
    }
    for (readout, expected) in [
        (MeterReadout::Fast, "26.0"),
        (MeterReadout::Momentary, "7.0"),
    ] {
        app.meter_readout = readout;
        let _ = meter_bank_frame(&mut app, &context, &frame, egui::vec2(1180.0, 760.0), 0.0);
        let output = meter_bank_frame(&mut app, &context, &frame, egui::vec2(1180.0, 760.0), 0.0);
        let text = painted_text(&output);
        for label in ["0", "Mono", readout.unit()] {
            assert!(
                text.iter().any(|(text, ..)| text == label),
                "missing meter label {label}"
            );
        }
        assert_eq!(
            text.iter().filter(|(text, ..)| text == expected).count(),
            2,
            "LFE and object meter must both use {readout:?}"
        );
        assert!(
            !text
                .iter()
                .any(|(text, ..)| text.contains('→') || text == "0: dBFS")
        );
        for visible in [true, false] {
            app.preferences.level_nameplates = visible;
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900.0, 640.0),
                    )),
                    ..Default::default()
                },
                |ui| app.draw_scene(ui, Some(&frame)),
            );
            output.textures_delta.clear();
            assert_eq!(
                painted_text(&output)
                    .iter()
                    .filter(|(text, ..)| text == expected)
                    .count(),
                if visible { 2 } else { 0 },
                "LFE and object nameplates with {readout:?}, visible={visible}"
            );
        }
    }
}

#[test]
fn meter_bank_only_shows_nothing_playing_when_all_channels_are_absent() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    app.meter_bank_open = true;
    let key = app.decoder.playback_key();
    for lfe in [None, Some(measured_lfe(0.5, 480))] {
        app.output
            .scene_view()
            .write_with_lfe(key, [], lfe, 0, 48_000);
        let frame = app.output.scene_view().read(key).unwrap_or_default();
        let output = meter_bank_frame(&mut app, &ctx, &frame, egui::vec2(1180., 760.), 0.);
        let labels = painted_text(&output);
        assert_eq!(
            labels.iter().any(|(s, ..)| *s == tr::bank_nothing()),
            lfe.is_none()
        );
        assert_eq!(labels.iter().any(|(s, ..)| s == "0"), lfe.is_some());
    }
}

fn measured_lfe(level: f32, frames: u32) -> crate::scene_view::LfeView {
    crate::scene_view::LfeView {
        element_id: 99,
        active: true,
        gain: 1.0,
        energy: crate::scene_view::ObjectEnergy {
            sum_squares: f64::from(level).powi(2) * f64::from(frames),
            frames,
            peak: level,
        },
    }
}

fn meter_bank_frame(
    app: &mut PlayerApp,
    context: &egui::Context,
    frame: &crate::scene_view::SceneViewFrame,
    size: egui::Vec2,
    scroll_delta: f32,
) -> egui::FullOutput {
    let mut bank_rect = egui::Rect::NOTHING;
    let mut bank_shapes = Vec::new();
    let mut events = vec![egui::Event::PointerMoved(egui::pos2(
        size.x - 120.0,
        size.y / 2.0,
    ))];
    if scroll_delta != 0.0 {
        events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, scroll_delta),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        });
    }
    let mut output = context.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            focused: true,
            ..Default::default()
        },
        |ui| {
            // Reserve space using the actual panels, including the bottom bar.
            app.draw_stage_column(ui, None);
            bank_rect = ui.available_rect_before_wrap();
            bank_rect.min.x = bank_rect.right() - crate::app::STAGE_BANK_WIDTH;
            let start = context.graphics(|layers| layers.get(ui.layer_id()).unwrap().next_idx().0);
            app.draw_meter_bank(ui, Some(frame));
            bank_shapes = context.graphics(|layers| {
                layers
                    .get(ui.layer_id())
                    .unwrap()
                    .all_entries()
                    .skip(start)
                    .cloned()
                    .collect()
            });
        },
    );
    output.textures_delta.clear();
    output.shapes = bank_shapes;
    // Check all visible paint, including separators drawn on the parent layer.
    for clipped in &output.shapes {
        let visible = clipped
            .shape
            .visual_bounding_rect()
            .intersect(clipped.clip_rect);
        if visible.is_positive() {
            assert!(
                bank_rect.expand(0.5).contains_rect(visible),
                "meter bank paints {visible:?} outside {bank_rect:?}"
            );
        }
    }
    output
}

#[test]
fn every_meter_row_fits_inside_the_bank_and_reads_out_what_it_measured() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    crate::theme::install(&context);
    settle(&mut app, &context);
    app.meter_bank_open = true;

    // Include the quiet levels seen in object mixes and a three-digit dB
    // value below the visual scale, alongside a clip and digital silence.
    let key = app.decoder.playback_key();
    let bin = crate::scene_view::loudness_bin_frames(48_000);
    let objects: Vec<_> = (0..crate::scene_view::MAX_VIEW_OBJECTS)
        .map(|slot| {
            let mean_square = match slot {
                0 => 1.0,
                1 => 0.063_095_734,
                2 => 10_f64.powf(-4.2),
                3 => 1.0 / f64::from(bin),
                4 => 1e-12,
                _ => 0.0,
            };
            crate::scene_view::ObjectView {
                element_id: u64::try_from(slot).unwrap() + 1,
                active: true,
                gain: 1.0,
                energy: crate::scene_view::ObjectEnergy {
                    sum_squares: mean_square * f64::from(bin),
                    frames: bin,
                    peak: match slot {
                        0 | 3 => 1.0,
                        1 => 0.3,
                        2 => 0.035,
                        4 => 1e-6,
                        _ => 0.0,
                    },
                },
                ..Default::default()
            }
        })
        .collect();
    app.output
        .scene_view()
        .write_with_lfe(key, objects, Some(measured_lfe(0.25, bin)), 0, 48_000);
    let frame = app
        .output
        .scene_view()
        .read(key)
        .expect("the mirror was just written");
    // Several long steps, so the ballistics have arrived rather than started.
    let start = Instant::now();
    for step in 0..6 {
        app.object_meters
            .advance(&frame, key, 48_000, start + Duration::from_secs(step));
    }

    for size in [egui::vec2(1180.0, 760.0), egui::vec2(920.0, 620.0)] {
        // Scroll to the start after resizing, allowing the scroll state to settle.
        let mut output = egui::FullOutput::default();
        for _ in 0..8 {
            output = meter_bank_frame(&mut app, &context, &frame, size, 1000.0);
        }
        let text = painted_text(&output);
        for number in 0..=crate::scene_view::MAX_VIEW_OBJECTS {
            let number = number.to_string();
            assert!(
                text.iter().any(|(value, ..)| *value == number),
                "no row {number}"
            );
        }
        for expected in ["0.0", "12.0", "42.0", "120.0", "∞"] {
            assert!(
                text.iter().any(|(value, ..)| value == expected),
                "no readout {expected}"
            );
        }
        // Even clipped rows must keep their readouts within the column width.
        for (value, bounds, _) in text.iter().filter(|(value, ..)| !value.trim().is_empty()) {
            assert!(
                bounds.left() >= size.x - crate::app::STAGE_BANK_WIDTH - 1.0
                    && bounds.right() <= size.x + 1.0,
                "{value:?} painted at {bounds:?}, outside the bank"
            );
        }
        let header = text
            .iter()
            .find(|(value, ..)| value == "Meter bank")
            .unwrap()
            .1;
        for _ in 0..8 {
            output = meter_bank_frame(&mut app, &context, &frame, size, -1000.0);
        }
        let scrolled = painted_text(&output);
        assert!(
            scrolled
                .iter()
                .any(|(value, bounds, clip)| value == "20" && clip.contains_rect(*bounds)),
            "the last row cannot be reached at {size:?}"
        );
        assert_eq!(
            scrolled
                .iter()
                .find(|(value, ..)| value == "Meter bank")
                .unwrap()
                .1,
            header,
            "scrolling the rows moved the bank header"
        );
    }
}

#[test]
fn retry_keeps_the_error_until_pending_preferences_are_actually_saved() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    let path = dir.path().join("settings.json");
    let original = std::fs::read(&path).unwrap();
    // Simulate a damaged primary during a running session, without a recovery backup.
    std::fs::write(&path, b"broken").unwrap();
    let backup = dir.path().join("settings.json.bak");
    if backup.exists() {
        std::fs::remove_file(backup).unwrap();
    }
    app.volume = 0.23;
    app.flush_persistence();
    until(&mut app, &context, |app| {
        !app.library.busy() && app.library.error.is_some()
    });
    app.library.retry();
    assert!(
        app.library.error.is_some(),
        "requesting retry is not a successful save"
    );
    until(&mut app, &context, |app| !app.library.busy());
    assert!(app.library.error.is_some());
    assert_eq!(std::fs::read(&path).unwrap(), b"broken");
    std::fs::write(&path, original).unwrap();
    app.library.retry();
    settle(&mut app, &context);
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert!((saved["preferences"]["volume"].as_f64().unwrap() - 0.23).abs() < 1e-6);
}

#[test]
fn media_error_updates_reuse_list_snapshots_and_are_persisted() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    let id = app.library.desired_browse.unwrap();
    app.library
        .mutate(Mutation::Add(id, vec![dir.path().join("missing.ac4")]));
    settle(&mut app, &context);
    let before = app.library.browse.clone().unwrap();
    let media = before.entries[0].media;
    app.library
        .mutate(Mutation::MediaError(media, Some("File missing".into())));
    settle(&mut app, &context);
    assert!(Arc::ptr_eq(&before, app.library.browse.as_ref().unwrap()));
    assert_eq!(
        app.library.media_errors[&media].as_deref(),
        Some("File missing")
    );
    app.library.mutate(Mutation::Rename(id, "Renamed".into()));
    settle(&mut app, &context);
    assert!(app.library.media_errors.is_empty());
    assert_eq!(
        app.library.browse.as_ref().unwrap().entries[0]
            .error
            .as_deref(),
        Some("File missing")
    );
    app.library.mutate(Mutation::MediaError(media, None));
    settle(&mut app, &context);
    assert!(app.library.media_errors[&media].is_none());
}

#[cfg(macinrender_output)]
#[test]
#[ignore = "requires MACINDECODE_AC4_TEST_MEDIA; silent native playback and app restart"]
fn real_playback_browse_pause_and_restart_restore_the_output_position() {
    let media = std::env::var_os("MACINDECODE_AC4_TEST_MEDIA").expect("real media fixture");
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    let mut settings = app.output.settings().clone();
    settings.null_output = true;
    settings.mode = crate::backend::SpatialBackendKind::SafBinaural;
    settings.head_source = crate::head_tracking::HeadSource::Off;
    app.output.install_settings(settings);
    let a = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(a, vec![media.into()]));
    settle(&mut app, &context);
    let entry = app.library.browse.as_ref().unwrap().entries[0].id;
    app.play_browsed_entry(entry);
    until(&mut app, &context, |app| {
        app.output.snapshot().playhead_frames() > 12_000
    });
    let request = app.decoder.request_id();
    app.library
        .mutate(Mutation::Create("Browse while playing".into()));
    settle(&mut app, &context);
    assert_eq!(app.decoder.request_id(), request);
    assert!(app.output.snapshot().is_playing());
    app.playback_intent = false;
    app.output.pause();
    app.tick(&context, false);
    app.flush_persistence();
    let frame = app.checkpoint.frame;
    assert!(frame > 0);
    app.library.shutdown();
    drop(app);
    let (mut restored, context) = open(dir.path());
    // Install a silent test endpoint before permitting decoder/output work.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !restored.library.ready {
        restored.poll_library(&context);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(restored.checkpoint.frame, frame);
    let mut settings = restored.output.settings().clone();
    settings.null_output = true;
    restored.output.install_settings(settings);
    until(&mut restored, &context, |app| {
        app.resume.is_none() && app.output.snapshot().phase() == crate::backend::OutputPhase::Paused
    });
    assert!(!restored.playback_intent);
    assert_eq!(restored.cursor.as_ref().unwrap().entry.id, entry);
    assert_eq!(restored.output.snapshot().playhead_frames(), frame);
}

fn settle_file_catalogs(app: &mut PlayerApp, context: &egui::Context) {
    // The managed folders are driven from `logic`, which no harness pass
    // reaches, so turn that one crank explicitly.
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.tick(context, false);
        app.poll_file_catalogs(context);
        if app.hptf.started && app.sofa.started && !app.hptf.busy() && !app.sofa.busy() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the profile folder never settled"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(macinrender_output)]
#[test]
fn missing_catalog_rows_can_be_forgotten_individually_or_together_across_restarts() {
    use crate::backend::SpatialBackendKind;

    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    let hptf = app.hptf.root.clone();
    let sofa = app.sofa.root.clone();
    for name in ["a.txt", "b.txt", "c.txt", "live.txt"] {
        std::fs::write(hptf.join(name), "Preamp: -2 dB\n").unwrap();
    }
    std::fs::write(sofa.join("old.sofa"), b"catalog fixture").unwrap();
    settle_file_catalogs(&mut app, &context);
    for name in ["a.txt", "b.txt", "c.txt"] {
        std::fs::remove_file(hptf.join(name)).unwrap();
    }
    std::fs::remove_file(sofa.join("old.sofa")).unwrap();
    app.hptf.refresh(Vec::new(), &context);
    app.sofa.refresh(Vec::new(), &context);
    settle_file_catalogs(&mut app, &context);

    let mut settings = app.output.settings().clone();
    settings.mode = SpatialBackendKind::SafBinaural;
    settings.headphones.shared.profile = hptf.join("a.txt").to_str().unwrap().to_owned();
    settings.headphones.pair.left = hptf.join("b.txt").to_str().unwrap().to_owned();
    app.output.install_settings(settings.clone());
    app.shell.page = shell::Page::Settings;
    app.settings_section = SettingsSection::Headphones;
    let click = |app: &mut PlayerApp, context: &egui::Context, label: &str, time| {
        let _ = ui_frame(app, context, time, vec![]);
        let page = ui_frame(app, context, time + 0.1, vec![]);
        let pos = painted_text(&page)
            .into_iter()
            .find(|(text, rect, clip)| text == label && clip.contains(rect.center()))
            .unwrap_or_else(|| panic!("missing control: {label}"))
            .1
            .center();
        click_widget(app, context, pos, time + 0.2);
    };

    click(&mut app, &context, "Forget", 0.0);
    let paths: Vec<_> = app
        .hptf
        .files
        .iter()
        .map(|entry| entry.path.as_path())
        .collect();
    assert_eq!(paths, ["b.txt", "c.txt", "live.txt"].map(Path::new));
    click(&mut app, &context, "Clear missing (2)", 1.0);
    assert_eq!(app.hptf.files.len(), 1);
    assert_eq!(app.hptf.notice, crate::file_catalog::Notice::Count(1));
    assert_eq!(
        super::super::catalog_notice(&app.hptf),
        "1 AutoEq profile entry"
    );
    assert!(app.sofa.files[0].is_missing());
    assert_eq!(app.output.settings(), &settings);
    app.flush_persistence();
    app.library.shutdown();
    drop(app);

    let (mut app, context) = open(dir.path());
    settle_file_catalogs(&mut app, &context);
    assert_eq!(app.hptf.files.len(), 1);
    assert_eq!(app.hptf.files[0].path, Path::new("live.txt"));
    assert_eq!(
        std::fs::read(hptf.join("live.txt")).unwrap(),
        b"Preamp: -2 dB\n"
    );
    assert_eq!(app.output.settings().headphones, settings.headphones);
    assert!(app.sofa.files[0].is_missing());
    app.shell.page = shell::Page::Settings;
    app.settings_section = SettingsSection::SafHrtf;
    click(&mut app, &context, "Clear missing (1)", 0.0);
    assert!(app.sofa.files.is_empty());
    std::fs::write(hptf.join("a.txt"), "Preamp: -3 dB\n").unwrap();
    app.hptf.refresh(Vec::new(), &context);
    settle_file_catalogs(&mut app, &context);
    assert!(
        app.hptf
            .files
            .iter()
            .any(|entry| entry.path == Path::new("a.txt") && entry.selectable())
    );
}

/// Saving a tuned profile has one invariant worth a test: selecting the new
/// file and putting the knobs back are *one* settings change. Split them and a
/// frame of the new profile — which already has the adjustment in its bands —
/// runs with the knobs still up, applying it twice.
#[test]
fn saving_a_tuned_profile_selects_it_and_puts_the_knobs_back() {
    use crate::hptf_profile::{Adjustment, Profile};
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    settle_file_catalogs(&mut app, &context);

    let adjustment = Adjustment {
        bass_db: 2.5,
        tilt_db_per_octave: -1.0,
    };
    let mut settings = app.output.settings().clone();
    settings.headphones.shared.tuning.bass_db = 2.5;
    settings.headphones.shared.tuning.tilt_db = -1.0;
    app.change_output_settings(settings, &context);
    // Without this the assertions below would pass on a test that never turned
    // a knob in the first place.
    assert!((app.output.settings().headphones.shared.tuning.bass_db - 2.5).abs() < f32::EPSILON);

    // Staged the way the Save button stages it: the adjustment already in the
    // bands, under the name the folder will keep.
    let tuned = Profile::parse("Preamp: -1 dB\nFilter 1: ON PK Fc 1000 Hz Gain 2 dB Q 1\n")
        .unwrap()
        .with(adjustment)
        .unwrap();
    let name = "Tuned (bass +2.5 dB, tilt -1.00 dB per octave).txt";
    let staging = tempfile::tempdir().unwrap();
    let file = staging.path().join(name);
    std::fs::write(&file, tuned.to_parametric_eq()).unwrap();
    app.hptf_saving = Some(staging);
    app.hptf.refresh(vec![file], &context);
    settle_file_catalogs(&mut app, &context);

    let settings = app.output.settings().clone();
    assert!(
        settings.headphones.shared.profile.ends_with(name),
        "{}",
        settings.headphones.shared.profile
    );
    assert!(
        settings.headphones.shared.tuning.bass_db == 0.0
            && settings.headphones.shared.tuning.tilt_db == 0.0
    );
    assert!(
        app.hptf_saving.is_none(),
        "the staging copy is released once the import has read it"
    );

    // What landed in hptf/ is the cascade that was staged, and it carries the
    // file's one band plus the adjustment's four.
    let landed =
        Profile::parse(&std::fs::read_to_string(&settings.headphones.shared.profile).unwrap())
            .unwrap();
    assert_eq!(tuned.disagreement(&landed), None);
    assert_eq!(
        landed.bands(),
        1 + u32::try_from(adjustment.bands().len()).unwrap()
    );

    app.flush_persistence();
    app.library.shutdown();
}

/// With separate ears a save writes the profile each ear is running, and each
/// lands on its own ear in the same settings change that puts the knobs back.
#[test]
fn saving_with_separate_ears_writes_one_profile_per_ear() {
    use crate::hptf_profile::{Adjustment, Profile};
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    settle_file_catalogs(&mut app, &context);

    let write = |name: &str, text: &str| {
        let path = app.hptf.root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path.to_str().unwrap().to_owned()
    };
    let left_text = "Preamp: -1 dB\nFilter 1: ON PK Fc 1000 Hz Gain 2 dB Q 1\n";
    let right_text = "Preamp: -2 dB\n";
    let left = write("left/EQ.txt", left_text);
    let right = write("right/eq.txt", right_text);
    let adjustment = Adjustment {
        bass_db: 2.5,
        tilt_db_per_octave: 0.0,
    };
    let mut settings = app.output.settings().clone();
    settings.headphones.pair.left.clone_from(&left);
    settings.headphones.separate_ears = true;
    settings.headphones.pair.right.clone_from(&right);
    settings.headphones.pair.tuning.bass_db = 2.5;
    app.change_output_settings(settings.clone(), &context);
    crate::app::hptf_curve(&mut app.hptf_drawing, Some(&left), 48_000, adjustment);
    crate::app::hptf_curve(
        &mut app.hptf_drawing_right,
        Some(&right),
        48_000,
        adjustment,
    );

    let staged = app.stage_tuned_hptf(&settings, adjustment).unwrap();
    assert_eq!(staged.files.len(), 2);
    assert_ne!(staged.files[0].parent(), staged.files[1].parent());
    app.hptf_saving = Some(staged.directory);
    app.hptf_targets = staged.targets;
    app.hptf.refresh(staged.files, &context);
    settle_file_catalogs(&mut app, &context);

    let saved = app.output.settings().clone();
    assert!(saved.headphones.separate_ears);
    let [left_saved, right_saved] = saved.headphones.ears();
    assert!(
        left_saved.ends_with("EQ (bass +2.5 dB).txt"),
        "{left_saved}"
    );
    assert!(
        Path::new(right_saved)
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("eq (bass +2.5 dB)"),
        "{right_saved}"
    );
    assert!(
        saved.headphones.pair.tuning.bass_db == 0.0 && saved.headphones.pair.tuning.tilt_db == 0.0
    );
    assert!(app.hptf_targets.is_empty() && app.hptf_saving.is_none());
    for (landed, text) in [(left_saved, left_text), (right_saved, right_text)] {
        let expected = Profile::parse(text).unwrap().with(adjustment).unwrap();
        let landed = Profile::parse(&std::fs::read_to_string(landed).unwrap()).unwrap();
        assert_eq!(expected.disagreement(&landed), None);
    }

    // One file on both ears is saved once, for both.
    let mut settings = saved;
    settings.headphones.pair.left.clone_from(&left);
    settings.headphones.pair.right.clone_from(&left);
    settings.headphones.pair.tuning.bass_db = 1.0;
    app.change_output_settings(settings.clone(), &context);
    let adjustment = Adjustment {
        bass_db: 1.0,
        tilt_db_per_octave: 0.0,
    };
    crate::app::hptf_curve(&mut app.hptf_drawing, Some(&left), 48_000, adjustment);
    let staged = app.stage_tuned_hptf(&settings, adjustment).unwrap();
    assert_eq!(staged.files.len(), 1);
    app.hptf_saving = Some(staged.directory);
    app.hptf_targets = staged.targets;
    app.hptf.refresh(staged.files, &context);
    settle_file_catalogs(&mut app, &context);
    let saved = app.output.settings();
    assert!(
        saved
            .headphones
            .pair
            .left
            .ends_with("EQ (bass +1.0 dB).txt"),
        "{}",
        saved.headphones.pair.left
    );
    assert_eq!(saved.headphones.pair.right, saved.headphones.pair.left);

    app.flush_persistence();
    app.library.shutdown();
}

#[test]
fn failed_profile_save_releases_staging_and_preserves_later_import_adjustments() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    settle_file_catalogs(&mut app, &context);

    let current = dir.path().join("current.txt");
    std::fs::write(&current, "Preamp: -2 dB\n").unwrap();
    let mut original = app.output.settings().clone();
    original.headphones.shared.profile = current.to_str().unwrap().to_owned();
    original.headphones.shared.tuning.bass_db = 2.5;
    original.headphones.shared.tuning.tilt_db = -1.0;
    app.change_output_settings(original.clone(), &context);
    assert_eq!(app.output.settings(), &original);

    // Fail the import deterministically, without relying on permissions or
    // available disk space: this isolated destination is no longer a folder.
    std::fs::remove_dir(&app.hptf.root).unwrap();
    std::fs::write(&app.hptf.root, b"not a directory").unwrap();
    let staging = tempfile::tempdir().unwrap();
    let staged_path = staging.path().to_path_buf();
    let saved = staged_path.join("saved.txt");
    std::fs::write(&saved, "Preamp: -3 dB\n").unwrap();
    app.hptf_saving = Some(staging);
    app.hptf.refresh(vec![saved], &context);
    settle_file_catalogs(&mut app, &context);

    assert!(
        matches!(&app.hptf.notice, crate::file_catalog::Notice::Error(e) if e.contains("regular")),
        "{:?}",
        app.hptf.notice
    );
    assert!(app.hptf_saving.is_none());
    assert!(
        !staged_path.exists(),
        "failed saves must release their staging copy"
    );
    assert_eq!(app.output.settings(), &original);

    // Recover the folder, then import an ordinary profile through the same
    // path as the file picker. Its selection must preserve both adjustments.
    std::fs::remove_file(&app.hptf.root).unwrap();
    std::fs::create_dir(&app.hptf.root).unwrap();
    let plain = dir.path().join("ordinary-import.txt");
    std::fs::write(&plain, "Preamp: -1 dB\n").unwrap();
    app.hptf.refresh(vec![plain], &context);
    settle_file_catalogs(&mut app, &context);

    let imported = app.hptf.root.join("ordinary-import.txt");
    assert!(imported.is_file());
    let mut expected = original;
    expected.headphones.shared.profile = imported.to_str().unwrap().to_owned();
    assert_eq!(app.output.settings(), &expected);
    app.flush_persistence();
    app.library.shutdown();
}

#[cfg(macinrender_output)]
#[test]
fn volume_leveling_switch_shares_one_persisted_setting_without_changing_master_volume() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    assert_eq!(
        app.preferences.volume_leveling,
        crate::preferences::LevelingMode::Off
    );
    app.volume = 0.63;
    app.muted = true;
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let before = ui_frame(&mut app, &ctx, 0.1, vec![]);
    // The playback bar's leveling cell names the mode and offers the others.
    let (_, cell, clip) = painted_text(&before)
        .into_iter()
        .find(|(s, _, _)| s == "Off")
        .unwrap();
    assert!(clip.contains_rect(cell));
    click_widget(&mut app, &ctx, cell.center(), 0.15);
    let menu = ui_frame(&mut app, &ctx, 0.20, vec![]);
    let (_, bounds, _) = painted_text(&menu)
        .into_iter()
        .rev()
        .find(|(s, _, _)| s == "Fast")
        .unwrap();
    click_widget(&mut app, &ctx, bounds.center(), 0.25);
    assert_eq!(
        app.preferences.volume_leveling,
        crate::preferences::LevelingMode::Fast
    );
    assert!(app.muted && (app.volume - 0.63).abs() < f32::EPSILON);
    app.shell.page = shell::Page::Settings;
    app.settings_section = SettingsSection::Output;
    // The compact output table stays readable in a narrow settings pane.
    app.shell.settings_size = egui::vec2(720., 640.);
    let _ = ui_frame(&mut app, &ctx, 0.5, vec![]);
    let scroll = scroll_at(
        app.shell.settings_size.to_pos2() * 0.5,
        -app.shell.settings_size.y * 0.5,
    );
    let _ = ui_frame(&mut app, &ctx, 0.6, scroll);
    let settings = ui_frame(&mut app, &ctx, 0.8, vec![]);
    let labels = painted_text(&settings);
    for expected in ["Loudness normalization", "Ready to measure the next track"] {
        assert!(
            labels
                .iter()
                .any(|(text, bounds, clip)| text == expected && clip.contains_rect(*bounds)),
            "missing or clipped after scrolling: {expected}"
        );
    }
    app.flush_persistence();
    app.library.shutdown();
    drop(app);
    let (mut loaded, ctx) = open(dir.path());
    settle(&mut loaded, &ctx);
    assert_eq!(
        loaded.preferences.volume_leveling,
        crate::preferences::LevelingMode::Fast
    );
    assert!(loaded.muted);
    assert!((loaded.volume - 0.63).abs() < f32::EPSILON);
}

#[cfg(all(macinrender_output, feature = "openjoc"))]
#[test]
fn volume_leveling_prepares_the_first_block_and_bypasses_without_a_seek() {
    use crate::backend::SpatialBackendKind;
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let path = dir.path().join("tones.ec3");
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/openjoc/48000-6ch.ec3"),
    )
    .unwrap();
    std::fs::write(&path, bytes.repeat(4)).unwrap();
    let list = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(list, vec![path]));
    settle(&mut app, &ctx);
    let entry = app.library.browse.as_ref().unwrap().entries[0].id;
    let mut settings = app.output.settings().clone();
    settings.mode = SpatialBackendKind::SystemSpatial;
    settings.null_output = true;
    app.output.install_settings(settings);
    app.preferences.volume_leveling = crate::preferences::LevelingMode::Wait;
    app.play_browsed_entry(entry);
    app.playback_intent = false;
    until(&mut app, &ctx, |a| a.leveling.waiting);
    let request = app.decoder.request_id();
    let epoch = app.decoder.playback_epoch();
    assert!(!app.output.is_configured_for_playback(request, epoch));
    until(&mut app, &ctx, |a| {
        a.output.is_configured_for_playback(request, epoch)
    });
    let reader = app.leveling.reader(app.decoder.scene_reader());
    let first = reader.track_gain();
    assert!(first > 1.0, "{}", app.leveling.status(None));
    assert_eq!(
        app.decoder.scene_reader().track_gain().to_bits(),
        1f32.to_bits()
    );
    app.preferences.volume_leveling = crate::preferences::LevelingMode::Off;
    app.tick(&ctx, false);
    assert_eq!(reader.track_gain().to_bits(), 1f32.to_bits());
    app.preferences.volume_leveling = crate::preferences::LevelingMode::Wait;
    until(&mut app, &ctx, |a| {
        a.leveling.status(None).contains("Saved result")
    });
    assert_eq!(reader.track_gain().to_bits(), first.to_bits());
    assert_eq!(
        (request, epoch),
        (app.decoder.request_id(), app.decoder.playback_epoch())
    );
    assert_eq!(app.output.snapshot().playhead_frames(), 0);
}

#[cfg(all(macinrender_output, feature = "openjoc"))]
#[test]
fn leveling_fast_releases_wait_before_eos_and_reuses_gain_on_replay() {
    use crate::preferences::LevelingMode;
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let path = dir.path().join("fast.ec3");
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/openjoc/48000-6ch.ec3"),
    )
    .unwrap();
    std::fs::write(&path, bytes.repeat(40)).unwrap();
    let id = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(id, vec![path]));
    settle(&mut app, &ctx);
    let entry = app.library.browse.as_ref().unwrap().entries[0].id;
    let mut settings = app.output.settings().clone();
    settings.mode = crate::backend::SpatialBackendKind::SystemSpatial;
    settings.null_output = true;
    app.output.install_settings(settings);
    app.preferences.volume_leveling = LevelingMode::Wait;
    app.play_browsed_entry(entry);
    app.playback_intent = false;
    until(&mut app, &ctx, |a| a.leveling.waiting);
    let request = app.decoder.request_id();
    app.preferences.volume_leveling = LevelingMode::Fast;
    until(&mut app, &ctx, |a| !a.leveling.waiting);
    assert_eq!(request, app.decoder.request_id());
    let reader = app.leveling.reader(app.decoder.scene_reader());
    assert_eq!(reader.track_gain().to_bits(), 1f32.to_bits());
    assert!(app.leveling.status(None).starts_with("Measuring"));
    until(&mut app, &ctx, |_| reader.track_gain() > 1.);
    let measured = reader.track_gain();
    app.play_browsed_entry(entry);
    app.playback_intent = false;
    until(&mut app, &ctx, |a| {
        a.output
            .is_configured_for_playback(a.decoder.request_id(), a.decoder.playback_epoch())
    });
    assert_eq!(
        app.leveling
            .reader(app.decoder.scene_reader())
            .track_gain()
            .to_bits(),
        measured.to_bits()
    );
    assert!(app.leveling.status(None).contains("Saved result"));
}

#[test]
fn previewing_a_shuffle_draw_does_not_consume_it_or_write_history() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let id = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(
        id,
        (0..5)
            .map(|i| dir.path().join(format!("{i}.ac4")))
            .collect(),
    ));
    app.library
        .mutate(Mutation::Mode(id, PlaybackMode::Shuffle));
    settle(&mut app, &ctx);
    let list = app.library.browse.as_ref().unwrap().clone();
    let entry = list.entries[0].clone();
    app.cursor = Some(PlaybackCursor::new(id, entry.clone()));
    app.library.playing = Some(list);
    let original = app.shuffle_state;
    let preview = app.shuffle_choice().unwrap();
    assert_eq!(app.shuffle_choice(), Some(preview));
    assert_eq!(app.shuffle_state, original);
    assert!(app.shuffle_history.is_empty());
    assert_eq!(
        app.neighbor_entry(PlaylistStep::Next).unwrap().1.id,
        preview.0
    );
    assert_eq!(app.shuffle_state, preview.1);
    assert_eq!(app.shuffle_history, vec![entry.id]);
}

#[cfg(all(macinrender_output, feature = "openjoc"))]
mod batch_leveling;

#[cfg(macinrender_output)]
#[test]
#[ignore = "requires MACINDECODE_AC4_TEST_MEDIA at 44.1 kHz, uses timed null output"]
fn room_resamples_a_real_track_and_seeks_on_the_source_clock() {
    let media = std::env::var_os("MACINDECODE_AC4_TEST_MEDIA").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let mut settings = app.output.settings().clone();
    settings.null_output = true;
    settings.head_source = crate::head_tracking::HeadSource::Off;
    settings.mode = crate::backend::SpatialBackendKind::SafBinaural;
    settings.binaural_renderer = crate::backend::BinauralRenderer::Room;
    app.output.install_settings(settings);
    let id = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(id, vec![media.into()]));
    settle(&mut app, &ctx);
    app.play_browsed_entry(app.library.browse.as_ref().unwrap().entries[0].id);
    until(&mut app, &ctx, |a| {
        a.output.snapshot().playhead_frames() >= 22_050
    });
    let metrics = app.decoder.snapshot().metrics().unwrap();
    assert_eq!(metrics.sample_rate(), 44_100);
    let duration = metrics.duration_frames().unwrap();
    let target = duration - 44_101;
    app.seek_for_endpoint_switch(target).unwrap();
    until(&mut app, &ctx, |a| {
        a.output.snapshot().playhead_frames() > target + 11_025
    });
    until(&mut app, &ctx, |a| {
        a.output.snapshot().phase() == crate::backend::OutputPhase::Ended
    });
    let status = app.output.snapshot();
    println!(
        "44.1 kHz Room seek to {target}, presented {duration} source frames, {} underruns",
        status.underruns()
    );
    assert_eq!(status.playhead_frames(), duration);
    assert_eq!(status.underruns(), 0);
}

#[cfg(macinrender_output)]
#[test]
#[ignore = "silent playback, MACINDECODE_LYRIC_TEST_MEDIA with embedded lyrics and cover"]
fn lyrics_follow_playback_across_browsing_seek_reload_and_demo() {
    let media = PathBuf::from(std::env::var_os("MACINDECODE_LYRIC_TEST_MEDIA").unwrap());
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let mut settings = app.output.settings().clone();
    crate::backend::TEST_SOFA.clone_into(&mut settings.sofa);
    settings.null_output = true;
    settings.mode = crate::backend::SpatialBackendKind::SafBinaural;
    settings.head_source = crate::head_tracking::HeadSource::Off;
    app.output.install_settings(settings);
    let id = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(id, vec![media.clone()]));
    settle(&mut app, &ctx);
    let song = app.library.browse.as_ref().unwrap().entries[0].id;
    app.play_browsed_entry(song);
    until(&mut app, &ctx, |a| {
        a.output.snapshot().playhead_frames() > 12_000 && a.lyrics.load.get().is_some()
    });
    let original = app.lyrics.load.get().unwrap().clone();
    assert!(original.art.is_some() && original.lyrics.as_ref().unwrap().timed);
    let rate = app.decoder.snapshot().metrics().unwrap().sample_rate();
    app.library
        .mutate(Mutation::Create("Browse another list".into()));
    settle(&mut app, &ctx);
    assert!(Arc::ptr_eq(
        &original,
        &app.playback_lyrics(&ctx, 1.8).unwrap().assets
    ));
    app.playback_intent = false;
    app.output.pause();
    until(&mut app, &ctx, |a| {
        a.output.snapshot().phase() == crate::backend::OutputPhase::Paused
    });
    let paused = app.playback_lyrics(&ctx, 1.8).unwrap().ms;
    app.tick(&ctx, false);
    assert_eq!(paused, app.playback_lyrics(&ctx, 1.8).unwrap().ms);
    let manual = dir.path().join("manual.lrc");
    std::fs::write(&manual, "[00:00]start\n[00:05]new[00:06]line[00:08]").unwrap();
    app.preferences.lyrics.update(crate::lyrics::Link {
        song: media,
        file: manual,
        offset: 250,
    });
    let export_copy = app.lyrics.load.clone();
    app.lyrics.load = crate::lyrics::Loader::default();
    until(&mut app, &ctx, |a| a.lyrics.load.get().is_some());
    assert!(Arc::ptr_eq(&original, export_copy.get().unwrap()));
    let target = 5 * u64::from(rate);
    app.seek_to_frame(target, rate);
    until(&mut app, &ctx, |a| {
        a.output.snapshot().playhead_frames() == target
            && a.output.snapshot().phase() == crate::backend::OutputPhase::Paused
    });
    let after = app.playback_lyrics(&ctx, 1.8).unwrap();
    assert_eq!(after.ms, 5250);
    assert_eq!(after.assets.lyrics.as_ref().unwrap().at(after.ms), Some(1));

    // A click on the 5 s cue must subtract this song's +250 ms adjustment.
    app.preferences.lyrics.style.mode = crate::lyrics::Mode::Page;
    app.preferences.lyrics.switch_ms = 0;
    let mut layer = app.playback_lyrics(&ctx, 1.8).unwrap();
    let canvas = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 500.));
    let row = layer.rows.iter().find(|r| r.active).unwrap();
    let pos = canvas.left_top() + row.area.center().to_vec2() * canvas.size();
    let press = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    for events in [
        vec![egui::Event::PointerMoved(pos)],
        vec![press(true)],
        vec![press(false)],
    ] {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(canvas),
                events,
                ..Default::default()
            },
            |ui| {
                let r = ui.interact(
                    canvas,
                    ui.id().with("lyrics"),
                    egui::Sense::click_and_drag(),
                );
                app.interact_lyrics(ui, &r, canvas, &mut layer);
            },
        );
        output.textures_delta.clear();
    }
    let clicked = (u64::from(rate) * 4750).div_ceil(1000);
    until(&mut app, &ctx, |a| {
        a.output.snapshot().playhead_frames() == clicked
            && a.output.snapshot().phase() == crate::backend::OutputPhase::Paused
    });
    app.activate_demo(true);
    assert!(app.playback_lyrics(&ctx, 1.8).is_none());
    app.activate_demo(false);
    assert!(Arc::ptr_eq(&original, export_copy.get().unwrap()));
}

fn load_display_track(directory: &Path, lyrics: bool) -> (PlayerApp, egui::Context) {
    load_track(directory, lyrics, [12, 8])
}

fn load_track(
    directory: &Path,
    lyrics: bool,
    [width, height]: [u32; 2],
) -> (PlayerApp, egui::Context) {
    let (mut app, ctx) = open(directory);
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    let path = directory.join("header.ac4");
    std::fs::write(&path, [0xac, 0x40, 0]).unwrap();
    if lyrics {
        std::fs::write(path.with_extension("lrc"), "[00:00]line").unwrap();
    } else {
        image::DynamicImage::new_rgb8(width, height)
            .save(directory.join("cover.png"))
            .unwrap();
    }
    let id = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(id, vec![path]));
    settle(&mut app, &ctx);
    let entry = app.library.browse.as_ref().unwrap().entries[0].clone();
    app.cursor = Some(PlaybackCursor::new(id, entry));
    app.shell.page = shell::Page::Stage;
    app.sync_lyrics(&ctx);
    let deadline = Instant::now() + Duration::from_secs(4);
    while app.lyrics.load.pending() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    (app, ctx)
}

#[test]
fn docked_cover_can_be_enlarged_and_hidden() {
    let directory = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(directory.path(), false);
    app.preferences.lyrics.switch_ms = 0;
    let cover = |frame: &egui::FullOutput| {
        frame.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default() => {
                Some(mesh.calc_bounds())
            }
            _ => None,
        })
    };
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let rect = cover(&frame).unwrap();
    assert!(rect.width() > rect.height());
    click_widget(&mut app, &ctx, rect.center(), 0.2);
    let _ = ui_frame(&mut app, &ctx, 0.4, vec![]);
    assert!(ctx.memory(|m| m.top_modal_layer().is_some()));
    click_widget(&mut app, &ctx, ctx.content_rect().center(), 0.6);
    let _ = ui_frame(&mut app, &ctx, 0.9, vec![]);
    assert!(ctx.memory(|m| m.top_modal_layer().is_none()));
    app.preferences.lyrics.style.cover = false;
    assert!(app.docked_cover(&ctx, egui::vec2(297., 297.)).is_none());
    assert!(cover(&ui_frame(&mut app, &ctx, 1.0, vec![])).is_none());
}

#[cfg(macinrender_output)]
#[test]
fn stage_leveling_menu_changes_the_playback_bar_setting() {
    let directory = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(directory.path());
    settle(&mut app, &ctx);
    app.shell.enter_stage();
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let position = |frame: &egui::FullOutput, label: &str| {
        painted_text(frame)
            .into_iter()
            .rev()
            .find(|(text, _, _)| text == label)
            .unwrap()
            .1
            .center()
    };
    click_widget(&mut app, &ctx, position(&frame, "Off"), 0.2);
    let menu = ui_frame(&mut app, &ctx, 0.3, vec![]);
    click_widget(&mut app, &ctx, position(&menu, "Fast"), 0.4);
    assert_eq!(
        app.preferences.volume_leveling,
        crate::preferences::LevelingMode::Fast
    );
    app.shell.leave_stage();
    let bar = ui_frame(&mut app, &ctx, 0.6, vec![]);
    assert!(position(&bar, "Fast").y > ctx.content_rect().bottom() - shell::BOTTOM_BAND);
}

#[test]
fn cover_only_tracks_keep_the_sidebar_art_in_every_stage_placement() {
    use crate::lyrics::{Mode, Style};
    let directory = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(directory.path(), false);
    app.preferences.lyrics.switch_ms = 0;
    let assets = app.lyrics.load.get().unwrap();
    assert!(assets.art.is_some() && assets.lyrics.is_none());
    for (mode, placed, expected) in [
        (Mode::Subtitles, false, false),
        (Mode::Subtitles, true, true),
        (Mode::Screen, true, true),
        (Mode::Screen, false, false),
        (Mode::Wall, false, true),
        (Mode::Page, false, true),
        (Mode::Off, true, false),
    ] {
        app.preferences.lyrics.style = Style {
            mode,
            wall_cover: placed,
            screen_cover: placed,
            ..Default::default()
        };
        assert_eq!(app.display_mode() != Mode::Off, expected);
        let frame = app.playback_lyrics(&ctx, 1.6);
        assert_eq!(frame.is_some(), expected);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.draw_stage_column(ui, None);
            app.draw_scene(ui, None);
        });
        output.textures_delta.clear();
        assert!(visible_label(&output, &tr::lyrics_title()).bottom() < shell::TOP_BAND);
        // The sidebar remains a separate zoom target even with a wall cover.
        let docked = output.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Mesh(mesh)
                if mesh.texture_id != egui::TextureId::default())
        });
        assert!(docked, "{mode:?} placed={placed}");
        app.preferences.lyrics.style.cover = false;
        assert!(app.playback_lyrics(&ctx, 1.6).is_none());
    }
}

#[test]
fn lyric_header_keeps_controls_in_one_row_with_no_metrics_below() {
    use crate::lyrics::Mode;
    let directory = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(directory.path(), true);
    app.scene_renderer_ready = true;
    app.fade_silent_objects = true;
    app.room_view_enabled = false;
    #[cfg(macinrender_output)]
    {
        let mut settings = app.output.settings().clone();
        settings.mode = crate::backend::SpatialBackendKind::SafBinaural;
        settings.null_output = true;
        app.output.install_settings(settings);
    }
    let frame = crate::scene_view::SceneViewFrame::default();
    for mode in [
        Mode::Off,
        Mode::Subtitles,
        Mode::Page,
        Mode::Screen,
        Mode::Wall,
    ] {
        app.preferences.lyrics.style.mode = mode;
        for w in [
            330., 395., 400., 462., 535., 570., 600., 625., 670., 795., 830., 855., 945., 975.,
            1080.,
        ] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(w + 40., 600.),
                    )),
                    ..Default::default()
                },
                |ui| app.draw_scene(ui, Some(&frame)),
            );
            output.textures_delta.clear();
            let labels = painted_text(&output);
            assert!(!labels.iter().any(|(text, ..)| text.contains("planar f32")));
            let find = |name: &str| {
                labels
                    .iter()
                    .find(|(s, _, _)| s == name)
                    .map(|(_, r, _)| *r)
            };
            for title in ["OBJECTS", "LFE", "POSITION", "BUFFER"] {
                assert!(find(title).is_none(), "{mode:?} {w}: {title}");
            }
            let seat = find("Sit down").unwrap();
            assert_eq!(
                labels.iter().filter(|(s, ..)| s == "Lyrics").count(),
                1,
                "{mode:?} {w}: {labels:?}"
            );
            assert!(find("...").is_some(), "{w}: {labels:?}");
            for removed in ["Panel", "Subtitles", "Screen", "Lyrics Wall", "Off"] {
                assert!(find(removed).is_none(), "{mode:?} {w}: {removed}");
            }
            // The views outlast the counters, which are spelled out, then one
            // word each, then without the silent one, then only in the menu.
            let counters = [["Scene relative", "Head locked"], ["Scene", "Head"]];
            let counted = counters.map(|names| names.map(find).iter().all(Option::is_some));
            let views = ["ISO", "POV"].map(find).iter().all(Option::is_some);
            assert!(find("Silent").is_none() || counted.contains(&true), "{w}");
            assert!(find("Silent").is_some() || !counted[0], "{w}");
            if mode == Mode::Page {
                assert!(!views && (counted[0] || w < 795.), "{w}: {labels:?}");
            } else {
                assert!(views || w < 795., "{w}: {labels:?}");
                assert!(counted[0] || w < 1080., "{w}: {labels:?}");
            }
            let mut controls = labels
                .iter()
                .filter(|(_, r, _)| r.center().y < seat.center().y + 18.)
                .collect::<Vec<_>>();
            controls.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
            for (label, bounds, clip) in &controls {
                assert!(
                    clip.expand(1.).contains_rect(*bounds) && bounds.right() < w + 22.,
                    "{w}: {label} {bounds:?} {clip:?}"
                );
                assert!(
                    (bounds.center().y - seat.center().y).abs() < 6.,
                    "{w}: {label} {bounds:?} {seat:?}"
                );
            }
            for pair in controls.windows(2) {
                assert!(pair[0].1.right() <= pair[1].1.left() + 1., "{w}: {pair:?}");
            }
        }
    }
}

#[test]
fn stage_toolbar_uses_short_labels_and_opens_the_meter_bank_in_both_languages() {
    use crate::i18n::{Language, with_language};

    let directory = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(directory.path(), true);
    app.scene_renderer_ready = true;
    app.room_view_enabled = false;
    let mut time = 0.;
    for (language, lyrics, meters, bank) in [
        (Language::SimplifiedChinese, "歌词", "电平", "电平表"),
        (Language::English, "Lyrics", "Meters", "Meter bank"),
    ] {
        with_language(language, || {
            app.meter_bank_open = false;
            let output = ui_frame(&mut app, &ctx, time, vec![]);
            let button = |label| {
                let text = visible_label(&output, label);
                assert!(text.bottom() < shell::TOP_BAND);
                crate::ui_kit::tests::painted_frame_at(&output, text.center())
            };
            let lyrics = button(lyrics);
            let meters = button(meters);
            assert!(lyrics.right() < meters.left());
            #[cfg(video_export)]
            {
                let export = button(match language {
                    Language::SimplifiedChinese => "导出",
                    Language::English => "Export",
                });
                assert!(meters.right() < export.left() && export.right() < button("...").left());
                if language == Language::SimplifiedChinese {
                    assert_eq!(tr::export_meter_position(), "电平表位置");
                }
            }
            click_widget(&mut app, &ctx, meters.center(), time + 0.1);
            assert!(app.meter_bank_open && !app.lyrics.open);
            let opened = ui_frame(&mut app, &ctx, time + 0.2, vec![]);
            assert!(visible_label(&opened, bank).left() > 1180. - crate::app::STAGE_BANK_WIDTH);
        });
        time += 1.;
    }
}

#[test]
fn lyrics_button_opens_and_closes_the_full_inspector_without_switching_tracks() {
    use crate::lyrics::Mode;
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), true);
    app.scene_renderer_ready = true;
    let track = app.cursor.as_ref().unwrap().entry.id;
    let pos = |app: &mut PlayerApp, time, label: &str| {
        let frame = ui_frame(app, &ctx, time, vec![]);
        let labels = painted_text(&frame);
        // The toolbar button sits to the left of the matching panel title.
        labels
            .iter()
            .filter(|(s, r, clip)| s == label && clip.contains(r.center()))
            .min_by(|a, b| a.1.left().total_cmp(&b.1.left()))
            .unwrap_or_else(|| panic!("missing {label} in {labels:?}"))
            .1
            .center()
    };
    let click = |app: &mut PlayerApp, time, label: &str| {
        let p = pos(app, time, label);
        click_widget(app, &ctx, p, time + 0.05);
    };
    click(&mut app, 0., "Lyrics");
    assert!(app.lyrics.open);
    assert!(!egui::Popup::is_any_open(&ctx));
    let panel = ui_frame(&mut app, &ctx, 0.15, vec![]);
    for label in [
        "Look",
        "Type",
        "Source",
        "Subtitles",
        "Cover on wall",
        "Align next",
    ] {
        visible_label(&panel, label);
    }
    click(&mut app, 0.2, "+100");
    click(&mut app, 0.4, "+500");
    assert_eq!(app.lyric_offset(), 600);
    click(&mut app, 0.6, "Screen");
    assert_eq!(app.preferences.lyrics.style.mode, Mode::Screen);
    click(&mut app, 0.8, "Slate niche");
    assert_eq!(app.preferences.lyrics.style.mode, Mode::Wall);
    assert!(app.preferences.lyrics.style.embedded());
    // Both the notice and the preset name follow the language while it is visible.
    pos(&mut app, 0.9, "Slate niche applied");
    crate::i18n::with_language(crate::i18n::Language::SimplifiedChinese, || {
        pos(&mut app, 0.95, "已应用“石板壁龛”");
    });
    click(&mut app, 1., "Floating");
    assert!(app.preferences.lyrics.style.outside);
    click(&mut app, 1.2, "Reset");
    assert_eq!(
        app.preferences.lyrics.style,
        crate::lyrics::Style::default()
    );
    assert_eq!(app.lyric_offset(), 0);
    click(&mut app, 1.4, "Lyrics");
    assert!(!app.lyrics.open);
    assert_eq!(app.cursor.as_ref().unwrap().entry.id, track);
}

#[test]
fn lyrics_dock_stays_on_the_bottom_band_across_tabs_and_source_types() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), false);
    app.scene_renderer_ready = true;
    app.lyrics.open = true;
    let frame = |app: &mut PlayerApp, time| ui_frame(app, &ctx, time, vec![]);
    frame(&mut app, 0.);
    let empty = frame(&mut app, 0.1);
    let y = 760. - shell::BOTTOM_BAND;
    assert!(visible_label(&empty, &tr::lyrics_link()).top() > y);
    // Without lyrics a sentence stands over the actions, in line with the
    // texts above it. Nothing in either tab is boxed inside its row.
    let boxed = |frame: &egui::FullOutput, row: egui::Rect| {
        frame.shapes.iter().any(|s| match &s.shape {
            egui::Shape::Rect(r) => r.stroke.width > 0. && r.rect.intersects(row),
            _ => false,
        })
    };
    let hint = visible_label(&empty, &tr::lyrics_none_hint());
    let section = visible_label(&empty, &tr::lyrics_quick_presets().to_uppercase());
    assert!((hint.left() - section.left()).abs() < 1.5);
    assert!(hint.top() > y + 10. && hint.bottom() < y + 37. && !boxed(&empty, hint));
    // The stage's own column has texts of the same names.
    let in_panel = |frame: &egui::FullOutput, label: &str| {
        let mut texts = painted_text(frame).into_iter();
        let text = texts.find(|(said, place, _)| said == label && place.left() > 812.);
        text.unwrap_or_else(|| panic!("no {label} in the panel")).1
    };
    let in_line = |frame: &egui::FullOutput, status: &str, origin: &str| {
        let song = in_panel(frame, "header");
        for (value, name) in [
            (status, tr::lyrics_source_kind()),
            ("header", tr::lyrics_source_title()),
            (origin, tr::lyrics_source_file()),
        ] {
            let [value, name] = [value, &name].map(|text| in_panel(frame, text));
            assert!((value.left() - song.left()).abs() < 1.5);
            assert!((value.center().y - name.center().y).abs() < 1.1);
            assert!((value.height() - name.height()).abs() < 4. && !boxed(frame, value));
        }
    };
    let src = visible_label(&empty, &tr::lyrics_tab_source()).center();
    click_widget(&mut app, &ctx, src, 0.25);
    let sources = frame(&mut app, 0.4);
    assert!(visible_label(&sources, &tr::lyrics_reveal()).bottom() < y);
    let track = tr::lyrics_origin_track("header.ac4");
    in_line(&sources, &tr::lyrics_album_only(), &track);
    let path = dir.path().join("header.lrc");
    for (i, content) in [
        (1, "First line\nSecond line"),
        (2, "[00:00]Timed line\n[00:03]Next line"),
    ] {
        std::fs::write(&path, content).unwrap();
        app.lyrics.load = crate::lyrics::Loader::default();
        app.sync_lyrics(&ctx);
        until(&mut app, &ctx, |app| !app.lyrics.load.pending());
        let loaded = frame(&mut app, f64::from(i));
        let (status, target) = if i == 1 {
            (tr::lyrics_plain_text(2), tr::lyrics_next_line())
        } else {
            (tr::lyrics_line_timing(2), "+500".to_owned())
        };
        in_line(&loaded, &status, &tr::lyrics_origin_file("header.lrc"));
        let button = visible_label(&loaded, &target);
        assert!(button.top() > y + 46.);
        click_widget(&mut app, &ctx, button.center(), f64::from(i) + 0.2);
        if i == 1 {
            assert_eq!(app.lyrics.page, 1);
        } else {
            assert_eq!(app.lyric_offset(), 500);
        }
    }
}

#[test]
fn lyric_inspector_keeps_stage_and_controls_separate_at_supported_widths() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), true);
    app.scene_renderer_ready = true;
    app.lyrics.open = true;
    app.meter_bank_open = true;
    app.preferences.lyrics.style.mode = crate::lyrics::Mode::Wall;
    for w in [920., 1100., 1180., 1360., 1500.] {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(w, 1100.),
                )),
                ..Default::default()
            },
            |ui| {
                app.draw_stage_column(ui, None);
                app.draw_meter_bank(ui, None);
                app.draw_scene(ui, None);
            },
        );
        output.textures_delta.clear();
        let labels = painted_text(&output);
        let bounds = |label: &str| {
            labels
                .iter()
                .find(|(s, ..)| s == label)
                .unwrap_or_else(|| panic!("missing {label} at {w} in {labels:?}"))
                .1
        };
        let left = bounds("Look").center().x - 137.5;
        assert!(bounds("...").right() < left, "options at {w}");
        assert!(
            labels.iter().any(|(name, r, clip)| name == "Lyrics"
                && r.right() < left
                && clip.contains_rect(*r)),
            "lyrics button at {w}"
        );
        // The view tools sit in the toolbar where they fit and in the "..."
        // menu where they do not; never over the scene or the inspector.
        for name in ["ISO", "RESET"] {
            if let Some((_, r, _)) = labels.iter().find(|(s, ..)| s == name) {
                assert!(r.right() < left && r.bottom() < 57., "{name} at {w}");
            }
        }
        for name in [
            "Subtitles",
            "Immersive page",
            "Warm White",
            "Source",
            "Type",
            "Align next",
            "+500",
            "0",
        ] {
            let r = bounds(name);
            assert!(
                r.left() >= left && r.right() <= left + 368.,
                "{name} at {w}: {r:?} {left}"
            );
        }
        for (name, r, clip) in labels
            .iter()
            .filter(|(_, r, _)| r.center().x > left && r.center().x < left + 368.)
        {
            if clip.contains(r.center()) {
                assert!(
                    clip.expand(1.).contains_rect(*r),
                    "clipped {name} at {w}: {r:?} {clip:?}"
                );
            }
        }
        // A 330 px stage column and a 196 px bank fit beside the inspector from 1360.
        assert_eq!(labels.iter().any(|(s, ..)| s == "Meter bank"), w >= 1360.);
        assert!(app.meter_bank_open);
    }
}

#[test]
fn lyric_drop_keeps_offsets_and_never_imports_subtitles_as_media() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), true);
    let song = app.lyrics.load.path.clone();
    let file = dir.path().join("manual.LrCx");
    std::fs::write(&file, "[00:01]manual lyrics").unwrap();
    let ttml = dir.path().join("commentary.TtMl");
    std::fs::write(&ttml, r#"<tt><body><p begin="1s">TTML</p></body></tt>"#).unwrap();
    app.preferences.lyrics.update(crate::lyrics::Link {
        song: song.clone(),
        file: PathBuf::new(),
        offset: -120,
    });
    app.lyrics.drop_zone = Some(egui::Rect::EVERYTHING);
    let mut mixed = vec![song.clone(), file.clone()];
    app.handle_lyric_drop(&ctx, &mut mixed);
    assert_eq!(mixed, std::slice::from_ref(&song));
    assert!(
        app.preferences
            .lyrics
            .link(&song)
            .unwrap()
            .file
            .as_os_str()
            .is_empty()
    );
    app.scene_renderer_ready = true;
    crate::i18n::with_language(crate::i18n::Language::SimplifiedChinese, || {
        let time = ctx.input(|i| i.time);
        assert!(
            painted_text(&ui_frame(&mut app, &ctx, time + 0.1, vec![]))
                .iter()
                .any(|(text, ..)| text == "一次只能拖入一个歌词文件")
        );
    });
    for (drop, expected, notice) in [
        (file.clone(), file, "Lyrics linked to current track"),
        (ttml.clone(), ttml, "Lyrics linked to current track"),
        (
            dir.path().join("missing.lrc"),
            song.with_extension("lrc"),
            "Link unavailable · Using automatic lookup",
        ),
    ] {
        let mut single = vec![drop];
        app.handle_lyric_drop(&ctx, &mut single);
        assert!(single.is_empty());
        app.sync_lyrics(&ctx);
        assert_eq!(app.lyric_offset(), -120);
        let deadline = Instant::now() + Duration::from_secs(4);
        while app.lyrics.load.pending() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        app.sync_lyrics(&ctx);
        assert_eq!(app.lyrics.load.get().unwrap().origin, Some(expected));
        let time = ctx.input(|i| i.time);
        assert!(
            painted_text(&ui_frame(&mut app, &ctx, time + 0.1, vec![]))
                .iter()
                .any(|(text, ..)| text == notice)
        );
        assert!(
            !painted_text(&ui_frame(&mut app, &ctx, time + 3., vec![]))
                .iter()
                .any(|(text, ..)| text == notice)
        );
    }
    app.preferences.lyrics.set_file(song, PathBuf::new());
    assert_eq!(app.lyric_offset(), -120);
}

#[test]
fn lyric_stage_return_and_context_actions_use_the_current_playback_link() {
    use crate::lyrics::{
        Assets, LyricsDocument, Mode, Style,
        layout::{Frame, Pose},
    };
    use egui::{Event, PointerButton, Pos2, Rect};
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), true);
    let canvas = Rect::from_min_size(Pos2::ZERO, egui::vec2(800., 500.));
    let style = Style {
        mode: Mode::Page,
        ..Default::default()
    };
    app.preferences.lyrics.style = style;
    let mut f = Frame::new(
        Arc::new(Assets {
            lyrics: LyricsDocument::parse(b"[offset:200]\n[00:01]First\n[00:04]Next"),
            ..Default::default()
        }),
        style,
        Pose::of(style),
        1500,
        0,
        1.6,
    );
    let pos = canvas.min + f.rows[0].area.center().to_vec2() * canvas.size();
    let mut render = |app: &mut PlayerApp, events, scroll| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(canvas),
                events,
                ..Default::default()
            },
            |ui| {
                let r = ui.interact(
                    canvas,
                    ui.id().with("camera"),
                    egui::Sense::click_and_drag(),
                );
                ui.input_mut(|i| i.smooth_scroll_delta.y = scroll);
                app.interact_lyrics(ui, &r, canvas, &mut f);
                app.lyric_return_button(ui, canvas);
            },
        );
        output.textures_delta.clear();
        painted_text(&output)
    };
    let find = |labels: &[(String, Rect, Rect)], name: &str| {
        labels
            .iter()
            .find(|(s, ..)| s == name)
            .unwrap_or_else(|| panic!("{name} absent: {labels:?}"))
            .1
            .center()
    };
    render(&mut app, vec![Event::PointerMoved(pos)], 0.);
    render(&mut app, vec![], -32.);
    let labels = render(&mut app, vec![], 0.);
    let back = find(&labels, "Back to current line");
    find(&labels, "00:00.800 · Seek unavailable");
    let mut click = |app: &mut PlayerApp, pos, button| {
        let press = |pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        render(app, vec![Event::PointerMoved(pos), press(true)], 0.);
        render(app, vec![press(false)], 0.);
        render(app, vec![], 0.)
    };
    let labels = click(&mut app, back, PointerButton::Primary);
    assert!(!labels.iter().any(|(s, ..)| s == "Back to current line"));
    let labels = click(&mut app, pos, PointerButton::Secondary);
    find(&labels, "Copy current line");
    assert!(!labels.iter().any(|(s, ..)| s == "Hide objects"));
    let advance = find(&labels, "Advance lyrics   +100 ms");
    click(&mut app, advance, PointerButton::Primary);
    assert_eq!(app.lyric_offset(), 100);
}

#[test]
fn lyric_inspector_motion_is_reachable_in_the_smallest_window() {
    use egui::{Event, Pos2, Rect, pos2, vec2};
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), true);
    app.lyrics.open = true;
    app.meter_bank_open = true;
    let mut time = 0.;
    let mut render = |app: &mut PlayerApp, events, scroll| {
        time += 0.3;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920., 620.))),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| {
                ui.input_mut(|i| i.smooth_scroll_delta.y = scroll);
                app.draw_stage_column(ui, None);
                app.draw_meter_bank(ui, None);
                app.draw_scene(ui, None);
            },
        );
        output.textures_delta.clear();
        painted_text(&output)
            .into_iter()
            .filter(|(_, r, clip)| clip.contains(r.center()))
            .collect::<Vec<_>>()
    };
    let position = |labels: &[(String, Rect, Rect)], name: &str| {
        labels
            .iter()
            .find(|(s, ..)| s.starts_with(name))
            .unwrap_or_else(|| panic!("missing {name} in {labels:?}"))
            .1
            .center()
    };
    let over_panel = Event::PointerMoved(pos2(820., 360.));
    let click = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    let initial = render(&mut app, vec![], 0.);
    assert!(
        initial
            .iter()
            .any(|(s, r, _)| s == "Lyrics" && r.right() < 920. - 368.)
    );
    position(&initial, "Subtitles");
    assert!(
        !initial
            .iter()
            .any(|(s, ..)| s == "Meter bank" || s == "SOURCE")
    );
    let header = position(&initial, "Type");
    assert!(!initial.iter().any(|(s, ..)| s == "Word lift"));
    render(
        &mut app,
        vec![Event::PointerMoved(header), click(header, true)],
        0.,
    );
    render(&mut app, vec![click(header, false)], 0.);
    render(&mut app, vec![], 0.);
    render(&mut app, vec![over_panel], -2000.);
    let expanded = render(&mut app, vec![], 0.);
    assert_eq!(position(&expanded, "+500"), position(&initial, "+500"));
    position(&expanded, "View transition");
    let wave = position(&expanded, "Wave");
    render(
        &mut app,
        vec![Event::PointerMoved(wave), click(wave, true)],
        0.,
    );
    render(&mut app, vec![click(wave, false)], 0.);
    assert_eq!(app.preferences.lyrics.style.lift, crate::lyrics::Lift::Wave);
}

#[test]
fn rail_draws_a_centred_player_icon_and_stage_starts_right_after_favourites() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let header = egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(shell::RAIL_WIDTH - 1., shell::TOP_BAND - 1.),
    );
    let tile = egui::Rect::from_center_size(header.center(), egui::Vec2::splat(16.));
    let mut textured_face = false;
    let mut symbol = egui::Rect::NOTHING;
    for s in &frame.shapes {
        match &s.shape {
            egui::Shape::Rect(r)
                if tile.contains_rect(r.rect) && r.fill == crate::theme::BACKGROUND =>
            {
                symbol = symbol.union(r.rect);
            }
            egui::Shape::Mesh(m) if m.calc_bounds().intersects(header) => {
                assert_eq!(m.calc_bounds(), tile);
                assert!(m.vertices.iter().all(|v| v.uv == egui::epaint::WHITE_UV));
                let tones: std::collections::HashSet<_> = m
                    .vertices
                    .iter()
                    .filter(|v| v.color.a() == 255)
                    .map(|v| v.color)
                    .collect();
                assert_eq!(tones.len(), 5);
                textured_face = true;
            }
            _ => {}
        }
    }
    assert!(textured_face);
    assert_eq!(symbol.size(), egui::vec2(6.5, 8.));

    let top = shell::TOP_BAND + 6. * shell::CELL;
    let former_gap = egui::pos2(shell::RAIL_WIDTH / 2., top + 5.);
    click_widget(&mut app, &ctx, former_gap, 0.2);
    assert_eq!(app.shell.page, shell::Page::Stage);
}

#[test]
fn the_queue_panel_lists_the_playing_list_and_jumps_on_double_click() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    crate::theme::install(&context);
    settle(&mut app, &context);
    let id = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(
        id,
        vec![dir.path().join("first.ac4"), dir.path().join("second.ac4")],
    ));
    settle(&mut app, &context);
    let list = app.library.browse.clone().unwrap();
    app.play_browsed_entry(list.entries[0].id);
    settle(&mut app, &context);
    // The queue sits beside a library page, not the playlist itself.
    app.shell.page = shell::Page::Albums;
    app.shell.queue_open = true;
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let output = ui_frame(&mut app, &context, 0.1, vec![]);
    let second = painted_text(&output)
        .into_iter()
        .find(|(text, ..)| text == "second")
        .expect("the queue lists the playing list")
        .1
        .center();
    let _ = click_widget(&mut app, &context, second, 1.0);
    let _ = click_widget(&mut app, &context, second, 1.15);
    assert_eq!(app.cursor.as_ref().unwrap().entry.id, list.entries[1].id);
    assert_eq!(app.shell.page, shell::Page::Albums);
}

#[test]
fn opening_the_queue_during_the_demo_uses_the_list_shown() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    ctx.enable_accesskit();
    settle(&mut app, &ctx);
    let id = app.library.desired_browse.unwrap();
    app.library
        .mutate(Mutation::Add(id, vec![dir.path().join("parked.ac4")]));
    settle(&mut app, &ctx);
    let first = app.library.browse.as_ref().unwrap().entries[0].id;
    app.play_browsed_entry(first);
    settle(&mut app, &ctx);
    app.library.mutate(Mutation::Create("Another list".into()));
    settle(&mut app, &ctx);
    assert_ne!(app.library.desired_browse, Some(id));

    app.activate_demo(true);
    app.shell.open(shell::Page::Albums);
    app.shell.queue_open = true;
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let output = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let text = painted_text(&output);
    assert!(text.iter().any(|(label, ..)| label == "parked"));
    let open = named(&output, &tr::shell_queue_open_list());
    let _ = click_widget(&mut app, &ctx, open, 1.);
    assert_eq!(app.shell.page, shell::Page::Playlists);
    assert_eq!(app.library.desired_browse, Some(id));
    assert!(!app.shell.queue_open);
    assert!(app.demo && app.cursor.is_none());
    assert_eq!(app.checkpoint.cursor.as_ref().unwrap().entry.id, first);
}

#[cfg(video_export)]
#[test]
fn scene_export_and_recenter_buttons_fit_beside_the_lyrics_wall_and_meter_bank() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), true);
    app.scene_renderer_ready = true;
    app.fade_silent_objects = true;
    app.room_view_enabled = false;
    app.meter_bank_open = true;
    let mut settings = app.output.settings().clone();
    settings.mode = crate::backend::SpatialBackendKind::SafBinaural;
    settings.null_output = true;
    app.output.install_settings(settings);
    app.output.manual_head([125., 0., 0.]);
    app.preferences.lyrics.style.mode = crate::lyrics::Mode::Wall;
    let frame = crate::scene_view::SceneViewFrame::default();
    for language in crate::i18n::Language::ALL {
        crate::i18n::with_language(language, || {
            for width in [920., 949., 1154., 1179., 1180., 1349., 1409.] {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 760.),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        app.draw_stage_column(ui, None);
                        app.draw_meter_bank(ui, Some(&frame));
                        app.draw_scene(ui, Some(&frame));
                    },
                );
                output.textures_delta.clear();
                let labels = painted_text(&output);
                let button = |name: &str| {
                    let (_, rect, clip) = labels
                        .iter()
                        .find(|(s, ..)| s == name)
                        .unwrap_or_else(|| panic!("{language:?}, {width}: missing {name}"));
                    let bounds = crate::ui_kit::tests::painted_frame_at(&output, rect.center());
                    assert!(clip.contains_rect(bounds), "{width}: {name} clipped");
                    bounds
                };
                let lyrics = button(&tr::lyrics_title());
                let export = button(&tr::scene_export());
                let recenter = button(&tr::scene_recenter());
                assert!(
                    lyrics.right() <= export.left() && export.right() <= recenter.left(),
                    "{language:?}, {width}: {export:?} {recenter:?}"
                );
            }
        });
    }
}

fn visible_label(frame: &egui::FullOutput, label: &str) -> egui::Rect {
    painted_text(frame)
        .into_iter()
        .find(|(text, rect, clip)| text == label && clip.contains(rect.center()))
        .unwrap_or_else(|| panic!("missing visible {label}"))
        .1
}

fn stage_options(app: &mut PlayerApp, ctx: &egui::Context, time: f64) -> egui::FullOutput {
    let frame = ui_frame(app, ctx, time, vec![]);
    click_widget(app, ctx, visible_label(&frame, "...").center(), time + 0.1);
    ui_frame(app, ctx, time + 0.2, vec![])
}

/// The head controls and export button depend on the platform. Give the
/// toolbar enough width for all of them alongside the presets.
#[test]
fn view_presets_in_the_stage_toolbar_move_the_camera() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    app.shell.page = shell::Page::Stage;
    app.scene_renderer_ready = true;
    app.preferences.lyrics.style.mode = crate::lyrics::Mode::Page;
    assert_eq!(app.display_mode(), crate::lyrics::Mode::Off);
    let draw = |app: &mut PlayerApp, time, events| {
        viewport_frame(app, &ctx, time, events, Some(egui::vec2(1600., 760.)))
    };
    let _ = draw(&mut app, 0.0, vec![]);
    let frame = draw(&mut app, 0.1, vec![]);
    let top = visible_label(&frame, &tr::camera_top());
    assert!(top.bottom() < shell::TOP_BAND);
    let before = app.camera.elevation_degrees();
    let press = |pressed| egui::Event::PointerButton {
        pos: top.center(),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = draw(
        &mut app,
        0.2,
        vec![egui::Event::PointerMoved(top.center()), press(true)],
    );
    let _ = draw(&mut app, 0.24, vec![press(false)]);
    for step in 1..40 {
        let _ = draw(&mut app, 0.3 + f64::from(step) * 0.05, vec![]);
    }
    assert!(
        (app.camera.elevation_degrees() - before).abs() > 10.0,
        "{before} -> {}",
        app.camera.elevation_degrees()
    );
}

#[test]
fn immersive_page_hides_camera_tools_in_the_toolbar_and_menu() {
    use crate::lyrics::Mode;
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), false);
    app.scene_renderer_ready = true;
    app.preferences.lyrics.switch_ms = 0;
    app.preferences.lyrics.style.mode = Mode::Page;
    assert_eq!(app.display_mode(), Mode::Page);
    let wide = viewport_frame(&mut app, &ctx, 0., vec![], Some(egui::vec2(1600., 760.)));
    assert!(
        !painted_text(&wide)
            .iter()
            .any(|(s, ..)| *s == tr::camera_top() || s == "PERSP")
    );
    app.lyrics.open = true;
    let menu = stage_options(&mut app, &ctx, 0.1);
    visible_label(&menu, &tr::scene_diagnostics());
    assert!(
        !painted_text(&menu)
            .iter()
            .any(|(s, ..)| *s == tr::camera_view())
    );
    app.preferences.lyrics.style.mode = Mode::Off;
    let menu = ui_frame(&mut app, &ctx, 0.4, vec![]);
    let view = visible_label(&menu, &tr::camera_view()).center();
    let _ = ui_frame(&mut app, &ctx, 0.5, vec![egui::Event::PointerMoved(view)]);
    let _ = ui_frame(&mut app, &ctx, 0.75, vec![]);
    let submenu = ui_frame(&mut app, &ctx, 0.85, vec![]);
    let top = visible_label(&submenu, &tr::camera_top());
    click_widget(&mut app, &ctx, top.center(), 0.9);
    for step in 1..20 {
        let _ = ui_frame(&mut app, &ctx, 1. + f64::from(step) * 0.05, vec![]);
    }
    assert!(app.camera.elevation_degrees() > 80.);
}

#[test]
fn license_text_remains_readable_above_the_docked_queue() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    app.shell.page = shell::Page::Settings;
    app.settings_section = SettingsSection::About;
    app.shell.queue_open = true;
    let mut frame = |events| {
        let mut input = crate::ui_kit::tests::window(egui::vec2(crate::MIN_WINDOW_WIDTH, 620.), 1.);
        input.events = events;
        let mut output = ctx.run_ui(input, |ui| draw_window(&mut app, ui));
        output.textures_delta.clear();
        output
    };
    let page = frame(vec![]);
    let tab = tr::about_licenses_tab(crate::licenses::load().len());
    let pos = visible_label(&page, &tab).center();
    for pressed in [true, false] {
        frame(vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
    }
    let page = frame(vec![]);
    visible_label(&page, &tr::about_copy());
    assert!(painted_text(&page).iter().any(|(text, rect, clip)| {
        text.contains("Michael Fischer v. Mollard") && rect.intersect(*clip).height() >= 20.
    }));
}

#[test]
fn about_is_inline_and_notice_shortcuts_copy_the_selected_original() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    ctx.enable_accesskit();
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    app.shell.page = shell::Page::Settings;
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    click_widget(
        &mut app,
        &ctx,
        visible_label(&frame, &tr::header_about()).center(),
        0.2,
    );
    assert_eq!(app.settings_section, SettingsSection::About);
    let page = ui_frame(&mut app, &ctx, 0.4, vec![]);
    let environment = click_widget(
        &mut app,
        &ctx,
        visible_label(&page, &tr::about_copy_environment()).center(),
        0.5,
    );
    assert!(environment.platform_output.commands.iter().any(|c| matches!(c,egui::OutputCommand::CopyText(t) if t.contains("OS/Arch:") && t.contains("Features:"))));
    // The credits follow the capabilities, below the fold of a small window.
    let pointer = egui::pos2(500., 500.);
    let _ = ui_frame(&mut app, &ctx, 0.55, scroll_at(pointer, -400.));
    let _ = ui_frame(&mut app, &ctx, 0.6, vec![]);
    let page = ui_frame(&mut app, &ctx, 0.65, vec![]);
    let notice = visible_label(&page, &tr::about_view_notice()).center();
    click_widget(&mut app, &ctx, notice, 0.7);
    let licenses = ui_frame(&mut app, &ctx, 0.9, vec![]);
    // The list and the text meet at one line, and the copy button ends where
    // the search field over it does.
    let copy = visible_label(&licenses, &tr::about_copy());
    let row = egui::Rect::from_center_size(copy.center(), egui::vec2(200., 40.));
    let copy_box = crate::ui_kit::tests::boxes(&licenses, row, 30.)[0];
    let width = app.shell.settings_size.x;
    assert!((copy_box.right() - width + 10.).abs() < 0.1);
    let left = crate::app::settings_window::SIDEBAR_WIDTH;
    let divider = (left + (width - left) * 0.42).round();
    let rules = crate::ui_kit::tests::rules_at(&licenses, copy.center().y);
    assert!(rules.iter().any(|x| (x - divider).abs() < 0.1), "{rules:?}");
    let original = crate::licenses::load()
        .into_iter()
        .find(|e| e.used_by.contains("SADIE"))
        .unwrap()
        .text;
    let copied = click_widget(
        &mut app,
        &ctx,
        visible_label(&licenses, &tr::about_copy()).center(),
        1.1,
    );
    assert!(
        copied
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c,egui::OutputCommand::CopyText(t) if t==&original))
    );
    let frame = ui_frame(&mut app, &ctx, 1.2, vec![]);
    click_widget(&mut app, &ctx, named(&frame, &tr::common_clear()), 1.4);
    let frame = ui_frame(&mut app, &ctx, 1.6, vec![]);
    let demo = painted_text(&frame)
        .into_iter()
        .find(|(name, r, _)| name.contains("CC BY 4.0") && r.left() < 450.)
        .unwrap()
        .1;
    click_widget(&mut app, &ctx, demo.center(), 1.7);
    let detail = ui_frame(&mut app, &ctx, 1.9, vec![]);
    assert!(
        painted_text(&detail)
            .iter()
            .any(|(t, r, _)| t.contains("Michael Fischer v. Mollard") && r.left() > demo.right())
    );
    assert_eq!(app.shell.page, shell::Page::Settings);
}

/// Settings search lists the sections that hold a match; a click opens the
/// section and ends the search.
#[test]
fn a_settings_search_result_opens_its_section() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    app.shell.page = shell::Page::Settings;
    app.settings_query = tr::head_pitch();
    let _ = ui_frame(&mut app, &ctx, 0.0, vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let labels = painted_text(&frame);
    assert!(labels.iter().any(|(s, ..)| *s == tr::head_pitch()));
    // The result row, drawn after the navigation's cell of the same name.
    let row = labels
        .iter()
        .rfind(|(s, ..)| *s == tr::settings_nav_head())
        .unwrap()
        .1;
    click_widget(&mut app, &ctx, row.center(), 0.2);
    assert_eq!(app.settings_section, SettingsSection::Head);
    assert!(app.settings_query.is_empty());
}

#[test]
fn settings_sidebar_exits_search_even_when_reselecting_the_current_section() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    app.shell.page = shell::Page::Settings;
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    for time in [0.1, 1.1] {
        let frame = ui_frame(&mut app, &ctx, time, vec![]);
        let search = visible_label(&frame, &tr::settings_search_hint());
        click_widget(&mut app, &ctx, search.center(), time + 0.1);
        let frame = ui_frame(
            &mut app,
            &ctx,
            time + 0.2,
            vec![egui::Event::Text("no-such-setting".into())],
        );
        assert_eq!(app.settings_query, "no-such-setting");
        let visual = visible_label(&frame, &tr::settings_nav_visual());
        assert!(visual.right() < crate::app::settings_window::SIDEBAR_WIDTH);
        click_widget(&mut app, &ctx, visual.center(), time + 0.3);
        let frame = ui_frame(&mut app, &ctx, time + 0.4, vec![]);
        assert_eq!(app.settings_section, SettingsSection::Visual);
        assert!(app.settings_query.is_empty());
        visible_label(&frame, &tr::visual_import_png());
    }
}

#[test]
fn stage_visual_settings_opens_the_controls_after_a_search() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    app.shell.page = shell::Page::Settings;
    app.settings_query = tr::head_pitch();
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    app.shell.enter_stage();
    app.scene_renderer_ready = true;
    let menu = stage_options(&mut app, &ctx, 0.1);
    let visual = visible_label(&menu, &tr::stage_visual_settings());
    click_widget(&mut app, &ctx, visual.center(), 0.4);
    let frame = ui_frame(&mut app, &ctx, 0.5, vec![]);
    assert_eq!(app.shell.page, shell::Page::Settings);
    assert_eq!(app.settings_section, SettingsSection::Visual);
    assert!(app.settings_query.is_empty());
    visible_label(&frame, &tr::visual_import_png());
}

/// Either kind of channel is enough to draw the mirrored scene.
#[test]
fn the_playback_bar_thumbnail_is_live_only_with_a_renderer_and_a_frame() {
    use crate::scene_view::{SceneViewFrame, SceneViewMirror};

    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let key = app.decoder.playback_key();
    let mirror = SceneViewMirror::new();
    mirror.write_with_lfe(
        key,
        (0..4u32).map(|i| crate::scene_view::ObjectView {
            element_id: u64::from(i) + 1,
            active: true,
            gain: 0.8,
            ..Default::default()
        }),
        None,
        0,
        48_000,
    );
    let frame = mirror.read(key).expect("a frame for the current key");
    let rect = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(60.0, 60.0));
    let live = |app: &mut PlayerApp, frame: Option<&SceneViewFrame>| {
        let shape = app.stage_thumbnail(rect, frame, None);
        assert!(
            shape.is_none() || matches!(&shape, Some(egui::Shape::Callback(c)) if c.rect == rect)
        );
        shape.is_some()
    };
    assert!(!live(&mut app, Some(&frame)), "no renderer");
    app.scene_renderer_ready = true;
    assert!(!live(&mut app, None), "no frame");
    assert!(
        !live(&mut app, Some(&SceneViewFrame::default())),
        "empty frame"
    );
    assert!(live(&mut app, Some(&frame)));
    mirror.write_with_lfe(key, [], Some(measured_lfe(0.5, 480)), 480, 48_000);
    let lfe_only = mirror.read(key).unwrap();
    assert!(lfe_only.objects().is_empty());
    assert!(live(&mut app, Some(&lfe_only)), "LFE only");
}

#[test]
fn transport_does_not_take_keys_from_editors_or_handle_key_repeats() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let mut text = String::new();
    let event = |repeat| egui::Event::Key {
        key: egui::Key::Space,
        physical_key: None,
        pressed: true,
        repeat,
        modifiers: egui::Modifiers::NONE,
    };
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        ui.text_edit_singleline(&mut text).request_focus();
    });
    output.textures_delta.clear();
    let mut output = ctx.run_ui(
        egui::RawInput {
            events: vec![event(false), egui::Event::Text(" ".into())],
            ..Default::default()
        },
        |ui| {
            app.read_keys(ui.ctx());
            assert!(ui.input(|i| i.key_pressed(egui::Key::Space)));
            ui.text_edit_singleline(&mut text).surrender_focus();
        },
    );
    output.textures_delta.clear();
    assert_eq!(text, " ");
    app.activate_demo(true);
    let mut output = ctx.run_ui(
        egui::RawInput {
            events: vec![event(true)],
            ..Default::default()
        },
        |ui| {
            app.read_keys(ui.ctx());
        },
    );
    output.textures_delta.clear();
    assert!(app.playback_intent);
}
