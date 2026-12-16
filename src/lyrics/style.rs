use crate::ui_kit;
use eframe::egui::{self, Rect, Stroke, pos2, vec2};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Off,
    Subtitles,
    Screen,
    Wall,
    Page,
}
impl Mode {
    pub fn full(self) -> bool {
        matches!(self, Self::Wall | Self::Page)
    }
    pub fn physical(self) -> bool {
        matches!(self, Self::Screen | Self::Wall)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effect {
    Cut,
    Type,
    Wipe,
    Glitch,
    Dissolve,
    Slide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lift {
    Off,
    Single,
    Wave,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Translation {
    All,
    Current,
    None,
    Only,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent visual preferences"
)]
pub struct Style {
    pub mode: Mode,
    pub outside: bool,
    pub depths: [f32; 2],
    pub fade: bool,
    pub hide_objects: bool,
    pub dark_screen: bool,
    pub cover: bool,
    pub wall_cover: bool,
    pub screen_cover: bool,
    pub pixel: bool,
    pub effect: Effect,
    pub delay: u32,
    pub translation: Translation,
    pub arrow: bool,
    pub karaoke: bool,
    pub dim: bool,
    pub scroll: bool,
    pub lift: Lift,
    pub height: u8,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            mode: Mode::Subtitles,
            outside: false,
            depths: [3., 1.5],
            fade: true,
            hide_objects: false,
            dark_screen: true,
            cover: true,
            wall_cover: false,
            screen_cover: false,
            pixel: true,
            effect: Effect::Slide,
            delay: 180,
            translation: Translation::All,
            arrow: true,
            karaoke: true,
            dim: true,
            scroll: true,
            lift: Lift::Single,
            height: 2,
        }
    }
}

impl Style {
    pub(super) const MAX_DEPTH: f32 = 6.;

    /// Resolve the saved choices for this track without overwriting them.
    pub fn for_assets(mut self, assets: Option<&super::Assets>) -> Self {
        self.cover &= assets.is_some_and(|a| a.art.is_some());
        if !self.cover_on_stage() && assets.is_none_or(|a| a.lyrics.is_none()) {
            self.mode = Mode::Off;
        }
        self
    }

    pub fn album_wall(self) -> bool {
        self.mode == Mode::Subtitles && self.cover && self.wall_cover
    }

    pub fn screen_album(self) -> bool {
        self.mode == Mode::Screen && self.cover && self.screen_cover
    }

    pub fn cover_on_stage(self) -> bool {
        (self.cover && self.mode.full()) || self.album_wall() || self.screen_album()
    }

    pub fn embedded(self) -> bool {
        (self.mode.physical() && !self.outside) || self.album_wall()
    }

    pub fn hides_objects(self) -> bool {
        self.hide_objects && self.embedded()
    }

