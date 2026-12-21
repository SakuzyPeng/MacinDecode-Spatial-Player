//! Edit info: one song's or one album's metadata, saved as the user's edits
//! in the library and never written into the audio files
//! (`library::overrides`, `docs/PLAYLISTS.md`).
//!
//! Only the fields the user changed are sent, so a value the catalog merely
//! guessed (a folder name, a majority) is not turned into one the user chose.
//! A field cleared to nothing reverts to the file's own value.
use super::pages::button;
use super::shell::TOP_BAND;
use super::{egui, theme, tr};
use crate::library::Mutation;
use crate::library::catalog::{Catalog, Song};
use crate::library::overrides::TrackMetadataPatch;
use crate::ui_kit::table;
use egui::{Align2, FontId, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

const WIDTH: f32 = 520.0;
const LABEL_WIDTH: f32 = 150.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Field {
    Title,
    Artist,
    Album,
    AlbumArtist,
    Genre,
    Year,
    Disc,
    Track,
}

impl Field {
    fn label(self) -> String {
        match self {
            Self::Title => tr::library_column_title(),
            Self::Artist => tr::library_column_artist(),
            Self::Album => tr::library_column_album(),
            Self::AlbumArtist => tr::edit_album_artist(),
            Self::Genre => tr::library_column_genre(),
            Self::Year => tr::library_column_year(),
            Self::Disc => tr::edit_disc(),
            Self::Track => tr::edit_track(),
        }
    }
    fn numeric(self) -> bool {
        matches!(self, Self::Year | Self::Disc | Self::Track)
    }
}

struct Entry {
    field: Field,
    initial: String,
    value: String,
    // Reset egui's persistent cursor and undo history when this field opens.
    reset: bool,
}

/// The open dialog.
pub(super) struct EditDialog {
    album: bool,
    // An inferred artist is a hint so entering that exact name is an edit.
    artist_hint: Option<String>,
    /// What the edit is written under: every version of every song.
    content_ids: Vec<String>,
    /// Songs that cannot be edited yet: the scanner has not read them whole.
    unidentified: usize,
    /// Any of them already carries an edit, so there is something to revert.
    edited: bool,
    entries: Vec<Entry>,
    invalid: bool,
}

/// What the dialog asks for when it closes.
pub(super) enum Outcome {
    Open,
    Cancel,
    Save(Mutation),
}

fn number(value: Option<u16>) -> String {
    value.map(|v| v.to_string()).unwrap_or_default()
}

impl EditDialog {
    pub fn song(catalog: &Catalog, index: usize) -> Self {
        let song = &catalog.songs[index];
        let album = &catalog.albums[song.album];
        let values = [
            (Field::Title, song.title.clone()),
            (
                Field::Artist,
                song.artist.named().unwrap_or_default().to_owned(),
            ),
            (
                Field::Album,
                album.title.named().unwrap_or_default().to_owned(),
            ),
            (
                Field::AlbumArtist,
                song.album_artist.clone().unwrap_or_default(),
            ),
            (Field::Genre, song.genre.clone().unwrap_or_default()),
            (Field::Year, number(song.year)),
            (Field::Disc, number(song.disc)),
            (Field::Track, number(song.track)),
        ];
        Self::new(false, &[song], values.into(), album.artist.named())
    }

    pub fn album(catalog: &Catalog, index: usize) -> Self {
        let album = &catalog.albums[index];
        let songs: Vec<&Song> = album.songs.iter().map(|&s| &catalog.songs[s]).collect();
        let values = [
            (
                Field::Album,
                album.title.named().unwrap_or_default().to_owned(),
            ),
            (
                Field::AlbumArtist,
                if songs.iter().any(|s| s.album_artist.is_some()) {
                    album.artist.named().unwrap_or_default().to_owned()
                } else {
                    String::new()
                },
            ),
            (Field::Genre, album.genre.clone().unwrap_or_default()),
            (Field::Year, number(album.year)),
        ];
        Self::new(true, &songs, values.into(), album.artist.named())
    }

    fn new(
        album: bool,
        songs: &[&Song],
        values: Vec<(Field, String)>,
        artist: Option<&str>,
    ) -> Self {
        Self {
            album,
            artist_hint: artist.map(str::to_owned),
            content_ids: songs
                .iter()
                .filter(|s| s.identified())
                .flat_map(|s| s.content_ids().map(str::to_owned))
                .collect(),
            unidentified: songs.iter().filter(|s| !s.identified()).count(),
            edited: songs.iter().any(|s| s.identified() && s.edited),
            entries: values
                .into_iter()
                .map(|(field, value)| Entry {
                    field,
                    reset: true,
                    initial: value.clone(),
                    value,
                })
                .collect(),
            invalid: false,
        }
    }

    /// The fields the user changed. `None` when a number does not parse.
    fn patch(&self) -> Option<TrackMetadataPatch> {
        let mut patch = TrackMetadataPatch::default();
        for entry in &self.entries {
            let value = entry.value.trim();
            if value == entry.initial.trim() {
                continue;
            }
            if entry.field.numeric() {
                let number = if value.is_empty() {
                    None
                } else {
                    Some(value.parse::<u16>().ok().filter(|&n| n > 0)?)
                };
                match entry.field {
                    Field::Year => patch.year = Some(number),
                    Field::Disc => patch.disc = Some(number),
                    _ => patch.track = Some(number),
                }
            } else {
                let text = Some(value.to_owned());
                match entry.field {
                    Field::Title => patch.title = text,
                    Field::Artist => patch.artist = text,
                    Field::Album => patch.album = text,
                    Field::AlbumArtist => patch.album_artist = text,
                    _ => patch.genre = text,
                }
            }
        }
        Some(patch)
    }

    #[cfg(test)]
    pub fn set(&mut self, label: &str, value: &str) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.field.label() == label) {
            value.clone_into(&mut entry.value);
        }
    }

    /// Draw the dialog over the window.
    #[allow(
        clippy::too_many_lines,
        reason = "the dialog's bands are laid out top to bottom in one place"
    )]
    pub fn show(&mut self, ctx: &egui::Context) -> Outcome {
        let mut outcome = Outcome::Open;
        let rows = self.entries.len();
        let height = TOP_BAND + 28.0 + table::top(rows) + TOP_BAND;
        let modal = egui::Modal::new(egui::Id::new("edit-info"))
            .frame(
                egui::Frame::NONE
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::RULE)),
            )
            .show(ctx, |ui| {
                let (area, _) = ui.allocate_exact_size(vec2(WIDTH, height), Sense::hover());
                let painter = ui.painter().clone();
                let rule = |y: f32, colour| {
                    painter.line_segment(
                        [pos2(area.left(), y - 0.5), pos2(area.right(), y - 0.5)],
                        Stroke::new(1.0, colour),
                    );
                };
                // Title band.
                let band = Rect::from_min_size(area.min, vec2(WIDTH, TOP_BAND));
                painter.text(
                    pos2(band.left() + 20.0, band.center().y),
                    Align2::LEFT_CENTER,
                    if self.album {
                        tr::edit_album_title()
                    } else {
                        tr::edit_song_title()
                    },
                    FontId::proportional(16.0),
                    theme::TEXT,
                );
                rule(band.bottom(), theme::RULE);
                // What saving does, or why it cannot.
                let note = if self.content_ids.is_empty() {
                    (tr::edit_unidentified(), theme::WARNING)
                } else if self.invalid {
                    (tr::edit_invalid_number(), theme::WARNING)
                } else if self.unidentified > 0 {
                    (
                        tr::edit_partly_unidentified(self.unidentified),
                        theme::LABEL,
                    )
                } else {
                    (tr::edit_note(), theme::LABEL)
                };
                let note_rect =
                    Rect::from_min_size(pos2(area.left(), band.bottom()), vec2(WIDTH, 28.0));
                painter.rect_filled(note_rect, 0.0, theme::SIDE);
                super::shell::text(
                    &painter,
                    pos2(note_rect.left() + 20.0, note_rect.center().y),
                    WIDTH - 40.0,
                    &note.0,
                    FontId::proportional(11.0),
                    note.1,
                );
                rule(note_rect.bottom(), theme::RULE_SOFT);
                let enabled = !self.content_ids.is_empty();
                // One ruled row per field: the label cell, then the field.
                let mut top = note_rect.bottom();
                for (i, entry) in self.entries.iter_mut().enumerate() {
                    let row =
                        Rect::from_min_size(pos2(area.left(), top), vec2(WIDTH, table::height(i)));
                    let label = Rect::from_min_size(row.min, vec2(LABEL_WIDTH, row.height()));
                    painter.rect_filled(label, 0.0, theme::SIDE);
                    painter.text(
                        pos2(label.left() + 20.0, label.center().y),
                        Align2::LEFT_CENTER,
                        entry.field.label(),
                        FontId::proportional(12.0),
                        theme::LABEL,
                    );
                    painter.line_segment(
                        [
                            pos2(label.right() + 0.5, row.top()),
                            pos2(label.right() + 0.5, row.bottom()),
                        ],
                        Stroke::new(1.0, theme::RULE_SOFT),
                    );
                    let field = Rect::from_min_max(
                        pos2(label.right() + 12.0, row.top() + 6.0),
                        pos2(row.right() - 12.0, row.bottom() - 6.0),
                    );
                    let changed = entry.value.trim() != entry.initial.trim();
                    let id = ui.id().with(("edit-field", entry.field));
                    if std::mem::take(&mut entry.reset) {
                        egui::TextEdit::store_state(
                            ctx,
                            id,
                            egui::text_edit::TextEditState::default(),
                        );
                    }
                    let hint = if entry.field == Field::AlbumArtist
                        && entry.initial.is_empty()
                        && let Some(artist) = self.artist_hint.as_deref()
                    {
                        tr::edit_inferred_artist(artist)
                    } else {
                        tr::edit_file_value()
                    };
                    ui.put(
                        field,
                        egui::TextEdit::singleline(&mut entry.value)
                            .id(id)
                            .interactive(enabled)
                            .hint_text(hint)
                            .text_color(if changed {
                                theme::ACCENT_TEXT
                            } else {
                                theme::TEXT
                            })
                            .vertical_align(egui::Align::Center),
                    );
                    rule(row.bottom(), theme::RULE_SOFT);
                    top = row.bottom();
                }
                // Actions: revert all on the left, cancel and save on the right.
                let actions = Rect::from_min_max(pos2(area.left(), top), area.max);
                rule(actions.top() + 1.0, theme::RULE);
                let y = actions.center().y - 15.0;
                let width = |label: &str| {
                    painter
                        .layout_no_wrap(label.to_owned(), FontId::proportional(12.0), theme::TEXT)
                        .size()
                        .x
                        + 24.0
                };
                let revert = tr::edit_revert_all();
                if button(
                    ui,
                    Rect::from_min_size(pos2(actions.left() + 20.0, y), vec2(width(&revert), 30.0)),
                    &revert,
                    false,
                    enabled && self.edited,
                )
                .clicked()
                {
                    outcome = Outcome::Save(Mutation::RevertMetadata(self.content_ids.clone()));
                }
                let save = tr::edit_save();
                let save_rect = Rect::from_min_size(
                    pos2(actions.right() - 20.0 - width(&save).max(80.0), y),
                    vec2(width(&save).max(80.0), 30.0),
                );
                let patch = self.patch();
                self.invalid = patch.is_none();
                let has_changes = patch.as_ref().is_some_and(|p| !p.is_empty());
                if button(ui, save_rect, &save, true, enabled && has_changes).clicked()
                    && let Some(patch) = patch
                {
                    outcome = Outcome::Save(Mutation::EditMetadata {
                        content_ids: self.content_ids.clone(),
                        patch,
                    });
                }
                let cancel = tr::edit_cancel();
                let cancel_rect = Rect::from_min_size(
                    pos2(save_rect.left() - 8.0 - width(&cancel), y),
                    vec2(width(&cancel), 30.0),
                );
                if button(ui, cancel_rect, &cancel, false, true).clicked() {
                    outcome = Outcome::Cancel;
                }
                ui.painter().rect_stroke(
                    area,
                    0.0,
                    Stroke::new(1.0, theme::RULE),
                    StrokeKind::Inside,
                );
            });
        if matches!(outcome, Outcome::Open) && modal.should_close() {
            outcome = Outcome::Cancel;
        }
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dialog(values: &[(Field, &str)]) -> EditDialog {
        EditDialog {
            album: false,
            artist_hint: None,
            content_ids: vec!["c1-a".into()],
            unidentified: 0,
            edited: false,
            entries: values
                .iter()
                .map(|&(field, value)| Entry {
                    field,
                    reset: true,
                    initial: value.to_owned(),
                    value: value.to_owned(),
                })
                .collect(),
            invalid: false,
        }
    }

    #[test]
    fn only_changed_fields_are_sent_and_a_cleared_one_reverts() {
        let mut d = dialog(&[
            (Field::Title, "Song"),
            (Field::Artist, "Folder Guess"),
            (Field::Track, "3"),
            (Field::Year, "1999"),
        ]);
        assert_eq!(d.patch(), Some(TrackMetadataPatch::default()));
        d.entries[0].value = "Better".into();
        d.entries[2].value = String::new();
        let patch = d.patch().expect("parses");
        assert_eq!(patch.title.as_deref(), Some("Better"));
        // Untouched: the guessed artist is not turned into the user's choice.
        assert_eq!(patch.artist, None);
        assert_eq!(patch.track, Some(None));
        assert_eq!(patch.year, None);
        d.entries[1].value = "  ".into();
        assert_eq!(d.patch().expect("parses").artist.as_deref(), Some(""));
    }

    #[test]
    fn a_number_that_does_not_parse_blocks_saving() {
        let mut d = dialog(&[(Field::Year, "")]);
        d.entries[0].value = "19x9".into();
        assert_eq!(d.patch(), None);
        d.entries[0].value = "0".into();
        assert_eq!(d.patch(), None);
        d.entries[0].value = "2001".into();
        assert_eq!(d.patch().expect("parses").year, Some(Some(2001)));
    }

    use crate::library::{
        MediaInfo,
        catalog::{Row, build_with},
        overrides::{Favourites, Overrides, TrackOverride},
    };
    use crate::media::{
        MediaCodec,
        format::{Container, Format},
        tags::Tags,
    };
    use crate::playlist::MediaId;
    use std::sync::Arc;

    fn make_row(i: i64, song: &str, id: Option<&str>) -> Row {
        Row {
            media: MediaId(i),
            path: format!("/music/a/{i}.m4a").into(),
            root: None,
            unavailable: false,
            stamp: None,
            content_id: id.map(String::from),
            info: Arc::new(MediaInfo {
                tags: Tags {
                    title: Some(song.into()),
                    artist: Some("Artist".into()),
                    album: Some("Live".into()),
                    year: Some(2020),
                    genre: Some("Electronic".into()),
                    ..Default::default()
                },
                format: Some(Format::new(MediaCodec::Ac4, Container::Mp4)),
                cover: None,
            }),
        }
    }

    fn value(dialog: &EditDialog, f: Field) -> String {
        dialog
            .entries
            .iter()
            .find(|e| e.field == f)
            .unwrap()
            .value
            .clone()
    }

    #[test]
    fn song_year_and_genre_round_trip_independently_of_the_album() {
        let rows = [make_row(1, "One", Some("a")), make_row(2, "Two", Some("b"))];
        let before = build_with(&rows, &[], &Overrides::new(), &Favourites::default());
        let mut d = EditDialog::song(&before, 1);
        d.set(&tr::library_column_year(), "1999");
        d.set(&tr::library_column_genre(), "Jazz");
        let patch = d.patch().unwrap();
        let edits: Overrides = d
            .content_ids
            .into_iter()
            .map(|id| (id, TrackOverride::default().merged(&patch)))
            .collect();
        assert_eq!(edits["b"].year, Some(1999));
        let after = build_with(&rows, &[], &edits, &Favourites::default());
        assert!(after.songs[1].edited);
        let d = EditDialog::song(&after, 1);
        assert_eq!(
            (value(&d, Field::Year), value(&d, Field::Genre)),
            ("1999".into(), "Jazz".into())
        );
    }

    #[test]
    fn edits_skip_the_whole_song_until_every_version_is_identified() {
        let mut rows = [
            make_row(1, "One", Some("a")),
            make_row(2, "One", None),
            make_row(3, "Two", Some("c")),
        ];
        let mut edits = Overrides::new();
        edits.insert(
            "a".to_owned(),
            TrackOverride {
                year: Some(1999),
                ..Default::default()
            },
        );
        let before = build_with(&rows, &[], &edits, &Favourites::default());
        assert_eq!(before.songs[0].versions.len(), 2);
        assert!(!before.songs[0].identified());
        let single = EditDialog::song(&before, 0);
        assert!(single.content_ids.is_empty());
        let album = EditDialog::album(&before, 0);
        assert_eq!(album.content_ids, ["c"]);
        assert_eq!(album.unidentified, 1);
        assert!(!album.edited, "revert must also skip the incomplete song");

        rows[1].content_id = Some("b".into());
        let ready = build_with(&rows, &[], &edits, &Favourites::default());
        let mut d = EditDialog::song(&ready, 0);
        assert_eq!(d.content_ids, ["a", "b"]);
        d.set(&tr::library_column_title(), "Updated");
        let patch = d.patch().unwrap();
        for id in d.content_ids {
            let entry = edits.entry(id).or_default();
            *entry = std::mem::take(entry).merged(&patch);
        }
        let after = build_with(&rows, &[], &edits, &Favourites::default());
        assert_eq!(after.songs.len(), 2);
        assert_eq!(after.songs[0].title, "Updated");
        assert_eq!(after.songs[0].versions.len(), 2);
    }

    #[test]
    fn retyping_an_inferred_album_artist_joins_folders() {
        let mut rows = [make_row(1, "One", Some("a")), make_row(2, "Two", Some("b"))];
        Arc::make_mut(&mut rows[1].info).tags.artist = Some("Artist (other spelling)".into());
        rows[1].path = "/music/b/2.m4a".into();
        let before = build_with(&rows, &[], &Overrides::new(), &Favourites::default());
        assert_eq!(before.albums.len(), 2);
        let mut edits = Overrides::new();
        for i in 0..2 {
            let mut d = EditDialog::album(&before, i);
            assert!(d.patch().unwrap().is_empty());
            assert_eq!(value(&d, Field::AlbumArtist), "");
            assert_eq!(d.artist_hint.as_deref(), before.albums[i].artist.named());
            // No album-artist tag on either side. Confirm the same artist on both.
            d.set(&tr::edit_album_artist(), "Artist");
            let patch = d.patch().unwrap();
            assert_eq!(patch.album_artist.as_deref(), Some("Artist"));
            for id in d.content_ids {
                edits.insert(id, TrackOverride::default().merged(&patch));
            }
        }
        let after = build_with(&rows, &[], &edits, &Favourites::default());
        assert_eq!(after.albums.len(), 1, "{edits:?}");
    }
}
