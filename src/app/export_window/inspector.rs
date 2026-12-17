//! Window-local navigation. Only the output settings are persisted.
use super::{
    Camera, Config, Motion, PAPER_PRESETS, PanEdit, Preset, ProjectionMode, Window, hdr_levels,
    motion_slider, theme, ui_kit,
};
use crate::{
    app::{MeterReadout, lyric_ui},
    export::config::{AudioMode, AudioTrack, Curve, Levels, Quality, SIZES, Sound},
    lyrics::Mode,
};
use eframe::egui::{self, Align, Layout, RichText, Ui, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Tab {
    Scene,
    Color,
    Output,
}

impl Tab {
    fn bar(&mut self, ui: &mut Ui, hdr: bool) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            ui.spacing_mut().button_padding.x = 2.;
            let width = ui.available_width() / 3.;
            for (tab, label) in [
                (Self::Scene, "Scene"),
                (Self::Color, "Color & HDR"),
                (Self::Output, "Output"),
            ] {
                let selected = *self == tab;
                let button =
                    egui::Button::new(RichText::new(label).size(12.).strong().color(if selected {
                        theme::INK
                    } else {
                        theme::MUTED
                    }))
                    .selected(selected)
                    .fill(if selected {
                        theme::SURFACE
                    } else {
                        theme::STAGE
                    })
                    .stroke(egui::Stroke::new(1., theme::BORDER));
                let response = ui.add_sized([width, 36.], button);
                let rect = response.rect;
                if response.clicked() {
                    *self = tab;
                }
                if selected || response.hovered() {
                    ui.painter().hline(
                        rect.x_range(),
                        rect.bottom() - 1.,
                        egui::Stroke::new(
                            2.,
                            if selected {
                                theme::ACCENT
                            } else {
                                ui_kit::BORDER_STRONG
                            },
                        ),
                    );
                }
                if tab == Self::Color {
                    let marker = egui::Rect::from_center_size(
                        rect.right_center() - vec2(8., 0.),
                        vec2(5., 5.),
                    );
                    ui.painter().rect_filled(
                        marker,
                        0.,
                        if hdr {
                            theme::ACCENT
                        } else {
                            ui_kit::BORDER_STRONG
                        },
                    );
                }
            }
        });
    }
}

