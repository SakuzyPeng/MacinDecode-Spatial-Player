//! The queue (`docs/PLAYLISTS.md`, "播放队列"), as a panel beside the library
//! pages and as a pane of the stage's column. Both have the same rows, which
//! can be dragged, taken out and played next. An edit leaves the list that
//! playback follows as it is: the library copies it into the queue first.
use super::library_grid;
use super::pages::{self, files};
use super::shell::{
    CELL, Icon, Page, RAIL_WIDTH, TOP_BAND, hline, icon_button, paint_icon, text, track_title,
    vline,
};
use super::{PlayerApp, egui, theme, tr};
use crate::library::Mutation;
use crate::playlist::{Entry, MediaId, PlaylistId, PlaylistSnapshot, QueueEdit};
use crate::playlist_ui::{self, codec_label};
use crate::ui_kit::{menu, table};
use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, pos2, vec2};

/// Where a row's number ends and its text begins, and what is left free at
/// the right. That end is the buttons' above, too.
const NUMBER: f32 = 36.;
const TEXT: f32 = 48.;
const RIGHT: f32 = 14.;
/// As wide as the two icons above it.
const CLEAR: f32 = 66.;
const SAVE: f32 = 102.;
const GAP: f32 = 6.;
/// How long the queue's button says that songs were added, in seconds.
const ADDED_SHOWN: f64 = 1.5;

/// When the queue's button is to look like itself again, once it is known.
pub(super) struct Added(Option<f64>);

/// The row that is being dragged.
struct Dragged(MediaId);

impl PlayerApp {
    /// Confirm a Play next request on the queue button.
    pub(super) fn play_next(&mut self, media: Vec<MediaId>) {
        self.queue_added = Some(Added(None));
        self.enqueue(media);
    }

    /// Its lines or, right after songs were added, a check mark.
    pub(super) fn queue_icon(&mut self, ctx: &egui::Context) -> Icon {
        let Some(added) = &mut self.queue_added else {
            return Icon::Queue;
        };
        let now = ctx.input(|input| input.time);
        let left = *added.0.get_or_insert(now + ADDED_SHOWN) - now;
        if left <= 0. {
            self.queue_added = None;
            return Icon::Queue;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        Icon::Done
    }

    /// The panel: the list playback follows with the playing row lit, a
    /// double-click to jump to another, and the way to the whole list.
    pub(super) fn draw_queue(&mut self, root: &mut egui::Ui) {
        if !self.shell.queue_open || self.shell.page == Page::Stage {
            return;
        }
        // Keep at least as much page width as the smallest supported window.
        // When a side column won't fit, put two rows above the transport.
        let spare = root.available_width() - (crate::MIN_WINDOW_WIDTH - RAIL_WIDTH);
        let below = spare < 240.;
        let panel = if below {
            egui::Panel::bottom("queue-bottom").exact_size(table::HEADER + 2. * CELL)
        } else {
            egui::Panel::right("queue").exact_size(spare.min(300.))
        };
        panel
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(theme::SIDE))
            .show(root, |ui| self.queue_panel(ui, below));
    }

