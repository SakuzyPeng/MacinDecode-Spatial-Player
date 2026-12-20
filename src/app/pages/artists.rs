//! Artist and favourite-artist browsers share the same catalog and album strip.
use super::{
    Album, Align2, Arc, BROWSER_WIDTH, CELL, Catalog, FIRST_COLUMN_INSET, FontId, Icon, Mutation,
    Page, PlayerApp, Rect, Request, Sense, Tracks, album_title, artist_name, button, codec_name,
    defaults, egui, hline, icon_button, inset, play_tools, pos2, song_summary, text, theme,
    top_band, tr, vec2, vline,
};
use crate::library::catalog::Artist;

#[derive(Default)]
pub(super) struct Selection {
    pub name: Option<String>,
    pub album: Option<String>,
    pub reveal: bool,
    by_count: bool,
}

impl Selection {
    pub fn choose(&mut self, artist: &Artist, album: Option<&Album>) {
        self.name = Some(artist.name.clone());
        self.album = album.map(|a| a.key.clone());
        self.reveal = true;
    }
}

fn artist_tracks(artist: &Artist, catalog: &Catalog, album: Option<usize>) -> Vec<usize> {
    // A release can credit an album artist who has no individual song
    // credit. Guests on a compilation should only see their own songs.
    let mut result = Vec::new();
    for &a in &artist.albums {
        if album.is_some_and(|id| id != a) {
            continue;
        }
        let lower = artist
            .songs
            .partition_point(|&i| catalog.songs[i].album < a);
        let upper = artist
            .songs
            .partition_point(|&i| catalog.songs[i].album <= a);
        if lower == upper {
            result.extend_from_slice(&catalog.albums[a].songs);
        } else {
            result.extend_from_slice(&artist.songs[lower..upper]);
        }
    }
    result
}

