use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Layout, RichText, Stroke};

use crate::i18n::{self, Language, Text, tr};
use crate::theme;
use crate::ui_kit::{self, BadgeTone};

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
pub struct Window {
    pub open: bool,
    tab: AboutTab,
    filter: String,
    entries: Option<Vec<License>>,
    icon_texture: Option<egui::TextureHandle>,
    copied_env_until: Option<Instant>,
}

impl Window {
    pub fn draw(&mut self, context: &egui::Context) {
        if !self.open {
            return;
        }
        let entries_len = self.entries.get_or_insert_with(load).len();
        let remains_open = context.show_viewport_immediate(
            egui::ViewportId::from_hash_of("about-macindecode"),
            egui::ViewportBuilder::default()
                .with_title(tr::about_window_title())
                .with_icon(crate::app_icon::load())
                .with_inner_size([680.0, 580.0])
                .with_min_inner_size([520.0, 440.0]),
            |root, _class| {
                let close_requested = root.ctx().input(|input| input.viewport().close_requested());
                self.draw_contents(root, entries_len);
                !close_requested
            },
        );
        self.open = remains_open;
    }

    #[allow(clippy::too_many_lines)]
    fn draw_contents(&mut self, root: &mut egui::Ui, total_licenses: usize) {
        let icon = self.icon_texture.get_or_insert_with(|| {
            root.ctx().load_texture(
                "about-app-icon",
                crate::app_icon::about_image(),
                egui::TextureOptions::NEAREST,
            )
        });
        let icon_id = icon.id();

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::BACKGROUND))
            .show(root, |ui| {
                // Hero header
                egui::Frame::NONE
                    .fill(theme::SURFACE)
                    .inner_margin(egui::Margin::same(20))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            egui::Frame::NONE
                                .stroke(Stroke::new(1.0, ui_kit::BORDER_STRONG))
                                .show(ui, |ui| {
                                    ui.image((icon_id, egui::Vec2::splat(64.0)));
                                });
                            ui.add_space(12.0);
                            ui.vertical(|ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new("MacinDecode Spatial Player")
                                            .size(18.0)
                                            .strong()
                                            .color(theme::INK),
                                    );
                                    ui_kit::badge(
                                        ui,
                                        concat!("v", env!("CARGO_PKG_VERSION")),
                                        BadgeTone::Accent,
                                    );
                                    ui_kit::badge(
                                        ui,
                                        &format!(
                                            "{} · {}",
                                            std::env::consts::OS,
                                            std::env::consts::ARCH
                                        ),
                                        BadgeTone::Neutral,
                                    );
                                });
                                ui.add_space(3.0);
                                ui.label(
                                    RichText::new(tr::about_tagline())
                                        .size(12.0)
                                        .color(theme::MUTED),
                                );
                            });
                        });

                        ui.add_space(14.0);
                        ui_kit::horizontal_controls(ui, |ui| {
                            let overview = tr::about_overview();
                            let licenses = tr::about_licenses_tab(total_licenses);
                            ui_kit::segmented(
                                ui,
                                &mut self.tab,
                                &[
                                    (AboutTab::Overview, overview.as_str()),
                                    (AboutTab::Licenses, licenses.as_str()),
                                ],
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let copied = self
                                    .copied_env_until
                                    .is_some_and(|until| Instant::now() < until);
                                let label = if copied {
                                    tr::about_copied()
                                } else {
                                    tr::about_copy_environment()
                                };
                                if ui.button(label).clicked() {
                                    ui.ctx().copy_text(environment_summary());
                                    self.copied_env_until =
                                        Some(Instant::now() + Duration::from_millis(1400));
                                }
                                if copied {
                                    ui.ctx().request_repaint_after(Duration::from_millis(200));
                                }
                            });
                        });
                    });
                ui_kit::hairline(ui);

                // Scrollable body
                egui::Frame::NONE
                    .fill(theme::BACKGROUND)
                    .inner_margin(egui::Margin::same(20))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt(("about-scroll", self.tab as u8))
                            .auto_shrink([false, false])
                            .show(ui, |ui| match self.tab {
                                AboutTab::Overview => self.draw_overview(ui),
                                AboutTab::Licenses => self.draw_licenses(ui),
                            });
                    });
            });
    }

    #[allow(clippy::too_many_lines)]
    fn draw_overview(&mut self, ui: &mut egui::Ui) {
        ui_kit::section_title(ui, &tr::about_capabilities());
        ui_kit::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (capability, enabled) in compiled_capabilities() {
                    ui_kit::badge(
                        ui,
                        &capability.name(),
                        if enabled {
                            BadgeTone::Success
                        } else {
                            BadgeTone::Neutral
                        },
                    );
                }
            });
            ui.add_space(10.0);
            ui_kit::hairline(ui);
            ui.add_space(8.0);
            ui.columns(3, |cols| {
                cols[0].label(
                    RichText::new(tr::about_graphics())
                        .size(11.0)
                        .color(theme::MUTED),
                );
                cols[0].label(RichText::new("eframe 0.36 · wgpu").size(12.0).monospace());

                cols[1].label(
                    RichText::new(tr::about_license())
                        .size(11.0)
                        .color(theme::MUTED),
                );
                cols[1].label(RichText::new("MIT License").size(12.0).monospace());

                cols[2].label(
                    RichText::new(tr::about_notice_bundle())
                        .size(11.0)
                        .color(theme::MUTED),
                );
                cols[2].label(
                    RichText::new(if EMBEDDED {
                        tr::about_embedded()
                    } else {
                        tr::about_development()
                    })
                    .size(12.0)
                    .monospace(),
                );
            });
        });

        ui.add_space(16.0);
        ui_kit::section_title(ui, &tr::about_acknowledgements());
        ui_kit::card_flush(ui, |ui| {
            #[cfg(feature = "openjoc")]
            {
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui_kit::setting_row(
                            ui,
                            crate::decoder::eac3::LABEL,
                            Some("Apache License 2.0 · github.com/chyinan/OpenJOC"),
                            |ui| {
                                ui.hyperlink_to(
                                    tr::about_open_repository(),
                                    "https://github.com/chyinan/OpenJOC",
                                );
                            },
                        );
                    });
                ui_kit::hairline(ui);
            }
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui_kit::setting_row(
                        ui,
                        &tr::about_sadie(),
                        Some(&tr::about_sadie_credit()),
                        |ui| {
                            if ui.button(tr::about_view_notice()).clicked() {
                                self.filter = "SADIE".into();
                                self.tab = AboutTab::Licenses;
                            }
                        },
                    );
                });
            ui_kit::hairline(ui);
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui_kit::setting_row(
                        ui,
                        &tr::about_demo_score(),
                        Some(&tr::about_demo_credit()),
                        |ui| {
                            if ui.button(tr::about_view_notice()).clicked() {
                                self.filter = "CC BY".into();
                                self.tab = AboutTab::Licenses;
                            }
                        },
                    );
                });
        });

        if !EMBEDDED {
            ui.add_space(12.0);
            ui_kit::banner(ui, ui_kit::BannerTone::Neutral, |ui| {
                ui.label(
                    RichText::new(tr::about_development_note())
                        .size(11.5)
                        .color(theme::MUTED),
                );
            });
        }
    }

    fn draw_licenses(&mut self, ui: &mut egui::Ui) {
        let entries = self.entries.get_or_insert_with(load);
        let matches = ui
            .horizontal(|ui| {
                let search_width = (ui.available_width() - 140.0).max(180.0);
                ui_kit::search_bar(ui, &mut self.filter, &tr::about_search(), search_width);
                let filter = self.filter.trim().to_lowercase();
                let matches: Vec<_> = entries
                    .iter()
                    .enumerate()
                    .filter_map(|(index, license)| {
                        license
                            .matching_heading(&filter)
                            .map(|heading| (index, heading))
                    })
                    .collect();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui_kit::badge(
                        ui,
                        &format!("{} / {}", matches.len(), entries.len()),
                        BadgeTone::Neutral,
                    );
                });
                matches
            })
            .inner;
        ui.add_space(10.0);

        if matches.is_empty() {
            ui_kit::card(ui, |ui| {
                ui.label(RichText::new(tr::about_no_match(self.filter.trim())).color(theme::MUTED));
            });
            return;
        }

        for (index, heading) in matches {
            let license = &entries[index];
            ui_kit::card(ui, |ui| {
                egui::CollapsingHeader::new(
                    RichText::new(heading).size(12.5).strong().color(theme::INK),
                )
                .id_salt(("about-license", index))
                .show(ui, |ui| {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for item in license.used_by.split(", ").filter(|s| !s.is_empty()) {
                            ui_kit::badge(ui, item, BadgeTone::Neutral);
                        }
                    });
                    ui.add_space(8.0);
                    ui_kit::stage_box(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(tr::about_license_text().to_uppercase())
                                    .size(10.5)
                                    .strong()
                                    .color(theme::MUTED),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(egui::Button::new(tr::about_copy()).small())
                                    .clicked()
                                {
                                    ui.ctx().copy_text(license.text.clone());
                                }
                            });
                        });
                        ui.add_space(4.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(&license.text)
                                    .size(11.5)
                                    .monospace()
                                    .color(theme::TEXT),
                            )
                            .selectable(true)
                            .wrap(),
                        );
                    });
                });
            });
            ui.add_space(6.0);
        }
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