impl Window {
    pub(in crate::app) fn settings_panel(
        &mut self,
        root: &mut Ui,
        c: &mut Config,
        supports_msaa: impl Fn(u32) -> bool,
        live_camera: Camera,
    ) {
        let busy = self.job.is_some();
        egui::Panel::right("export-controls")
            .exact_size((root.available_width() * 0.4).min(430.))
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(theme::BACKGROUND)
                    .stroke(egui::Stroke::new(1., theme::BORDER)),
            )
            .show(root, |ui| {
                ui_kit::compact_controls(ui);
                self.tab.bar(ui, c.hdr);
                egui::ScrollArea::vertical()
                    .id_salt(("export-settings", self.tab))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::NONE.inner_margin(9.).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add_enabled_ui(!busy, |ui| match self.tab {
                                Tab::Scene => self.scene_controls(ui, c, live_camera),
                                Tab::Color => self.color_controls(ui, c),
                                Tab::Output => self.output_controls(ui, c, &supports_msaa),
                            });
                        });
                    });
            });
        if c.motion != Motion::Pan || c.lyrics.mode == Mode::Page {
            self.finish_pan(c, false);
        }
    }

    fn scene_controls(&mut self, ui: &mut Ui, c: &mut Config, live_camera: Camera) {
        if c.lyrics.mode != Mode::Page {
            self.camera_controls(ui, c, live_camera);
            self.stage_controls(ui, c);
        }
        self.lyric_controls(ui, c);
    }

    fn camera_controls(&mut self, ui: &mut Ui, c: &mut Config, live_camera: Camera) {
        ui_kit::section_title(ui, "Camera & motion");
        ui_kit::card(ui, |ui| {
            ui_kit::horizontal_controls(ui, |ui| {
                let mut persp = self.stage.camera.projection_mode() == ProjectionMode::Perspective;
                if ui_kit::segmented(ui, &mut persp, &[(false, "Ortho"), (true, "Persp")]) {
                    self.stage.camera.toggle_projection();
                }
                if ui_kit::secondary_button(ui, "Sync from player").clicked() {
                    self.stage.camera = live_camera;
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (p, name) in [
                    (Preset::Iso, "Iso"),
                    (Preset::Back, "Back"),
                    (Preset::Side, "Side"),
                    (Preset::Top, "Top"),
                ] {
                    if ui_kit::secondary_button(ui, name).clicked() {
                        self.stage
                            .camera
                            .apply_preset(p, c.size[0] as f32 / c.size[1] as f32);
                        self.stage.camera.advance(1.);
                    }
                }
            });
            ui_kit::hairline(ui);
            if ui_kit::segmented(
                ui,
                &mut c.motion,
                &[
                    (Motion::Static, "Static"),
                    (Motion::Sway, "Sway"),
                    (Motion::Orbit, "360° orbit"),
                    (Motion::Pan, "2-point pan"),
                ],
            ) {
                self.finish_pan(c, false);
            }
            match c.motion {
                Motion::Static => {
                    ui.weak("Drag the preview to set the view.");
                }
                Motion::Sway => {
                    motion_slider(ui, &mut c.sway[0], 0.0..=60., "Yaw ±°");
                    motion_slider(ui, &mut c.sway[1], 0.0..=20., "Pitch ±°");
                    motion_slider(ui, &mut c.sway_period, 4.0..=60., "Period (s)");
                    choice_row(
                        ui,
                        "Curve",
                        &mut c.curve,
                        &[
                            (Curve::Sine, "Sine"),
                            (Curve::EaseSquared, "Ease²"),
                            (Curve::Linear, "Linear"),
                        ],
                    );
                }
                Motion::Orbit => {
                    motion_slider(ui, &mut c.orbit_period, 12.0..=120., "Period (s)");
                    motion_slider(ui, &mut c.orbit_pitch, 0.0..=18., "Pitch wave °");
                    ui_kit::toggle_row(ui, "Clockwise", None, &mut c.clockwise);
                }
                Motion::Pan => self.pan_controls(ui, c),
            }
        });
    }

    fn pan_controls(&mut self, ui: &mut Ui, c: &mut Config) {
        for (index, label) in ["Edit start", "Edit end"].into_iter().enumerate() {
            let editing = self
                .editing_pan
                .as_ref()
                .is_some_and(|e| e.endpoint == index);
            let [az, el] = c.pan[index];
            ui_kit::horizontal_controls(ui, |ui| {
                ui.monospace(format!("{az:+.0}° / {el:+.0}°"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if editing {
                        if ui_kit::primary_button(ui, "Use this angle").clicked() {
                            self.finish_pan(c, true);
                        }
                    } else {
                        if ui_kit::secondary_button(ui, label).clicked() {
                            self.begin_pan(c, index);
                        }
                        ui.add_enabled_ui(self.editing_pan.is_none(), |ui| {
                            if ui_kit::secondary_button(ui, "View").clicked() {
                                self.playing = false;
                                self.carry = 0.;
                                self.frame = if index == 0 {
                                    0
                                } else {
                                    self.timeline(c).frame_count().saturating_sub(1)
                                };
                            }
                        });
                    }
                });
            });
        }
        ui.add_enabled_ui(self.editing_pan.is_none(), |ui| {
            if ui_kit::secondary_button(ui, "Swap start & end").clicked() {
                c.pan.swap(0, 1);
            }
        });
    }

    pub(super) fn begin_pan(&mut self, c: &Config, endpoint: usize) {
        let original = self
            .editing_pan
            .as_ref()
            .map_or(self.stage.camera, |edit| edit.original);
        self.editing_pan = Some(PanEdit { endpoint, original });
        let [az, el] = c.pan[endpoint];
        self.stage.camera = original.with_angles(az, el);
        self.playing = false;
        self.carry = 0.;
    }

    pub(super) fn finish_pan(&mut self, c: &mut Config, confirm: bool) {
        let Some(edit) = self.editing_pan.take() else {
            return;
        };
        if confirm {
            let draft = self.stage.camera;
            c.pan[edit.endpoint] = [draft.azimuth_degrees(), draft.elevation_degrees()];
            // Projection and zoom are shared by both endpoints. The static
            // view keeps its original angles when leaving Pan.
            self.stage.camera = draft.with_angles(
                edit.original.azimuth_degrees(),
                edit.original.elevation_degrees(),
            );
        } else {
            self.stage.camera = edit.original;
        }
    }

    fn stage_controls(&self, ui: &mut Ui, c: &mut Config) {
        ui_kit::section_title(ui, "Stage overlays");
        ui_kit::card(ui, |ui| {
            let hidden = self.stage.lyric_style(c).hides_objects();
            if hidden {
                ui.weak("Hide objects is enabled on the lyrics display.");
            }
            ui.add_enabled_ui(!hidden, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.toggle_value(&mut c.labels, "Object IDs")
                        .on_hover_text("Show channel names or object numbers on the faces.");
                    ui.add_enabled_ui(c.labels, |ui| {
                        ui.toggle_value(&mut c.db, "+ dB")
                            .on_hover_text("Include level");
                    });
                    ui.toggle_value(&mut c.trails, "Trails")
                        .on_hover_text("Trails and ground marks");
                });
            });
            ui_kit::toggle_row(ui, "Meters", None, &mut c.meters);
            if c.meters {
                ui_kit::horizontal_controls(ui, |ui| {
                    ui_kit::segmented(ui, &mut c.right, &[(false, "Bottom"), (true, "Right")]);
                    ui_kit::segmented(
                        ui,
                        &mut c.readout,
                        &[
                            (MeterReadout::Momentary, "LUFS-M"),
                            (MeterReadout::Fast, "Fast"),
                        ],
                    );
                });
            }
            ui_kit::toggle_row(ui, "Title and timecode", None, &mut c.hud);
            ui.add_enabled_ui(self.stage.room.is_some(), |ui| {
                ui_kit::toggle_row(ui, "Physical room", None, &mut c.room);
            });
        });
    }

    fn lyric_controls(&self, ui: &mut Ui, c: &mut Config) {
        if self.lyrics.pending() {
            ui.weak("Loading lyrics and cover…");
            return;
        }
        let Some(assets) = &self.stage.assets else {
            return;
        };
        if assets.art.is_none() && assets.lyrics.is_none() {
            return;
        }
        ui_kit::section_title(ui, "Lyrics & cover");
        ui_kit::card(ui, |ui| {
            c.lyrics.controls(ui, Some(assets));
            if assets.art.is_some() && !c.lyrics.mode.full() && !c.lyrics.cover_on_stage() {
                ui_kit::toggle_row(ui, "Cover in upper left", None, &mut c.cover_badge);
            }
            if c.lyrics.mode == Mode::Off {
                return;
            }
            if let Some(doc) = &assets.lyrics {
                ui_kit::hairline(ui);
                if doc.timed {
                    ui.label("Export timing offset");
                    lyric_ui::offset_controls(ui, &mut c.lyric_offset);
                } else {
                    ui.weak("Static line");
                    lyric_ui::plain_pager(ui, &mut c.lyric_page, doc.lines.len());
                }
            }
        });
    }
}

