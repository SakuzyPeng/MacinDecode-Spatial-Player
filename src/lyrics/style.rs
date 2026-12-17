use crate::i18n::tr;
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
impl Lift {
    pub const ALL: [Self; 3] = [Self::Off, Self::Single, Self::Wave];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Translation {
    All,
    Current,
    None,
    Only,
}
impl Translation {
    pub const ALL: [Self; 4] = [Self::All, Self::Current, Self::None, Self::Only];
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
            (Mode::Off, tr::lyrics_mode_off(), tr::lyrics_mode_off_hint()),
            (
                Mode::Subtitles,
                if album {
                    tr::lyrics_mode_front()
                } else {
                    tr::lyrics_mode_subtitles()
                },
                tr::lyrics_mode_subtitles_hint(),
            ),
            (
                Mode::Screen,
                tr::lyrics_mode_screen(),
                tr::lyrics_mode_screen_hint(),
            ),
            (
                Mode::Wall,
                tr::lyrics_mode_wall(),
                tr::lyrics_mode_wall_hint(),
            ),
            (
                Mode::Page,
                tr::lyrics_mode_page(),
                tr::lyrics_mode_page_hint(),
            ),
        ];
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            let width = (ui.available_width() - 16.) / 5.;
            for (mode, label, hint) in modes {
                ui_kit::icon_choice(ui, &mut self.mode, mode, &label, width, |p, r, ink| {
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
            ui.label(tr::lyrics_album_display());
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
                &tr::lyrics_mount(),
                &mut self.outside,
                &[
                    (false, tr::lyrics_mount_in_wall()),
                    (true, tr::lyrics_mount_floating()),
                ],
            );
        }
        if !album && export.is_none_or(|a| a.art.is_some()) {
            if export.is_none() || self.mode.full() {
                ui_kit::toggle_row(ui, &tr::lyrics_album_cover(), None, &mut self.cover);
            }
            let placement = match self.mode {
                Mode::Subtitles => Some((&mut self.wall_cover, tr::lyrics_cover_on_wall())),
                Mode::Screen => Some((&mut self.screen_cover, tr::lyrics_cover_on_screen())),
                _ => None,
            };
            if let Some((place, label)) = placement {
                let mut enabled = self.cover && *place;
                if ui_kit::toggle_row(ui, &label, None, &mut enabled).changed() {
                    *place = enabled;
                    self.cover |= enabled;
                }
            }
        }
        if self.mode.physical() || self.album_wall() {
            ui_kit::hairline(ui);
            segments(
                ui,
                &tr::lyrics_surface(),
                &mut self.dark_screen,
                &[
                    (true, tr::lyrics_surface_slate()),
                    (false, tr::lyrics_surface_white()),
                ],
            );
            let inset = self.embedded();
            if !quick {
                slider(
                    ui,
                    &if inset {
                        tr::lyrics_niche_depth()
                    } else {
                        tr::lyrics_slab_thickness()
                    },
                    egui::Slider::new(&mut self.depths[usize::from(!inset)], 0.5..=Self::MAX_DEPTH)
                        .step_by(0.1)
                        .fixed_decimals(1)
                        .suffix("%"),
                )
                .on_hover_text(tr::lyrics_depth_hint());
            }
            if inset {
                ui_kit::toggle_row(ui, &tr::lyrics_hide_objects(), None, &mut self.hide_objects)
                    .on_hover_text(tr::lyrics_hide_objects_hint());
                if !quick && !self.hide_objects {
                    let label = if album {
                        tr::lyrics_fade_over_album()
                    } else {
                        tr::lyrics_fade_over_lyrics()
                    };
                    ui_kit::toggle_row(ui, &label, None, &mut self.fade);
                }
            }
        }
    }

