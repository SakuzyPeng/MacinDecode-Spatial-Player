//! Settings search: the sections and the settings they hold, by the names the
//! page shows them under, matched in the current interface language.
//!
//! The index is written out by hand rather than collected from what the page
//! draws: a section that is not open draws nothing, and search has to find
//! settings in exactly those.
use super::{ActiveEngine, SettingsSection, available_engines};
use crate::backend::{SpatialBackendKind, SpeakerLayout, SpeakerRenderer};
use crate::head_tracking::HeadSource;
use crate::i18n::{Language, tr};
use crate::scene3d::skin::BodyType;
use crate::shortcuts::Action;
use eframe::egui::{self, cache};
use std::sync::Arc;

/// What a section is called, as in the navigation.
pub(super) fn section_label(section: SettingsSection) -> String {
    match section {
        SettingsSection::Output => tr::settings_nav_output(),
        SettingsSection::SafHrtf => ActiveEngine::SafHrtf.label(),
        SettingsSection::Room => ActiveEngine::Room.label(),
        SettingsSection::Speakers => ActiveEngine::Speakers.label(),
        SettingsSection::WindowsPassthrough => tr::settings_nav_windows_passthrough(),
        SettingsSection::Headphones => tr::settings_nav_headphones(),
        SettingsSection::Head => tr::settings_nav_head(),
        SettingsSection::Visual => tr::settings_nav_visual(),
        SettingsSection::Shortcuts => tr::shortcuts_nav(),
        SettingsSection::Language => tr::language_nav(),
        SettingsSection::Library => tr::playlist_library_folders(),
        SettingsSection::About => tr::header_about(),
    }
}

/// The sections this build shows, in the navigation's order.
fn sections() -> Vec<SettingsSection> {
    let mut sections = vec![SettingsSection::Output];
    sections.extend(available_engines().iter().map(|&engine| engine.section()));
    sections.extend([
        SettingsSection::Headphones,
        SettingsSection::Head,
        SettingsSection::Visual,
        SettingsSection::Shortcuts,
        SettingsSection::Library,
        SettingsSection::Language,
        SettingsSection::About,
    ]);
    sections
}

fn output_terms() -> Vec<String> {
    let mut labels = vec![
        tr::output_playback_mode(),
        tr::output_engine_section(),
        tr::header_output_device(),
        tr::settings_nav_headphones(),
        tr::settings_nav_head(),
        tr::output_flow_section(),
    ];
    labels.extend(
        SpatialBackendKind::ALL
            .into_iter()
            .filter(|mode| mode.supported())
            .map(crate::app::backend_mode_name),
    );
    #[cfg(macinrender_output)]
    labels.extend([
        tr::leveling_title(),
        tr::leveling_off(),
        tr::leveling_wait(),
        tr::leveling_fast(),
        tr::leveling_reference(),
        tr::leveling_applied_gain(),
        tr::leveling_track(),
        tr::leveling_target(),
        tr::leveling_headroom(),
        tr::leveling_measurement(),
        tr::leveling_measured(),
        tr::leveling_peak(),
    ]);
    // Endpoint capabilities are displayed below the output overview, even
    // when another renderer is selected.
    #[cfg(windows_spatial_output)]
    labels.extend([
        tr::endpoints_title(),
        tr::endpoints_max_dynamic(),
        tr::endpoints_active_format(),
        tr::endpoints_static_mask(),
        tr::endpoints_static_7_1_4(),
        tr::endpoints_static_8_1_4_4(),
    ]);
    labels
}

