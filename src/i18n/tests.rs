use super::*;

#[path = "../../build/i18n.rs"]
mod compiler;

fn generate(files: &[(&str, &str)]) -> Result<String, String> {
    let dir = tempfile::tempdir().unwrap();
    for (name, source) in files {
        let path = dir.path().join("i18n").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }
    compiler::generate(dir.path(), dir.path())?;
    Ok(std::fs::read_to_string(dir.path().join("i18n_messages.rs")).unwrap())
}

#[test]
fn messages_and_terms_share_one_namespace_across_files() {
    let error = generate(&[
        ("en/common.ftl", "-app-name = Player"),
        ("en/title.ftl", "app-name = Player"),
    ])
    .unwrap_err();
    assert!(error.contains("app-name is already defined"), "{error}");
    assert!(error.contains("common.ftl") && error.contains("title.ftl"));
}

#[test]
fn invalid_references_fail_during_generation_even_in_unused_patterns() {
    for (source, expected) in [
        (
            "-first = { -second }\n-second = { -first }",
            "-first -> -second -> -first",
        ),
        (
            "title = { -name }\n-name = { title }",
            "-name -> title -> -name",
        ),
        (
            "title = { title.hint }\n    .hint = { title }",
            "title -> title.hint -> title",
        ),
        ("-name = { -missing }", "undefined -missing"),
        (
            "-name = Player\n    .hint = { missing }",
            "undefined missing",
        ),
        (
            "-name = Player\ntitle = { -name.gender ->\n   *[other] Player\n}",
            "undefined -name.gender",
        ),
        (
            "title = Player\n    .hint = One\n    .hint = Two",
            "duplicate attribute title.hint",
        ),
        ("title = { MISSING(1) }", "unregistered function MISSING"),
    ] {
        let error = generate(&[("en/test.ftl", source)]).unwrap_err();
        assert!(
            error.contains("en/test.ftl") && error.contains(expected),
            "{source}: {error}"
        );
    }
}

#[test]
fn attributes_inherit_message_arguments_but_terms_keep_local_arguments() {
    let generated = generate(&[
        ("en/common.ftl", "-brand = { $style }\n    .gender = other"),
        ("en/title.ftl", "title = { $name }\n    .hint = { title } { -brand(style: \"short\") }\ncaption = { title.hint }"),
        ("zh-CN/common.ftl", "-brand = 品牌"),
        ("zh-CN/title.ftl", "title = { $name }\n    .hint = { $name } { -brand }\ncaption = { $name }"),
    ]).unwrap();
    for function in ["title", "title_hint", "caption"] {
        let signature =
            format!("pub fn {function}<'a>(name: impl Into<FluentValue<'a>>) -> String");
        assert!(generated.contains(&signature), "{generated}");
    }
}

