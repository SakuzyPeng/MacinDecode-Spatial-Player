//! Lines of text by the middle of a full-height glyph. Names with and without
//! descenders, digits and Chinese then share the baselines of a row.
use super::{CLEAR, CONTROL_SIZE, Cell, INSET, NOTE_SIZE, PITCH, ROW, SECOND, rows, theme};
use eframe::egui::{
    self, Color32, FontId, Galley, Rect, Response, Sense, Ui, Vec2, WidgetInfo, WidgetType, pos2,
    vec2,
};
use std::sync::Arc;

/// The section's name in the band above its settings. Returns where the band's
/// status starts: at the same place whichever section is open.
pub(crate) fn title(ui: &Ui, cell: Cell, name: &str) -> f32 {
    let at = pos2(cell.rect.left() + INSET, cell.rect.center().y);
    let (end, _) = line(ui, at, f32::INFINITY, name, 15., theme::TEXT);
    (cell.rect.left() + 160.).max(end + INSET)
}

/// A short state after an optional mark in its colour.
pub(crate) fn state(
    ui: &mut Ui,
    area: Rect,
    dot: Option<Color32>,
    text: &str,
    ink: Color32,
) -> Response {
    let y = area.center().y;
    let mut left = area.left();
    if let Some(dot) = dot {
        let mark = Rect::from_center_size(pos2(left + 3., y), Vec2::splat(5.));
        ui.painter().rect_filled(mark, 0., dot);
        left += 14.;
    }
    let width = area.right() - left;
    let cut = if text_width(ui, text, CONTROL_SIZE) > width {
        // A message that has to be read gets a second line.
        let galley = laid(ui, text, NOTE_SIZE, ink, width, 2);
        let cut = galley.elided;
        let above = if galley.rows.len() > 1 {
            PITCH / 2.
        } else {
            0.
        };
        let at = pos2(left, line_top(ui, y - above, NOTE_SIZE));
        ui.painter().galley(at, galley, ink);
        cut
    } else {
        line(ui, pos2(left, y), width, text, CONTROL_SIZE, ink).1
    };
    let response = ui.interact(area, ui.id().with("state"), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    explain(response, if cut { text } else { "" })
}

/// A sentence across the pane.
pub(crate) fn remark(ui: &mut Ui, text: &str, ink: Color32) -> Response {
    let row = rows::ruled_band(ui, ROW, theme::RULE_SOFT);
    sentence(ui, row, text, ink)
}

/// A sentence that has a cell to itself.
pub(crate) fn sentence(ui: &mut Ui, row: Rect, text: &str, ink: Color32) -> Response {
    let width = row.width() - 2. * INSET;
    let galley = laid(ui, text, NOTE_SIZE, ink, width, 3);
    #[allow(clippy::cast_precision_loss, reason = "up to three lines")]
    let below = (galley.rows.len().max(1) - 1) as f32 * PITCH;
    let top = line_top(ui, row.center().y - below / 2., NOTE_SIZE);
    let cut = galley.elided;
    ui.painter()
        .galley(pos2(row.left() + INSET, top), galley, ink);
    let response = ui.interact(row, ui.next_auto_id().with("remark"), Sense::hover());
    ui.skip_ahead_auto_ids(1);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    explain(response, if cut { text } else { "" })
}

pub(super) fn explain(response: Response, text: &str) -> Response {
    if text.is_empty() {
        response
    } else {
        response.on_hover_text(text)
    }
}

/// Text of up to `lines` lines, the last one cut short where it must be. A
/// separator stays with the words before it, so that no line starts with one.
pub(super) fn laid(
    ui: &Ui,
    text: &str,
    size: f32,
    ink: Color32,
    width: f32,
    lines: usize,
) -> Arc<Galley> {
    let font = FontId::proportional(size);
    let text = if lines > 1 {
        text.replace(" · ", "\u{a0}· ")
    } else {
        text.to_owned()
    };
    let mut job = egui::text::LayoutJob::simple(text, font, ink, width.max(1.));
    job.wrap.max_rows = lines;
    job.wrap.break_anywhere = lines == 1;
    if lines > 1 {
        job.sections[0].format.line_height = Some(size + PITCH - NOTE_SIZE);
    }
    ui.painter().layout_job(job)
}

pub(crate) fn text_width(ui: &Ui, text: &str, size: f32) -> f32 {
    let font = FontId::proportional(size);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, theme::TEXT);
    galley.size().x
}