fn choice_row<T: PartialEq + Copy>(
    ui: &mut Ui,
    label: &str,
    current: &mut T,
    choices: &[(T, &str)],
) {
    ui_kit::horizontal_controls(ui, |ui| {
        ui.label(label);
        ui_kit::segmented(ui, current, choices);
    });
}

impl Window {
    fn color_controls(&self, ui: &mut Ui, c: &mut Config) {
        ui_kit::section_title(ui, "Color pipeline");
        ui_kit::card(ui, |ui| {
            let hdr = if c.prores {
                "HDR · HLG"
            } else {
                "Dolby Vision 8.4 · HLG"
            };
            ui_kit::segmented(ui, &mut c.hdr, &[(false, "SDR · Rec.709"), (true, hdr)]);
            if !c.hdr {
                ui.weak("Rec.709 standard dynamic range. Switch to HDR to adjust paper white and highlight levels.");
                return;
            }
            choice_row(
                ui,
                "Peak",
                &mut c.peak,
                &[(400, "400 nit"), (600, "600 nit"), (1000, "1000 nit")],
            );
            let mut paper = if c.levels.stage == c.levels.panel() {
                c.levels.stage
            } else {
                0
            };
            ui_kit::horizontal_controls(ui, |ui| {
                ui.label("Paper")
                    .on_hover_text("Set stage and meter panel white together, in nits.");
                if ui_kit::segmented(ui, &mut paper, &PAPER_PRESETS) {
                    c.levels.stage = paper;
                    c.levels.panel = paper;
                }
            });
        });
        if c.hdr {
            ui_kit::horizontal_controls(ui, |ui| {
                ui_kit::section_title(ui, "HDR element levels");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui_kit::secondary_button(ui, "Reset levels").clicked() {
                        c.levels = Levels::default();
                    }
                });
            });
            ui_kit::card(ui, |ui| hdr_levels(ui, c, &self.stage));
        }
    }

    fn output_controls(
        &mut self,
        ui: &mut Ui,
        c: &mut Config,
        supports_msaa: &impl Fn(u32) -> bool,
    ) {
        ui_kit::section_title(ui, "Quick export presets");
        for row in PRESETS.as_chunks::<2>().0 {
            ui.columns(2, |cols| {
                for (ui, preset) in cols.iter_mut().zip(row) {
                    if preset.button(ui) {
                        preset.apply(c);
                        self.sync_extension(c);
                        self.message = format!("{} applied", preset.name);
                    }
                }
            });
        }
        self.video_controls(ui, c);
        self.audio_controls(ui, c);
        advanced_encoder(ui, c, supports_msaa);
    }

    fn sync_extension(&mut self, c: &Config) {
        self.path
            .set_extension(if c.prores { "mov" } else { "mp4" });
    }

    fn video_controls(&mut self, ui: &mut Ui, c: &mut Config) {
        ui_kit::section_title(ui, "Video format");
        ui_kit::card(ui, |ui| {
            if ui_kit::segmented(
                ui,
                &mut c.prores,
                &[(false, "MP4 · HEVC Main 10"), (true, "MOV · ProRes 422")],
            ) {
                self.sync_extension(c);
                if c.prores && c.mp4_audio == Sound::Flac {
                    c.mov_audio = Sound::Alac;
                    self.message = "MOV lossless track · ALAC 24-bit".into();
                }
            }
            ui_kit::horizontal_controls(ui, |ui| {
                ui.label("Resolution");
                egui::ComboBox::from_id_salt("export-resolution")
                    .selected_text(resolution(c.size))
                    .width(ui.available_size_before_wrap().x)
                    .show_ui(ui, |ui| {
                        for size in SIZES {
                            ui.selectable_value(&mut c.size, size, resolution(size));
                        }
                    });
            });
            choice_row(
                ui,
                "Frame rate",
                &mut c.fps,
                &[(30, "30 fps"), (60, "60 fps"), (120, "120 fps")],
            );
            if !c.prores {
                choice_row(
                    ui,
                    "Quality",
                    &mut c.quality,
                    &[
                        (Quality::Standard, "Standard"),
                        (Quality::High, "High"),
                        (Quality::Archival, "Archival"),
                    ],
                );
            }
        });
    }

    /// A temporary restriction should not discard the saved full-track choice.
    pub(super) fn audio_mode(&self, config: &Config) -> AudioMode {
        if config.audio_mode.original() && (self.clip || self.source.path().is_none()) {
            AudioMode::Binaural
        } else {
            config.audio_mode
        }
    }

    fn audio_controls(&self, ui: &mut Ui, c: &mut Config) {
        ui_kit::section_title(ui, "Audio track");
        ui_kit::card(ui, |ui| {
            let available = !self.clip && self.source.path().is_some();
            let mut mode = self.audio_mode(c);
            if ui_kit::segmented_enabled(
                ui,
                &mut mode,
                &[
                    (AudioMode::Binaural, "Binaural"),
                    (AudioMode::Original, "Original"),
                    (AudioMode::Dual, "Dual"),
                    (AudioMode::VideoOnly, "Video only"),
                ],
                vec2(0., ui_kit::SEGMENT_HEIGHT),
                |option| available || !option.original(),
            ) {
                c.audio_mode = mode;
            }
            if !available {
                ui.weak(if self.source.path().is_none() {
                    "The demo has no original audio stream."
                } else {
                    "Original and Dual require Full to preserve spatial audio across frame boundaries."
                });
            }
            if mode == AudioMode::Dual {
                track_order(ui, c);
            }
            if mode.original() {
                ui.weak(if mode.binaural() {
                    "Original audio is copied. The controls below affect only the binaural track."
                } else {
                    "Copy the original audio without re-encoding, normalization or headphone processing."
                });
            }
            if !mode.binaural() {
                return;
            }
            ui_kit::hairline(ui);
            ui_kit::key_value(ui, "Renderer", self.audio.binaural_renderer.label());
            let mode = if c.prores {
                &mut c.mov_audio
            } else {
                &mut c.mp4_audio
            };
            let codecs = [
                (Sound::Aac, "AAC 320k"),
                (Sound::Alac, "ALAC 24"),
                (Sound::Flac, "FLAC 24"),
            ];
            choice_row(
                ui,
                "Codec",
                mode,
                if c.prores { &codecs[..2] } else { &codecs },
            );
            ui.add_enabled_ui(self.audio.headphones.ready(), |ui| {
                ui_kit::toggle_row(ui, "Include headphone HpTF", None, &mut c.headphones);
            });
            ui_kit::toggle_row(ui, "Normalize clip to −14 LUFS", None, &mut c.normalize);
        });
    }
}

