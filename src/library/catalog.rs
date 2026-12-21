//! Albums, songs and artists built from every probed library row.
//!
//! The album grouping is ported from Shannon Player, `core/src/scan.rs` at
//! commit `41cec0c` (`aggregate`, `album_group_key`, `majority`,
//! `merge_groups_by_cover`, `strip_disc_suffix`, `folder_hint`, and the
//! `title_key` of `dedupe_within_album`), together with its grouping tests.
//! Two things differ from the original:
//!
//! - "Various artists" and "unknown" are enum values the interface formats,
//!   never strings stored in a name.
//! - Nothing is folded away on a guess. Only rows holding the same content ID
//!   (copies of one encoded stream) become one item; other files of one song,
//!   such as its AC-4 and E-AC-3 releases, are listed side by side as
//!   versions of it.
//!
//! An album's `key` is derived from its members and changes when they change:
//! it only serves navigation within a session and is never stored.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::overrides::{Favourites, Overrides, TrackOverride, artist_key};
use super::probe::{MediaInfo, Origin};
use crate::media::MediaCodec;
use crate::media::format::Format;
use crate::playlist::{MediaId, RootId};

/// One probed library row with a supported stream.
#[derive(Debug, Clone)]
pub struct Row {
    pub media: MediaId,
    pub path: PathBuf,
    pub root: Option<RootId>,
    pub unavailable: bool,
    pub stamp: Option<crate::media::FileStamp>,
    pub content_id: Option<String>,
    pub info: Arc<MediaInfo>,
}

/// An artist or album name, or the fact that none could be found.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Name {
    Named(String),
    Unknown,
}

impl Name {
    pub fn named(&self) -> Option<&str> {
        match self {
            Self::Named(name) => Some(name),
            Self::Unknown => None,
        }
    }
}

/// Whose album it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AlbumArtist {
    Named(String),
    /// No artist holds the share a single owner needs.
    Various,
    Unknown,
}

impl AlbumArtist {
    pub fn named(&self) -> Option<&str> {
        match self {
            Self::Named(name) => Some(name),
            Self::Various | Self::Unknown => None,
        }
    }
}

/// Identity of the exact file displayed, including folded copies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionFile {
    pub media: MediaId,
    pub path: PathBuf,
    pub stamp: Option<crate::media::FileStamp>,
    pub unavailable: bool,
}

impl From<&Row> for VersionFile {
    fn from(row: &Row) -> Self {
        Self {
            media: row.media,
            path: row.path.clone(),
            stamp: row.stamp.clone(),
            unavailable: row.unavailable,
        }
    }
}

/// Copies with the same content ID are one version.
#[derive(Debug, Clone)]
pub struct Version {
    pub file: VersionFile,
    /// The key of this version's edits and favourite; `None` until the
    /// scanner has read the whole track.
    pub content_id: Option<String>,
    /// This file's own title, which may carry a suffix such as "(Dolby Atmos)".
    pub title: String,
    pub format: Format,
    pub copies: Vec<VersionFile>,
}

impl Version {
    pub fn files(&self) -> impl Iterator<Item = &VersionFile> {
        std::iter::once(&self.file).chain(&self.copies)
    }
}

#[derive(Debug, Clone)]
pub struct Song {
    pub title: String,
    pub title_from: Origin,
    pub artist: Name,
    pub artist_from: Origin,
    /// Index into [`Catalog::albums`].
    pub album: usize,
    /// Effective fields of this song, before the album-wide vote and fallbacks.
    pub album_artist: Option<String>,
    pub year: Option<u16>,
    pub genre: Option<String>,
    pub disc: Option<u16>,
    pub track: Option<u16>,
    /// At least one; the first is the one played by default.
    pub versions: Vec<Version>,
    /// Any of its versions is a favourite song.
    pub favourite: bool,
    /// Any of its versions carries the user's edits.
    pub edited: bool,
}

impl Song {
    pub fn multiple_files(&self) -> bool {
        self.versions.len() > 1 || !self.versions[0].copies.is_empty()
    }

    /// Mutations must reach every version. Writing only the known IDs could
    /// split one song into two as soon as its edited title takes effect.
    pub fn identified(&self) -> bool {
        self.versions.iter().all(|v| v.content_id.is_some())
    }

