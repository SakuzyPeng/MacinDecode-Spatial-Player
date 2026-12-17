use super::*;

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