fn track_order(ui: &mut Ui, c: &mut Config) {
    ui_kit::hairline(ui);
    // Both selectors edit one permutation. The default follows its audio
    // content even when the tracks swap places.
    for (kind, label) in [
        (AudioTrack::Binaural, "Binaural"),
        (AudioTrack::Original, "Original"),
    ] {
        ui_kit::horizontal_controls(ui, |ui| {
            ui.label(label);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui_kit::segmented(
                    ui,
                    &mut c.first_audio,
                    &[(kind.other(), "Track 2"), (kind, "Track 1")],
                );
            });
        });
    }
    ui_kit::horizontal_controls(ui, |ui| {
        ui.label("Default");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui_kit::segmented(
                ui,
                &mut c.default_audio,
                &[
                    (AudioTrack::Original, "Original"),
                    (AudioTrack::Binaural, "Binaural"),
                ],
            );
        });
    });
}

fn resolution([w, h]: [u32; 2]) -> String {
    let ratio = match w.cmp(&h) {
        std::cmp::Ordering::Greater => "16:9",
        std::cmp::Ordering::Equal => "1:1",
        std::cmp::Ordering::Less => "9:16",
    };
    format!("{w} × {h}  ({ratio})")
}

fn advanced_encoder(ui: &mut Ui, c: &mut Config, supports_msaa: &impl Fn(u32) -> bool) {
    let encoder = if c.prores {
        "ProRes"
    } else if c.software {
        "x265"
    } else {
        "Auto"
    };
    let summary = format!("Advanced encoder   ·   {}× MSAA · {encoder}", c.samples);
    ui_kit::card_flush(ui, |ui| {
        egui::CollapsingHeader::new(RichText::new(summary).size(11.5).strong())
            .id_salt("export-advanced")
            .show_background(true)
            .icon(|ui, openness, response| {
                ui_kit::paint_disclosure_icon(
                    ui,
                    response,
                    response.rect.center(),
                    openness >= 0.5,
                );
            })
            .show_unindented(ui, |ui| {
                egui::Frame::NONE.inner_margin(10.).show(ui, |ui| {
                    ui_kit::horizontal_controls(ui, |ui| {
                        ui.label("MSAA");
                        for n in [4, 8] {
                            if ui
                                .add_enabled(
                                    supports_msaa(n),
                                    egui::Button::selectable(c.samples == n, format!("{n}×")),
                                )
                                .clicked()
                            {
                                c.samples = n;
                            }
                        }
                    });
                    if !c.prores {
                        ui_kit::segmented(
                            ui,
                            &mut c.software,
                            &[(false, "Auto · hardware first"), (true, "External x265")],
                        );
                        ui_kit::horizontal_controls(ui, |ui| {
                            ui.label("ffmpeg");
                            let mut path = c.ffmpeg.to_string_lossy().into_owned();
                            let width = (ui.available_size_before_wrap().x - 88.).max(60.);
                            if ui
                                .add(egui::TextEdit::singleline(&mut path).desired_width(width))
                                .changed()
                            {
                                c.ffmpeg = path.into();
                            }
                            if ui_kit::secondary_button(ui, "Browse…").clicked()
                                && let Some(p) = rfd::FileDialog::new().pick_file()
                            {
                                c.ffmpeg = p;
                            }
                        });
                    }
                });
            });
    });
}