    /// Known keys for display, including during a scan. Check `identified`
    /// before using these to edit or favourite the song.
    pub fn content_ids(&self) -> impl Iterator<Item = &str> {
        self.versions.iter().filter_map(|v| v.content_id.as_deref())
    }
    pub fn duration_ms(&self) -> Option<u64> {
        self.versions[0].format.duration_ms
    }
}

#[derive(Debug, Clone)]
pub struct Album {
    /// Session-only identity, see the module notes.
    pub key: String,
    pub title: Name,
    pub title_from: Origin,
    pub artist: AlbumArtist,
    pub artist_from: Origin,
    pub year: Option<u16>,
    pub genre: Option<String>,
    pub cover: Option<String>,
    /// Indexes into [`Catalog::songs`], by disc, track and title.
    pub songs: Vec<usize>,
    /// Every codec among the songs' versions, in [`codec_rank`] order.
    pub codecs: Vec<MediaCodec>,
    /// The default versions' durations; songs without one add nothing.
    pub duration_ms: u64,
    /// Songs whose title is the file name.
    pub untitled: usize,
    /// Any of its songs is in a favourite album group.
    pub favourite: bool,
}

impl Album {
    /// Songs with more than one version.
    pub fn versioned(&self, catalog: &Catalog) -> usize {
        self.songs
            .iter()
            .filter(|&&s| catalog.songs[s].versions.len() > 1)
            .count()
    }
}

#[derive(Debug, Clone)]
pub struct Artist {
    pub name: String,
    pub favourite: bool,
    /// Albums the artist owns or sings on.
    pub albums: Vec<usize>,
    /// Songs the artist sings.
    pub songs: Vec<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub songs: Vec<Song>,
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
    /// Each media row, including folded copies, maps to a song and version.
    by_media: HashMap<MediaId, (usize, usize)>,
    /// Distinct accessible songs indexed in each watched folder.
    pub folder_counts: HashMap<RootId, usize>,
    /// Rows not listed because another row holds the same content.
    pub copies: usize,
}

impl Catalog {
    pub fn version_for(&self, media: MediaId) -> Option<(usize, &Version)> {
        let &(song, version) = self.by_media.get(&media)?;
        Some((song, &self.songs[song].versions[version]))
    }

    /// The representative spelling may change when albums are reordered.
    pub fn artist(&self, name: &str) -> Option<&Artist> {
        self.artists
            .binary_search_by_key(&artist_key(name), |a| artist_key(&a.name))
            .ok()
            .map(|i| &self.artists[i])
    }

    pub fn album(&self, key: &str) -> Option<usize> {
        self.albums.iter().position(|a| a.key == key)
    }
}

/// The order versions and codec badges are listed in.
pub fn codec_rank(codec: MediaCodec) -> u8 {
    match codec {
        MediaCodec::Ac4 => 0,
        MediaCodec::Eac3 => 1,
        MediaCodec::Apac => 2,
    }
}

/// The share of an album's songs one artist needs to own it.
///
/// The original's reasoning: on a circle's album the lead artist usually has
/// seventy or eighty percent and should own it; a real compilation is spread
/// thin and should be marked as one.
const MAJORITY_RATIO: f64 = 0.6;

/// Durations of two versions of one song may differ by encoder priming and
/// padding, never by this much.
const VERSION_DURATION_SLACK_MS: u64 = 2_000;

/// Per row, after the first pass.
struct Pending<'a> {
    row: &'a Row,
    format: &'a Format,
    title: String,
    title_from: Origin,
    artist: Name,
    artist_from: Origin,
    album: Name,
    album_from: Origin,
    album_artist: Option<&'a str>,
    edit: &'a TrackOverride,
    disc: Option<u16>,
    track: Option<u16>,
    group: String,
}

/// Group rows into albums and songs.
///
/// Two passes, as in the original: fields are settled per file first, and the
/// album artist is decided per group afterwards. That second pass cannot be
/// skipped: whether a song belongs to its singer's album or to a compilation
/// is a property of the group, and falling back to each song's own artist is
/// what once split a compilation into a dozen albums.
#[allow(
    clippy::too_many_lines,
    reason = "the two passes of the ported aggregation are kept together"
)]
#[cfg(test)]
pub fn build(rows: &[Row], roots: &[PathBuf]) -> Catalog {
    build_with(rows, roots, &Overrides::default(), &Favourites::default())
}

