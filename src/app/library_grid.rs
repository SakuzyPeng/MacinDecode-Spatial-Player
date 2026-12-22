//! Logical column edges shared by library tables, toolbars and the transport.
//! Coordinates are relative to the real content pane, including a queue when docked.
use super::shell::CONTROL_WIDTH;
use crate::library::catalog::{Catalog, Song};
use crate::theme;
use eframe::egui::{self, Rect};
use std::path::Path;
use unicode_segmentation::UnicodeSegmentation;

pub(crate) const NUMBER_WIDTH: f32 = 56.;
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

    /// The number/title divider bisects Add. Centre Remove on the first
    /// visible text-column boundary with space for both movement buttons.
    /// When the text columns collapse, the codec boundary is still present.
    pub fn playlist_buttons(self, footer: Rect) -> [Rect; 5] {
        let left = footer.left();
        let divider = if self.show_artist(footer) && self.control_left - left >= 276. {
            self.control_left
        } else if self.show_album(footer) {
            self.centre
        } else {
            self.version
        };
        let gap = if divider - left < 300. { 4. } else { 6. };
        let row = footer
            .with_min_y(footer.center().y - 14.)
            .with_max_y(footer.center().y + 14.);
        let add = row
            .with_min_x(left + 10.)
            .with_max_x(left + 2. * NUMBER_WIDTH - 10.);
        let remove = row.with_min_x(divider - 38.).with_max_x(divider + 38.);
        // Move down needs a little more space than Move up in English.
        let mid = add.right().midpoint(remove.left()) - 5.;
        let up = row.with_min_x(add.right() + gap).with_max_x(mid - gap / 2.);
        let down = row
            .with_min_x(mid + gap / 2.)
            .with_max_x(remove.left() - gap);
        let more = row
            .with_min_x(remove.right() + gap)
            .with_max_x(remove.right() + gap + 32.);
        [add, up, down, remove, more]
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

/// A file row has two baselines and occupies exactly one navigation cell.
pub(crate) const FILE_HEIGHT: f32 = crate::ui_kit::NAV_CELL_HEIGHT;

pub(crate) fn cover(title: Rect) -> Rect {
    Rect::from_center_size(
        egui::pos2(title.left() + 22., title.center().y),
        egui::vec2(28., 28.),
    )
}

/// The two-line headers follow the same inset and baselines as the data.
pub(crate) fn heading(painter: &egui::Painter, rect: Rect, label: &str, sub: &str) {
    let [first, second] = lines(rect);
    for (line, value, size) in [(first, label, 12.), (second, sub, 11.)] {
        super::shell::text(
            painter,
            line.left_center() + egui::vec2(10., 0.),
            line.width() - 20.,
            value,
            egui::FontId::proportional(size),
            theme::LABEL,
        );
    }
}

#[allow(clippy::cast_precision_loss, reason = "scroll positions in points")]
pub(crate) fn file_top(index: usize) -> f32 {
    index as f32 * FILE_HEIGHT
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "nonnegative scroll offset"
)]
pub(crate) fn file_index(offset: f32) -> usize {
    (offset.max(0.) / FILE_HEIGHT) as usize
}

pub(crate) fn visible_files(
    ui: &mut egui::Ui,
    viewport: Rect,
    count: usize,
) -> std::ops::Range<usize> {
    let start = file_index(viewport.top()).min(count);
    let end = (file_index(viewport.bottom()) + 1).min(count);
    ui.set_height(file_top(count));
    ui.add_space(file_top(start));
    ui.skip_ahead_auto_ids(start);
    start..end
}

pub(crate) fn lines(rect: Rect) -> [Rect; 2] {
    [
        rect.with_min_y(rect.top() + 8.).with_max_y(rect.center().y),
        rect.with_min_y(rect.center().y)
            .with_max_y(rect.bottom() - 8.),
    ]
}

fn common_prefix(a: &str, b: &str) -> usize {
    a.graphemes(true)
        .zip(b.graphemes(true))
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.len())
        .sum()
}

