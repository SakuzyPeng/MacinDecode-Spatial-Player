//! Dialogs on the grid of the page they cover.
//!
//! Across: the page's own column lines, so that a divider runs on from the
//! page through the dialog. Names take the first column and what they name the
//! rest. The buttons are the boxed ones of the pages' headers and stand in the
//! columns the same way, without lines between them: going ahead at the right
//! end, going back before it.
//!
//! - Over the library: the two halves of the transport, where the artist and
//!   album columns are, then the codec column, on whose line the dialog ends.
//!   The first column mirrors that one about the transport's axis.
//! - Over the settings: the place of the first setting in a row, from the
//!   sidebar's edge to the line between the halves, or across a pane that has
//!   one setting to a row. The buttons stand where those of the rows do.
//! - Over the stage: the library's columns, from the edge of the stage's own.
//!
//! Down: whole navigation cells, on the lines of the rail and of the rows.
use super::library_grid::{self, Tracks};
pub(crate) use super::pages::Tone;
use super::settings_form as form;
use super::settings_rows as rows;
use super::settings_window::SIDEBAR_WIDTH;
use super::shell::{self, BOTTOM_BAND, CELL, CONTROL_WIDTH, RAIL_WIDTH, TOP_BAND};
use super::{egui, pages, theme};
use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// The first column's inset, as in every table; later cells have 10 pt.
const INSET: f32 = pages::FIRST_COLUMN_INSET;
const CELL_INSET: f32 = 10.;

/// The page a dialog belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Over {
    Library,
    #[cfg_attr(
        not(posebridge_input),
        allow(dead_code, reason = "only the sensor asks over the settings page")
    )]
    Settings,
    Stage,
}

impl Over {
    /// The five vertical lines of a dialog, the outer two its edges.
    fn lines(self, window: Rect) -> [f32; 5] {
        let page = window.with_min_x(window.left() + RAIL_WIDTH);
        match self {
            Self::Library => {
                let tracks = Tracks::new(page);
                let end = tracks.layout - tracks.version;
                [
                    tracks.control_left - end,
                    tracks.control_left,
                    tracks.centre,
                    tracks.version,
                    tracks.layout,
                ]
            }
            Self::Stage => {
                let lines = Self::Library.lines(window);
                let edge = window.left() + CONTROL_WIDTH - self.offset();
                lines.map(|x| x + edge - lines[0])
            }
            Self::Settings => {
                let rows = page.with_min_x(page.left() + SIDEBAR_WIDTH);
                let right = form::column_end(rows);
                let [back, ahead] = self.buttons(window, rows.with_max_x(right));
                [
                    rows.left(),
                    rows::name_divider(rows),
                    back.left() - form::GAP,
                    ahead.left() - form::GAP,
                    right,
                ]
            }
        }
    }

    /// Where going back and going ahead stand in a row of the dialog.
    fn buttons(self, window: Rect, row: Rect) -> [Rect; 2] {
        match self {
            Self::Library | Self::Stage => {
                let [.., centre, version, layout] = self.lines(window);
                [(centre, version), (version, layout)]
                    .map(|(left, right)| pages::inset(row.with_min_x(left).with_max_x(right)))
            }
            Self::Settings => {
                let left = window.left() + RAIL_WIDTH + SIDEBAR_WIDTH;
                let cell = form::Cell::whole(window.with_min_x(left)).at(row);
                [cell.slot(1), cell.slot(0)]
            }
        }
    }

    /// The library and the stage centre a column line on its coordinate; the
    /// settings end it there.
    fn offset(self) -> f32 {
        match self {
            Self::Library | Self::Stage => 0.5,
            Self::Settings => 0.,
        }
    }

    fn line(self, painter: &egui::Painter, x: f32, band: Rect) {
        let x = x + self.offset();
        pages::vline(painter, x, band.top(), band.bottom(), theme::RULE_SOFT);
    }
}

/// Where a dialog of `cells` navigation cells goes.
#[allow(clippy::cast_precision_loss, reason = "a handful of cells")]
fn place(over: Over, window: Rect, cells: usize) -> Rect {
    let [left, .., right] = over.lines(window);
    let room = ((window.height() - TOP_BAND - BOTTOM_BAND) / CELL).floor();
    let above = ((room - cells as f32) / 2.).max(0.).floor();
    let top = window.top() + TOP_BAND + above * CELL;
    Rect::from_min_max(pos2(left, top), pos2(right, top + cells as f32 * CELL))
}