    pub fn mode_buttons(&mut self, ui: &mut egui::Ui, album: bool) {
        let modes = [
            (Mode::Off, "Off", "Keep the object scene only"),
            (
                Mode::Subtitles,
                if album { "Front" } else { "Subtitles" },
                "Subtitles below the scene or album on the front wall",
            ),
            (Mode::Screen, "Screen", "Compact two-line display"),
            (Mode::Wall, "Wall", "Full display in the 3D scene"),
            (Mode::Page, "Page", "Full page without the 3D scene"),
        ];
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            let width = (ui.available_width() - 16.) / 5.;
            for (mode, label, hint) in modes {
                ui_kit::icon_choice(ui, &mut self.mode, mode, label, width, |p, r, ink| {
                    let stroke = Stroke::new(1., ink);
                    p.rect_stroke(r, 0., stroke, egui::StrokeKind::Inside);
                    let bar = |x, y, w| {
                        p.rect_filled(
                            Rect::from_min_size(r.min + vec2(x, y), vec2(w, 1.5)),
                            0.,
                            ink,
                        );
                    };
                    match mode {
                        Mode::Off => {
                            p.line_segment(
                                [r.shrink(3.).left_bottom(), r.shrink(3.).right_top()],
                                stroke,
                            );
                        }
                        Mode::Subtitles if !album => bar(4., 10., 16.),
                        Mode::Screen => {
                            bar(5., 5., 14.);
                            bar(7., 8., 10.);
                        }
                        Mode::Wall => {
                            bar(4., 3., 12.);
                            bar(4., 6., 16.);
                            bar(4., 9., 13.);
                        }
                        Mode::Subtitles | Mode::Page => {
                            p.rect_filled(
                                Rect::from_min_size(
                                    pos2(r.left() + 3., r.top() + 4.),
                                    vec2(6., 6.),
                                ),
                                0.,
                                ink,
                            );
                            bar(11., 4., 10.);
                            bar(11., 8., 7.);
                        }
                    }
                })
                .on_hover_text(hint);
            }
        });
    }

    /// Player choices survive track changes. Export only offers controls
    /// applicable to its fixed assets, including a dedicated album layout.
    pub fn display_controls(
        &mut self,
        ui: &mut egui::Ui,
        export: Option<&super::Assets>,
        quick: bool,
    ) {
        let album = export.is_some_and(|a| a.lyrics.is_none());
        if album {
            ui.label("Album display");
        }
        self.mode_buttons(ui, album);
        if self.mode == Mode::Off {
            return;
        }
        if album {
            self.cover = true;
            self.wall_cover = self.mode == Mode::Subtitles;
            self.screen_cover = self.mode == Mode::Screen;
        }
        if self.mode.physical() {
            ui_kit::hairline(ui);
            segments(
                ui,
                "Mount",
                &mut self.outside,
                &[(false, "In front wall"), (true, "Floating")],
            );
        }
        if !album && export.is_none_or(|a| a.art.is_some()) {
            if export.is_none() || self.mode.full() {
                ui_kit::toggle_row(ui, "Album cover", None, &mut self.cover);
            }
            let placement = match self.mode {
                Mode::Subtitles => Some((&mut self.wall_cover, "Cover on wall")),
                Mode::Screen => Some((&mut self.screen_cover, "Cover on screen")),
                _ => None,
            };
            if let Some((place, label)) = placement {
                let mut enabled = self.cover && *place;
                if ui_kit::toggle_row(ui, label, None, &mut enabled).changed() {
                    *place = enabled;
                    self.cover |= enabled;
                }
            }
        }
        if self.mode.physical() || self.album_wall() {
            ui_kit::hairline(ui);
            segments(
                ui,
                "Surface",
                &mut self.dark_screen,
                &[(true, "Warm Slate"), (false, "Warm White")],
            );
            let inset = self.embedded();
            if !quick {
                slider(
                    ui,
                    if inset {
                        "Niche depth"
                    } else {
                        "Slab thickness"
                    },
                    egui::Slider::new(&mut self.depths[usize::from(!inset)], 0.5..=Self::MAX_DEPTH)
                        .step_by(0.1)
                        .fixed_decimals(1)
                        .suffix("%"),
                )
                .on_hover_text("Percentage of room depth");
            }
            if inset {
                ui_kit::toggle_row(ui, "Hide objects", None, &mut self.hide_objects).on_hover_text(
                    "Hide cubes, trails, labels and LFE cabinets. Audio and meters keep running.",
                );
                if !quick && !self.hide_objects {
                    let label = if album {
                        "Fade objects over album"
                    } else {
                        "Fade objects over lyrics"
                    };
                    ui_kit::toggle_row(ui, label, None, &mut self.fade);
                }
            }
        }
    }

    #[cfg(video_export)]
    pub fn controls(&mut self, ui: &mut egui::Ui, export: Option<&super::Assets>) {
        ui.scope(|ui| {
            control_spacing(ui);
            self.display_controls(ui, export, false);
            if self.mode != Mode::Off {
                ui_kit::hairline(ui);
                self.motion_controls(ui, export.is_some_and(|a| a.lyrics.is_none()));
            }
        });
    }

    pub fn motion_controls(&mut self, ui: &mut egui::Ui, album: bool) {
        segments(
            ui,
            "Typeface",
            &mut self.pixel,
            &[(true, "Fusion Pixel"), (false, "Noto Sans")],
        );
        if album {
            return;
        }
        ui.label("Translation");
        ui_kit::segmented(
            ui,
            &mut self.translation,
            &[
                (Translation::All, "All"),
                (Translation::Current, "Current"),
                (Translation::None, "Off"),
                (Translation::Only, "Only"),
            ],
        );
        ui_kit::hairline(ui);
        ui_kit::toggle_row(ui, "Highlight timed words", None, &mut self.karaoke);
        if self.karaoke {
            segments(
                ui,
                "Word lift",
                &mut self.lift,
                &[
                    (Lift::Off, "Off"),
                    (Lift::Single, "Single"),
                    (Lift::Wave, "Wave"),
                ],
            );
            if self.lift != Lift::Off {
                segments(
                    ui,
                    "Height (dots)",
                    &mut self.height,
                    &[(1, "1"), (2, "2"), (3, "3"), (4, "4")],
                );
            }
        }
        ui_kit::hairline(ui);
        if self.mode.full() {
            ui_kit::toggle_row(ui, "Pixel arrow", None, &mut self.arrow);
            ui_kit::toggle_row(ui, "Dim distant lines", None, &mut self.dim);
            ui_kit::toggle_row(ui, "Pixel-step scrolling", None, &mut self.scroll);
        } else {
            ui.label("Line transition");
            ui_kit::segmented_sized(
                ui,
                &mut self.effect,
                &[
                    (Effect::Cut, "Cut"),
                    (Effect::Type, "Typewriter"),
                    (Effect::Wipe, "Scan line"),
                    (Effect::Glitch, "Glitch"),
                    (Effect::Dissolve, "Dissolve"),
                    (Effect::Slide, "Slide"),
                ],
                vec2((ui.available_width() - 12.) / 3., ui_kit::SEGMENT_HEIGHT),
            );
            slider(
                ui,
                "Translation delay",
                egui::Slider::new(&mut self.delay, 0..=600)
                    .step_by(10.)
                    .suffix(" ms"),
            );
        }
    }
}