impl PlayerApp {
    pub(super) fn artists_page(
        &mut self,
        ui: &mut egui::Ui,
        area: Rect,
        catalog: &Arc<Catalog>,
        requests: &mut Vec<Request>,
    ) {
        let (band, body) = top_band(ui, area, "");
        let back = matches!(self.shell.page, Page::Artist(_));
        let mut x = band.left() + FIRST_COLUMN_INSET;
        if back {
            let rect = Rect::from_center_size(pos2(x + 8., band.center().y), vec2(30., 30.));
            if icon_button(
                ui,
                rect,
                Icon::Back,
                true,
                false,
                false,
                &tr::library_back(),
            )
            .clicked()
            {
                requests.push(Request::Back);
            }
            x = rect.right() + 8.;
        }
        let end = band.left() + BROWSER_WIDTH;
        let sort = Rect::from_center_size(pos2(end - 48., band.center().y), vec2(76., 30.));
        let title = if back {
            tr::nav_artists()
        } else {
            format!("{}  {}", tr::nav_artists(), catalog.artists.len())
        };
        text(
            ui.painter(),
            pos2(x, band.center().y),
            sort.left() - x - 4.,
            &title,
            FontId::proportional(15.),
            theme::TEXT,
        );
        let state = &mut self.shell.pages;
        let order = if state.artists.by_count {
            tr::library_artist_by_count()
        } else {
            tr::library_artist_by_name()
        };
        if button(ui, sort, &order, false, true).clicked() {
            state.artists.by_count = !state.artists.by_count;
            state.artists.reveal = true;
        }
        let by_count = state.artists.by_count;
        let indices = state.artist_order.get(by_count.to_string(), || {
            let mut all = (0..catalog.artists.len()).collect::<Vec<_>>();
            if by_count {
                all.sort_by_key(|&id| std::cmp::Reverse(catalog.artists[id].songs.len()));
            }
            all
        });
        vline(
            ui.painter(),
            end + 0.5,
            band.top(),
            band.bottom(),
            theme::RULE,
        );
        self.artist_browser(ui, band, body, catalog, &indices, false, requests);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn artist_browser(
        &mut self,
        ui: &mut egui::Ui,
        band: Rect,
        body: Rect,
        catalog: &Arc<Catalog>,
        indices: &[usize],
        saved: bool,
        requests: &mut Vec<Request>,
    ) {
        let sidebar = body.with_max_x(body.left() + BROWSER_WIDTH);
        let detail = body.with_min_x(sidebar.right());
        let tracks = Tracks::new(band);
        let state = &mut self.shell.pages;
        let selection = if saved {
            &mut state.saved_artists
        } else {
            &mut state.artists
        };
        if !saved
            && let Page::Artist(name) = &self.shell.page
            && selection.name.as_ref() != Some(name)
            && let Some(artist) = catalog.artist(name)
        {
            selection.choose(artist, None);
        }
        let Some(&first) = indices.first() else {
            ui.painter().text(
                body.center(),
                Align2::CENTER_CENTER,
                tr::library_no_artists(),
                FontId::proportional(12.),
                theme::LABEL,
            );
            return;
        };
        let mut artist = selection
            .name
            .as_deref()
            .and_then(|name| catalog.artist(name))
            .filter(|a| !saved || a.favourite)
            .unwrap_or(&catalog.artists[first]);
        if selection.name.as_ref() != Some(&artist.name) {
            selection.choose(artist, None);
        }
        let reveal = std::mem::take(&mut selection.reveal);
        if let Some((index, double)) =
            artist_list(ui, sidebar, catalog, indices, artist, saved, reveal)
        {
            artist = &catalog.artists[index];
            selection.choose(artist, None);
            selection.reveal = false;
            if matches!(self.shell.page, Page::Artist(_)) {
                self.shell.page = Page::Artist(artist.name.clone());
            }
            if double {
                let songs = artist_tracks(artist, catalog, None);
                if !songs.is_empty() {
                    requests.push(Request::Play(defaults(catalog, &songs, state.preferred), 0));
                }
            }
        }
        let mut album = selection.album.as_ref().and_then(|key| {
            artist
                .albums
                .iter()
                .copied()
                .find(|&a| catalog.albums[a].key == *key)
        });
        let strip = detail.with_max_y(detail.top() + 2. * CELL);
        let id = if saved { "saved-artist" } else { "artist" };
        album = self.artist_strip(ui, strip, catalog, artist, album, reveal, tracks, id);
        let selection = if saved {
            &mut self.shell.pages.saved_artists
        } else {
            &mut self.shell.pages.artists
        };
        selection.album = album.map(|a| catalog.albums[a].key.clone());
        let songs = artist_tracks(artist, catalog, album);
        let preferred = self.shell.pages.preferred;
        if saved {
            super::band_summary(
                ui,
                band.with_max_x(tracks.control_left),
                &tr::nav_favourites(),
                &format!(
                    "{} · {}",
                    artist.name,
                    tr::library_album_count(artist.albums.len())
                ),
            );
        } else {
            let info = band.with_min_x(sidebar.right()).with_max_x(tracks.version);
            let summary = format!(
                "{} · {}",
                tr::library_album_count(artist.albums.len()),
                song_summary(catalog, &songs, preferred)
            );
            let width = info.width() - 28.;
            text(
                ui.painter(),
                pos2(info.left() + 14., info.center().y - 10.),
                width,
                &artist.name,
                FontId::proportional(15.),
                theme::TEXT,
            );
            text(
                ui.painter(),
                pos2(info.left() + 14., info.center().y + 10.),
                width,
                &summary,
                FontId::proportional(11.),
                theme::LABEL,
            );
        }
        let [bookmark, random, play] = tracks.tail(band);
        let label = if artist.favourite {
            tr::library_artist_saved()
        } else {
            tr::library_artist_save()
        };
        if button(ui, inset(bookmark), &label, false, true)
            .on_hover_text(if artist.favourite {
                tr::favourite_remove()
            } else {
                tr::favourite_add()
            })
            .clicked()
        {
            requests.push(Request::Mutate(Mutation::FavouriteArtist {
                name: artist.name.clone(),
                on: !artist.favourite,
            }));
        }
        play_tools(
            ui,
            [random, play],
            &tr::library_play_all(),
            catalog,
            &songs,
            super::Picks::regular(preferred),
            requests,
        );
        let key = format!("{id}-{}-{album:?}", artist.name);
        self.song_table(
            ui,
            detail.with_min_y(strip.bottom()),
            catalog,
            &songs,
            album.is_none(),
            &key,
            requests,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn artist_strip(
        &mut self,
        ui: &mut egui::Ui,
        strip: Rect,
        catalog: &Catalog,
        artist: &Artist,
        selected: Option<usize>,
        reveal: bool,
        tracks: Tracks,
        id: &str,
    ) -> Option<usize> {
        let wing = strip.right() - tracks.version;
        let lead = (tracks.version - strip.left() - wing).max(104.);
        let all = strip.with_max_x(strip.left() + lead);
        let area = strip.with_min_x(all.right());
        let width = (tracks.version - area.left()).max(190.);
        let mut change = selected;
        let choose = ui.interact(all, ui.id().with(("artist-all", id)), Sense::click());
        choose.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::Button,
                true,
                selected.is_none(),
                tr::library_all_works(),
            )
        });
        let painter = ui.painter_at(all);
        card_surface(&painter, all, selected.is_none(), choose.hovered());
        for (delta, label, ink) in [
            (-20., tr::library_all_works(), theme::TEXT),
            (
                1.,
                tr::library_album_count(artist.albums.len()),
                theme::LABEL,
            ),
            (
                20.,
                tr::library_song_count(artist.songs.len()),
                theme::LABEL,
            ),
        ] {
            text(
                &painter,
                pos2(all.left() + 12., all.center().y + delta),
                all.width() - 18.,
                &label,
                FontId::proportional(12.),
                ink,
            );
        }
        if choose.clicked() {
            change = None;
        }
        let mut child = super::super::settings_rows::child(ui, area);
        child.spacing_mut().item_spacing.x = 0.;
        let mut scroll = egui::ScrollArea::horizontal()
            .id_salt((id, "releases", &artist.name))
            .auto_shrink([false, false]);
        if reveal && let Some(index) = artist.albums.iter().position(|i| Some(*i) == selected) {
            scroll = scroll.horizontal_scroll_offset(width * index as f32);
        }
        scroll.show_viewport(&mut child, |ui, viewport| {
            ui.set_width(width * artist.albums.len() as f32);
            for (i, &index) in artist.albums.iter().enumerate() {
                let x = area.left() + i as f32 * width - viewport.left();
                if x + width <= area.left() {
                    continue;
                }
                if x >= area.right() {
                    break;
                }
                let card = area.with_min_x(x).with_max_x(x + width);
                let album = &catalog.albums[index];
                let response = self.release_card(ui, card, album, selected == Some(index), id);
                if response.double_clicked() {
                    self.shell.push(Page::Album(album.key.clone()));
                    change = Some(index);
                } else if response.clicked() {
                    change = (selected != Some(index)).then_some(index);
                }
            }
        });
        hline(
            ui.painter(),
            strip.left(),
            strip.right(),
            strip.bottom(),
            theme::RULE,
        );
        change
    }

