use std::time::{Duration, Instant};

use eframe::egui::{self, Rect, RichText, Ui, pos2, vec2};

use crate::app::settings_rows::{self as rows, Style};
use crate::i18n::{self, Language, Text, tr};
use crate::theme;
use crate::ui_kit::NAV_CELL_HEIGHT as CELL;

pub const EMBEDDED: bool = matches!(env!("MACINDECODE_HAS_LICENSES").as_bytes(), b"true");

pub struct License {
    pub name: String,
    pub heading: Text,
    pub text: String,
    pub used_by: String,
}

impl License {
    fn from_report(license: &serde_json::Value) -> Self {
        let name = license["name"].as_str().unwrap_or("License");
        let users = license["used_by"].as_array().map_or(&[][..], Vec::as_slice);
        let heading = match users {
            [] => name.into(),
            [one] => {
                let first = one["crate"]["name"].as_str().unwrap_or("dependency");
                format!("{name} · {first}").into()
            }
            _ => {
                let name = name.to_owned();
                let count = users.len();
                Text::from(move || tr::about_license_group(count, name.as_str()))
            }
        };
        Self {
            heading,
            name: name.into(),
            text: license["text"].as_str().unwrap_or_default().into(),
            used_by: users
                .iter()
                .map(|used| {
                    format!(
                        "{} {}",
                        used["crate"]["name"].as_str().unwrap_or_default(),
                        used["crate"]["version"].as_str().unwrap_or_default()
                    )
                })
                .collect::<Vec<_>>()
                .join(", "),
        }
    }

    fn matching_heading(&self, filter_lower: &str) -> Option<String> {
        let heading = self.heading.get();
        (filter_lower.is_empty()
            || self.name.to_lowercase().contains(filter_lower)
            || heading.to_lowercase().contains(filter_lower)
            || self.used_by.to_lowercase().contains(filter_lower))
        .then_some(heading)
    }
}

/// An attribution that is not a crate, and so cannot come from cargo-about.
///
/// The demo track's notes were transcribed from a Mutopia typesetting. The
/// composition is public domain and the synthesis is ours, but the typesetting
/// is neither, so it is credited whether or not this build embedded the
/// dependency notices -- a development build shows an empty list otherwise,
/// and the obligation does not depend on how the binary was made.
fn demo_score() -> License {
    License {
        name: "CC BY 4.0".into(),
        heading: "CC BY 4.0 · Canon per 3 Violini e Basso (demo score)".into(),
        used_by: "Canon per 3 Violini e Basso, Mutopia-2015/09/02-2047".into(),
        text: "The built-in demo plays Johann Pachelbel's Canon in D \
               (Canon per 3 Violini e Basso, 1694), which is in the public domain. \
               It is synthesised in real time by this application; no recording is \
               included.\n\n\
               The notes were transcribed from the LilyPond typesetting published by \
               the Mutopia Project as Mutopia-2015/09/02-2047, maintained by \
               Michael Fischer v. Mollard, which is licensed under the Creative \
               Commons Attribution 4.0 International licence \
               (https://creativecommons.org/licenses/by/4.0/).\n\n\
               Source: https://www.mutopiaproject.org/"
            .into(),
    }
}