struct ExportPreset {
    name: &'static str,
    detail: &'static str,
    size: [u32; 2],
    prores: bool,
    hdr_peak: Option<u32>,
}
const PRESETS: [ExportPreset; 4] = [
    ExportPreset {
        name: "Web 1080p60 SDR",
        detail: "HEVC · AAC 320k",
        size: [1920, 1080],
        prores: false,
        hdr_peak: None,
    },
    ExportPreset {
        name: "4K60 Dolby Vision",
        detail: "600 nit · ALAC 24",
        size: [3840, 2160],
        prores: false,
        hdr_peak: Some(600),
    },
    ExportPreset {
        name: "Vertical 9:16",
        detail: "1080 × 1920 · 60 SDR",
        size: [1080, 1920],
        prores: false,
        hdr_peak: None,
    },
    ExportPreset {
        name: "ProRes 422 Master",
        detail: "4K60 HLG · ALAC 24",
        size: [3840, 2160],
        prores: true,
        hdr_peak: Some(1000),
    },
];

impl ExportPreset {
    fn button(&self, ui: &mut Ui) -> bool {
        let mut text = egui::text::LayoutJob::default();
        for (label, size, color) in [
            (self.name, 11.5, theme::INK),
            ("\n", 10., theme::MUTED),
            (self.detail, 10., theme::MUTED),
        ] {
            text.append(
                label,
                0.,
                egui::TextFormat::simple(egui::FontId::proportional(size), color),
            );
        }
        ui.add_sized([ui.available_width(), 46.], egui::Button::new(text))
            .clicked()
    }
    fn apply(&self, c: &mut Config) {
        c.size = self.size;
        c.fps = 60;
        c.hdr = self.hdr_peak.is_some();
        if let Some(peak) = self.hdr_peak {
            c.peak = peak;
        }
        c.prores = self.prores;
        if self.prores {
            c.mov_audio = Sound::Alac;
        } else {
            c.quality = Quality::High;
            c.mp4_audio = if c.hdr { Sound::Alac } else { Sound::Aac };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::{Assets, LyricsDocument, Style, TrackArtwork};
    use std::sync::Arc;

    fn card_context() -> egui::Context {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        ctx
    }

    fn draw_card(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        mut draw: impl FnMut(&mut Ui),
    ) -> Vec<(String, egui::Pos2)> {
        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(276., 1400.));
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(bounds),
                events,
                ..Default::default()
            },
            |ui| {
                ui_kit::compact_controls(ui);
                draw(ui);
                assert!(
                    ui.min_rect().right() <= bounds.right() + 1.,
                    "card bounds: {:?}",
                    ui.min_rect()
                );
            },
        );
        out.textures_delta.clear();
        let mut text = Vec::new();
        for s in &out.shapes {
            if let egui::Shape::Text(t) = &s.shape {
                let r = t.visual_bounding_rect();
                if r.is_positive() {
                    assert!(
                        bounds.expand(1.).contains_rect(r),
                        "{} at {r:?}",
                        t.galley.text()
                    );
                }
                // Use the line box for alignment, as letters with descenders
                // extend below the ink bounds of e.g. "Binaural".
                text.push((
                    t.galley.text().to_owned(),
                    t.pos + t.galley.rect.center().to_vec2(),
                ));
            }
        }
        text
    }

    fn click(ctx: &egui::Context, label: &str, index: usize, mut draw: impl FnMut(&mut Ui)) {
        let text = draw_card(ctx, vec![], &mut draw);
        let pos = text
            .iter()
            .filter(|(s, _)| s == label)
            .nth(index)
            .unwrap_or_else(|| panic!("missing {label}[{index}] in {text:?}"))
            .1;
        for pressed in [true, false] {
            draw_card(
                ctx,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                &mut draw,
            );
        }
    }

    #[test]
    fn dual_track_buttons_swap_the_pair_and_keep_the_default_by_content() {
        use crate::{decoder::PlaybackSource, media::MediaSource};
        use std::path::Path;
        let ctx = card_context();
        let mut window = super::super::tests::window();
        window.source = PlaybackSource::Media(MediaSource::new(Path::new("sample.ec3")));
        let mut c = Config::default();
        click(&ctx, "Dual", 0, |ui| window.audio_controls(ui, &mut c));
        assert_eq!(c.audio_mode, AudioMode::Dual);
        let text = draw_card(&ctx, vec![], |ui| window.audio_controls(ui, &mut c));
        let positions = |label: &str| {
            text.iter()
                .filter_map(|(s, pos)| (s == label).then_some(*pos))
                .collect::<Vec<_>>()
        };
        let first = positions("Track 1");
        let second = positions("Track 2");
        assert_eq!((first.len(), second.len()), (2, 2));
        for i in 0..2 {
            assert!(
                first[i].x < second[i].x && (first[i].y - second[i].y).abs() < 1.,
                "{text:?}"
            );
        }
        assert!(
            (positions("Binaural")[0].y - positions("Video only")[0].y).abs() < 1.,
            "{text:?}"
        );
        // Move Binaural to track 2, then use the Original row to move it back.
        click(&ctx, "Track 2", 0, |ui| window.audio_controls(ui, &mut c));
        assert_eq!(c.first_audio, AudioTrack::Original);
        assert_eq!(c.default_audio, AudioTrack::Binaural);
        click(&ctx, "Track 2", 1, |ui| window.audio_controls(ui, &mut c));
        assert_eq!(c.first_audio, AudioTrack::Binaural);
        click(&ctx, "Original", 2, |ui| window.audio_controls(ui, &mut c));
        assert_eq!(c.default_audio, AudioTrack::Original);
        assert_eq!(c.first_audio, AudioTrack::Binaural);

        window.clip = true;
        click(&ctx, "Original", 0, |ui| window.audio_controls(ui, &mut c));
        assert_eq!(window.audio_mode(&c), AudioMode::Binaural);
        assert_eq!(c.audio_mode, AudioMode::Dual);
        window.clip = false;
        assert_eq!(window.audio_mode(&c), AudioMode::Dual);
        assert_eq!(c.default_audio, AudioTrack::Original);
        window.source = PlaybackSource::Demo;
        assert_eq!(window.audio_mode(&c), AudioMode::Binaural);
        click(&ctx, "Video only", 0, |ui| {
            window.audio_controls(ui, &mut c);
        });
        click(&ctx, "Dual", 0, |ui| window.audio_controls(ui, &mut c));
        assert_eq!(c.audio_mode, AudioMode::VideoOnly);
    }

    #[test]
    fn lyric_controls_fit_the_smallest_export_card_and_edit_a_local_offset() {
        let ctx = card_context();
        let mut window = super::super::tests::window();
        window.stage.assets = Some(Arc::new(Assets {
            lyrics: LyricsDocument::parse(b"[00:00]line"),
            art: Some(Arc::new(TrackArtwork {
                size: [1, 1],
                rgba: vec![255; 4],
            })),
            ..Assets::default()
        }));
        let mut c = Config {
            lyrics: Style {
                mode: Mode::Screen,
                ..Style::default()
            },
            lyric_offset: -599_500,
            ..Config::default()
        };
        for label in ["Typography & motion", "+500"] {
            click(&ctx, label, 0, |ui| window.lyric_controls(ui, &mut c));
        }
        assert_eq!(c.lyric_offset, -599_000);

        // Switching languages must leave the expanded section open.
        crate::i18n::with_language(crate::i18n::Language::SimplifiedChinese, || {
            let text = draw_card(&ctx, vec![], |ui| window.lyric_controls(ui, &mut c));
            assert!(text.iter().any(|(label, _)| label == "字体与动效"));
            assert!(text.iter().any(|(label, _)| label == "字体"));
        });
    }
}
