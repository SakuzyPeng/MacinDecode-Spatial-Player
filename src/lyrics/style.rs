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
    pub cover: bool,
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
    pub dark: bool,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            mode: Mode::Subtitles,
            outside: false,
            depths: [3., 1.5],
            fade: true,
            cover: true,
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
            dark: true,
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
    pub fn controls(&mut self, ui: &mut egui::Ui, export: bool) {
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
        if !export || self.mode.full() {
            ui.checkbox(&mut self.cover, "Album cover");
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
            ui.horizontal_wrapped(|ui| {
                ui.label("Thickness");
                ui.add(
                    egui::DragValue::new(&mut self.depths[usize::from(self.outside)])
                        .speed(0.1)
                        .range(0.5..=6.)
                        .suffix("%"),
                );
                ui.weak("of room depth");
            });
            ui.checkbox(&mut self.fade, "Fade objects over lyrics");
        }
        choices(
            ui,
            "Typeface",
            &mut self.pixel,
            &[(true, "Fusion Pixel"), (false, "Noto Sans")],
        );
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
            if self.mode == Mode::Page {
                ui.checkbox(&mut self.dark, "Dark lyric page");
            }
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
