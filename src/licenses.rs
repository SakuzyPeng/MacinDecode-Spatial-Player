use std::time::{Duration, Instant};

use eframe::egui::{self, Rect, RichText, Ui, vec2};

use crate::app::settings_form::{self as form, Beside, Button, Setting};
use crate::app::settings_rows as rows;
use crate::i18n::{self, Language, Text, tr};
use crate::theme;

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

    /// The player's own name, version and licence, and which part is shown.
    fn draw_header(&mut self, ui: &mut Ui, total: usize) {
        const SIDE: f32 = 96.;
        const NAME: &str = "MacinDecode Spatial Player";
        const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));
        // With the queue docked below, stacking the icon can leave no room
        // after the filter and copy rows. Keep two rows for reading if possible.
        let compact = !form::paired(ui.max_rect()) && ui.available_height() < 8. * form::ROW;
        let narrow = if compact {
            Beside::Left(SIDE + 2. * form::INSET)
        } else {
            Beside::Above(2. * form::ROW)
        };
        let (picture, mut cells) = form::beside(ui, 2, narrow);
        let (version, license) = (cells.next(), cells.next());
        form::end_group(ui);
        let corner = picture.min + vec2(form::INSET, form::GAP);
        let icon = Rect::from_min_size(corner, vec2(SIDE, SIDE));
        let edge = egui::Stroke::new(1., theme::RULE);
        ui.painter()
            .rect(icon, 0., theme::STAGE, edge, egui::StrokeKind::Inside);
        crate::app_icon::paint(ui.painter(), icon.center(), 56.);
        let platform = format!("{} · {}", std::env::consts::OS, std::env::consts::ARCH);
        let (name, note) = if compact {
            (NAME, format!("{VERSION} · {platform}"))
        } else {
            let words = picture
                .with_min_x(icon.right())
                .with_min_y(icon.center().y - form::HALF)
                .with_max_y(icon.center().y + form::HALF);
            Setting::new(NAME, &tr::about_tagline()).plain(ui, version.at(words));
            (VERSION, platform)
        };
        let copied = self.copied_env_until.is_some_and(|t| Instant::now() < t);
        let label = copy_label(ui, copied, tr::about_copy_environment());
        let [copy] = Setting::new(name, &note).buttons(ui, version, [Button::new(&label)]);
        if copy.clicked() {
            ui.ctx().copy_text(environment_summary());
            self.copied_env_until = Some(Instant::now() + Duration::from_millis(1400));
        }
        Setting::new(&tr::about_license(), env!("CARGO_PKG_LICENSE")).choice(
            ui,
            license,
            &mut self.tab,
            &[
                (AboutTab::Overview, tr::about_overview()),
                (AboutTab::Licenses, tr::about_licenses_tab(total)),
            ],
            true,
        );
    }

    fn draw_overview(&mut self, ui: &mut Ui) {
        let available = compiled_capabilities();
        let mut cells = form::many(ui, available.len() + 1);
        for (capability, enabled) in available {
            let (state, ink) = if enabled {
                (tr::about_included(), crate::ui_kit::SUCCESS_TEXT)
            } else {
                (tr::about_unavailable(), theme::LABEL)
            };
            Setting::new(&capability.name(), &state)
                .ink(ink)
                .plain(ui, cells.next());
        }
        Setting::new(&tr::about_graphics(), "eframe 0.36 · wgpu").plain(ui, cells.next());
        form::end_group(ui);
        let openjoc = usize::from(cfg!(feature = "openjoc"));
        let mut cells = form::many(ui, 3 + openjoc);
        #[cfg(feature = "openjoc")]
        {
            let label = tr::about_open_repository();
            let [open] = Setting::new(
                crate::decoder::eac3::LABEL,
                "Apache License 2.0 · github.com/chyinan/OpenJOC",
            )
            .buttons(ui, cells.next(), [Button::new(&label)]);
            if open.clicked() {
                ui.ctx()
                    .open_url(egui::OpenUrl::new_tab("https://github.com/chyinan/OpenJOC"));
            }
        }
        let view = tr::about_view_notice();
        for (name, credit, key) in [
            (tr::about_sadie(), tr::about_sadie_credit(), "SADIE II D1"),
            (
                tr::about_demo_score(),
                tr::about_demo_credit(),
                "Mutopia-2015/09/02-2047",
            ),
        ] {
            let [open] =
                Setting::new(&name, &credit).buttons(ui, cells.next(), [Button::new(&view)]);
            if open.clicked() {
                key.clone_into(&mut self.filter);
                self.selected = None;
                self.tab = AboutTab::Licenses;
            }
        }
        let notices = if EMBEDDED {
            tr::about_embedded()
        } else {
            tr::about_development_note()
        };
        Setting::new(&tr::about_notice_bundle(), &notices).plain(ui, cells.next());
        form::end_group(ui);
    }

    /// The licences beside the text of the selected one, each with a scroll
    /// region of its own.
    fn draw_licenses(&mut self, ui: &mut Ui) {
        let entries = self.entries.get_or_insert_with(load);
        let query = self.filter.trim().to_lowercase();
        let matches: Vec<_> = entries
            .iter()
            .enumerate()
            .filter_map(|(i, entry)| entry.matching_heading(&query).map(|name| (i, name)))
            .collect();
        let count = format!("{} / {}", matches.len(), entries.len());
        let [] = form::filter(ui, &mut self.filter, &tr::about_search(), &count, []);
        form::end_group(ui);
        let Some((first, _)) = matches.first() else {
            let none = tr::about_no_match(self.filter.as_str());
            form::remark(ui, &none, theme::LABEL);
            return;
        };
        let mut selected = self
            .selected
            .filter(|index| matches.iter().any(|(i, _)| i == index))
            .unwrap_or(*first);
        let body = ui.available_rect_before_wrap();
        let [left, right] = form::panes(ui, body, 0.42);
        let mut list = rows::child(ui, left);
        let scroll = egui::ScrollArea::vertical()
            .id_salt("license-index")
            .auto_shrink([false, false]);
        rows::scroll(&mut list, scroll, |ui| {
            for (index, heading) in &matches {
                let row = form::row(ui);
                let users = &entries[*index].used_by;
                let chosen = *index == selected;
                let response = ui
                    .push_id(*index, |ui| {
                        Setting::new(heading, users).pick(ui, row, chosen, "")
                    })
                    .inner;
                if response.clicked() {
                    selected = *index;
                }
            }
        });
        self.selected = Some(selected);
        let entry = &entries[selected];
        let mut pane = rows::child(ui, right);
        let copied = self
            .copied_license
            .is_some_and(|(idx, t)| idx == selected && Instant::now() < t);
        let label = copy_label(&pane, copied, tr::about_copy());
        let row = form::row(&mut pane);
        let [copy] = Setting::new(&entry.heading.get(), &tr::about_license_text()).buttons(
            &mut pane,
            row,
            [Button::new(&label)],
        );
        if copy.clicked() {
            ui.ctx().copy_text(entry.text.clone());
            self.copied_license = Some((selected, Instant::now() + Duration::from_millis(1400)));
        }
        license_text(&mut pane, selected, entry);
    }
}

fn license_text(ui: &mut Ui, selected: usize, entry: &License) {
    egui::ScrollArea::vertical()
        .id_salt(("license-text", selected))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(20, 12))
                .show(ui, |ui| {
                    let users = RichText::new(&entry.used_by).size(11.5).color(theme::LABEL);
                    ui.add(egui::Label::new(users).wrap().selectable(true));
                    ui.add_space(10.);
                    let text = RichText::new(&entry.text)
                        .size(11.5)
                        .monospace()
                        .color(theme::TEXT);
                    ui.add(egui::Label::new(text).wrap().selectable(true));
                });
        });
}

/// A copy button's name, or for a moment that it was done.
fn copy_label(ui: &Ui, copied: bool, label: String) -> String {
    if copied {
        ui.ctx().request_repaint_after(Duration::from_millis(200));
        tr::about_copied()
    } else {
        label
    }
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

/// The version, the system and the features, for a report of a problem.
pub(crate) fn environment_summary() -> String {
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
