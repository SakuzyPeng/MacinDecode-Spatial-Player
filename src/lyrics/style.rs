use eframe::egui;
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

fn choices<T: Copy + PartialEq>(ui: &mut egui::Ui, label: &str, value: &mut T, list: &[(T, &str)]) {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        let name = list
            .iter()
            .find(|v| v.0 == *value)
            .map_or("Default", |v| v.1);
        egui::ComboBox::from_id_salt(label)
            .selected_text(name)
            .show_ui(ui, |ui| {
                for &(key, name) in list {
                    ui.selectable_value(value, key, name);
                }
            });
    });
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

    pub fn screen_options(&mut self, ui: &mut egui::Ui, choose_cover: bool) {
        let option = match self.mode {
            Mode::Subtitles if choose_cover => Some((&mut self.wall_cover, "Cover on wall")),
            Mode::Screen if choose_cover => Some((&mut self.screen_cover, "Cover on screen")),
            _ => None,
        };
        if let Some((value, label)) = option {
            let mut enabled = self.cover && *value;
            if ui.checkbox(&mut enabled, label).changed() {
                *value = enabled;
                if enabled {
                    self.cover = true;
                }
            }
        }
        if self.mode.physical() || self.album_wall() {
            ui.checkbox(&mut self.dark_screen, "Dark screen");
            if self.embedded() {
                ui.checkbox(&mut self.hide_objects, "Hide objects")
                    .on_hover_text(
                        "Hide cubes, trails, labels and LFE cabinets. Audio and meters keep running.",
                    );
            }
        }
    }

    // An export with only artwork needs one placement selector. Reuse the
    // corresponding display geometry and mount settings from lyric layouts.
    fn album_layout(&mut self, ui: &mut egui::Ui) {
        choices(
            ui,
            "Album display",
            &mut self.mode,
            &[
                (Mode::Off, "Off"),
                (Mode::Subtitles, "Front wall"),
                (Mode::Screen, "Compact screen"),
                (Mode::Wall, "Full screen"),
                (Mode::Page, "Album page"),
            ],
        );
        if self.mode != Mode::Off {
            self.cover = true;
            self.wall_cover = self.mode == Mode::Subtitles;
            self.screen_cover = self.mode == Mode::Screen;
        }
    }

    fn lyric_layout(&mut self, ui: &mut egui::Ui, export: Option<&super::Assets>) {
        choices(
            ui,
            "Layout",
            &mut self.mode,
            &[
                (Mode::Off, "Off"),
                (Mode::Subtitles, "Subtitles"),
                (Mode::Screen, "Screen"),
                (Mode::Wall, "Lyrics Wall"),
                (Mode::Page, "Lyrics"),
            ],
        );
        if export.is_none() || (self.mode.full() && export.is_some_and(|a| a.art.is_some())) {
            ui.checkbox(&mut self.cover, "Album cover");
        }
    }

    pub fn controls(&mut self, ui: &mut egui::Ui, export: Option<&super::Assets>) {
        // Player preferences apply to future songs. An export has fixed assets.
        let album_only = export.is_some_and(|a| a.lyrics.is_none());
        if album_only {
            self.album_layout(ui);
        } else {
            self.lyric_layout(ui, export);
        }
        if self.mode == Mode::Off {
            return;
        }
        if self.mode.physical() {
            choices(
                ui,
                "Mount",
                &mut self.outside,
                &[(false, "In front wall"), (true, "Floating outside")],
            );
        }
        self.screen_options(ui, !album_only && export.is_none_or(|a| a.art.is_some()));
        if self.mode.physical() || self.album_wall() {
            ui.horizontal_wrapped(|ui| {
                ui.label("Thickness");
                ui.add(
                    egui::DragValue::new(&mut self.depths[usize::from(!self.embedded())])
                        .speed(0.1)
                        .range(0.5..=Self::MAX_DEPTH)
                        .suffix("%"),
                );
                ui.weak("of room depth");
            });
            if self.embedded() && !self.hide_objects {
                let label = if album_only {
                    "Fade objects over album"
                } else {
                    "Fade objects over lyrics"
                };
                ui.checkbox(&mut self.fade, label);
            }
        }
        choices(
            ui,
            "Typeface",
            &mut self.pixel,
            &[(true, "Fusion Pixel"), (false, "Noto Sans")],
        );
        if album_only {
            return;
        }
        choices(
            ui,
            "Translation",
            &mut self.translation,
            &[
                (Translation::All, "All lines"),
                (Translation::Current, "Current line"),
                (Translation::None, "Off"),
                (Translation::Only, "Translation only"),
            ],
        );
        ui.checkbox(&mut self.karaoke, "Highlight timed words");
        if self.mode.full() {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.arrow, "Pixel arrow");
                ui.checkbox(&mut self.dim, "Dim distant lines");
            });
            ui.checkbox(&mut self.scroll, "Pixel-step scrolling");
        } else {
            choices(
                ui,
                "Transition",
                &mut self.effect,
                &[
                    (Effect::Cut, "Cut"),
                    (Effect::Type, "Typewriter"),
                    (Effect::Wipe, "Scan line"),
                    (Effect::Glitch, "Glitch"),
                    (Effect::Dissolve, "Pixel dissolve"),
                    (Effect::Slide, "Pixel slide"),
                ],
            );
            ui.horizontal_wrapped(|ui| {
                ui.label("Translation delay");
                ui.add(
                    egui::DragValue::new(&mut self.delay)
                        .speed(10)
                        .range(0..=600)
                        .suffix(" ms"),
                );
            });
        }
        self.lift_controls(ui);
    }
    fn lift_controls(&mut self, ui: &mut egui::Ui) {
        if self.karaoke {
            choices(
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
                ui.horizontal(|ui| {
                    ui.label("Height");
                    ui.add(
                        egui::DragValue::new(&mut self.height)
                            .range(1..=4)
                            .suffix(" dots"),
                    );
                });
            }
        }
    }
}
