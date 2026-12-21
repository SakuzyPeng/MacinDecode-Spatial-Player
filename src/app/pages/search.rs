//! Live search results are scoped to one immutable catalog. A hit may
//! belong to an alternate file of a song, so keep the edition with the hit.
use super::{
    Align2, Arc, CELL, Catalog, CodecFilter, Color32, FontId, Icon, MediaCodec, Page, Picks,
    PlayerApp, Rect, Request, Sense, SongOrder, Tracks, Version, band_summary, button, cell_text,
    clock, codec_label, codec_name, egui, hline, inset, layout_text, paint_icon, play_tools, pos2,
    text, theme, top_band, tr, vec2, vline,
};
use crate::app::settings_rows as rows;

#[derive(Default)]
pub(super) struct Results {
    key: String,
    pub query: String,
    songs: Vec<usize>,
    pub editions: Vec<usize>,
    albums: Vec<usize>,
    artist: Option<String>,
    duration: u64,
}

fn has(value: Option<&str>, query: &str) -> bool {
    value.is_some_and(|s| s.to_lowercase().contains(query))
}

fn version_hit(version: &Version, query: &str) -> bool {
    let format = &version.format;
    version.title.to_lowercase().contains(query)
        || version
            .files()
            .any(|file| file.path.to_string_lossy().to_lowercase().contains(query))
        || format
            .data_rate_kbps
            .is_some_and(|rate| format!("{rate} kb/s").contains(query))
        || codec_label(format).to_lowercase().contains(query)
        || layout_text(format).to_lowercase().contains(query)
        || has(format.layout.as_deref(), query)
        || (format.joc && "dolby atmos".contains(query))
}

impl Results {
    pub(super) fn build(
        catalog: &Catalog,
        query: String,
        filter: CodecFilter,
        preferred: Option<MediaCodec>,
        order: SongOrder,
        descending: bool,
    ) -> Self {
        let mut found = Self {
            editions: vec![0; catalog.songs.len()],
            ..Self::default()
        };
        for (a, album) in catalog.albums.iter().enumerate() {
            let album_hit = has(album.title.named(), &query) || has(album.artist.named(), &query);
            let mut related = false;
            for &i in &album.songs {
                let song = &catalog.songs[i];
                let by_artist = has(song.artist.named(), &query);
                let shared = album_hit || by_artist || song.title.to_lowercase().contains(&query);
                let Some((index, version)) = song
                    .versions
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| {
                        filter.codec().is_none_or(|codec| v.format.codec == codec)
                            && (shared || version_hit(v, &query))
                    })
                    .min_by_key(|(_, v)| (v.file.unavailable, Some(v.format.codec) != preferred))
                else {
                    continue;
                };
                found.editions[i] = index;
                found.songs.push(i);
                found.duration += version.format.duration_ms.unwrap_or_default();
                related |= album_hit
                    || by_artist
                    || codec_name(version.format.codec)
                        .to_lowercase()
                        .contains(&query);
                if by_artist && found.artist.is_none() {
                    found.artist = song.artist.named().map(str::to_owned);
                }
            }
            if related {
                found.albums.push(a);
            }
        }
        order.arrange(catalog, &mut found.songs, descending);
        if found.artist.is_none() {
            found.artist = found
                .albums
                .iter()
                .find_map(|&a| catalog.albums[a].artist.named().map(str::to_owned));
        }
        found.query = query;
        found
    }
}

/// Rebuild the highlighted spans in original byte coordinates. Lowercasing
/// can change UTF-8 length, e.g. a capital dotted I.
fn spans(value: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    let lower = value.to_lowercase();
    if query.is_empty() || !lower.contains(query) {
        return vec![];
    }
    let mut source = Vec::with_capacity(lower.len() + 1);
    for (i, c) in value.char_indices() {
        for mapped in c.to_lowercase() {
            source.extend(std::iter::repeat_n(i, mapped.len_utf8()));
        }
    }
    source.push(value.len());
    let mut ranges = Vec::new();
    for (i, matched) in lower.match_indices(query) {
        let start = source[i];
        let end = i + matched.len();
        let last = source[end - 1];
        let next = source[end..]
            .iter()
            .copied()
            .find(|&pos| pos > last)
            .unwrap_or(value.len());
        if ranges
            .last()
            .is_none_or(|r: &std::ops::Range<usize>| r.end <= start)
        {
            ranges.push(start..next);
        }
    }
    ranges
}

pub(super) fn cell(painter: &egui::Painter, rect: Rect, value: &str, ink: Color32, query: &str) {
    let hits = if query.is_empty() {
        Vec::new()
    } else {
        spans(value, query)
    };
    if hits.is_empty() {
        cell_text(painter, rect, false, false, value, ink, false);
        return;
    }
    let normal = egui::TextFormat::simple(FontId::proportional(12.), ink);
    let emphasis = egui::TextFormat {
        background: theme::ACCENT_SOFT,
        color: theme::ACCENT_TEXT,
        ..normal.clone()
    };
    let mut job = egui::text::LayoutJob::default();
    let mut pos = 0;
    for r in hits {
        job.append(&value[pos..r.start], 0., normal.clone());
        pos = r.end;
        job.append(&value[r], 0., emphasis.clone());
    }
    job.append(&value[pos..], 0., normal);
    job.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - 18.).max(1.));
    let g = painter.layout_job(job);
    painter.galley(
        pos2(rect.left() + 10., rect.center().y - g.size().y / 2.),
        g,
        ink,
    );
}