pub fn load() -> Vec<License> {
    let data: serde_json::Value =
        serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/licenses.json")))
            .expect("Embedded license report must be valid JSON");
    let sadie = License {
        name: "Apache License 2.0".into(),
        heading: "Apache License 2.0 · SADIE II D1 HRIR".into(),
        used_by: "SADIE II D1 · University of York".into(),
        text: concat!(
            include_str!("../assets/hrtf/NOTICE.txt"),
            "\n",
            include_str!("../assets/hrtf/LICENSE-APACHE.txt")
        )
        .into(),
    };
    [demo_score(), sadie]
        .into_iter()
        .chain(
            data["licenses"]
                .as_array()
                .into_iter()
                .flatten()
                .map(License::from_report),
        )
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum AboutTab {
    #[default]
    Overview,
    Licenses,
}

#[derive(Default)]
pub struct Page {
    tab: AboutTab,
    filter: String,
    selected: Option<usize>,
    entries: Option<Vec<License>>,
    copied_env_until: Option<Instant>,
    copied_license: Option<(usize, Instant)>,
}

impl Page {
    pub fn draw(&mut self, ui: &mut Ui) {
        let total = self.entries.get_or_insert_with(load).len();
        self.draw_header(ui, total);
        match self.tab {
            AboutTab::Overview => {
                let scroll = egui::ScrollArea::vertical()
                    .id_salt("about-overview")
                    .auto_shrink([false, false]);
                rows::scroll(ui, scroll, |ui| self.draw_overview(ui));
            }
            AboutTab::Licenses => self.draw_licenses(ui),
        }
    }

    fn draw_header(&mut self, ui: &mut Ui, total: usize) {
        let band = rows::band(ui, CELL * 2.);
        let columns = rows::Columns::new(band);
        let [icon, right] = rows::at(ui, band, columns.name_end);
        ui.painter().rect_filled(icon.shrink(0.5), 0., theme::STAGE);
        crate::app_icon::paint(ui.painter(), icon.center(), 56.);
        let heading = right.with_max_y(right.bottom() - crate::ui_kit::table::HEADER);
        let (description, platform) = if heading.width() >= 400. {
            let [description, platform] = rows::at(ui, heading, columns.actions_start);
            (description, Some(platform))
        } else {
            (heading, None)
        };
        let name = description.with_max_y(description.top() + 37.);
        let title = concat!("MacinDecode Spatial Player  v", env!("CARGO_PKG_VERSION"));
        let mut title_ui = rows::child(ui, name);
        title_ui.put(
            name.shrink2(vec2(10., 0.)),
            egui::Label::new(RichText::new(title).size(14.).color(theme::TEXT).strong())
                .truncate()
                .halign(egui::Align::Min),
        );
        if let Some(platform) = platform {
            let (os, license) = halves(platform);
            rows::reading(
                ui,
                os,
                &format!("{} · {}", std::env::consts::OS, std::env::consts::ARCH),
            );
            rows::text(ui, license, env!("CARGO_PKG_LICENSE"), theme::LABEL);
        }
        rows::text(
            ui,
            description.with_min_y(name.bottom()),
            &tr::about_tagline(),
            theme::TEXT_SECONDARY,
        );
        let controls = right.with_min_y(heading.bottom());
        let [tabs, rest] = rows::at(ui, controls, columns.control_end);
        let [_, copy] = rows::at(ui, rest, columns.actions_start);
        rows::choices(
            ui,
            tabs,
            "about-tabs",
            &mut self.tab,
            &[
                (AboutTab::Overview, tr::about_overview()),
                (AboutTab::Licenses, tr::about_licenses_tab(total)),
            ],
            true,
        );
        let copied = self.copied_env_until.is_some_and(|t| Instant::now() < t);
        if copy_button(ui, copy, copied, &tr::about_copy_environment()) {
            ui.ctx().copy_text(environment_summary());
            self.copied_env_until = Some(Instant::now() + Duration::from_millis(1400));
        }
    }

    fn draw_overview(&mut self, ui: &mut Ui) {
        let available = compiled_capabilities();
        let count = available.iter().filter(|(_, v)| *v).count();
        let band = rows::band(ui, CELL);
        let columns = rows::Columns::new(band);
        let [title, items] = rows::at(ui, band, columns.name_end);
        pair(
            ui,
            title,
            &tr::about_capabilities(),
            &format!("{count} / {}", available.len()),
            theme::TEXT,
        );
        for (i, (cap, enabled)) in available.iter().enumerate() {
            let r = rows::part(items, i, available.len());
            let name = cap.name();
            let compact = match cap {
                Capability::OpenJoc => "E-AC-3 JOC",
                Capability::Room => "MacinRender",
                Capability::PoseBridge => "PoseBridge",
                _ => &name,
            };
            let state = if *enabled {
                tr::about_included()
            } else {
                tr::about_unavailable()
            };
            pair(
                ui,
                r,
                compact,
                &state,
                if *enabled {
                    theme::SUCCESS
                } else {
                    theme::MUTED
                },
            );
            ui.interact(r, ui.id().with(("about-cap", i)), egui::Sense::hover())
                .on_hover_text(name);
        }
        let build = rows::band(ui, CELL);
        let specs = rows::label(ui, build, &tr::about_build());
        let notices = if EMBEDDED {
            tr::about_embedded()
        } else {
            tr::about_development()
        };
        for (i, (key, value)) in [
            (tr::about_graphics(), "eframe 0.36 · wgpu"),
            (tr::about_license(), env!("CARGO_PKG_LICENSE")),
            (tr::about_notice_bundle(), notices.as_str()),
        ]
        .into_iter()
        .enumerate()
        {
            pair(ui, rows::part(specs, i, 3), &key, value, theme::TEXT);
        }
        let mut table = rows::Rows::default();
        #[cfg(feature = "openjoc")]
        {
            let line = table.row(ui, crate::decoder::eac3::LABEL);
            let [credit, action] = rows::at(ui, line, columns.actions_start);
            rows::text(
                ui,
                credit,
                "Apache License 2.0 · github.com/chyinan/OpenJOC",
                theme::LABEL,
            );
            if rows::action(ui, action, &tr::about_open_repository(), Style::Plain, true).clicked()
            {
                ui.ctx()
                    .open_url(egui::OpenUrl::new_tab("https://github.com/chyinan/OpenJOC"));
            }
        }
        for (name, credit, key) in [
            (tr::about_sadie(), tr::about_sadie_credit(), "SADIE II D1"),
            (
                tr::about_demo_score(),
                tr::about_demo_credit(),
                "Mutopia-2015/09/02-2047",
            ),
        ] {
            let line = table.row(ui, &name);
            let [credit_cell, action] = rows::at(ui, line, columns.actions_start);
            rows::text(ui, credit_cell, &credit, theme::LABEL);
            if rows::action(ui, action, &tr::about_view_notice(), Style::Plain, true).clicked() {
                key.clone_into(&mut self.filter);
                self.selected = None;
                self.tab = AboutTab::Licenses;
            }
        }
        if !EMBEDDED {
            let row = table.full(ui);
            rows::text(ui, row, &tr::about_development_note(), theme::LABEL);
        }
    }

    fn draw_licenses(&mut self, ui: &mut Ui) {
        let entries = self.entries.get_or_insert_with(load);
        let mut table = rows::Rows::default();
        let line = table.row(ui, &tr::about_licenses());
        let columns = rows::Columns::new(ui.max_rect());
        let [input, count] = rows::at(ui, line, columns.actions_mid);
        rows::filter(ui, input, &mut self.filter, &tr::about_search());
        let query = self.filter.trim().to_lowercase();
        let matches: Vec<_> = entries
            .iter()
            .enumerate()
            .filter_map(|(i, entry)| entry.matching_heading(&query).map(|name| (i, name)))
            .collect();
        rows::reading(ui, count, &format!("{} / {}", matches.len(), entries.len()));
        let Some((first, _)) = matches.first() else {
            let row = table.full(ui);
            rows::text(
                ui,
                row,
                &tr::about_no_match(self.filter.as_str()),
                theme::LABEL,
            );
            return;
        };
        let mut selected = self
            .selected
            .filter(|index| matches.iter().any(|(i, _)| i == index))
            .unwrap_or(*first);
        let body = ui.available_rect_before_wrap();
        let [left, right] = rows::at(ui, body, columns.control_mid);
        let mut list = rows::child(ui, left);
        let scroll = egui::ScrollArea::vertical()
            .id_salt("license-index")
            .auto_shrink([false, false]);
        rows::scroll(&mut list, scroll, |ui| {
            for (index, heading) in &matches {
                let row = rows::band(ui, CELL);
                let response = rows::list_item(ui, row, heading, *index == selected, true);
                let (name, users) = halves(row);
                rows::text(
                    ui,
                    name,
                    heading,
                    if selected == *index {
                        theme::ACCENT_TEXT
                    } else {
                        theme::TEXT
                    },
                );
                rows::text(ui, users, &entries[*index].used_by, theme::LABEL);
                if response.clicked() {
                    selected = *index;
                }
            }
        });
        self.selected = Some(selected);
        let entry = &entries[selected];
        let mut pane = rows::child(ui, right);
        let heading = rows::band(&mut pane, crate::ui_kit::table::HEADER);
        let [name, copy] = rows::at(&pane, heading, columns.actions_mid);
        rows::text(&mut pane, name, &entry.heading.get(), theme::INK);
        let copied = self
            .copied_license
            .is_some_and(|(idx, t)| idx == selected && Instant::now() < t);
        if copy_button(&mut pane, copy, copied, &tr::about_copy()) {
            ui.ctx().copy_text(entry.text.clone());
            self.copied_license = Some((selected, Instant::now() + Duration::from_millis(1400)));
        }
        egui::ScrollArea::vertical()
            .id_salt(("license-text", selected))
            .auto_shrink([false, false])
            .show(&mut pane, |ui| {
                egui::Frame::NONE.inner_margin(12).show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&entry.used_by).size(11.5).color(theme::LABEL),
                        )
                        .wrap()
                        .selectable(true),
                    );
                    ui.add_space(10.);
                    ui.add(
                        egui::Label::new(
                            RichText::new(&entry.text)
                                .size(11.5)
                                .monospace()
                                .color(theme::TEXT),
                        )
                        .wrap()
                        .selectable(true),
                    );
                });
            });
    }
}