fn head_terms() -> Vec<String> {
    let mut labels = vec![
        tr::head_orientation(),
        tr::head_status(),
        tr::head_view(),
        tr::head_presets(),
        tr::head_euler(),
        tr::head_yaw(),
        tr::head_pitch(),
        tr::head_roll(),
        tr::head_recenter(),
        tr::head_preset_left(),
        tr::head_preset_right(),
        tr::head_preset_up(),
        tr::head_preset_tilt(),
        tr::head_camera_iso(),
        tr::head_camera_front(),
        tr::head_camera_side(),
        tr::head_camera_top(),
    ];
    labels.extend(
        HeadSource::ALL
            .into_iter()
            .filter(|source| source.available())
            .map(HeadSource::name),
    );
    if HeadSource::Osc.available() {
        labels.extend([
            tr::head_osc_note(),
            tr::head_osc_port(),
            tr::head_osc_address(),
            tr::head_osc_network(),
        ]);
    }
    if HeadSource::Osc.available() || HeadSource::PoseBridge.available() {
        labels.extend([tr::pb_smoothing_short(), tr::pb_expiry_short()]);
    }
    #[cfg(posebridge_input)]
    labels.extend([
        tr::pb_tools(),
        tr::pb_mounting_check(),
        tr::pb_tab_device(),
        tr::pb_tab_maintenance(),
        tr::pb_tab_magnetic(),
        tr::pb_tab_diagnostics(),
        tr::pb_mounting(),
        tr::pb_enhance_short(),
        tr::pb_sample_rate(),
        tr::pb_fusion(),
        tr::pb_sensor(),
        tr::pb_output_format(),
        tr::pb_scan(),
        tr::pb_connect(),
    ]);
    labels
}

fn room_terms() -> Vec<String> {
    vec![
        tr::room_objects(),
        tr::room_objects_direct(),
        tr::room_objects_speakers(),
        tr::room_array(),
        tr::room_stage(),
        tr::room_package_section(),
        tr::room_import(),
        tr::room_open_folder(),
        tr::room_use_builtin(),
        tr::room_hrir(),
        tr::room_choose_hrir(),
        tr::room_use_default(),
        tr::room_quality(),
        tr::room_quality_short_light(),
        tr::room_quality_short_full(),
        tr::room_early(),
        tr::room_late(),
        tr::room_per_channel(),
        tr::room_link_lr(),
        tr::room_matrix_layout(),
        tr::room_matrix_layer(),
        tr::room_criteria(),
        tr::room_apply_levels(),
        tr::room_revert(),
        tr::room_reset_levels(),
        tr::room_scene_unit(),
        tr::room_scale_automatic(),
        tr::room_scale_fixed(),
        tr::room_geometry_title(),
        tr::room_details(),
        tr::room_screen_mapping(),
        tr::room_reproduction(),
        tr::room_reference(),
        tr::room_reference_standard(),
        tr::room_reference_custom(),
        tr::room_coordinates(),
        tr::room_polar(),
        tr::room_cartesian(),
        tr::room_aspect_ratio(),
        tr::room_azimuth(),
        tr::room_elevation(),
        tr::room_distance(),
        tr::room_width(),
        tr::room_apply(),
        tr::room_copy_json(),
    ]
}

fn speaker_terms() -> Vec<String> {
    let mut labels = vec![
        tr::speakers_renderer(),
        SpeakerRenderer::SafVbap.label().to_owned(),
        SpeakerRenderer::TripleBalance.label().to_owned(),
        tr::speakers_layout(),
        tr::speakers_geometry_title(),
        tr::speakers_metadata_compatibility(),
    ];
    labels.extend(SpeakerLayout::ALL.map(|layout| layout.label().to_owned()));
    #[cfg(all(target_os = "macos", macinrender_output))]
    labels.extend([
        tr::speakers_atmos_label(),
        tr::speakers_lfe_routing(),
        tr::speakers_lfe_copy(),
        tr::speakers_lfe_direct(),
    ]);
    labels
}

fn shortcut_terms() -> Vec<String> {
    let mut labels = vec![tr::shortcuts_all(), tr::shortcuts_reset_all()];
    labels.extend(Action::ALL.map(Action::name));
    labels.extend([
        tr::shortcut_select_all(),
        tr::shortcut_play_selected(),
        tr::shortcut_remove_selected(),
        tr::shortcut_dismiss(),
        tr::shortcut_zoom(),
        tr::shortcut_quit(),
    ]);
    labels
}