/// The most cells a dialog may have in this window.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a small count"
)]
pub(crate) fn room(ctx: &egui::Context) -> usize {
    ((ctx.content_rect().height() - TOP_BAND - BOTTOM_BAND) / CELL)
        .floor()
        .max(3.) as usize
}

pub(crate) struct Sheet<'a> {
    pub ui: &'a mut Ui,
    over: Over,
    area: Rect,
    lines: [f32; 5],
    y: f32,
}

/// A modal of `cells` navigation cells.
pub(crate) fn show<R>(
    ctx: &egui::Context,
    over: Over,
    id: &str,
    cells: usize,
    contents: impl FnOnce(&mut Sheet<'_>) -> R,
) -> egui::ModalResponse<R> {
    let window = ctx.content_rect();
    let area = place(over, window, cells);
    // The border lies on the page's lines too: a row's line ends at its
    // coordinate, a column's is centred on it.
    let x = over.offset();
    let outer = Rect::from_min_max(
        area.min - vec2(1. - x, 1.),
        pos2(area.right() + x, area.bottom()),
    );
    let id = egui::Id::new(id);
    egui::Modal::new(id)
        .area(egui::Modal::default_area(id).anchor(Align2::LEFT_TOP, outer.min - window.min))
        .frame(egui::Frame::NONE.fill(theme::SURFACE))
        .show(ctx, |ui| {
            ui.allocate_exact_size(outer.size(), Sense::hover());
            let mut inner = rows::child(ui, outer);
            let result = contents(&mut Sheet {
                ui: &mut inner,
                over,
                area,
                lines: over.lines(window),
                y: area.top(),
            });
            ui.painter()
                .rect_stroke(outer, 0., Stroke::new(1., theme::RULE), StrokeKind::Inside);
            result
        })
}

/// Where a text field goes in its cell, for its frame to end 10 pt from both
/// lines as a boxed button does. egui draws that frame a point outside the
/// place it is given: `theme::install` sets the expansion.
pub(crate) fn input_place(cell: Rect, height: f32) -> Rect {
    let frame = vec2(cell.width() - 2. * CELL_INSET, height);
    Rect::from_center_size(cell.center() - vec2(0., 0.5), frame).shrink(1.)
}

impl Sheet<'_> {
    /// Between two lines, for text: insets count from the coordinate, as in
    /// the page's own columns.
    fn column(&self, band: Rect, from: usize, to: usize) -> Rect {
        band.with_min_x(self.lines[from]).with_max_x(self.lines[to])
    }

    /// The same for a fill, which starts where the left line ends. Its last
    /// point is the right line's own.
    fn cell(&self, band: Rect, from: usize, to: usize) -> Rect {
        self.column(band, from, to)
            .translate(vec2(self.over.offset(), 0.))
    }

    pub fn left(&self) -> f32 {
        self.area.bottom() - self.y
    }

    /// The next `height` points, ruled below.
    pub fn band(&mut self, height: f32, rule: Color32) -> Rect {
        let band = Rect::from_min_size(
            pos2(self.area.left(), self.y),
            vec2(self.area.width(), height),
        );
        self.y += height;
        pages::hline(
            self.ui.painter(),
            band.left(),
            band.right(),
            band.bottom(),
            rule,
        );
        band
    }

    fn split(&self, band: Rect, n: usize) {
        self.over.line(self.ui.painter(), self.lines[n], band);
    }

    /// The title, and in the fourth column what it is about.
    pub fn title(&mut self, title: &str, aside: Option<(&str, Color32)>) {
        let band = self.band(CELL, theme::RULE);
        let end = if aside.is_some() { 3 } else { 4 };
        let cell = self.column(band, 0, end);
        shell::text(
            self.ui.painter(),
            pos2(cell.left() + INSET, cell.center().y),
            cell.width() - INSET - CELL_INSET,
            title,
            FontId::proportional(16.),
            theme::TEXT,
        );
        if let Some((text, ink)) = aside {
            rows::text(self.ui, self.column(band, 3, 4), text, ink);
        }
    }

    /// What going ahead does, in one cell for one line of text or three.
    pub fn note(&mut self, text: &str, ink: Color32) {
        let band = self.band(CELL, theme::RULE_SOFT);
        self.ui
            .painter()
            .rect_filled(band.with_max_y(band.bottom() - 1.), 0., theme::SIDE);
        self.wrapped(band.with_min_x(band.left() + INSET - CELL_INSET), text, ink);
    }

    /// A one-line note that is also the first row of a table.
    pub fn heading(&mut self, text: &str, ink: Color32, height: f32) {
        let band = self.band(height, theme::RULE_SOFT);
        self.ui
            .painter()
            .rect_filled(band.with_max_y(band.bottom() - 1.), 0., theme::SIDE);
        self.wrapped(band.with_min_x(band.left() + INSET - CELL_INSET), text, ink);
    }

    #[cfg_attr(
        not(posebridge_input),
        allow(dead_code, reason = "only the sensor's dialogs have paragraphs")
    )]
    pub fn paragraph(&mut self, text: &str, ink: Color32) {
        let cells = text_cells(self.ui.ctx(), self.over, text);
        #[allow(clippy::cast_precision_loss, reason = "a few cells")]
        let band = self.band(cells as f32 * CELL, theme::RULE_SOFT);
        self.wrapped(band.with_min_x(band.left() + INSET - CELL_INSET), text, ink);
    }

    /// Text with a cell's inset, centred on the band as a block.
    fn wrapped(&self, cell: Rect, text: &str, ink: Color32) {
        let galley = self.ui.painter().layout(
            text.to_owned(),
            FontId::proportional(11.5),
            ink,
            cell.width() - CELL_INSET - INSET,
        );
        let y = cell.center().y - 0.5 - galley.size().y / 2.;
        self.ui
            .painter()
            .galley(pos2(cell.left() + CELL_INSET, y), galley, ink);
    }

    /// A row with its name in the first column; returns the other three.
    pub fn field(&mut self, name: &str, height: f32) -> Rect {
        let band = self.band(height, theme::RULE_SOFT);
        let fill = self.cell(band, 0, 1);
        self.ui.painter().rect_filled(
            fill.with_max_x(fill.right() - 1.)
                .with_max_y(fill.bottom() - 1.),
            0.,
            theme::SIDE,
        );
        self.split(band, 1);
        rows::first_column_text(self.ui, self.column(band, 0, 1), name, theme::LABEL);
        self.column(band, 1, 4)
    }

    #[cfg_attr(
        not(posebridge_input),
        allow(dead_code, reason = "only the sensor's confirmation names its device")
    )]
    pub fn reading(&mut self, name: &str, value: &str, height: f32) {
        let cell = self.field(name, height);
        self.wrapped(cell, value, theme::TEXT);
    }

    pub fn input(&mut self, name: &str, height: f32, value: &mut String) -> egui::Response {
        let cell = self.field(name, height);
        let input = input_place(cell, (height - 12.).min(30.));
        rows::child(self.ui, cell).put(
            input,
            egui::TextEdit::singleline(value).vertical_align(egui::Align::Center),
        )
    }

    /// Going ahead in the last column, going back in the one before it, and
    /// what belongs to neither under the names. The same place in every dialog.
    pub fn actions(
        &mut self,
        other: Option<(&str, bool)>,
        confirm: Option<(&str, Tone, bool)>,
        cancel: &str,
    ) -> Option<Answer> {
        // The last row's own rule becomes the line between two regions.
        let (left, right) = (self.area.left(), self.area.right());
        pages::hline(self.ui.painter(), left, right, self.y, theme::RULE);
        let band = Rect::from_min_size(pos2(left, self.y), vec2(right - left, CELL));
        self.y += CELL;
        let mut answer = None;
        if let Some((label, enabled)) = other {
            let place = pages::inset(self.column(band, 0, 1)).with_min_x(left + INSET);
            if pages::toned(self.ui, place, label, Tone::Plain, enabled).clicked() {
                answer = Some(Answer::Other);
            }
        }
        let [back, ahead] = self.over.buttons(self.ui.ctx().content_rect(), band);
        let place = if confirm.is_some() { back } else { ahead };
        if pages::toned(self.ui, place, cancel, Tone::Plain, true).clicked() {
            answer = Some(Answer::Cancel);
        }
        if let Some((label, tone, enabled)) = confirm
            && pages::toned(self.ui, ahead, label, tone, enabled).clicked()
        {
            answer = Some(Answer::Confirm);
        }
        answer
    }

    /// Files in the rows of the song table: title over path, codec over size.
    pub fn files(&mut self, height: f32, files: &[File]) {
        let area = Rect::from_min_size(
            pos2(self.area.left(), self.y),
            vec2(self.area.width(), height),
        );
        self.y += height;
        let (over, divider) = (self.over, self.lines[3]);
        // The column line runs on below the last row.
        over.line(self.ui.painter(), divider, area);
        let mut list = rows::child(self.ui, area);
        let scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
        rows::scroll(&mut list, scroll, |ui| {
            for file in files {
                file.row(ui, over, divider);
            }
        });
    }
}