fn halves(cell: Rect) -> (Rect, Rect) {
    (
        cell.with_max_y(cell.center().y),
        cell.with_min_y(cell.center().y),
    )
}

fn pair(ui: &mut Ui, cell: Rect, key: &str, value: &str, colour: egui::Color32) {
    let (top, bottom) = halves(cell);
    ui.painter().line_segment(
        [
            pos2(cell.right() - 0.5, cell.top()),
            pos2(cell.right() - 0.5, cell.bottom()),
        ],
        egui::Stroke::new(1., theme::RULE_SOFT),
    );
    rows::text(ui, top, key, theme::LABEL);
    rows::text(ui, bottom, value, colour);
}

fn copy_button(ui: &mut Ui, rect: Rect, copied: bool, label: &str) -> bool {
    if copied {
        ui.ctx().request_repaint_after(Duration::from_millis(200));
    }
    let text = if copied {
        tr::about_copied()
    } else {
        label.to_owned()
    };
    rows::action(ui, rect, &text, Style::Plain, true).clicked()
}

/// What this binary was compiled with. The window names each one in the
/// interface language; the copied environment summary keeps the English name.
#[derive(Clone, Copy)]
enum Capability {
    Ac4,
    Apac,
    OpenJoc,
    Room,
    PoseBridge,
}