/// Index the controls this build can show, including those behind a choice
/// or a disclosure in the section.
fn terms(section: SettingsSection) -> Vec<String> {
    match section {
        SettingsSection::Output => output_terms(),
        SettingsSection::SafHrtf => vec![
            tr::catalog_current_hrir(),
            tr::hrtf_builtin(),
            tr::hrtf_custom(),
            tr::catalog_import(),
            tr::catalog_refresh(),
            tr::hrtf_choose(),
            tr::hrtf_use_sadie(),
            tr::hrtf_refresh(),
            tr::hrtf_folder(),
            tr::hrtf_filter(),
        ],
        SettingsSection::Room => room_terms(),
        SettingsSection::Speakers => speaker_terms(),
        SettingsSection::WindowsPassthrough => vec![
            tr::engine_windows_passthrough(),
            tr::settings_windows_pipeline(),
            tr::settings_windows_configure_head(),
        ],
        SettingsSection::Headphones => vec![
            "HpTF".to_owned(),
            tr::hptf_comparison(),
            tr::hptf_apply(),
            tr::settings_headphones_bypass(),
            tr::hptf_strategy(),
            tr::hptf_auto_label(),
            tr::hptf_edit_left(),
            tr::hptf_edit_right(),
            tr::catalog_import(),
            tr::catalog_refresh(),
            tr::hptf_choose(),
            tr::hptf_refresh(),
            tr::hptf_folder(),
            tr::hptf_shared(),
            tr::hptf_separate(),
            tr::hptf_auto_trim(),
            tr::hptf_bass(),
            tr::hptf_tilt(),
            tr::hptf_save(),
            tr::hptf_response(),
        ],
        SettingsSection::Head => head_terms(),
        SettingsSection::Visual => vec![
            tr::visual_listener_avatar(),
            tr::visual_element_labels(),
            tr::visual_fade_silent(),
            tr::visual_dynamic_footprints(),
            tr::visual_level_nameplates(),
            tr::visual_meter_bank(),
            tr::visual_room(),
            tr::visual_projection(),
            tr::visual_perspective(),
            tr::visual_ortho(),
            tr::visual_import_png(),
            tr::visual_remove(),
            tr::visual_default_figure(),
            tr::visual_body_model(),
            tr::visual_body_auto(),
            BodyType::Steve.name().to_owned(),
            BodyType::Alex.name().to_owned(),
        ],
        SettingsSection::Shortcuts => shortcut_terms(),
        SettingsSection::Language => {
            let mut labels = vec![
                tr::language_title(),
                tr::language_system_current(Language::system().native_name()),
            ];
            labels.extend(Language::ALL.map(|lang| lang.native_name().to_owned()));
            labels
        }
        SettingsSection::About => vec![
            tr::about_overview(),
            tr::about_copy_environment(),
            tr::about_search(),
            tr::about_licenses(),
            tr::about_sadie(),
            tr::about_demo_score(),
        ],
        SettingsSection::Library => vec![
            tr::playlist_add_folder(),
            tr::playlist_remove_folder(),
            tr::playlist_scan_again(),
            tr::playlist_merge_folders(),
            tr::playlist_moved_files(),
            tr::playlist_moved_merge(),
            tr::playlist_moved_dismiss(),
        ],
    }
}

/// One section that matched, and which of its settings did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Hit {
    pub section: SettingsSection,
    pub label: String,
    pub matches: Vec<String>,
}

/// Sections whose name or settings contain `query`, ignoring case. A section
/// that matches by name lists all its settings; otherwise only those that
/// matched.
fn find(query: &str) -> Vec<Hit> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    sections()
        .into_iter()
        .filter_map(|section| {
            let label = section_label(section);
            let terms = terms(section);
            let by_name = label.to_lowercase().contains(&query);
            let matches: Vec<String> = terms
                .into_iter()
                .filter(|term| by_name || term.to_lowercase().contains(&query))
                .collect();
            (by_name || !matches.is_empty()).then_some(Hit {
                section,
                label,
                matches,
            })
        })
        .collect()
}