pub fn control_spacing(ui: &mut egui::Ui) {
    ui_kit::control_row(ui);
    ui.spacing_mut().item_spacing = vec2(6., 6.);
    ui.spacing_mut().button_padding.x = 6.;
    ui.spacing_mut().interact_size.y = 28.;
}

fn segments<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    title: &str,
    value: &mut T,
    choices: &[(T, &str)],
) {
    ui_kit::horizontal_controls(ui, |ui| {
        ui.label(title);
        ui_kit::segmented(ui, value, choices);
    });
}

fn slider(ui: &mut egui::Ui, title: &str, slider: egui::Slider<'_>) -> egui::Response {
    ui.horizontal(|ui| {
        let label = ui.label(title);
        ui.spacing_mut().slider_width = (ui.available_width() - 72.).max(60.);
        ui.add(ui_kit::slider(slider)).labelled_by(label.id)
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme;

    #[test]
    fn depth_and_delay_rails_are_visible_without_hovering_on_paper() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        for outside in [false, true] {
            let mut style = Style {
                mode: Mode::Screen,
                outside,
                ..Default::default()
            };
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_width(346.);
                control_spacing(ui);
                ui_kit::card(ui, |ui| {
                    style.display_controls(ui, None, false);
                    style.motion_controls(ui, false);
                    assert_eq!(ui.visuals().widgets.inactive.bg_fill, theme::SURFACE);
                    assert_eq!(ui.visuals().selection.bg_fill, theme::ACCENT_SOFT);
                });
            });
            output.textures_delta.clear();
            let tracks = |colour| {
                output
                    .shapes
                    .iter()
                    .filter_map(|item| match &item.shape {
                        egui::Shape::Rect(r)
                            if r.fill == colour && (r.rect.height() - 4.).abs() < f32::EPSILON =>
                        {
                            Some(r.rect.intersect(item.clip_rect))
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            let rails = tracks(theme::MUTED);
            let fills = tracks(theme::ACCENT);
            assert_eq!((rails.len(), fills.len()), (2, 2));
            for (rail, fill) in rails.iter().zip(fills) {
                assert!(rail.contains_rect(fill));
                assert!(fill.width() > 10. && rail.right() - fill.right() > 10.);
            }
        }
    }
}