/// [`build`], with the user's edits applied where the scan's values were and
/// their favourites marked. An edited album artist regroups the song, which
/// is how two folders of one album are joined.
#[allow(
    clippy::too_many_lines,
    reason = "the two passes of the ported aggregation are kept together"
)]
pub fn build_with(
    rows: &[Row],
    roots: &[PathBuf],
    edits: &Overrides,
    favourites: &Favourites,
) -> Catalog {
    let Folded { kept, aliases } = fold_copies(rows);
    let unedited = TrackOverride::default();
    let mut pending: Vec<Pending> = Vec::with_capacity(kept.len());
    for &row in &kept {
        let Some(format) = row.info.format.as_ref() else {
            continue;
        };
        let tags = &row.info.tags;
        let edit = row
            .content_id
            .as_deref()
            .and_then(|id| edits.get(id))
            .unwrap_or(&unedited);
        let (dir_artist, dir_album) = folder_hint(&row.path, roots);
        let (title, title_from) = match &edit.title {
            Some(title) => (std::borrow::Cow::Owned(title.clone()), Origin::UserEdit),
            None => row.info.title(&row.path),
        };
        // Without tags, fall back on the Artist/Album/Track folder layout:
        // folding every untagged file into one unknown album would ruin the
        // album view, and folder names are usually how people organise files.
        let (artist, artist_from) = match (nonempty(tags.artist.as_deref()), dir_artist) {
            _ if edit.artist.is_some() => (
                Name::Named(edit.artist.clone().unwrap_or_default()),
                Origin::UserEdit,
            ),
            (Some(artist), _) => (Name::Named(artist.to_owned()), Origin::Tag),
            (None, Some(folder)) => (Name::Named(folder), Origin::Folder),
            (None, None) => (Name::Unknown, Origin::Folder),
        };
        let (album, album_from) = match (nonempty(tags.album.as_deref()), dir_album) {
            _ if edit.album.is_some() => (
                Name::Named(edit.album.clone().unwrap_or_default()),
                Origin::UserEdit,
            ),
            (Some(album), _) => (Name::Named(album.to_owned()), Origin::Tag),
            (None, Some(folder)) => (Name::Named(folder), Origin::Folder),
            (None, None) => (Name::Unknown, Origin::Folder),
        };
        let album_artist = nonempty(tags.album_artist.as_deref());
        let group = album_group_key(
            album.named().unwrap_or(""),
            edit.album_artist.as_deref(),
            album_artist,
            &row.path,
        );
        pending.push(Pending {
            row,
            format,
            title: title.into_owned(),
            title_from,
            artist,
            artist_from,
            album,
            album_from,
            album_artist,
            edit,
            disc: edit.disc.or(tags.disc),
            track: edit.track.or(tags.track),
            group,
        });
    }

    // Second pass: merge same-named albums, then decide each one's artist.
    let mut buckets: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, item) in pending.iter().enumerate() {
        buckets.entry(item.group.as_str()).or_default().push(i);
    }
    let mut infos: Vec<GroupInfo> = buckets
        .into_iter()
        .map(|(key, members)| {
            let first = &pending[members[0]];
            GroupInfo {
                album_norm: strip_disc_suffix(first.album.named().unwrap_or(""))
                    .trim()
                    .to_lowercase(),
                covers: members
                    .iter()
                    .filter_map(|&i| pending[i].row.info.cover.clone())
                    .collect(),
                dir_names: members
                    .iter()
                    .filter_map(|&i| {
                        pending[i]
                            .row
                            .path
                            .parent()
                            .and_then(Path::file_name)
                            .map(|n| n.to_string_lossy().trim().to_lowercase())
                    })
                    .collect(),
                // A tagged member may precede a matching user assignment.
                // Other assignments of the same artist already share the key.
                mergeable: first.album != Name::Unknown
                    && members
                        .iter()
                        .all(|&i| pending[i].edit.album_artist.is_none()),
                key: key.to_owned(),
                members,
            }
        })
        .collect();
    // A fixed order: the union-find merges by index.
    infos.sort_by(|a, b| a.key.cmp(&b.key));
    let representative = merge_groups_by_cover(&infos);
    let mut merged: HashMap<usize, (String, Vec<usize>)> = HashMap::new();
    for (i, info) in infos.iter().enumerate() {
        merged
            .entry(representative[i])
            .or_insert_with(|| (info.key.clone(), Vec::new()))
            .1
            .extend(info.members.iter().copied());
    }
    let mut merged: Vec<(String, Vec<usize>)> = merged.into_values().collect();
    merged.sort_by(|a, b| a.0.cmp(&b.0));

    let mut albums = Vec::with_capacity(merged.len());
    let mut songs = Vec::with_capacity(pending.len());
    for (key, mut members) in merged {
        members.sort_unstable();
        // Count each song once, even when it is present in several codecs.
        let album = albums.len();
        let first_song = songs.len();
        let mut tagged = Vec::new();
        let mut user = Vec::new();
        for group in versions_of(&pending, &members) {
            let chosen = group
                .iter()
                .find_map(|&i| pending[i].edit.album_artist.as_deref());
            let tag = group.iter().find_map(|&i| pending[i].album_artist);
            if let Some(name) = chosen {
                user.push(name);
            } else if let Some(name) = tag {
                tagged.push(name);
            }
            songs.push(song(&pending, &group, album, chosen.or(tag)));
        }
        // The user's album artist outranks the tags; the group key already
        // keeps songs with different ones apart.
        let (artist, artist_from) = match majority(&user) {
            Some(name) => (AlbumArtist::Named(name), Origin::UserEdit),
            None => album_artist(&songs[first_song..], &tagged),
        };
        // Year and genre come from the first song that has one, so a few
        // untagged songs cannot clear them.
        let year = songs[first_song..].iter().find_map(|s| s.year);
        let genre = songs[first_song..].iter().find_map(|s| s.genre.clone());
        // The disc-stripped majority: merged discs are named after the album,
        // not after one disc.
        let names: Vec<&str> = members
            .iter()
            .filter_map(|&i| pending[i].album.named().map(strip_disc_suffix))
            .collect();
        let title = majority(&names).map_or(Name::Unknown, Name::Named);
        let title_from = [Origin::UserEdit, Origin::Tag]
            .into_iter()
            .find(|&wanted| members.iter().any(|&i| pending[i].album_from == wanted))
            .unwrap_or(Origin::Folder);
        let cover = members
            .iter()
            .find_map(|&i| pending[i].row.info.cover.clone());

        let mut indexes: Vec<usize> = (first_song..songs.len()).collect();
        indexes.sort_by(|&a, &b| {
            let (a, b) = (&songs[a], &songs[b]);
            a.disc
                .unwrap_or(u16::MAX)
                .cmp(&b.disc.unwrap_or(u16::MAX))
                .then(
                    a.track
                        .unwrap_or(u16::MAX)
                        .cmp(&b.track.unwrap_or(u16::MAX)),
                )
                .then_with(|| a.title.cmp(&b.title))
        });
        let mut codecs: Vec<MediaCodec> = indexes
            .iter()
            .flat_map(|&s| songs[s].versions.iter().map(|v| v.format.codec))
            .collect();
        codecs.sort_by_key(|&c| codec_rank(c));
        codecs.dedup();
        albums.push(Album {
            key,
            title,
            title_from,
            artist,
            artist_from,
            year,
            genre,
            cover,
            duration_ms: indexes.iter().filter_map(|&s| songs[s].duration_ms()).sum(),
            untitled: indexes
                .iter()
                .filter(|&&s| songs[s].title_from == Origin::FileName)
                .count(),
            favourite: false,
            songs: indexes,
            codecs,
        });
    }
    let mut catalog = sort_albums(albums, songs, aliases.len());
    catalog.by_media.reserve(kept.len() + aliases.len());
    for (s, song) in catalog.songs.iter().enumerate() {
        for (v, version) in song.versions.iter().enumerate() {
            catalog.by_media.insert(version.file.media, (s, v));
        }
    }
    for (row, slot) in aliases {
        let (song, version) = catalog.by_media[&kept[slot].media];
        catalog.by_media.insert(row.media, (song, version));
        catalog.songs[song].versions[version]
            .copies
            .push(row.into());
    }
    // Count after folding, off the UI thread. A track with several versions
    // or identical copies counts once in each folder that can play it.
    let mut counted = HashSet::new();
    for row in rows {
        if let Some(root) = row.root
            && !row.unavailable
            && let Some(&(song, _)) = catalog.by_media.get(&row.media)
            && counted.insert((root, song))
        {
            *catalog.folder_counts.entry(root).or_default() += 1;
        }
    }
    mark_favourites(&mut catalog, favourites);
    catalog
}