    #[cfg(video_export)]
    pub fn controls(&mut self, ui: &mut egui::Ui, export: Option<&super::Assets>) {
        ui.scope(|ui| {
            ui_kit::compact_controls(ui);
            self.display_controls(ui, export, false);
            if self.mode != Mode::Off {
                ui_kit::hairline(ui);
                egui::CollapsingHeader::new(tr::lyrics_typography())
                    .id_salt("export-lyrics-motion")
                    .show_unindented(ui, |ui| {
                        self.motion_controls(ui, export.is_some_and(|a| a.lyrics.is_none()));
                    });
            }
        });
    }

    pub fn motion_controls(&mut self, ui: &mut egui::Ui, album: bool) {
        segments(
            ui,
            &tr::lyrics_typeface(),
            &mut self.pixel,
            &[(true, "Fusion Pixel".into()), (false, "Noto Sans".into())],
        );
        if album {
            return;
        }
        ui.label(tr::lyrics_translation());
        let translations = Translation::ALL.map(|t| (t, translation_name(t)));
        ui_kit::segmented(ui, &mut self.translation, &borrowed(&translations));
        ui_kit::hairline(ui);
        ui_kit::toggle_row(ui, &tr::lyrics_highlight_words(), None, &mut self.karaoke);
        if self.karaoke {
            segments(
                ui,
                &tr::lyrics_word_lift(),
                &mut self.lift,
                &Lift::ALL.map(|lift| (lift, lift_name(lift))),
            );
            if self.lift != Lift::Off {
                segments(
                    ui,
                    &tr::lyrics_lift_height(),
                    &mut self.height,
                    &[1, 2, 3, 4].map(|dots| (dots, dots.to_string())),
                );
            }
        }
        ui_kit::hairline(ui);
        if self.mode.full() {
            ui_kit::toggle_row(ui, &tr::lyrics_pixel_arrow(), None, &mut self.arrow);
            ui_kit::toggle_row(ui, &tr::lyrics_dim_distant(), None, &mut self.dim);
            ui_kit::toggle_row(ui, &tr::lyrics_pixel_scroll(), None, &mut self.scroll);
        } else {
            ui.label(tr::lyrics_line_transition());
            let effects = [
                (Effect::Cut, tr::lyrics_effect_cut()),
                (Effect::Type, tr::lyrics_effect_typewriter()),
                (Effect::Wipe, tr::lyrics_effect_scan_line()),
                (Effect::Glitch, tr::lyrics_effect_glitch()),
                (Effect::Dissolve, tr::lyrics_effect_dissolve()),
                (Effect::Slide, tr::lyrics_effect_slide()),
            ];
            ui_kit::segmented_sized(
                ui,
                &mut self.effect,
                &borrowed(&effects),
                vec2((ui.available_width() - 12.) / 3., ui_kit::SEGMENT_HEIGHT),
            );
            slider(
                ui,
                &tr::lyrics_translation_delay(),
                egui::Slider::new(&mut self.delay, 0..=600)
                    .step_by(10.)
                    .suffix(" ms"),
            );
        }
    }
}

fn segments<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    title: &str,
    value: &mut T,
    choices: &[(T, String)],
) {
    ui_kit::horizontal_controls(ui, |ui| {
        ui.label(title);
        ui_kit::segmented(ui, value, &borrowed(choices));
    });
}

/// `ui_kit`'s segmented controls take borrowed labels; translated ones are owned.
pub(crate) fn borrowed<T: Copy>(items: &[(T, String)]) -> Vec<(T, &str)> {
    items
        .iter()
        .map(|(value, label)| (*value, label.as_str()))
        .collect()
}

pub(crate) fn translation_name(translation: Translation) -> String {
    match translation {
        Translation::All => tr::lyrics_translation_all(),
        Translation::Current => tr::lyrics_translation_current(),
        Translation::None => tr::lyrics_off(),
        Translation::Only => tr::lyrics_translation_only(),
    }
}

pub(crate) fn lift_name(lift: Lift) -> String {
    match lift {
        Lift::Off => tr::lyrics_off(),
        Lift::Single => tr::lyrics_lift_single(),
        Lift::Wave => tr::lyrics_lift_wave(),
    }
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
                ui_kit::compact_controls(ui);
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