    pub(super) fn release_card(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        album: &Album,
        active: bool,
        id: &str,
    ) -> egui::Response {
        let response = ui
            .interact(rect, ui.id().with((id, &album.key)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let title = album_title(album);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, &title)
        });
        let painter = ui.painter_at(rect);
        card_surface(&painter, rect, active, response.hovered());
        let size = (rect.width() * 0.32).clamp(56., 88.);
        let square = Rect::from_center_size(
            pos2(rect.left() + 14. + size / 2., rect.center().y),
            vec2(size, size),
        );
        self.library_cover(ui.ctx(), &painter, square, album);
        let x = square.right() + 12.;
        let width = rect.right() - x - 8.;
        let year = album
            .year
            .map_or_else(String::new, |year| format!("{year} · "));
        let subtitle = format!("{year}{}", tr::library_song_count(album.songs.len()));
        let formats = album
            .codecs
            .iter()
            .copied()
            .map(codec_name)
            .collect::<Vec<_>>()
            .join(" / ");
        for (offset, label, size, ink) in [
            (
                -22.,
                &title,
                13.,
                if active {
                    theme::ACCENT_TEXT
                } else {
                    theme::TEXT
                },
            ),
            (1., &subtitle, 11., theme::TEXT_SECONDARY),
            (22., &formats, 11., theme::LABEL),
        ] {
            text(
                &painter,
                pos2(x, rect.center().y + offset),
                width,
                label,
                FontId::proportional(size),
                ink,
            );
        }
        response.on_hover_text(format!("{} · {title}", artist_name(&album.artist)))
    }
}