fn mark_favourites(catalog: &mut Catalog, favourites: &Favourites) {
    for song in &mut catalog.songs {
        let favourite = song.content_ids().any(|id| favourites.tracks.contains(id));
        song.favourite = favourite;
    }
    for album in &mut catalog.albums {
        let songs = &catalog.songs;
        album.favourite =
            favourites.has_album(album.songs.iter().flat_map(|&s| songs[s].content_ids()));
    }
    if !favourites.artists.is_empty() {
        // Older libraries stored the original spelling.
        let keys: HashSet<_> = favourites
            .artists
            .iter()
            .map(|name| artist_key(name))
            .collect();
        for artist in &mut catalog.artists {
            artist.favourite = keys.contains(&artist_key(&artist.name));
        }
    }
}

fn album_artist(songs: &[Song], tagged: &[&str]) -> (AlbumArtist, Origin) {
    if let Some(name) = majority(tagged) {
        return (AlbumArtist::Named(name), Origin::Tag);
    }
    let first = &songs[0];
    if songs.iter().all(|song| song.artist == first.artist) {
        let artist = match &first.artist {
            Name::Named(name) => AlbumArtist::Named(name.clone()),
            Name::Unknown => AlbumArtist::Unknown,
        };
        return (artist, first.artist_from);
    }
    let names: Vec<&str> = songs.iter().filter_map(|s| s.artist.named()).collect();
    if let Some(top) = majority(&names) {
        let votes = names.iter().filter(|name| **name == top.as_str()).count();
        if share_at_least(votes, songs.len(), MAJORITY_RATIO) {
            return (AlbumArtist::Named(top), Origin::Majority);
        }
    }
    (AlbumArtist::Various, Origin::Majority)
}