impl Capability {
    fn name(self) -> String {
        match self {
            Self::Ac4 => tr::about_capability_ac4(),
            Self::Apac => tr::about_capability_apac(),
            Self::OpenJoc => format!("E-AC-3 JOC · {}", crate::decoder::OPENJOC_LABEL),
            Self::Room => tr::about_capability_room(),
            Self::PoseBridge => tr::about_capability_posebridge(),
        }
    }
}

fn compiled_capabilities() -> [(Capability, bool); 5] {
    [
        (Capability::Ac4, cfg!(feature = "decode")),
        (Capability::Apac, cfg!(feature = "decode")),
        (Capability::OpenJoc, cfg!(feature = "openjoc")),
        (Capability::Room, cfg!(macinrender_output)),
        (Capability::PoseBridge, cfg!(posebridge_input)),
    ]
}

fn environment_summary() -> String {
    let caps = i18n::with_language(Language::English, || {
        compiled_capabilities()
            .into_iter()
            .filter(|&(_, on)| on)
            .map(|(capability, _)| capability.name())
            .collect::<Vec<_>>()
            .join(", ")
    });
    format!(
        "MacinDecode Spatial Player v{}\nOS/Arch: {} ({})\nFeatures: {}\nNotices: {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        caps,
        if EMBEDDED { "embedded" } else { "dev" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn license_groups_follow_the_language_in_headings_and_search() {
        let mut report = serde_json::json!({
            "name": "Apache License 2.0",
            "text": "Original notice",
            "used_by": [
                {"crate": {"name": "first", "version": "1.0"}},
                {"crate": {"name": "second", "version": "2.0"}}
            ]
        });
        let group = License::from_report(&report);
        report["used_by"].as_array_mut().unwrap().pop();
        let single = License::from_report(&report);
        assert_eq!(
            group.matching_heading("dependencies").as_deref(),
            Some("Apache License 2.0 · 2 dependencies")
        );
        i18n::with_language(Language::SimplifiedChinese, || {
            assert_eq!(
                group.matching_heading("依赖项").as_deref(),
                Some("Apache License 2.0 · 2 个依赖项")
            );
            assert!(group.matching_heading("dependencies").is_none());
            assert!(group.matching_heading("second").is_some());
            assert_eq!(group.text, "Original notice");
            assert_eq!(single.heading.get(), "Apache License 2.0 · first");
        });
    }

    /// The window follows the interface language, but what it copies goes
    /// into bug reports and stays English.
    #[test]
    fn the_copied_environment_stays_english_in_any_language() {
        let english = environment_summary();
        i18n::with_language(Language::SimplifiedChinese, || {
            assert_eq!(environment_summary(), english);
            assert_eq!(Capability::Ac4.name(), "AC-4 解码");
        });
        if cfg!(feature = "decode") {
            assert!(english.contains("AC-4 Decode"), "{english}");
        }
    }

    #[test]
    fn openjoc_keeps_its_experimental_label_even_on_a_disabled_badge() {
        let expected = "E-AC-3 JOC · OpenJOC · Experimental third-party";
        for language in Language::ALL {
            i18n::with_language(language, || {
                assert_eq!(Capability::OpenJoc.name(), expected);
                assert_eq!(
                    environment_summary().contains(expected),
                    cfg!(feature = "openjoc")
                );
            });
        }
    }

    #[test]
    fn the_demo_score_is_credited_in_every_build() {
        // cargo-about only reports crates, and a development build embeds an
        // empty report, so nothing in the generated list would carry this. The
        // obligation does not depend on how the binary was made.
        let first = load().into_iter().next().expect("an About entry");
        assert_eq!(first.name, "CC BY 4.0");
        assert!(first.used_by.contains("Mutopia-2015/09/02-2047"));
        assert!(
            first.text.contains("Michael Fischer v. Mollard"),
            "the attribution must name the maintainer it credits"
        );
        assert!(
            first
                .text
                .contains("no recording is\n               included")
                || first.text.contains("no recording is included"),
            "and must say the audio is synthesised rather than recorded"
        );
    }
}
