//! Settings search: the sections and the settings they hold, by the names the
//! page shows them under, matched in the current interface language.
//!
//! The index is written out by hand rather than collected from what the page
//! draws: a section that is not open draws nothing, and search has to find
//! settings in exactly those.
use super::{ActiveEngine, SettingsSection, available_engines};
use crate::backend::SpatialBackendKind;
use crate::head_tracking::HeadSource;
use crate::i18n::tr;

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
        SettingsSection::Language => tr::language_nav(),
        SettingsSection::Library => tr::playlist_library_folders(),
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
        SettingsSection::Language,
        SettingsSection::Library,
    ]);
    sections
}

fn output_terms() -> Vec<String> {
    let mut labels = vec![
        tr::output_title(),
        tr::output_engine_section(),
        tr::output_policy_section(),
        tr::output_playback_mode(),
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
        tr::leveling_measurement(),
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
        tr::head_euler(),
        tr::head_yaw(),
        tr::head_pitch(),
        tr::head_roll(),
        tr::head_recenter(),
    ];
    labels.extend(
        HeadSource::ALL
            .into_iter()
            .filter(|source| source.available())
            .map(HeadSource::name),
    );
    #[cfg(posebridge_input)]
    labels.extend([tr::head_bridge_panel(), tr::head_bridge_recenter()]);
    labels
}

/// Index the controls this build can show, including those behind a choice
/// or a disclosure in the section.
fn terms(section: SettingsSection) -> Vec<String> {
    match section {
        SettingsSection::Output => output_terms(),
        SettingsSection::SafHrtf => vec![
            tr::hrtf_custom(),
            tr::hrtf_choose(),
            tr::hrtf_use_sadie(),
            tr::hrtf_refresh(),
            tr::hrtf_filter(),
        ],
        SettingsSection::Room => vec![
            tr::room_package_section(),
            tr::room_import(),
            tr::room_hrir(),
            tr::room_quality(),
            tr::room_scene_section(),
            tr::room_scene_unit(),
            tr::room_levels_section(),
            tr::room_early(),
            tr::room_late(),
            tr::room_per_channel(),
            tr::room_speaker_table(),
        ],
        SettingsSection::Speakers => vec![
            tr::settings_speakers_title(),
            tr::speakers_renderer(),
            tr::speakers_layout(),
            #[cfg(all(target_os = "macos", macinrender_output))]
            tr::speakers_atmos_label(),
            tr::speakers_metadata_compatibility(),
            #[cfg(all(target_os = "macos", macinrender_output))]
            tr::speakers_lfe_routing(),
        ],
        SettingsSection::WindowsPassthrough => vec![
            tr::engine_windows_passthrough(),
            tr::settings_windows_pipeline(),
            tr::settings_windows_configure_head(),
        ],
        SettingsSection::Headphones => vec![
            #[cfg(macinrender_output)]
            tr::settings_headphones_bypass(),
            tr::hptf_choose(),
            tr::hptf_search(),
            tr::hptf_separate(),
            tr::hptf_bass(),
            tr::hptf_tilt(),
            tr::hptf_save(),
            tr::hptf_response(),
        ],
        SettingsSection::Head => head_terms(),
        SettingsSection::Visual => vec![
            tr::visual_listener_avatar(),
            tr::visual_scene_overlays(),
            tr::visual_workspace(),
            tr::visual_element_labels(),
            tr::visual_object_loudness(),
            tr::visual_fade_silent(),
            tr::visual_meter_bank(),
            tr::visual_room(),
            tr::visual_import_png(),
        ],
        SettingsSection::Language => vec![tr::language_title()],
        SettingsSection::Library => vec![tr::playlist_add_folder()],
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
pub(super) fn find(query: &str) -> Vec<Hit> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};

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
    fn matches_in_the_interface_language() {
        crate::i18n::with_language(crate::i18n::Language::SimplifiedChinese, || {
            let hits = find(&tr::head_pitch());
            assert!(hits.iter().any(|h| h.section == SettingsSection::Head));
        });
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
                    (tr::head_bridge_panel(), Head, cfg!(posebridge_input)),
                ] {
                    let hits: Vec<_> = find(&label).into_iter().map(|h| h.section).collect();
                    assert_eq!(hits, present.then_some(section).as_slice(), "{label}");
                }
            });
        }
    }
}