/// Albums by artist, then title; known names first.
fn sort_albums(mut albums: Vec<Album>, mut songs: Vec<Song>, copies: usize) -> Catalog {
    let rank = |artist: &AlbumArtist| match artist {
        AlbumArtist::Named(name) => (0, name.to_lowercase()),
        AlbumArtist::Various => (1, String::new()),
        AlbumArtist::Unknown => (2, String::new()),
    };
    let title = |album: &Album| match &album.title {
        Name::Named(name) => (0, name.to_lowercase()),
        Name::Unknown => (1, String::new()),
    };
    let mut order: Vec<usize> = (0..albums.len()).collect();
    order.sort_by(|&a, &b| {
        rank(&albums[a].artist)
            .cmp(&rank(&albums[b].artist))
            .then_with(|| title(&albums[a]).cmp(&title(&albums[b])))
            .then_with(|| albums[a].key.cmp(&albums[b].key))
    });
    let mut new_index = vec![0; albums.len()];
    for (new, &old) in order.iter().enumerate() {
        new_index[old] = new;
    }
    for song in &mut songs {
        song.album = new_index[song.album];
    }
    let mut slots: Vec<Option<Album>> = albums.drain(..).map(Some).collect();
    let albums: Vec<Album> = order.iter().filter_map(|&old| slots[old].take()).collect();
    let artists = artists(&albums, &songs);
    Catalog {
        songs,
        albums,
        artists,
        by_media: HashMap::new(),
        folder_counts: HashMap::new(),
        copies,
    }
}

fn artists(albums: &[Album], songs: &[Song]) -> Vec<Artist> {
    fn artist<'a>(by_name: &'a mut HashMap<String, Artist>, name: &str) -> &'a mut Artist {
        by_name.entry(artist_key(name)).or_insert_with(|| Artist {
            name: name.to_owned(),
            favourite: false,
            albums: Vec::new(),
            songs: Vec::new(),
        })
    }
    let mut by_name: HashMap<String, Artist> = HashMap::new();
    for (index, album) in albums.iter().enumerate() {
        if let Some(name) = album.artist.named() {
            artist(&mut by_name, name).albums.push(index);
        }
    }
    // A singer on a compilation may own no album at all and still needs a
    // page with the songs they sing.
    for (index, song) in songs.iter().enumerate() {
        if let Some(name) = song.artist.named() {
            let artist = artist(&mut by_name, name);
            artist.songs.push(index);
            if !artist.albums.contains(&song.album) {
                artist.albums.push(song.album);
            }
        }
    }
    let mut artists: Vec<Artist> = by_name.into_values().collect();
    for artist in &mut artists {
        artist.albums.sort_unstable();
        artist.songs.sort_by_key(|&s| (songs[s].album, s));
    }
    artists.sort_by_cached_key(|a| artist_key(&a.name));
    artists
}