fn card_surface(painter: &egui::Painter, rect: Rect, active: bool, hover: bool) {
    painter.rect_filled(
        rect,
        0.,
        if active {
            theme::ACCENT_SOFT
        } else if hover {
            theme::HOVER
        } else {
            theme::SURFACE
        },
    );
    if active {
        painter.rect_filled(rect.with_min_y(rect.bottom() - 3.), 0., theme::ACCENT);
    }
    vline(
        painter,
        rect.right(),
        rect.top(),
        rect.bottom(),
        theme::RULE,
    );
}

fn artist_list(
    ui: &mut egui::Ui,
    sidebar: Rect,
    catalog: &Catalog,
    indices: &[usize],
    current: &Artist,
    saved: bool,
    reveal: bool,
) -> Option<(usize, bool)> {
    let mut child = super::super::settings_rows::child(ui, sidebar);
    child.painter().rect_filled(sidebar, 0., theme::SIDE);
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(("artist-list", saved))
        .auto_shrink([false, false]);
    if reveal
        && let Some(i) = indices
            .iter()
            .position(|&i| catalog.artists[i].name == current.name)
    {
        scroll = scroll.vertical_scroll_offset((i as f32 * CELL - sidebar.height() / 2.).max(0.));
    }
    let mut clicked = None;
    let adjust = crate::ui_kit::table::scroll_origin_adjustment(&child, sidebar.top());
    scroll.show_rows(&mut child, CELL, indices.len(), |ui, range| {
        ui.add_space(adjust);
        for i in range {
            let index = indices[i];
            let artist = &catalog.artists[index];
            let selected = artist.name == current.name;
            let (rect, response) =
                ui.allocate_exact_size(vec2(sidebar.width(), CELL), Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, &artist.name)
            });
            let painter = ui.painter();
            if selected || response.hovered() {
                painter.rect_filled(
                    rect,
                    0.,
                    if selected {
                        theme::SURFACE
                    } else {
                        theme::HOVER
                    },
                );
            }
            if selected {
                painter.rect_filled(rect.with_max_x(rect.left() + 3.), 0., theme::ACCENT);
            }
            let x = rect.left() + 16.;
            text(
                painter,
                pos2(x, rect.top() + 19.),
                rect.width() - 42.,
                &artist.name,
                FontId::proportional(13.),
                if selected {
                    theme::ACCENT_TEXT
                } else {
                    theme::TEXT
                },
            );
            if artist.favourite {
                painter.rect_filled(
                    Rect::from_center_size(
                        pos2(rect.right() - 16., rect.top() + 19.),
                        vec2(5., 5.),
                    ),
                    0.,
                    theme::ACCENT,
                );
            }
            let facts = format!(
                "{} · {}",
                tr::library_album_count(artist.albums.len()),
                tr::library_song_count(artist.songs.len())
            );
            text(
                painter,
                pos2(x, rect.top() + 39.),
                rect.width() - 86.,
                &facts,
                FontId::proportional(10.5),
                theme::LABEL,
            );
            if let Some(format) = artist
                .songs
                .first()
                .map(|&idx| catalog.songs[idx].versions[0].format.codec)
            {
                painter.text(
                    pos2(rect.right() - 13., rect.top() + 39.),
                    Align2::RIGHT_CENTER,
                    codec_name(format),
                    FontId::proportional(10.5),
                    theme::LABEL,
                );
            }
            hline(
                painter,
                rect.left(),
                rect.right(),
                rect.bottom(),
                theme::RULE_SOFT,
            );
            if response.clicked() {
                clicked = Some((index, response.double_clicked()));
            }
        }
    });
    vline(
        ui.painter(),
        sidebar.right() + 0.5,
        sidebar.top(),
        sidebar.bottom(),
        theme::RULE,
    );
    clicked
}
