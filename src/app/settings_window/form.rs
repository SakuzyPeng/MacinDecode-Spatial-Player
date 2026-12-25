//! How the settings page is arranged: two settings to a row, each with its name
//! over a short note on the left and its control at the right end. The line
//! between the halves is the only vertical one, so a row is open space rather
//! than a run of cells. A pane too narrow for two has one setting to a row.
//!
//! Dialogs, the report windows and the lyric panels keep [`super::rows`].
mod controls;
mod setting;
#[cfg(test)]
mod tests;
mod text;

use super::super::{pages, theme};
use super::rows;
use crate::ui_kit::{self, table};
use eframe::egui::{Rect, Ui, Vec2, pos2, vec2};

#[cfg(posebridge_input)]
pub(crate) use controls::marks;
#[cfg(any(macinrender_output, posebridge_input))]
pub(crate) use controls::readings;
pub(crate) use controls::{
    Button, Item, KeyBox, bare_number, dropdown_in, filter, link, number_in, search, segments,
    step, switch_in,
};
pub(crate) use setting::{Level, Setting};
#[cfg(posebridge_input)]
pub(crate) use text::below;
pub(crate) use text::{
    Caption, caption, caption_width, centred, line, remark, sentence, state, text_width, title,
};

/// One navigation cell, so that every rule meets the sidebar's.
pub(crate) const ROW: f32 = ui_kit::NAV_CELL_HEIGHT;
/// Half of one: the rows of a table, and the title over a part of the page.
pub(crate) const HALF: f32 = ROW / 2.;
/// From the edge of a cell to its words.
pub(crate) const INSET: f32 = pages::FIRST_COLUMN_INSET;
/// From a control to the edge of its cell, and between two controls.
pub(crate) const GAP: f32 = 10.;
/// Between the words and whatever follows them.
const CLEAR: f32 = 12.;
/// As high as the boxed buttons of the other pages.
const BOX: f32 = 30.;
const SWITCH: Vec2 = vec2(40., 22.);
/// The number at the end of a slider, as wide as the longest unit needs.
pub(crate) const NUMBER: f32 = 84.;
/// The two baselines of a song's row in the library, by the middle of a line.
/// The sections beside the page have theirs there too.
pub(crate) const FIRST: f32 = 18.5;
pub(crate) const SECOND: f32 = 39.5;
/// A note of two lines, set closer so that the name stays where it is.
const PITCH: f32 = 13.5;
const NAME_SIZE: f32 = 12.;
const NOTE_SIZE: f32 = 11.;
const CONTROL_SIZE: f32 = 11.5;
/// The narrowest pane with two settings to a row: every name fits before its
/// control, together with a switch and a way back.
const PAIRED: f32 = 850.;

/// Whether settings stand two to a row in a pane this wide.
pub(crate) fn paired(pane: Rect) -> bool {
    pane.width() >= PAIRED
}

/// Where the first setting of a row ends: on the line between the halves, or
/// with the pane.
pub(crate) fn column_end(pane: Rect) -> f32 {
    if paired(pane) {
        pane.center().x.round()
    } else {
        pane.right()
    }
}

/// How wide a control is in a pane: the same in every row, whether the setting
/// has half of it or all of it. Even, for two buttons to end on whole points.
fn control_width(pane: Rect) -> f32 {
    let column = if paired(pane) {
        pane.width() / 2.
    } else {
        pane.width()
    };
    2. * (column * 0.2).round().clamp(115., 160.)
}

/// The place of one setting.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cell {
    pub rect: Rect,
    width: f32,
}

impl Cell {
    /// A row of its own. Its control has the edges of the right half's.
    pub(crate) fn whole(row: Rect) -> Self {
        Self {
            rect: row,
            width: control_width(row),
        }
    }

    /// The same for another place of the page.
    pub(crate) fn at(self, rect: Rect) -> Self {
        Self { rect, ..self }
    }

    fn right(self) -> f32 {
        self.rect.right() - GAP
    }

    /// The cell without the rules that end it.
    fn inside(self) -> Rect {
        Rect::from_min_max(self.rect.min, self.rect.max - vec2(1., 1.))
    }

    /// A box from one point of the cell to another, as high as every control.
    pub(crate) fn boxed(self, left: f32, right: f32) -> Rect {
        let middle = self.rect.center().y;
        Rect::from_min_max(
            pos2(left, middle - BOX / 2.),
            pos2(right.max(left), middle + BOX / 2.),
        )
    }

    /// Where the control goes, under that of the setting above.
    pub(crate) fn control(self) -> Rect {
        self.boxed(self.right() - self.width, self.right())
    }

    /// The button `index` places from the right end. Two take the control's
    /// room, and a third stands beside them.
    pub(crate) fn slot(self, index: u8) -> Rect {
        let width = (self.width - GAP) / 2.;
        let right = self.right() - f32::from(index) * (width + GAP);
        self.boxed(right - width, right)
    }

    /// The control's room for three boxes of one width.
    #[cfg(posebridge_input)]
    pub(crate) fn thirds(self) -> [Rect; 3] {
        let control = self.control();
        let width = ((control.width() - 2. * GAP) / 3.).floor();
        [0., 1., 2.].map(|i| {
            let left = control.left() + i * (width + GAP);
            let right = if i < 2. {
                left + width
            } else {
                control.right()
            };
            self.boxed(left, right)
        })
    }

    /// The room a wide control has in a row of its own. In a wide pane it
    /// starts where the controls of the left half do.
    pub(crate) fn wide(self) -> Rect {
        let left = if paired(self.rect) {
            self.rect.center().x.round() - GAP - self.width
        } else {
            self.rect.left() + 130.
        };
        self.boxed(left, self.right())
    }
}