struct Folded<'a> {
    kept: Vec<&'a Row>,
    /// Point at a slot, since a better representative may replace its row.
    aliases: Vec<(&'a Row, usize)>,
}

/// Prefer a present copy, then a library folder, then the first path.
/// Keep a representative even when every copy is temporarily unavailable.
fn fold_copies(rows: &[Row]) -> Folded<'_> {
    fn rank(row: &Row) -> (bool, bool, &Path) {
        (row.unavailable, row.root.is_none(), &row.path)
    }
    let mut by_content: HashMap<&str, usize> = HashMap::new();
    let mut kept: Vec<&Row> = Vec::with_capacity(rows.len());
    let mut aliases = Vec::new();
    for row in rows {
        if row.info.format.is_none() {
            continue;
        }
        if let Some(at) = row
            .content_id
            .as_deref()
            .and_then(|id| by_content.get(id).copied())
        {
            let other = if rank(row) < rank(kept[at]) {
                std::mem::replace(&mut kept[at], row)
            } else {
                row
            };
            aliases.push((other, at));
        } else {
            if let Some(id) = row.content_id.as_deref() {
                by_content.insert(id, kept.len());
            }
            kept.push(row);
        }
    }
    Folded { kept, aliases }
}

/// Songs of one album, each a list of members that are versions of it.
///
/// Members are versions of one song when their titles agree once trailing
/// bracketed notes are dropped, their disc and track numbers do not
/// contradict each other, and their durations agree.
fn versions_of(pending: &[Pending], members: &[usize]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut by_title: HashMap<String, Vec<usize>> = HashMap::new();
    for &i in members {
        let key = title_key(&pending[i].title);
        let candidates = by_title.entry(key).or_default();
        let found = candidates.iter().copied().find(|&g| {
            groups[g]
                .iter()
                .all(|&other| same_song(&pending[i], &pending[other]))
        });
        if let Some(g) = found {
            groups[g].push(i);
        } else {
            candidates.push(groups.len());
            groups.push(vec![i]);
        }
    }
    groups
}

fn same_song(a: &Pending, b: &Pending) -> bool {
    let agree = |x: Option<u16>, y: Option<u16>| x.is_none() || y.is_none() || x == y;
    let tags = (a, b);
    let durations = match (a.format.duration_ms, b.format.duration_ms) {
        (Some(x), Some(y)) => x.abs_diff(y) <= VERSION_DURATION_SLACK_MS,
        _ => true,
    };
    agree(tags.0.disc, tags.1.disc) && agree(tags.0.track, tags.1.track) && durations
}