/// The top of a line whose middle is at `y`, whatever its letters are.
pub(super) fn line_top(ui: &Ui, y: f32, size: f32) -> f32 {
    let place = Rect::from_center_size(pos2(0., y), vec2(1., 20.));
    rows::line_top(ui.painter(), place, size)
}

/// One line from `at`, which is its left end at half its height. Returns where
/// the line ends, and whether it was cut.
pub(crate) fn line(
    ui: &Ui,
    at: egui::Pos2,
    width: f32,
    text: &str,
    size: f32,
    ink: Color32,
) -> (f32, bool) {
    if text.is_empty() {
        return (at.x, false);
    }
    let galley = laid(ui, text, size, ink, width, 1);
    let (end, cut) = (at.x + galley.size().x, galley.elided);
    let top = line_top(ui, at.y, size);
    ui.painter().galley(pos2(at.x, top), galley, ink);
    (end, cut)
}

/// One line in the middle of `area`.
pub(crate) fn centred(ui: &Ui, area: Rect, text: &str, size: f32, ink: Color32) -> bool {
    let galley = laid(ui, text, size, ink, area.width() - 8., 1);
    let cut = galley.elided;
    let left = area.center().x - galley.size().x / 2.;
    let top = line_top(ui, area.center().y, size);
    ui.painter().galley(pos2(left, top), galley, ink);
    cut
}

/// One line at the left end of `area`, as a control sets it. Returns whether
/// it was cut.
pub(crate) fn caption(ui: &Ui, area: Rect, text: &str, ink: Color32) -> bool {
    let size = if text_width(ui, text, CONTROL_SIZE) > area.width() {
        10.5
    } else {
        CONTROL_SIZE
    };
    line(ui, area.left_center(), area.width(), text, size, ink).1
}

/// What a [`caption`] takes at its full size.
pub(crate) fn caption_width(ui: &Ui, text: &str) -> f32 {
    text_width(ui, text, CONTROL_SIZE)
}

/// A sentence in the lower left corner of a picture, laid out ahead of it for
/// the picture to leave it room.
pub(crate) struct Caption(Arc<Galley>);

impl Caption {
    pub(crate) fn new(ui: &Ui, picture: Rect, text: &str) -> Self {
        let width = picture.width() - 2. * CLEAR;
        Self(laid(ui, text, NOTE_SIZE, theme::LABEL, width, 2))
    }

    /// From the bottom of the picture to the top of the first line.
    pub(crate) fn height(&self) -> f32 {
        self.0.size().y + 9.
    }

    pub(crate) fn paint(self, ui: &Ui, picture: Rect) {
        let at = picture.left_bottom() + vec2(CLEAR, -self.height());
        ui.painter().galley(at, self.0, theme::LABEL);
    }
}

/// A note where a setting has its own, for a cell whose first line is drawn by
/// the caller. Returns whether it was cut.
#[cfg(posebridge_input)]
pub(crate) fn below(ui: &Ui, place: Rect, text: &str, ink: Color32) -> bool {
    note_lines(ui, place, text, NOTE_SIZE, ink, 0.).1
}

/// The note of a cell `place` wide, on its line or, where it is longer, on two
/// that are set closer. Leaves `reserve` free after its last line. Returns
/// where that ends, and whether the note was cut.
pub(super) fn note_lines(
    ui: &Ui,
    place: Rect,
    text: &str,
    size: f32,
    ink: Color32,
    reserve: f32,
) -> (egui::Pos2, bool) {
    let (left, top, width) = (place.left(), place.top(), place.width());
    if text_width(ui, text, size) + reserve <= width {
        let at = pos2(left, top + SECOND);
        let (end, _) = line(ui, at, width, text, size, ink);
        return (pos2(end, at.y), false);
    }
    // Two lines rather than half a sentence. The name does not move, so it
    // stays level with that of the setting beside it.
    let end = |galley: &Galley| galley.rows.last().map_or(0., |row| row.rect().right());
    let mut galley = laid(ui, text, size, ink, width, 2);
    if galley.elided || end(&galley) + reserve > width {
        galley = laid(ui, text, size, ink, width - reserve, 2);
    }
    let above = top + 34.;
    #[allow(clippy::cast_precision_loss, reason = "one or two lines")]
    let last = above + (galley.rows.len().max(1) - 1) as f32 * (size + PITCH - NOTE_SIZE);
    let (end, cut) = (pos2(left + end(&galley), last), galley.elided);
    let at = pos2(left, line_top(ui, above, size));
    ui.painter().galley(at, galley, ink);
    (end, cut)
}