/// The halves of a row, with the line between them.
fn halves(ui: &Ui, row: Rect) -> [Rect; 2] {
    let x = row.center().x.round();
    let painter = ui.painter();
    pages::vline(painter, x, row.top(), row.bottom(), theme::RULE_SOFT);
    [row.with_max_x(x), row.with_min_x(x)]
}

/// Room for `count` settings. The last of an odd number has its row to itself.
pub(crate) fn many(ui: &mut Ui, count: usize) -> Cells {
    let pane = ui.max_rect();
    let width = control_width(pane);
    let mut cells = Vec::with_capacity(count);
    while cells.len() < count {
        let row = rows::ruled_band(ui, ROW, theme::RULE_SOFT);
        if paired(pane) && count - cells.len() > 1 {
            cells.extend(halves(ui, row).map(|rect| Cell { rect, width }));
        } else {
            cells.push(Cell { rect: row, width });
        }
    }
    Cells(cells.into_iter())
}

/// The cells of [`many`] in the order the settings are read.
pub(crate) struct Cells(std::vec::IntoIter<Cell>);

impl Cells {
    pub(crate) fn next(&mut self) -> Cell {
        self.0.next().expect("a cell for every setting")
    }
}

/// The same for a number of settings that never changes.
pub(crate) fn cells<const N: usize>(ui: &mut Ui) -> [Cell; N] {
    let mut cells = many(ui, N);
    std::array::from_fn(|_| cells.next())
}

/// A list beside what it is a list of. In a narrow pane it gets `share` of
/// the width.
pub(crate) fn panes(ui: &Ui, body: Rect, share: f32) -> [Rect; 2] {
    if paired(body) {
        return halves(ui, body);
    }
    let x = (body.left() + body.width() * share).round();
    pages::vline(ui.painter(), x, body.top(), body.bottom(), theme::RULE_SOFT);
    [body.with_max_x(x), body.with_min_x(x)]
}

/// A row for one setting.
pub(crate) fn row(ui: &mut Ui) -> Cell {
    Cell::whole(rows::ruled_band(ui, ROW, theme::RULE_SOFT))
}

/// A picture beside or above `count` settings. Where they stand side by side,
/// the picture is as high as the settings together.
pub(crate) fn beside(ui: &mut Ui, count: u8, narrow: Beside) -> (Rect, Cells) {
    let pane = ui.max_rect();
    let width = control_width(pane);
    let x = match narrow {
        _ if paired(pane) => pane.center().x.round(),
        Beside::Left(picture) => (pane.left() + picture).round(),
        Beside::Above(height) => {
            let picture = rows::ruled_band(ui, height, theme::RULE_SOFT);
            return (picture, many(ui, count.into()));
        }
    };
    let block = rows::ruled_band(ui, f32::from(count) * ROW, theme::RULE_SOFT);
    let painter = ui.painter();
    pages::vline(painter, x, block.top(), block.bottom(), theme::RULE_SOFT);
    let cells: Vec<_> = (0..count)
        .map(|i| {
            let top = block.top() + f32::from(i) * ROW;
            let rect = Rect::from_min_max(pos2(x, top), pos2(block.right(), top + ROW));
            if i + 1 < count {
                pages::hline(painter, x, rect.right(), rect.bottom(), theme::RULE_SOFT);
            }
            Cell { rect, width }
        })
        .collect();
    (block.with_max_x(x), Cells(cells.into_iter()))
}

/// Where a picture goes in a pane without room for two settings to a row.
#[derive(Clone, Copy)]
pub(crate) enum Beside {
    /// Over the settings, this high.
    Above(f32),
    /// Left of them still, this wide.
    Left(f32),
}

/// The stronger line that ends a group of settings.
pub(crate) fn end_group(ui: &Ui) {
    let (pane, y) = (ui.max_rect(), ui.cursor().top());
    pages::hline(ui.painter(), pane.left(), pane.right(), y, theme::RULE);
}

/// A row of a table half a cell high, in one or two parts.
pub(crate) fn table_row(ui: &mut Ui, parts: usize) -> Vec<Rect> {
    let row = rows::ruled_band(ui, HALF, theme::RULE_SOFT);
    if parts > 1 {
        halves(ui, row).to_vec()
    } else {
        vec![row]
    }
}

/// The head of such a table.
pub(crate) fn header(ui: &mut Ui, parts: usize) -> Vec<Rect> {
    let row = table_row(ui, parts);
    for part in &row {
        let fill = Rect::from_min_max(part.min, part.max - vec2(1., 1.));
        ui.painter().rect_filled(fill, 0., theme::SIDE);
    }
    row
}

/// The rows of a list: two to a row where settings are, on the pitch of the
/// library's tables. An odd last one keeps to its column.
pub(crate) fn list(ui: &mut Ui, count: usize) -> Cells {
    let pane = ui.max_rect();
    let width = control_width(pane);
    let across = if paired(pane) { 2 } else { 1 };
    let mut cells = Vec::with_capacity(count + 1);
    for index in 0..count.div_ceil(across) {
        // The list starts on a cell of the sidebar, so its first row is a tall
        // one like the header it has no use for.
        let height = if index == 0 {
            table::HEADER
        } else {
            table::height(index - 1)
        };
        let row = rows::ruled_band(ui, height, theme::RULE_SOFT);
        if across == 2 {
            cells.extend(halves(ui, row).map(|rect| Cell { rect, width }));
        } else {
            cells.push(Cell { rect: row, width });
        }
    }
    Cells(cells.into_iter())
}