fn song(pending: &[Pending], group: &[usize], album: usize, album_artist: Option<&str>) -> Song {
    let mut versions: Vec<&Pending> = group.iter().map(|&i| &pending[i]).collect();
    versions.sort_by(|a, b| {
        (a.row.unavailable, codec_rank(a.format.codec), &a.row.path).cmp(&(
            b.row.unavailable,
            codec_rank(b.format.codec),
            &b.row.path,
        ))
    });
    // A user's title names the song; otherwise the plainest tagged one,
    // "Song" rather than "Song (Dolby Atmos)", which names one version of it.
    let rank = |from: Origin| match from {
        Origin::UserEdit => 0,
        Origin::Tag => 1,
        _ => 2,
    };
    let named = versions
        .iter()
        .min_by_key(|p| (rank(p.title_from), p.title.chars().count()))
        .copied()
        .unwrap_or(versions[0]);
    let artist = versions
        .iter()
        .min_by_key(|p| rank(p.artist_from))
        .copied()
        .unwrap_or(versions[0]);
    let mode = |pick: fn(&Pending) -> Option<u16>| {
        let values: Vec<u16> = versions.iter().filter_map(|p| pick(p)).collect();
        let mut counts: HashMap<u16, usize> = HashMap::new();
        for value in &values {
            *counts.entry(*value).or_default() += 1;
        }
        counts
            .into_iter()
            .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
            .map(|(value, _)| value)
    };
    Song {
        title: named.title.clone(),
        title_from: named.title_from,
        artist: artist.artist.clone(),
        artist_from: artist.artist_from,
        album,
        album_artist: album_artist.map(str::to_owned),
        year: versions
            .iter()
            .find_map(|p| p.edit.year)
            .or_else(|| versions.iter().find_map(|p| p.row.info.tags.year)),
        genre: versions
            .iter()
            .find_map(|p| p.edit.genre.as_deref())
            .or_else(|| {
                versions
                    .iter()
                    .find_map(|p| nonempty(p.row.info.tags.genre.as_deref()))
            })
            .map(str::to_owned),
        disc: mode(|p| p.disc),
        track: mode(|p| p.track),
        versions: versions
            .iter()
            .map(|p| Version {
                file: p.row.into(),
                content_id: p.row.content_id.clone(),
                title: p.title.clone(),
                format: p.format.clone(),
                copies: Vec::new(),
            })
            .collect(),
        favourite: false,
        edited: versions.iter().any(|p| !p.edit.is_empty()),
    }
}

fn nonempty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|v| !v.is_empty())
}

fn share_at_least(count: usize, total: usize, ratio: f64) -> bool {
    #[allow(
        clippy::cast_precision_loss,
        reason = "song counts are far below the 2^52 where f64 stops being exact"
    )]
    let share = count as f64 / total.max(1) as f64;
    share >= ratio
}

/// A loose key for a title: trailing bracketed notes are dropped, since they
/// are usually a translation or the name of one release ("Winter Alice" /
/// "Winter Alice (冬日爱丽丝)", "Song" / "Song (Dolby Atmos)"). A note before
/// the end stays, so "Alive ~rearranged~ (活着·重编版)" does not become
/// "Alive".
pub fn title_key(title: &str) -> String {
    let mut base = title.trim();
    loop {
        let mut stripped = None;
        for (open, close) in [('(', ')'), ('（', '）'), ('[', ']'), ('【', '】')] {
            if let Some(before_close) = base.strip_suffix(close)
                && let Some(at) = before_close.rfind(open)
            {
                let candidate = before_close[..at].trim_end();
                if !candidate.is_empty() {
                    stripped = Some(candidate);
                    break;
                }
            }
        }
        match stripped {
            Some(next) => base = next,
            None => break,
        }
    }
    base.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '～' | '〜' => '~',
            _ => c,
        })
        .collect()
}

/// Drop a disc suffix from an album name, so the discs of one album are
/// recognised as one: `Rebirth Story 5 Disc 1 SUN` → `Rebirth Story 5`.
/// Only a separate word matches; `Discovery` and `CD Player` are left alone.
fn strip_disc_suffix(album: &str) -> &str {
    let mut cut = None;
    let mut index = 0usize;
    let words: Vec<&str> = album.split_whitespace().collect();
    for (w, word) in words.iter().enumerate() {
        // Where the word starts in the original, keeping case and spacing.
        index = album[index..].find(*word).map_or(index, |off| index + off);
        let bare = word.trim_matches(|c: char| matches!(c, '(' | '[' | ')' | ']'));
        let lower = bare.to_lowercase();
        let keyword = matches!(lower.as_str(), "disc" | "disk" | "cd");
        // "disc 1" written apart, or "cd2" written together.
        let joined = ["disc", "disk", "cd"].iter().any(|k| {
            lower
                .strip_prefix(k)
                .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
        });
        let next_is_number = words
            .get(w + 1)
            .is_some_and(|n| n.chars().next().is_some_and(|c| c.is_ascii_digit()));
        if (keyword && next_is_number) || joined {
            cut = Some(index);
            break;
        }
        index += word.len();
    }
    match cut {
        // An album actually called "Disc 1" keeps its name.
        Some(at) if !album[..at].trim().is_empty() => album[..at].trim_end(),
        _ => album,
    }
}