    fn queue_panel(&mut self, ui: &mut egui::Ui, below: bool) {
        let area = ui.max_rect();
        let painter = ui.painter_at(area);
        if below {
            let y = area.top() + 1.;
            hline(&painter, area.left(), area.right(), y, theme::RULE);
        } else {
            let x = area.left() + 1.;
            vline(&painter, x, area.top(), area.bottom(), theme::RULE);
        }
        let height = if below { table::HEADER } else { TOP_BAND };
        let band = area.with_max_y(area.top() + height);
        let rule = |y| hline(&painter, area.left(), area.right(), y, theme::RULE);
        rule(band.bottom());
        let list = self.library.playing.clone();
        let list = list.filter(|list| !list.entries.is_empty());

        let close = Rect::from_center_size(
            pos2(band.right() - RIGHT - 15., band.center().y),
            vec2(30., 30.),
        );
        let label = tr::shell_queue_close();
        if icon_button(ui, close, Icon::Close, true, false, false, &label).clicked() {
            self.shell.queue_open = false;
        }
        let open = close.translate(vec2(-30. - GAP, 0.));
        let label = tr::shell_queue_open_list();
        let enabled = list.is_some();
        if icon_button(ui, open, Icon::Playlists, enabled, false, false, &label).clicked() {
            self.show_queue();
            return;
        }
        // Beside the page the buttons have the place of its table's head, so
        // that the rows below stand on the lines of the page's own.
        let tools = if below {
            band.with_max_x(open.left() - GAP)
        } else {
            let tools = band.translate(vec2(0., height));
            let tools = tools.with_max_y(tools.top() + CELL);
            rule(tools.bottom());
            tools.with_max_x(close.right())
        };
        let clear = Rect::from_min_max(
            pos2(tools.right() - CLEAR, tools.center().y - 15.),
            pos2(tools.right(), tools.center().y + 15.),
        );
        let start = area.left() + 20.;
        let save = clear.with_max_x(clear.left() - GAP);
        let save = save.with_min_x(if below { save.right() - SAVE } else { start });
        self.queue_buttons(ui, save, clear, list.as_deref());

        let name = tr::shell_queue_title();
        let font = FontId::proportional(14.);
        let end = if below { save.left() } else { open.left() } - 12.;
        let facts = if below {
            let name = text(
                &painter,
                pos2(start, band.center().y),
                end - start,
                &name,
                font,
                theme::TEXT,
            );
            band.with_min_x(name.right() + 12.)
        } else {
            let first = pos2(start, band.center().y - 10.);
            text(&painter, first, end - start, &name, font, theme::TEXT);
            Rect::from_min_max(pos2(start, band.center().y), band.max)
        };
        let Some(list) = list else {
            let rows = area.with_min_y(tools.bottom().max(band.bottom()));
            empty(ui, rows);
            return;
        };
        let facts = Rect::from_center_size(
            pos2(
                facts.left().midpoint(end),
                band.center().y + if below { 0. } else { 10. },
            ),
            vec2((end - facts.left()).max(0.), 16.),
        );
        self.queue_facts(ui, facts, &list, true);
        let rows = area.with_min_y(tools.bottom().max(band.bottom()));
        self.draw_queue_rows(ui, rows.with_min_x(area.left() + 1.), &list);
    }

    /// The stage's pane: the band every pane begins with, then the rows.
    pub(super) fn queue_pane(&mut self, ui: &mut egui::Ui, body: Rect) {
        let list = self.library.playing.clone();
        let Some(list) = list.filter(|list| !list.entries.is_empty()) else {
            empty(ui, body);
            return;
        };
        let (_, end) = super::pane_band(ui);
        let clear = end.with_min_x(end.right() - CLEAR);
        let save = clear.with_max_x(clear.left() - GAP);
        let save = save.with_min_x(save.right() - SAVE);
        self.queue_buttons(ui, save, clear, Some(&list));
        let facts = save.with_min_x(body.left() + RIGHT);
        self.queue_facts(ui, facts.with_max_x(save.left() - GAP), &list, false);
        self.draw_queue_rows(ui, body.with_min_y(ui.cursor().top()), &list);
    }

    /// How long the list is, or whose it is if `source` is wanted, and how
    /// many of its songs were put there by hand and have yet to play.
    fn queue_facts(&self, ui: &egui::Ui, place: Rect, list: &PlaylistSnapshot, source: bool) {
        let mut facts = tr::library_song_count(list.entries.len());
        if source && !list.summary.now_playing {
            let name = tr::queue_following(list.summary.display_name());
            let id = ui.id().with("queue-source");
            ui.interact(place, id, Sense::hover())
                .on_hover_text(format!("{name} · {facts}"));
            facts = name;
        }
        let painter = ui.painter();
        let font = FontId::proportional(11.);
        let shown = text(
            painter,
            place.left_center(),
            place.width(),
            &facts,
            font.clone(),
            theme::LABEL,
        );
        let waiting = self.checkpoint.queued.len();
        if waiting > 0 {
            let at = pos2(shown.right() + 8., place.center().y);
            let width = place.right() - at.x;
            let waiting = tr::queue_waiting(waiting);
            text(painter, at, width, &waiting, font, theme::ACCENT_TEXT);
        }
    }

    fn queue_buttons(
        &mut self,
        ui: &mut egui::Ui,
        save: Rect,
        clear: Rect,
        list: Option<&PlaylistSnapshot>,
    ) {
        let queue = list.filter(|list| list.summary.now_playing);
        let label = tr::queue_save();
        if pages::button(ui, save, &label, false, queue.is_some()).clicked()
            && let Some(list) = queue
        {
            self.shell.pages.dialog = Some(files::Dialog::Create {
                name: String::new(),
                media: list.entries.iter().map(|entry| entry.media).collect(),
                move_from: None,
            });
        }
        let others = list.is_some_and(|list| {
            let current = self.cursor.as_ref().filter(|cursor| cursor.attached);
            list.entries.len() > usize::from(current.is_some())
        });
        if pages::button(ui, clear, &tr::queue_clear(), false, others)
            .on_hover_text(tr::queue_clear_hint())
            .clicked()
        {
            self.library.mutate(Mutation::Queue(QueueEdit::Clear));
        }
    }