impl PlayerApp {
    pub(super) fn search_page(
        &mut self,
        ui: &mut egui::Ui,
        area: Rect,
        catalog: &Arc<Catalog>,
        requests: &mut Vec<Request>,
    ) {
        let (band, body) = top_band(ui, area, &tr::nav_search());
        let tracks = Tracks::new(band);
        let [codec, random, play] = tracks.tail(band);
        let state = &mut self.shell.pages;
        let field = inset(tracks.controls(band));
        ui.painter().rect(
            field,
            0.,
            theme::SURFACE,
            egui::Stroke::new(1., theme::RULE),
            egui::StrokeKind::Inside,
        );
        paint_icon(
            ui.painter(),
            pos2(field.left() + 16., field.center().y),
            Icon::Search,
            theme::LABEL,
        );
        let inner = field.shrink2(vec2(29., 1.));
        let mut input = rows::child(ui, inner);
        let response = input.put(
            inner,
            egui::TextEdit::singleline(&mut state.query)
                .id_salt("library-search")
                .frame(egui::Frame::NONE)
                .hint_text(tr::library_search_hint())
                .vertical_align(egui::Align::Center),
        );
        if std::mem::take(&mut state.focus_search) || ui.ctx().memory(|m| m.focused().is_none()) {
            response.request_focus();
        }
        if !state.query.is_empty() {
            let clear = ui.interact(
                field.with_min_x(field.right() - 28.),
                ui.id().with("clear-library-search"),
                Sense::click(),
            );
            clear.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr::common_clear())
            });
            paint_icon(
                ui.painter(),
                clear.rect.center(),
                Icon::Close,
                if clear.hovered() {
                    theme::ACCENT_TEXT
                } else {
                    theme::LABEL
                },
            );
            if clear.on_hover_text(tr::common_clear()).clicked() {
                state.query.clear();
                state.search_codec = CodecFilter::All;
                response.request_focus();
            }
        }
        let label = state
            .search_codec
            .codec()
            .map_or_else(tr::library_all_codecs, |v| codec_name(v).to_owned());
        let filter = rows::menu(ui, inset(codec), "search-codec", &label, true);
        egui::Popup::menu(&filter).show(|ui| {
            for format in [
                None,
                Some(MediaCodec::Ac4),
                Some(MediaCodec::Eac3),
                Some(MediaCodec::Apac),
            ] {
                let key = format.map_or(CodecFilter::All, CodecFilter::Codec);
                let name = format.map_or_else(tr::library_all_codecs, |v| codec_name(v).to_owned());
                if ui
                    .selectable_value(&mut state.search_codec, key, name)
                    .clicked()
                {
                    ui.close();
                }
            }
        });
        let query = state.query.trim().to_lowercase();
        let key = format!(
            "{:?}/{:?}/{:?}/{:?}/{:?}/{query}",
            state.search_codec,
            state.preferred,
            state.order,
            state.descending,
            crate::i18n::language()
        );
        if state.found.as_ref().is_none_or(|v| v.key != key) {
            let mut results = if query.is_empty() {
                Results::default()
            } else {
                Results::build(
                    catalog,
                    query,
                    state.search_codec,
                    state.preferred,
                    state.order,
                    state.descending,
                )
            };
            results.key = key;
            state.found = Some(Arc::new(results));
            state.versions = None;
            state.song_menu = None;
        }
        let found = Arc::clone(state.found.as_ref().expect("search just resolved"));
        let summary = if found.query.is_empty() {
            tr::library_search_available(catalog.songs.len())
        } else {
            format!(
                "{} · {}",
                tr::library_song_count(found.songs.len()),
                clock(found.duration)
            )
        };
        band_summary(
            ui,
            band.with_max_x(tracks.control_left),
            &tr::nav_search(),
            &summary,
        );
        play_tools(
            ui,
            [random, play],
            &tr::library_play_results(),
            catalog,
            &found.songs,
            Picks {
                preferred: state.preferred,
                found: Some(&found),
            },
            requests,
        );
        if found.songs.is_empty() {
            let prompt = if found.query.is_empty() {
                tr::library_search_empty()
            } else {
                tr::library_search_none(&state.query)
            };
            text_centre(ui, body, &prompt);
            if found.query.is_empty() {
                let mut hints = vec![
                    "Atmos".to_owned(),
                    "AC-4".to_owned(),
                    "E-AC-3".to_owned(),
                    "APAC".to_owned(),
                ];
                hints.extend(
                    catalog
                        .artists
                        .iter()
                        .filter(|a| a.name.chars().count() <= 15)
                        .take(2)
                        .map(|a| a.name.clone()),
                );
                let widths = hints
                    .iter()
                    .map(|v| super::button_width(ui, v))
                    .collect::<Vec<_>>();
                let total = widths.iter().sum::<f32>() + 8. * (hints.len() - 1) as f32;
                let mut x = body.center().x - total / 2.;
                for (name, width) in hints.into_iter().zip(widths) {
                    let r = Rect::from_min_size(pos2(x, body.center().y + 7.), vec2(width, 30.));
                    if button(ui, r, &name, false, true).clicked() {
                        state.query = name;
                        state.focus_search = true;
                    }
                    x += width + 8.;
                }
            } else {
                let r = Rect::from_center_size(body.center() + vec2(0., 22.), vec2(156., 30.));
                if button(ui, r, &tr::library_clear_search(), false, true).clicked() {
                    state.query.clear();
                    state.search_codec = CodecFilter::All;
                    state.focus_search = true;
                }
            }
            return;
        }
        let table = if found.albums.is_empty() {
            body
        } else {
            let strip = body.with_max_y(body.top() + 2. * CELL);
            self.related_releases(ui, strip, tracks, catalog, &found);
            body.with_min_y(strip.bottom())
        };
        self.song_table(ui, table, catalog, &found.songs, true, "search", requests);
    }

    fn related_releases(
        &mut self,
        ui: &mut egui::Ui,
        strip: Rect,
        tracks: Tracks,
        catalog: &Catalog,
        found: &Results,
    ) {
        let cards = if tracks.controls(strip).width() < super::super::shell::CONTROL_WIDTH {
            1
        } else {
            2
        };
        let width = strip.right() - tracks.version;
        let lead = strip.with_max_x(strip.right() - width * cards as f32);
        let artist = found
            .artist
            .as_deref()
            .and_then(|name| catalog.artist(name));
        let response = ui.interact(
            lead,
            ui.id().with("related-artist"),
            if artist.is_some() {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let painter = ui.painter_at(lead);
        painter.rect_filled(
            lead,
            0.,
            if response.hovered() {
                theme::HOVER
            } else {
                theme::SIDE
            },
        );
        let mut x = lead.left() + 16.;
        if let Some(artist) = artist {
            let square = Rect::from_center_size(pos2(x + 38., lead.center().y), vec2(76., 76.));
            self.library_cover(ui.ctx(), &painter, square, &catalog.albums[found.albums[0]]);
            x = square.right() + 14.;
            text(
                &painter,
                pos2(x, lead.center().y - 14.),
                lead.right() - x - 8.,
                &artist.name,
                FontId::proportional(14.),
                theme::TEXT,
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &artist.name)
            });
            if response.clicked() {
                self.shell.pages.artists.choose(artist, None);
                self.shell.push(Page::Artist(artist.name.clone()));
            }
        }
        text(
            &painter,
            pos2(x, lead.center().y + 12.),
            lead.right() - x - 8.,
            &tr::library_related_albums(found.albums.len()),
            FontId::proportional(11.5),
            theme::LABEL,
        );
        vline(
            ui.painter(),
            lead.right(),
            strip.top(),
            strip.bottom(),
            theme::RULE,
        );
        for (i, &index) in found.albums.iter().take(cards).enumerate() {
            let x = lead.right() + i as f32 * width;
            let rect = strip.with_min_x(x).with_max_x(x + width);
            let album = &catalog.albums[index];
            let card = self.release_card(ui, rect, album, false, "search-card");
            if card.clicked() {
                if let Some(owner) = album.artist.named().and_then(|name| catalog.artist(name)) {
                    self.shell.pages.artists.choose(owner, Some(album));
                    self.shell.push(Page::Artist(owner.name.clone()));
                } else {
                    self.shell.push(Page::Album(album.key.clone()));
                }
            }
        }
        hline(
            ui.painter(),
            strip.left(),
            strip.right(),
            strip.bottom(),
            theme::RULE,
        );
    }
}

fn text_centre(ui: &egui::Ui, body: Rect, prompt: &str) {
    let g = ui.painter().layout(
        prompt.to_owned(),
        FontId::proportional(13.),
        theme::LABEL,
        body.width() - 40.,
    );
    let pos = Align2::CENTER_BOTTOM
        .anchor_size(body.center() - vec2(0., 12.), g.size())
        .min;
    ui.painter_at(body).galley(pos, g, theme::LABEL);
}

#[cfg(test)]
mod tests {
    use super::spans;
    #[test]
    fn highlighting_tracks_utf8_offsets_after_case_conversion() {
        let value = "İ / 電波 / i";
        assert_eq!(
            spans(value, "i")
                .iter()
                .map(|r| &value[r.clone()])
                .collect::<Vec<_>>(),
            ["İ", "i"]
        );
        assert_eq!(&value[spans(value, "電波")[0].clone()], "電波");
    }
}