/// Hide shared words first. Where a difference is buried inside a long
/// token, keep the start of the differing portion and the extension.
fn fit_name(name: &str, common: usize, fits: impl Fn(&str) -> bool) -> String {
    if fits(name) {
        return name.to_owned();
    }
    let ext = name
        .rfind('.')
        .filter(|&i| i > 0 && name.len() - i <= 10)
        .unwrap_or(name.len());
    let start = if common >= 4 && common < ext {
        common
    } else {
        0
    };
    let boundary = |c: char| c.is_whitespace() || "_-.[(/\\".contains(c);
    if start > 0 && fits(&format!("…{}", &name[start..])) {
        let mut best = start;
        for (i, c) in name[..start].char_indices().rev() {
            if boundary(c) {
                let next = i + c.len_utf8();
                if !fits(&format!("…{}", &name[next..])) {
                    break;
                }
                best = next;
            }
        }
        return format!("…{}", &name[best..]);
    }
    let stem = &name[start..ext];
    let prefix = if start == 0 { "" } else { "…" };
    let extension = &name[ext..];
    let cuts: Vec<_> = stem.grapheme_indices(true).map(|(i, _)| i).collect();
    let candidate = |i| format!("{prefix}{}…{extension}", &stem[..i]);
    let n = cuts.partition_point(|&i| fits(&candidate(i)));
    if n > 0 {
        candidate(cuts[n - 1])
    } else {
        "…".to_owned()
    }
}

/// Show enough parent components to tell equally named files apart.
fn label(path: &Path, siblings: &[Song]) -> (String, usize) {
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    let mut common = 0;
    let mut depth = 1;
    for other in siblings
        .iter()
        .map(|s| s.file.path.as_path())
        .filter(|&p| p != path)
    {
        let name = other.file_name().unwrap_or_default().to_string_lossy();
        if name == file {
            let equal = path
                .components()
                .rev()
                .zip(other.components().rev())
                .take_while(|(a, b)| a == b)
                .count();
            depth = depth.max(equal + 1);
        } else {
            common = common.max(common_prefix(&file, &name));
        }
    }
    if depth == 1 {
        return (file.into_owned(), common);
    }
    let parent = path.ancestors().nth(depth).unwrap_or(Path::new(""));
    (
        path.strip_prefix(parent)
            .unwrap_or(path)
            .to_string_lossy()
            .into_owned(),
        0,
    )
}

pub(crate) fn filename(
    painter: &egui::Painter,
    response: &egui::Response,
    rect: Rect,
    path: &Path,
    catalog: &Catalog,
    song: Option<&Song>,
) -> bool {
    let siblings = song.map_or(&[][..], |s| &catalog.songs[s.siblings.clone()]);
    let (name, common) = label(path, siblings);
    let font = egui::FontId::proportional(11.);
    let width = (rect.width() - 20.).max(1.);
    let shown = fit_name(&name, common, |s| {
        painter
            .layout_no_wrap(s.into(), font.clone(), theme::LABEL)
            .size()
            .x
            <= width
    });
    let mut job =
        egui::text::LayoutJob::single_section(shown, egui::TextFormat::simple(font, theme::LABEL));
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let g = painter.layout_job(job);
    painter.galley(
        egui::pos2(rect.left() + 10., rect.center().y - g.size().y / 2.),
        g,
        theme::LABEL,
    );
    if response.hover_pos().is_some_and(|p| rect.contains(p)) {
        response
            .clone()
            .on_hover_text_at_pointer(path.to_string_lossy().as_ref());
        return true;
    }
    false
}

#[test]
fn elision_keeps_the_unique_suffix_and_extension() {
    let a = "01_Dead_Atmos_Remix_2026-12-18_v4_eac3_joc.m4a";
    let b = "01_Dead_Atmos_Remix_2026-12-18_v5_eac3_joc.m4a";
    let n = common_prefix(a, b);
    for (s, wanted) in [(a, "v4"), (b, "v5")] {
        let display = fit_name(s, n, |v| v.chars().count() <= 17);
        assert!(
            display.contains(wanted)
                && Path::new(&display)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("m4a")),
            "{display}"
        );
    }
    let graphemes = fit_name("音乐🎧e\u{301}abcdef.m4a", 0, |s| {
        s.graphemes(true).count() <= 9
    });
    assert_eq!(graphemes, "音乐🎧e\u{301}….m4a");
}