/// One file as the tables show it, and the cell at its end.
pub(crate) struct File {
    pub title: String,
    pub path: String,
    pub end: End,
}

pub(crate) enum End {
    Facts(String, String),
    Reason(String),
}

impl File {
    /// Neither the path nor a reason is ever shortened. A cell holds one line
    /// of path and three of a reason; more takes half a cell at a time.
    pub fn height(&self, ctx: &egui::Context, name: f32, end: f32) -> f32 {
        let lines = |text: &str, width: f32| {
            ctx.fonts_mut(|fonts| {
                fonts
                    .layout(
                        text.to_owned(),
                        FontId::proportional(11.),
                        theme::LABEL,
                        width,
                    )
                    .rows
                    .len()
            })
        };
        let path = lines(&self.path, name - INSET - CELL_INSET);
        let reason = match &self.end {
            End::Reason(reason) => lines(reason, end - 2. * CELL_INSET),
            End::Facts(..) => 1,
        };
        #[allow(clippy::cast_precision_loss, reason = "a few lines")]
        let more = path
            .saturating_sub(1)
            .max(reason.saturating_sub(3))
            .div_ceil(2) as f32;
        CELL + more * CELL / 2.
    }

    fn row(&self, ui: &mut Ui, over: Over, divider: f32) {
        let bounds = ui.max_rect();
        let height = self.height(ui.ctx(), divider - bounds.left(), bounds.right() - divider);
        let row = rows::ruled_band(ui, height, theme::RULE_SOFT);
        let (name, end) = (row.with_max_x(divider), row.with_min_x(divider));
        over.line(ui.painter(), divider, row);
        let painter = ui.painter_at(row);
        let line = |cell: Rect, inset: f32, text: &str, size: f32, ink: Color32| {
            let at = pos2(cell.left() + inset, cell.center().y);
            shell::text(
                &painter,
                at,
                cell.width() - inset - 8.,
                text,
                FontId::proportional(size),
                ink,
            );
        };
        // The two baselines of the table's rows, whatever the path needs.
        let [first, second] = library_grid::lines(name.with_max_y(name.top() + CELL));
        line(first, INSET, &self.title, 12., theme::TEXT);
        let path = egui::RichText::new(&self.path)
            .size(11.)
            .color(theme::LABEL);
        let width = name.width() - INSET - CELL_INSET;
        let lines = ui.painter().layout(
            self.path.clone(),
            FontId::proportional(11.),
            theme::LABEL,
            width,
        );
        let place = Rect::from_min_size(
            pos2(name.left() + INSET, second.top()),
            vec2(width, second.height().max(lines.size().y)),
        );
        // Selectable, so that a path can be copied out of the question.
        let mut cell = rows::child(ui, place);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        cell.allocate_ui_with_layout(place.size(), layout, |ui| {
            ui.add(egui::Label::new(path).selectable(true).wrap());
        });
        match &self.end {
            End::Facts(codec, size) => {
                let [first, second] = library_grid::lines(end.with_max_y(end.top() + CELL));
                line(first, CELL_INSET, codec, 12., theme::TEXT_SECONDARY);
                line(second, CELL_INSET, size, 11., theme::LABEL);
            }
            End::Reason(reason) => {
                let galley = painter.layout(
                    reason.clone(),
                    FontId::proportional(11.),
                    theme::WARNING,
                    end.width() - 2. * CELL_INSET,
                );
                let y = end.center().y - 0.5 - galley.size().y / 2.;
                painter.galley(pos2(end.left() + CELL_INSET, y), galley, theme::WARNING);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Answer {
    Confirm,
    Cancel,
    Other,
}

/// The height of a list: every row, in whole cells, as far as there is room.
pub(crate) fn list_cells(ctx: &egui::Context, over: Over, files: &[File], others: usize) -> usize {
    let [left, .., divider, right] = over.lines(ctx.content_rect());
    let total: f32 = files
        .iter()
        .map(|f| f.height(ctx, divider - left, right - divider))
        .sum();
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a small count"
    )]
    let cells = (total / CELL).ceil() as usize;
    cells.min(room(ctx).saturating_sub(others)).max(1)
}

/// Navigation cells for a paragraph across the dialog, three lines to a cell.
#[cfg_attr(
    not(posebridge_input),
    allow(dead_code, reason = "only the sensor's dialogs have paragraphs")
)]
pub(crate) fn text_cells(ctx: &egui::Context, over: Over, text: &str) -> usize {
    let [left, .., right] = over.lines(ctx.content_rect());
    cells_of(ctx, text, right - left - 2. * INSET, 0.)
}