/// Playback can repaint the settings page many times per second. Reuse the
/// translated results until the query or language changes, then let egui
/// discard the old entry when it stops being drawn.
pub(super) fn results(ctx: &egui::Context, query: &str) -> Arc<[Hit]> {
    #[derive(Default)]
    struct Lookup;
    impl cache::ComputerMut<(&str, &str), Arc<[Hit]>> for Lookup {
        fn compute(&mut self, (_, query): (&str, &str)) -> Arc<[Hit]> {
            find(query).into()
        }
    }
    ctx.memory_mut(|memory| {
        let cache = memory
            .caches
            .cache::<cache::FrameCache<Arc<[Hit]>, Lookup>>();
        Arc::clone(cache.get((crate::i18n::language().tag(), query.trim())))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::with_language;

    #[test]
    fn changing_language_refreshes_results_for_the_same_query() {
        let ctx = egui::Context::default();
        for lang in Language::ALL {
            with_language(lang, || {
                let hits = results(&ctx, "PNG");
                assert!(
                    hits.iter()
                        .any(|hit| hit.matches.contains(&tr::visual_import_png()))
                );
            });
        }
    }

    #[test]
    fn finds_a_setting_in_its_section_and_a_section_by_name() {
        let hits = find("pitch");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].section, SettingsSection::Head);
        assert_eq!(hits[0].matches, vec![tr::head_pitch()]);
        let hits = find("  LANGUAGE ");
        assert!(hits.iter().any(|h| h.section == SettingsSection::Language));
        assert!(find("").is_empty());
        assert!(find("no such setting anywhere").is_empty());
    }

    #[test]
    fn finds_control_labels_in_every_interface_language() {
        use SettingsSection::{Head, Headphones, Library, Room, SafHrtf, Shortcuts, Visual};
        for language in Language::ALL {
            with_language(language, || {
                for (label, section) in [
                    (tr::head_pitch(), Head),
                    (tr::head_source_automatic(), Head),
                    (tr::visual_body_model(), Visual),
                    (tr::visual_dynamic_footprints(), Visual),
                    (tr::visual_level_nameplates(), Visual),
                    (tr::room_screen_mapping(), Room),
                    (tr::room_link_lr(), Room),
                    (tr::catalog_import(), SafHrtf),
                    (tr::catalog_refresh(), SafHrtf),
                    (tr::hptf_auto_trim(), Headphones),
                    ("HpTF".to_owned(), Headphones),
                    (tr::playlist_scan_again(), Library),
                    (tr::shortcut_hold(), Shortcuts),
                    (Action::OpenStage.name(), Shortcuts),
                    (tr::shortcuts_reset_all(), Shortcuts),
                ] {
                    let hits = find(&label);
                    assert!(
                        hits.iter()
                            .any(|hit| hit.section == section && hit.matches.contains(&label)),
                        "{label}: {hits:?}"
                    );
                }
            });
        }
    }

    #[test]
    fn platform_settings_lead_to_the_section_that_draws_them() {
        use SettingsSection::{Head, Output, Speakers, WindowsPassthrough};
        for language in Language::ALL {
            with_language(language, || {
                let windows = cfg!(windows_spatial_output);
                let mac = cfg!(all(target_os = "macos", macinrender_output));
                for (label, section, present) in [
                    (tr::endpoints_title(), Output, windows),
                    (tr::endpoints_max_dynamic(), Output, windows),
                    (tr::endpoints_active_format(), Output, windows),
                    (tr::endpoints_static_mask(), Output, windows),
                    (tr::settings_windows_pipeline(), WindowsPassthrough, windows),
                    (tr::leveling_title(), Output, cfg!(macinrender_output)),
                    (tr::speakers_atmos_label(), Speakers, mac),
                    (tr::speakers_lfe_routing(), Speakers, mac),
                    (tr::pb_tools(), Head, cfg!(posebridge_input)),
                    (tr::head_osc_port(), Head, cfg!(spatial_output)),
                ] {
                    let hits: Vec<_> = find(&label).into_iter().map(|h| h.section).collect();
                    assert_eq!(hits, present.then_some(section).as_slice(), "{label}");
                }
            });
        }
    }
}