    /// Virtualized rows shared by the library queue and stage sidebar.
    #[allow(
        clippy::too_many_lines,
        reason = "a row's text, buttons, menu and drag share one response"
    )]
    fn draw_queue_rows(&mut self, ui: &mut egui::Ui, rows: Rect, list: &PlaylistSnapshot) {
        let mut jump = None;
        let mut edit = None;
        let mut actions = Vec::new();
        let current = self
            .cursor
            .as_ref()
            .filter(|c| c.attached)
            .map(|c| c.entry.id);
        let index = current.and_then(|id| list.positions.get(&id).copied());
        let dragged = egui::DragAndDrop::payload::<Dragged>(ui.ctx());
        let from = dragged.as_ref().and_then(|dragged| {
            let mut entries = list.entries.iter();
            entries.position(|entry| entry.media == dragged.0)
        });
        // A gap next to the dragged row is where it is already.
        let mut drop = |gap: usize| {
            if let Some(from) = from.filter(|&from| gap != from && gap != from + 1) {
                edit = Some(QueueEdit::Move {
                    media: list.entries[from].media,
                    before: list.entries.get(gap).map(|entry| entry.media),
                });
            }
        };
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt("queue-body").max_rect(rows));
        child.set_clip_rect(rows.intersect(ui.clip_rect()));
        child.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let opened = egui::Id::new((
            self.decoder.request_id(),
            index.map(|index| list.entries[index].media),
        ));
        let grid = (self.shell.page == Page::Stage)
            .then(|| super::PaneRows::new(rows, CELL, list.entries.len()));
        let scroll = queue_scroll(&child, opened, index, rows.height(), grid);
        let mut remove = None;
        let output = scroll.show_viewport(&mut child, |ui, viewport| {
            if from.is_some() {
                table::scroll_at_edges(ui);
            }
            let range = match grid {
                Some(grid) => grid.visible(ui, viewport),
                None => library_grid::visible_files(ui, viewport, list.entries.len()),
            };
            for (slot, index) in range.enumerate() {
                let entry = &list.entries[index];
                let height = grid.map_or(CELL, |grid| grid.height(ui, slot));
                let (rect, response) =
                    ui.allocate_exact_size(vec2(rows.width(), height), Sense::click_and_drag());
                let playing = current == Some(entry.id);
                let over = from.is_none() && ui.rect_contains_pointer(rect);
                let fill = if from == Some(index) {
                    theme::ACCENT_SOFT
                } else if playing {
                    theme::PRESSED
                } else if over {
                    theme::HOVER
                } else {
                    theme::SIDE
                };
                ui.painter().rect_filled(rect, 0., fill);
                let bottom = rect.bottom();
                hline(
                    ui.painter(),
                    rect.left(),
                    rect.right(),
                    bottom,
                    theme::RULE_SOFT,
                );
                self.queue_row(ui, rect, &response, entry);
                let number = rect.with_max_x(rect.left() + TEXT - 4.);
                if over {
                    if take_out(ui, number, response.id) {
                        remove = Some(entry.media);
                    }
                } else if playing {
                    // Its bars end where the numbers do.
                    let bars = rect.with_max_x(rect.left() + NUMBER + 11.5);
                    pages::paint_level(ui.painter(), bars);
                } else {
                    let ink = if self.checkpoint.queued.contains(&entry.media) {
                        theme::ACCENT_TEXT
                    } else {
                        theme::LABEL
                    };
                    ui.painter().text(
                        pos2(rect.left() + NUMBER, rect.center().y),
                        Align2::RIGHT_CENTER,
                        (index + 1).to_string(),
                        FontId::monospace(11.),
                        ink,
                    );
                }
                if queue_double_click(&response, list.summary.id, entry.media) {
                    jump = Some(entry.clone());
                }
                if response.drag_started() {
                    response.dnd_set_drag_payload(Dragged(entry.media));
                }
                if from.is_some()
                    && let Some(pointer) = ui.input(|input| input.pointer.hover_pos())
                    && response.contains_pointer()
                {
                    let below = pointer.y > rect.center().y;
                    let y = if below { rect.bottom() } else { rect.top() };
                    let line = [pos2(rect.left(), y), pos2(rect.right(), y)];
                    ui.painter()
                        .line_segment(line, Stroke::new(2., theme::ACCENT));
                    if response.dnd_release_payload::<Dragged>().is_some() {
                        drop(index + usize::from(below));
                    }
                }
                menu::context(&response, |ui| {
                    if menu::item(ui, &tr::playlist_play()).clicked() {
                        jump = Some(entry.clone());
                        ui.close();
                    }
                    // Even the adjacent song needs a manual place to take
                    // priority over shuffle and survive a change of list.
                    let already_next = current
                        .and_then(|id| list.positions.get(&id))
                        .is_some_and(|at| at + 1 == index)
                        && self.checkpoint.queued.contains(&entry.media);
                    if menu::item_enabled(ui, &tr::queue_play_next(), !playing && !already_next)
                        .clicked()
                    {
                        actions.push(playlist_ui::Action::PlayNext(vec![entry.media]));
                        ui.close();
                    }
                    if menu::item(ui, &tr::queue_remove()).clicked() {
                        remove = Some(entry.media);
                        ui.close();
                    }
                    menu::rule(ui);
                    menu::sub(ui, &tr::library_add_to_playlist(), |ui| {
                        actions.extend(files::destinations(
                            ui,
                            &self.library.summaries,
                            None,
                            false,
                            || vec![entry.media],
                        ));
                    });
                    if menu::item(ui, &tr::playlist_open_folder()).clicked() {
                        let path = entry.source.path().to_owned();
                        actions.push(playlist_ui::Action::OpenContainingFolder(path));
                        ui.close();
                    }
                    if menu::item(ui, &tr::library_copy_path()).clicked() {
                        let path = entry.source.path().to_string_lossy();
                        ui.ctx().copy_text(path.into_owned());
                        ui.close();
                    }
                });
            }
        });
        if from.is_some() {
            child.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            // Below the last row is the end of the queue.
            let end = output.inner_rect.top() + output.content_size.y - output.state.offset.y;
            let free = rows.with_min_y(end.max(rows.top()));
            let free = child.interact(free, child.id().with("queue-end"), Sense::hover());
            if free.dnd_release_payload::<Dragged>().is_some() {
                drop(list.entries.len());
            }
        }
        if let Some(edit) = remove.map(QueueEdit::Remove).or(edit) {
            self.library.mutate(Mutation::Queue(edit));
        }
        for action in actions {
            self.handle_playlist_action(action);
        }
        if let Some(entry) = jump {
            self.activate_entry(list.summary.id, entry, true, false);
        }
    }

    /// Title over file name, and codec over duration: what tells two versions
    /// of one song apart is on the row, not only in its tooltip.
    fn queue_row(&self, ui: &egui::Ui, rect: Rect, response: &egui::Response, entry: &Entry) {
        let painter = ui.painter();
        let probed = self.library.media_info.get(&entry.media);
        let info = probed.or(entry.info.as_ref()).cloned().unwrap_or_default();
        let song = self.library.catalog.track(entry.media);
        let text_area = Rect::from_center_size(rect.center(), vec2(rect.width(), CELL));
        let [first, second] = library_grid::lines(text_area);
        let format = info.format.as_ref();
        let small = FontId::proportional(11.);
        // One column for all rows, as wide as the longest codec.
        let widest = painter.layout_no_wrap("E-AC-3 JOC".into(), small.clone(), theme::LABEL);
        let end = rect.right() - RIGHT;
        painter.text(
            pos2(end, first.center().y),
            Align2::RIGHT_CENTER,
            format.map(codec_label).unwrap_or_default(),
            small,
            theme::TEXT_SECONDARY,
        );
        let duration = format.and_then(|format| format.duration_ms);
        painter.text(
            pos2(end, second.center().y),
            Align2::RIGHT_CENTER,
            duration.map(playlist_ui::clock).unwrap_or_default(),
            FontId::monospace(11.),
            theme::LABEL,
        );
        let left = rect.left() + TEXT;
        let right = end - widest.size().x - 12.;
        let playing = self
            .cursor
            .as_ref()
            .is_some_and(|cursor| cursor.attached && cursor.entry.id == entry.id);
        let ink = if self.library.file_missing(entry) {
            theme::WARNING
        } else if playing {
            theme::ACCENT_TEXT
        } else {
            theme::TEXT
        };
        let title = track_title(song, &info, entry.source.path());
        let line = first.with_min_x(left).with_max_x(right);
        cell(painter, response, line, &title, ink);
        library_grid::filename(
            painter,
            response,
            second.with_min_x(left - 10.).with_max_x(right + 10.),
            entry.source.path(),
            &self.library.catalog,
            song,
        );
    }

    /// The queue is the list playback follows: open it on the playlists page.
    pub(super) fn show_queue(&mut self) {
        // The demo parks the cursor, but the queue still shows the watched
        // list. Fall back to the cursor while a new snapshot is in flight.
        if let Some(list) = self
            .library
            .playing
            .as_ref()
            .map(|list| list.summary.id)
            .or_else(|| self.cursor.as_ref().and_then(|c| c.playlist))
        {
            self.switch_playlist(list);
        }
        self.shell.queue_open = false;
        self.shell.open(Page::Playlists);
    }
}