/// Navigation cells for a fine row and a reading below it.
#[cfg_attr(
    not(posebridge_input),
    allow(dead_code, reason = "only the sensor's confirmation wraps a reading")
)]
pub(crate) fn reading_cells(ctx: &egui::Context, over: Over, text: &str) -> usize {
    let [_, name, _, _, right] = over.lines(ctx.content_rect());
    cells_of(ctx, text, right - name - CELL_INSET - INSET, 39.)
}

/// Whole cells for `text` in lines of `width`, below `above` points.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a small count"
)]
fn cells_of(ctx: &egui::Context, text: &str, width: f32, above: f32) -> usize {
    let font = FontId::proportional(11.5);
    let text = ctx.fonts_mut(|fonts| fonts.layout(text.to_owned(), font, theme::TEXT, width));
    // Three lines and the space around them make one cell.
    ((above + text.size().y + 10.) / CELL).ceil().max(1.) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_kit::tests::{boxes, cut_labels, label_box, rules_at, window};

    fn close(found: &[Rect], expected: &[(f32, f32)], what: &str) {
        assert_eq!(found.len(), expected.len(), "{what}: {found:?}");
        for (frame, (left, right)) in found.iter().zip(expected) {
            assert!(
                (frame.left() - left).abs() < 0.01 && (frame.right() - right).abs() < 0.01,
                "{what}: {frame:?} should be {left}..{right}"
            );
        }
    }

    /// Fields, buttons and lists of every dialog take the page's columns, at
    /// any window size; the frame stands on the page's lines.
    #[test]
    fn fields_buttons_and_dividers_stand_in_the_columns_of_the_page() {
        for over in [Over::Library, Over::Settings] {
            for (size, density) in [
                (vec2(920., 620.), 1.),
                (vec2(1180., 760.), 2.),
                (vec2(1511., 866.), 1.25),
                (vec2(1920., 1080.), 1.),
            ] {
                let ctx = egui::Context::default();
                theme::install(&ctx);
                let mut name = "Evening".to_owned();
                let file = File {
                    title: "Song".into(),
                    path: "/Music/Album/01 Song.m4a".into(),
                    end: End::Facts("AC-4".into(), "21.00 MiB".into()),
                };
                let mut output = None;
                for _ in 0..3 {
                    let mut pass = ctx.run_ui(window(size, density), |ui| {
                        show(ui.ctx(), over, "test", 4, |sheet| {
                            sheet.title("Title", None);
                            sheet.input("Name", CELL, &mut name);
                            sheet.files(CELL, std::slice::from_ref(&file));
                            let confirm = Some(("Save", Tone::Primary, true));
                            sheet.actions(Some(("Revert", true)), confirm, "Cancel");
                        });
                    });
                    pass.textures_delta.clear();
                    output = Some(pass);
                }
                let output = output.unwrap();
                let screen = Rect::from_min_size(egui::Pos2::ZERO, size);
                let lines = over.lines(screen);
                let area = place(over, screen, 4);
                let row = |n: f32| {
                    Rect::from_min_size(area.min + vec2(0., n * CELL), vec2(area.width(), CELL))
                };
                let what = format!("{size:?}");
                // Whole cells on the lines of the navigation rail.
                let above = (area.top() - TOP_BAND) / CELL;
                assert!((above - above.round()).abs() < 0.001, "{what}: {area:?}");
                let frame = boxes(&output, area, 4. * CELL + 1.);
                let x = over.offset();
                close(&frame, &[(lines[0] - 1. + x, lines[4] + x)], &what);
                // Ten points from the lines of their own columns, like the
                // buttons of the pages' headers.
                close(
                    &boxes(&output, row(1.), 30.),
                    &[(lines[1] + 10., lines[4] - 10.)],
                    &what,
                );
                let buttons = boxes(&output, row(3.), 30.);
                // The headers of the library have a line between two buttons,
                // which the rows of the settings do not.
                let between = if over == Over::Library { 10. } else { 0. };
                close(
                    &buttons,
                    &[
                        (lines[0] + INSET, lines[1] - 10.),
                        (lines[2] + 10., lines[3] - between),
                        (lines[3] + 10., lines[4] - 10.),
                    ],
                    &what,
                );
                // Beside the settings below, which have one width of button.
                if over == Over::Settings {
                    let width = buttons[2].width();
                    assert!((buttons[1].width() - width).abs() < 0.01, "{what}");
                }
                for (button, label) in buttons.iter().zip(["Revert", "Cancel", "Save"]) {
                    let offset = label_box(&output, label).center().x - button.center().x;
                    assert!(offset.abs() < 0.6, "{what} {label}: {offset}");
                }
                assert_eq!(
                    rules_at(&output, row(1.).center().y),
                    [lines[1] + x],
                    "{what}"
                );
                assert_eq!(
                    rules_at(&output, row(2.).center().y),
                    [lines[3] + x],
                    "{what}"
                );
                assert!(rules_at(&output, row(3.).center().y).is_empty(), "{what}");
                assert_eq!(cut_labels(&output), [""; 0], "{what}");
            }
        }
    }

    /// What a dialog asks about is never shortened: the row grows instead.
    #[test]
    fn long_paths_and_reasons_make_their_row_higher() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let path = format!(
            "/Volumes/Music/{}01 Song.m4a",
            "Deluxe Edition 2023/".repeat(12)
        );
        let reason =
            "The process cannot access the file because it is being used by another process.";
        let short = |end| File {
            title: "Song".into(),
            path: "/Music/01 Song.m4a".into(),
            end,
        };
        let rows = [
            short(End::Facts("AC-4".into(), "21.00 MiB".into())),
            File {
                path,
                ..short(End::Facts("AC-4".into(), "21.00 MiB".into()))
            },
            short(End::Reason(reason.into())),
        ];
        let size = vec2(920., 620.);
        let mut heights = [0.; 3];
        let mut output = None;
        for _ in 0..3 {
            let mut pass = ctx.run_ui(window(size, 1.), |ui| {
                let [left, .., divider, right] = Over::Library.lines(ui.ctx().content_rect());
                heights = rows
                    .each_ref()
                    .map(|file| file.height(ui.ctx(), divider - left, right - divider));
                let cells = list_cells(ui.ctx(), Over::Library, &rows, 1);
                show(ui.ctx(), Over::Library, "test", cells + 1, |sheet| {
                    sheet.files(sheet.left() - CELL, &rows);
                    sheet.actions(None, None, "Close");
                });
            });
            pass.textures_delta.clear();
            output = Some(pass);
        }
        let output = output.unwrap();
        assert!((heights[0] - CELL).abs() < 0.01, "{heights:?}");
        assert!(heights[1] > CELL && heights[2] > CELL, "{heights:?}");
        assert_eq!(cut_labels(&output), [""; 0]);
        // The next row starts below everything the last one shows.
        let long = label_box(&output, &rows[1].path);
        let next = label_box(&output, reason);
        assert!(long.bottom() < next.top(), "{long:?} {next:?}");
    }

    /// A message takes the cells it needs, and nothing below it is covered.
    #[test]
    fn a_paragraph_has_whole_cells_for_all_its_lines() {
        for over in [Over::Library, Over::Settings] {
            for words in [3, 30, 90] {
                let ctx = egui::Context::default();
                theme::install(&ctx);
                let text = "calibration ".repeat(words);
                let mut cells = 0;
                let mut output = None;
                for _ in 0..3 {
                    let mut pass = ctx.run_ui(window(vec2(920., 620.), 1.), |ui| {
                        cells = text_cells(ui.ctx(), over, &text);
                        show(ui.ctx(), over, "test", cells + 1, |sheet| {
                            sheet.paragraph(&text, theme::TEXT);
                            sheet.actions(None, None, "Close");
                        });
                    });
                    pass.textures_delta.clear();
                    output = Some(pass);
                }
                let output = output.unwrap();
                let area = place(
                    over,
                    Rect::from_min_size(egui::Pos2::ZERO, vec2(920., 620.)),
                    cells + 1,
                );
                let shown = label_box(&output, &text);
                #[allow(clippy::cast_precision_loss, reason = "a few cells")]
                let below = area.top() + cells as f32 * CELL;
                assert!(
                    shown.top() > area.top() && shown.bottom() < below,
                    "{shown:?} in {area:?}"
                );
                assert!(
                    shown.right() <= area.right() - INSET + 0.5,
                    "{shown:?} in {area:?}"
                );
                assert_eq!(cells == 1, words == 3, "{words}: {cells}");
            }
        }
    }
}
