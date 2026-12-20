//! Logical column edges shared by library tables, toolbars and the transport.
//! Coordinates are relative to the real content pane, including a queue when docked.
use super::shell::CONTROL_WIDTH;
use eframe::egui::Rect;
pub(crate) const HEADER_HEIGHT: f32 = super::shell::TOP_BAND;
pub(crate) const FOOTER_HEIGHT: f32 = (super::shell::BOTTOM_BAND - 1.) / 2.;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Tracks {
    pub control_left: f32,
    pub centre: f32,
    pub version: f32,
    pub layout: f32,
    pub duration: f32,
}

impl Tracks {
    pub fn new(area: Rect) -> Self {
        // Allow all seven controls and two time labels. Reserve the technical
        // columns *before* dividing the wings, even between viewport presets.
        const MIN_RIGHT: f32 = 340.;
        let width = area.width();
        let controls = (width - 2. * MIN_RIGHT).clamp(276., CONTROL_WIDTH);
        let side = ((width - controls) / 2.).max(MIN_RIGHT);
        let duration = (104. + (side - MIN_RIGHT) * 0.25).min(120.).round();
        let version = (side * 0.38).round().min(188.).min(side - duration - 116.);
        let x = area.right() - side;
        Self {
            control_left: x - controls,
            centre: x - controls / 2.,
            version: x,
            layout: x + version,
            duration: area.right() - duration,
        }
    }

    /// On narrow panes keep at least 140 points for the title after its number.
    pub fn show_artist(self, body: Rect) -> bool {
        self.control_left - body.left() >= 196. && self.version - self.control_left >= CONTROL_WIDTH
    }
    pub fn show_album(self, body: Rect) -> bool {
        self.centre - body.left() >= 196. && self.version - self.control_left >= CONTROL_WIDTH
    }

    pub fn controls(self, row: Rect) -> Rect {
        row.with_min_x(self.control_left).with_max_x(self.version)
    }

    pub fn tail(self, row: Rect) -> [Rect; 3] {
        [
            row.with_min_x(self.version).with_max_x(self.layout),
            row.with_min_x(self.layout).with_max_x(self.duration),
            row.with_min_x(self.duration),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};
    #[test]
    fn technical_columns_survive_every_width_between_presets() {
        for width in 920u16..=1920 {
            let pane = Rect::from_min_size(pos2(84., 57.), vec2(f32::from(width) - 84., 93.));
            let t = Tracks::new(pane);
            let [v, l, d] = t.tail(pane);
            assert!(v.width() >= 120. && l.width() >= 116. && d.width() >= 104.);
            let controls = t.controls(pane);
            assert!(controls.width() >= 276. && controls.width() <= 330.);
            assert!(controls.left() - pane.left() >= 220.);
            if width >= 1040 {
                assert!((t.centre - pane.center().x).abs() < 0.01);
            }
        }
    }
}
