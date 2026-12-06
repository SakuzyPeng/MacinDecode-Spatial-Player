use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Layout, RichText, Stroke};

use crate::theme;
use crate::ui_kit::{self, BadgeTone};

pub const EMBEDDED: bool = matches!(env!("MACINDECODE_HAS_LICENSES").as_bytes(), b"true");

pub struct License {
    pub name: String,
    pub heading: String,
    pub text: String,
    pub used_by: String,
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
                .map(|license| {
                    let first = license["used_by"][0]["crate"]["name"]
                        .as_str()
                        .unwrap_or("dependency");
                    let count = license["used_by"].as_array().map_or(0, Vec::len);
                    let name = license["name"].as_str().unwrap_or("License");
                    let heading = if count > 1 {
                        format!("{name} · {count} dependencies")
                    } else {
                        format!("{name} · {first}")
                    };
                    License {
                        heading,
                        name: license["name"].as_str().unwrap_or("License").into(),
                        text: license["text"].as_str().unwrap_or_default().into(),
                        used_by: license["used_by"]
                            .as_array()
                            .into_iter()
                            .flatten()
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
                }),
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
                .with_title("About MacinDecode Spatial Player")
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
                crate::app_icon::color_image(),
                egui::TextureOptions::LINEAR,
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
                                .fill(theme::STAGE)
                                .stroke(Stroke::new(1.0, ui_kit::BORDER_STRONG))
                                .inner_margin(egui::Margin::same(4))
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Image::new((icon_id, egui::vec2(56.0, 56.0)))
                                            .fit_to_exact_size(egui::vec2(56.0, 56.0)),
                                    );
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
                                    RichText::new(
                                        "Object-based spatial audio decoder, 3D scene visualiser, and independent SAF HRTF / Room Renderer.",
                                    )
                                    .size(12.0)
                                    .color(theme::MUTED),
                                );
                            });
                        });

                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            let lic_tab_label = format!("Third-party Licenses ({total_licenses})");
                            ui_kit::segmented(
                                ui,
                                &mut self.tab,
                                &[
                                    (AboutTab::Overview, "Overview"),
                                    (AboutTab::Licenses, lic_tab_label.as_str()),
                                ],
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let copied = self
                                    .copied_env_until
                                    .is_some_and(|until| Instant::now() < until);
                                let label = if copied {
                                    "Copied ✓"
                                } else {
                                    "Copy environment info"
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
        ui_kit::section_title(ui, "Compiled Capabilities");
        ui_kit::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (name, enabled) in compiled_capabilities() {
                    ui_kit::badge(
                        ui,
                        name,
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
                    RichText::new("UI / Graphics")
                        .size(11.0)
                        .color(theme::MUTED),
                );
                cols[0].label(RichText::new("eframe 0.36 · wgpu").size(12.0).monospace());

                cols[1].label(RichText::new("License").size(11.0).color(theme::MUTED));
                cols[1].label(RichText::new("MIT License").size(12.0).monospace());

                cols[2].label(
                    RichText::new("Notice bundle")
                        .size(11.0)
                        .color(theme::MUTED),
                );
                cols[2].label(
                    RichText::new(if EMBEDDED {
                        "Embedded (Release)"
                    } else {
                        "Development build"
                    })
                    .size(12.0)
                    .monospace(),
                );
            });
        });

        ui.add_space(16.0);
        ui_kit::section_title(ui, "Key Acknowledgements");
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
                                    "Open repository ↗",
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
                        "SADIE II D1 HRIR Dataset",
                        Some("University of York · Apache License 2.0"),
                        |ui| {
                            if ui.button("View notice").clicked() {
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
                        "Canon per 3 Violini e Basso (Built-in Demo Score)",
                        Some("Mutopia-2015/09/02-2047 · CC BY 4.0 · Synthesised in real time"),
                        |ui| {
                            if ui.button("View notice").clicked() {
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
                    RichText::new(
                        "Development build: the installer build embeds the complete third-party dependency notices.",
                    )
                    .size(11.5)
                    .color(theme::MUTED),
                );
            });
        }
    }

    fn draw_licenses(&mut self, ui: &mut egui::Ui) {
        let entries = self.entries.get_or_insert_with(load);
        let filter_lower = self.filter.trim().to_lowercase();
        let matched_count = entries
            .iter()
            .filter(|license| {
                filter_lower.is_empty()
                    || license.name.to_lowercase().contains(&filter_lower)
                    || license.heading.to_lowercase().contains(&filter_lower)
                    || license.used_by.to_lowercase().contains(&filter_lower)
            })
            .count();

        ui.horizontal(|ui| {
            let search_width = (ui.available_width() - 140.0).max(180.0);
            ui_kit::search_bar(
                ui,
                &mut self.filter,
                "Search dependencies, crates, or licenses…",
                search_width,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui_kit::badge(
                    ui,
                    &format!("{matched_count} / {}", entries.len()),
                    BadgeTone::Neutral,
                );
            });
        });
        ui.add_space(10.0);

        if matched_count == 0 {
            ui_kit::card(ui, |ui| {
                ui.label(
                    RichText::new(format!("No licenses matching \"{}\".", self.filter.trim()))
                        .color(theme::MUTED),
                );
            });
            return;
        }

        for (index, license) in entries.iter().enumerate() {
            if !filter_lower.is_empty()
                && !license.name.to_lowercase().contains(&filter_lower)
                && !license.heading.to_lowercase().contains(&filter_lower)
                && !license.used_by.to_lowercase().contains(&filter_lower)
            {
                continue;
            }
            ui_kit::card(ui, |ui| {
                egui::CollapsingHeader::new(
                    RichText::new(&license.heading)
                        .size(12.5)
                        .strong()
                        .color(theme::INK),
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
                                RichText::new("LICENSE TEXT")
                                    .size(10.5)
                                    .strong()
                                    .color(theme::MUTED),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.add(egui::Button::new("Copy").small()).clicked() {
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

fn compiled_capabilities() -> [(&'static str, bool); 5] {
    [
        ("AC-4 Decode", cfg!(feature = "decode")),
        ("APAC / CAC", cfg!(feature = "decode")),
        ("E-AC-3 JOC · OpenJOC", cfg!(feature = "openjoc")),
        ("MacinRender Room", cfg!(feature = "macinrender")),
        ("PoseBridge IMU", cfg!(feature = "posebridge")),
    ]
}

fn environment_summary() -> String {
    let caps: Vec<&str> = compiled_capabilities()
        .into_iter()
        .filter_map(|(name, on)| on.then_some(name))
        .collect();
    format!(
        "MacinDecode Spatial Player v{}\nOS/Arch: {} ({})\nFeatures: {}\nNotices: {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        caps.join(", "),
        if EMBEDDED { "embedded" } else { "dev" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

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