/// A line cut to its place. The rest of it is the tooltip.
fn cell(painter: &egui::Painter, row: &egui::Response, place: Rect, value: &str, ink: Color32) {
    let font = egui::TextFormat::simple(FontId::proportional(12.5), ink);
    let mut job = egui::text::LayoutJob::single_section(value.to_owned(), font);
    job.wrap = egui::text::TextWrapping::truncate_at_width(place.width().max(0.));
    let galley = painter.layout_job(job);
    table::cell_tooltip(row, place, &galley);
    let place = Align2::LEFT_CENTER.anchor_size(place.left_center(), galley.size());
    painter.galley(place.min, galley, ink);
}

/// The way out of the queue, in the place of the row's number while the
/// pointer is on the row.
fn take_out(ui: &egui::Ui, place: Rect, row: egui::Id) -> bool {
    let response = ui.interact(place, row.with("remove"), Sense::click());
    let label = tr::queue_remove();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    let ink = if response.hovered() {
        theme::ACCENT_TEXT
    } else {
        theme::LABEL
    };
    let centre = pos2(place.left() + NUMBER - 7., place.center().y);
    paint_icon(ui.painter(), centre, Icon::Close, ink);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
        .clicked()
}

/// What an empty queue says: how songs get there.
fn empty(ui: &egui::Ui, place: Rect) {
    let painter = ui.painter_at(place);
    let mut hint = egui::text::LayoutJob::simple(
        tr::queue_empty_hint(),
        FontId::proportional(11.5),
        theme::LABEL,
        place.width() - 40.,
    );
    hint.halign = egui::Align::Center;
    let hint = painter.layout_job(hint);
    let top = place.center() - vec2(0., hint.size().y / 2.);
    painter.text(
        top - vec2(0., 14.),
        Align2::CENTER_CENTER,
        tr::queue_empty(),
        FontId::proportional(13.),
        theme::TEXT,
    );
    painter.galley(top + vec2(0., 8.), hint, theme::LABEL);
}

