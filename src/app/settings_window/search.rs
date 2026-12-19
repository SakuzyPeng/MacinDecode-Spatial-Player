//! Settings search: the sections and the settings they hold, by the names the
//! page shows them under, matched in the current interface language.
//!
//! The index is written out by hand rather than collected from what the page
//! draws: a section that is not open draws nothing, and search has to find
//! settings in exactly those.
use super::{ActiveEngine, SettingsSection, available_engines};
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

/// The settings a section holds, by their labels.
fn terms(section: SettingsSection) -> Vec<String> {
    match section {
        SettingsSection::Output => vec![
            tr::output_engine_section(),
            tr::output_policy_section(),
            tr::output_playback_mode(),
            tr::output_flow_section(),
            tr::leveling_title(),
        ],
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
            tr::speakers_atmos_label(),
            tr::speakers_metadata_compatibility(),
            tr::speakers_lfe_routing(),
        ],
        SettingsSection::WindowsPassthrough => vec![
            tr::engine_windows_passthrough(),
            tr::settings_windows_pipeline(),
            tr::endpoints_max_dynamic(),
            tr::endpoints_active_format(),
        ],
        SettingsSection::Headphones => vec![
            tr::settings_headphones_bypass(),
            tr::hptf_choose(),
            tr::hptf_search(),
            tr::hptf_separate(),
            tr::hptf_bass(),
            tr::hptf_tilt(),
            tr::hptf_save(),
            tr::hptf_response(),
        ],
        SettingsSection::Head => vec![
            tr::head_orientation(),
            tr::head_yaw(),
            tr::head_pitch(),
            tr::head_roll(),
            tr::head_recenter(),
            tr::head_source_manual(),
            tr::head_source_airpods(),
            tr::head_source_posebridge(),
            tr::head_source_off(),
            tr::head_bridge_panel(),
        ],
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
    fn only_sections_this_build_shows_are_offered() {
        let windows = SettingsSection::WindowsPassthrough;
        let shown = available_engines().iter().any(|e| e.section() == windows);
        assert_eq!(
            find(&tr::settings_windows_pipeline())
                .iter()
                .any(|h| h.section == windows),
            shown
        );
    }
}