#[test]
fn generated_locals_cannot_shadow_fluent_parameters() {
    let functions = generate(&[("en/test.ftl", "note = { $args } { $fluent-args }")]).unwrap();
    assert!(functions.contains(r#"__fluent_args.set("args", args);"#));
    assert!(functions.contains(r#"__fluent_args.set("fluent-args", fluent_args);"#));
    assert!(functions.contains("Some(&__fluent_args)"));
}

#[test]
fn catalogs_are_in_language_order() {
    let tags: Vec<&str> = CATALOGS.iter().map(|(tag, _)| *tag).collect();
    let expected: Vec<&str> = Language::ALL
        .iter()
        .map(|language| language.tag())
        .collect();
    assert_eq!(tags, expected);
    for language in Language::ALL {
        assert_eq!(Language::ALL[language.index()], language);
        assert_eq!(Language::from_tag(language.tag()), Some(language));
    }
}

#[test]
fn every_message_formats_cleanly_in_every_language() {
    BUNDLES.with(|bundles| {
        for language in Language::ALL {
            let bundle = &bundles[language.index()];
            for (id, attribute, variables) in MESSAGES {
                let mut args = FluentArgs::new();
                for variable in *variables {
                    args.set(*variable, 2);
                }
                let message = bundle.get_message(id).expect(id);
                let pattern = match attribute {
                    Some(attribute) => message.get_attribute(attribute).expect(id).value(),
                    None => message.value().expect(id),
                };
                let mut errors = Vec::new();
                let text = bundle.format_pattern(pattern, Some(&args), &mut errors);
                let name = format!(
                    "{}: {id}{}",
                    language.tag(),
                    attribute.map_or(String::new(), |a| format!(".{a}"))
                );
                assert!(errors.is_empty(), "{name}: {errors:?}");
                assert!(!text.trim().is_empty(), "{name} is empty");
                assert!(
                    !text.contains(['\u{2068}', '\u{2069}']),
                    "{name} carries isolation marks egui cannot draw"
                );
            }
        }
    });
}

#[test]
fn generated_functions_follow_this_threads_language() {
    assert_eq!(language(), Language::English);
    assert_eq!(
        tr::engine_switch_to("Room Renderer"),
        "Switch to Room Renderer"
    );
    assert_eq!(
        tr::settings_window_title(),
        "MacinDecode Spatial Player — Settings"
    );
    with_language(Language::SimplifiedChinese, || {
        assert_eq!(tr::engine_switch_to(tr::engine_room()), "切换到房间渲染器");
        assert_eq!(
            tr::settings_window_title(),
            "MacinDecode Spatial Player — 设置"
        );
        // Another thread keeps its own language, so a worker cannot pick up
        // the interface's, and tests cannot disturb each other.
        let english = std::thread::spawn(tr::common_active).join().unwrap();
        assert_eq!(english, "Active");
    });
    assert_eq!(tr::common_active(), "Active");
}

#[test]
fn the_system_locale_list_is_negotiated_in_order() {
    for (locales, expected) in [
        (&[][..], Language::English),
        (&["en-US"][..], Language::English),
        (&["zh-CN"][..], Language::SimplifiedChinese),
        (&["zh-Hans-CN"][..], Language::SimplifiedChinese),
        (&["zh_CN.UTF-8"][..], Language::SimplifiedChinese),
        (&["zh-TW"][..], Language::SimplifiedChinese),
        (
            &["de-DE", "zh-CN", "en-GB"][..],
            Language::SimplifiedChinese,
        ),
        (&["de-DE", "en-GB", "zh-CN"][..], Language::English),
        (&["de-DE", "fr-FR"][..], Language::English),
        (&["C"][..], Language::English),
    ] {
        assert_eq!(
            Language::negotiate(locales.iter().copied()),
            expected,
            "{locales:?}"
        );
    }
}

#[test]
fn the_preference_saves_as_a_tag_and_reads_anything() {
    for (preference, saved) in [
        (LanguagePreference::System, "\"system\""),
        (LanguagePreference::Fixed(Language::English), "\"en\""),
        (
            LanguagePreference::Fixed(Language::SimplifiedChinese),
            "\"zh-CN\"",
        ),
    ] {
        assert_eq!(serde_json::to_string(&preference).unwrap(), saved);
        assert_eq!(
            serde_json::from_str::<LanguagePreference>(saved).unwrap(),
            preference
        );
    }
    for unknown in ["\"tlh\"", "\"\"", "3", "null", "{\"zh\":true}"] {
        assert_eq!(
            serde_json::from_str::<LanguagePreference>(unknown).unwrap(),
            LanguagePreference::System,
            "{unknown}"
        );
    }
}

/// Generated parameters follow the variables' alphabetical order, not the
/// order they appear in the text, so renaming a variable can move it to a
/// different position without any compile error. These calls pass a distinct
/// value to each parameter and check that each value lands where the call
/// sites in `app.rs` expect it.
#[test]
fn several_arguments_land_in_their_own_places() {
    assert_eq!(
        tr::device_static_dynamic(5, 1),
        "1 static + 5 dynamic · fixed orientation"
    );
    assert_eq!(
        tr::device_too_small(4, 9),
        "Needs 9 dynamic objects; endpoint provides 4"
    );
    assert_eq!(tr::metric_buffer_frames(3, 8), "3 / 8 frames");
    assert_eq!(
        tr::decoder_ready(300, 1, 12),
        "Decoder ready: 12 objects + 1 LFE, 300 ms buffered"
    );
    assert_eq!(
        tr::decoder_ended(2000, "a.m4a", 60),
        "Decoded a.m4a to end: 60 AUs, 2000 ms of scene PCM"
    );
    assert_eq!(
        tr::output_playing(16, 480, 2),
        "Spatial playback at frame 480: 16 object buffers, 2 underruns"
    );
    assert_eq!(tr::diag_scene_elements_value(1, 12), "12 objects + 1 LFE");
    assert_eq!(
        tr::diag_dynamic_objects_value(3, 32, 16),
        "3 active / 16 reserved / 32 max"
    );
    assert_eq!(tr::diag_scene_objects_value(3, 16), "3 active / 16 total");
    assert_eq!(tr::room_layout_tab(11, "7.1.4"), "7.1.4 (11 ch)");
    assert_eq!(
        tr::room_lfe_note(22, "22.2", "LFE1/LFE2"),
        "22.2 · 22 full-range + LFE1/LFE2"
    );
    assert_eq!(
        tr::room_unit_pulled("ear level, overhead", "1.80"),
        "At 1.80 m, the walls pull in unit distance at ear level, overhead"
    );
    assert_eq!(
        tr::room_unit_gain_range("-1.5", "+2.0", "1.20"),
        "Unit distance plays -1.5 to +2.0 dB against the room's 1.20 m reference"
    );
    assert_eq!(
        tr::room_spans("-5.0", "+29.0", "-29.0", "+8.0"),
        "Spans azimuth -29.0° to +29.0°, elevation -5.0° to +8.0°"
    );
    assert_eq!(
        tr::room_criterion_near_integer("2", "1.5", "l/w 2.03"),
        "l/w 2.03 is 1.5 % from 2"
    );
    assert_eq!(tr::room_passed(4, 5), "4 / 5 passed");
    assert_eq!(
        tr::head_angles("-10", "5", "30"),
        "Yaw 30° · Pitch -10° · Roll 5°"
    );
    assert_eq!(
        tr::hptf_full_comparison("+3", "-18"),
        "Full comparison: -18 to +3 dB"
    );
    assert_eq!(tr::hptf_bands_adjusted(2, 9), "9 bands + 2 adjustment");
    assert_eq!(
        tr::hptf_showing_bands(10, 9),
        "Showing 9 bands, but the renderer is running 10."
    );
    assert_eq!(
        tr::hptf_showing_peak("+1.00", "+0.50"),
        "Showing a peak of +0.50 dB, but the renderer measured +1.00 dB."
    );
    assert_eq!(
        tr::hptf_reading_value(2, "Q", "0.7", "0.71"),
        "Reading filter 2's Q as 0.7, but the renderer reads 0.71."
    );
    assert_eq!(
        tr::output_playing_queued(480, 1024, 2),
        "Spatial playback at frame 480: 1024 queued output frames, 2 underruns"
    );
}

/// English counts its catalog entries in the singular and the plural.
#[test]
fn catalog_counts_follow_english_plurals() {
    assert_eq!(tr::catalog_sofa_count(1), "1 SOFA entry");
    assert_eq!(tr::catalog_sofa_count(3), "3 SOFA entries");
    assert_eq!(tr::catalog_hptf_count(1), "1 AutoEq profile entry");
    assert_eq!(tr::catalog_hptf_count(0), "0 AutoEq profile entries");
    with_language(Language::SimplifiedChinese, || {
        assert_eq!(tr::catalog_sofa_count(1), "1 个 SOFA 条目");
    });
}

/// The same check for the windows that compile only on macOS and Windows
/// (`PoseBridge` and Export Video), whose call sites the Linux tests cannot run.
#[test]
fn platform_window_arguments_land_in_their_own_places() {
    assert_eq!(
        tr::pb_capturing("Pitch", "92", "35", "2.4"),
        "2.4 s · 35° about Pitch · 92% clean"
    );
    assert_eq!(
        tr::pb_operation_flags("false", "true", "yes"),
        "Sent: yes · Readback: true · Completion observed: false"
    );
    assert_eq!(
        tr::pb_mag_compare_when(9, 48, 48),
        "Before and after compare once both have read every direction: before 48 / 48, after 9 / 48."
    );
    assert_eq!(
        tr::pb_mag_centre_change("3.0 µT", "12.5"),
        "Centre offset 12.5 → 3.0 µT"
    );
    assert_eq!(
        tr::pb_mag_sweep_summary(48, 30, "2.0 %", "After"),
        "After · 30 / 48 directions · spread 2.0 %"
    );
    assert_eq!(
        tr::pb_prediction("1.20", "35.0", "0.40"),
        "Prediction: 35.0 ms / 1.20° · gyro residual 0.40°"
    );
    assert_eq!(
        tr::export_estimate("1:00.00", 3600, "45"),
        "3600 frames · 1:00.00 · ~45 MB"
    );
    assert_eq!(
        tr::export_progress(120, "Finalizing", 3600),
        "Finalizing · 120 / 3600 frames"
    );
    assert_eq!(
        tr::export_speed("30", "1.50"),
        "1.50× realtime   ·   30s remaining"
    );
    assert_eq!(
        tr::export_headroom_compressed("2.0", "4.9"),
        "Headroom 2.0× · compressed, needs 4.9×"
    );
    assert_eq!(
        tr::export_advanced("x265", 8),
        "Advanced encoder   ·   8× MSAA · x265"
    );
}