/// Follow track changes, but leave manual scrolling alone between them, also
/// when an edit moves the current song or copies its list. The rows stay on
/// their lines, with as many above the current one as below it at most.
fn queue_scroll(
    ui: &egui::Ui,
    opened: egui::Id,
    index: Option<usize>,
    height: f32,
    grid: Option<super::PaneRows>,
) -> egui::ScrollArea {
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt("queue-rows")
        .auto_shrink([false, false]);
    let anchor = ui.make_persistent_id("queue-anchor");
    let changed = ui.data_mut(|d| {
        let previous = d.get_temp::<egui::Id>(anchor);
        d.insert_temp(anchor, opened);
        previous != Some(opened)
    });
    if changed && let Some(index) = index {
        let top = grid.map_or_else(
            || {
                let above = ((height / CELL - 1.) / 2.).max(0.).floor() * CELL;
                library_grid::file_top(index) - above
            },
            |grid| grid.offset(index),
        );
        scroll = scroll.vertical_scroll_offset(top.max(0.));
    }
    scroll
}

/// egui can count the queue button and the two immediately following row
/// clicks as a triple click. Require the last pair to hit the same entry,
/// and consume the pair so a third click cannot restart playback.
fn queue_double_click(response: &egui::Response, list: PlaylistId, media: MediaId) -> bool {
    if !response.clicked() {
        return false;
    }
    let now = response.ctx.input(|i| i.time);
    let delay = response
        .ctx
        .options(|o| o.input_options.max_double_click_delay);
    let key = egui::Id::new("queue-last-click");
    let row = egui::Id::new((list, media));
    let multiple = response.double_clicked() || response.triple_clicked();
    response.ctx.data_mut(|d| {
        if multiple
            && d.get_temp::<(egui::Id, f64)>(key)
                .is_some_and(|(id, at)| id == row && now - at < delay)
        {
            d.remove::<(egui::Id, f64)>(key);
            true
        } else {
            d.insert_temp(key, (row, now));
            false
        }
    })
}