/// The most common value; ties go to the smallest, so every build agrees.
fn majority(values: &[&str]) -> Option<String> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    for value in values {
        *count.entry(*value).or_insert(0) += 1;
    }
    count
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(a.0)))
        .map(|(value, _)| value.to_owned())
}

/// The album grouping key: the name plus a scope. Conservative on purpose;
/// merging is the next step's job.
///
/// The scope is the user's album artist, else the tagged one, else the
/// folder. It never falls back to the name alone, or two singers'
/// "Greatest Hits" would become one album. The user's album artist arrives
/// with metadata editing.
fn album_group_key(
    album: &str,
    user_album_artist: Option<&str>,
    tag_album_artist: Option<&str>,
    path: &Path,
) -> String {
    let scope = if let Some(artist) = nonempty(user_album_artist).or(nonempty(tag_album_artist)) {
        format!("aa:{}", artist.to_lowercase())
    } else {
        format!(
            "dir:{}",
            path.parent()
                .map(|d| d.to_string_lossy().into_owned())
                .unwrap_or_default()
        )
    };
    format!(
        "{}\x1f{}",
        strip_disc_suffix(album.trim()).to_lowercase(),
        scope
    )
}

/// Facts about one group that merging needs.
struct GroupInfo {
    key: String,
    album_norm: String,
    covers: HashSet<String>,
    /// Folder names, without their paths: the fallback evidence where
    /// there is no artwork to compare.
    dir_names: HashSet<String>,
    /// Only named albums without an explicit user assignment may merge.
    mergeable: bool,
    members: Vec<usize>,
}

/// Merge same-named groups that share artwork.
///
/// Artwork is evidence for merging, never a reason to split: songs of one
/// album often carry different editions of the cover, and keying on it split
/// whole albums in two. Same-named groups sharing one cover, on the other
/// hand, are almost certainly one album (a 116-song compilation across six
/// artist folders was only recognisable this way).
///
/// Only same-named groups without a user-chosen album artist are compared.
fn merge_groups_by_cover(groups: &[GroupInfo]) -> Vec<usize> {
    fn find(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut parent: Vec<usize> = (0..groups.len()).collect();
    let mut by_album: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, group) in groups.iter().enumerate() {
        if group.mergeable {
            by_album
                .entry(group.album_norm.as_str())
                .or_default()
                .push(i);
        }
    }
    let mut buckets: Vec<Vec<usize>> = by_album.into_values().collect();
    buckets.sort_unstable();
    for bucket in buckets {
        for (bi, &i) in bucket.iter().enumerate() {
            for &j in &bucket[bi + 1..] {
                let (a, b) = (&groups[i], &groups[j]);
                let by_cover = !a.covers.is_disjoint(&b.covers);
                // The fallback: exactly one side has no artwork at all and the
                // folder names match. That is an album sitting in one place
                // with a few stray, untagged files filed under another artist.
                // It has to be one side only: with no artwork on either side
                // there is no evidence at all, and two singers may each have
                // an album of the same name.
                let one_side_coverless = a.covers.is_empty() != b.covers.is_empty();
                let by_dir_name = one_side_coverless && !a.dir_names.is_disjoint(&b.dir_names);
                if !by_cover && !by_dir_name {
                    continue;
                }
                let (ra, rb) = (find(&mut parent, i), find(&mut parent, j));
                if ra != rb {
                    let (low, high) = if ra < rb { (ra, rb) } else { (rb, ra) };
                    parent[high] = low;
                }
            }
        }
    }
    (0..groups.len()).map(|i| find(&mut parent, i)).collect()
}

/// Artist and album guessed from the path: the parent folder is the album,
/// the one above it the artist. Only used where the tags say nothing.
///
/// A library folder itself is neither: it is the user's music folder, and
/// using its name once turned loose files into an album named after it.
fn folder_hint(path: &Path, roots: &[PathBuf]) -> (Option<String>, Option<String>) {
    let is_root = |d: &Path| roots.iter().any(|r| r.as_path() == d);
    let name = |d: &Path| d.file_name().map(|s| s.to_string_lossy().into_owned());
    let parent = path.parent().filter(|d| !is_root(d));
    let album = parent.and_then(name);
    let artist = parent
        .and_then(Path::parent)
        .filter(|d| !is_root(d))
        .and_then(name);
    (artist, album)
}

#[cfg(test)]
mod tests;
