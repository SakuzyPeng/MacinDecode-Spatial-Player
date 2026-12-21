//! The grouping tests are ported from Shannon Player's `core/src/scan.rs`
//! (commit `41cec0c`); the version tests replace its duplicate folding.
use super::*;
use crate::media::format::Container;
use crate::media::tags::Tags;

fn format(codec: MediaCodec, duration_ms: u64) -> Format {
    Format {
        duration_ms: Some(duration_ms),
        ..Format::new(codec, Container::Mp4)
    }
}

/// A row; `album_artist` `None` is a file without that tag.
fn full(
    path: &str,
    title: &str,
    artist: &str,
    album: &str,
    album_artist: Option<&str>,
    cover: Option<&str>,
) -> Row {
    static NEXT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(1);
    Row {
        media: MediaId(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)),
        path: PathBuf::from(path),
        root: None,
        unavailable: false,
        stamp: None,
        content_id: None,
        info: Arc::new(MediaInfo {
            tags: Tags {
                title: Some(title.into()),
                artist: Some(artist.into()),
                album_artist: album_artist.map(Into::into),
                album: Some(album.into()),
                year: Some(2020),
                genre: Some("Electronic".into()),
                ..Tags::default()
            },
            format: Some(format(MediaCodec::Ac4, 100_000)),
            cover: cover.map(Into::into),
        }),
    }
}

fn at(path: &str, title: &str, artist: &str, album: &str, album_artist: Option<&str>) -> Row {
    full(path, title, artist, album, album_artist, None)
}

fn covered(path: &str, title: &str, artist: &str, album: &str, cover: &str) -> Row {
    full(path, title, artist, album, None, Some(cover))
}

fn with(row: Row, change: impl FnOnce(&mut MediaInfo)) -> Row {
    let mut info = (*row.info).clone();
    change(&mut info);
    Row {
        info: Arc::new(info),
        ..row
    }
}

fn build_all(rows: &[Row]) -> Catalog {
    build(rows, &[PathBuf::from("/m")])
}

fn named(artist: &AlbumArtist) -> &str {
    artist.named().unwrap_or("")
}

#[test]
fn untagged_files_group_by_folder() {
    let root = PathBuf::from("/m");
    for (artist, album) in [("白鲸电台", "长夜电波"), ("Radiohead", "In Rainbows")] {
        let path = root.join(artist).join(album).join("01.ac4");
        let (a, b) = folder_hint(&path, std::slice::from_ref(&root));
        assert_eq!(a.as_deref(), Some(artist));
        assert_eq!(b.as_deref(), Some(album));
    }
}

/// The library folder is neither an album nor an artist; loose files at its
/// top level once became an album named after it.
#[test]
fn a_library_folder_is_not_used_as_album_or_artist() {
    let root = PathBuf::from("/Users/x/Music");
    let (artist, album) = folder_hint(&root.join("loose.ac4"), std::slice::from_ref(&root));
    assert_eq!(album, None);
    assert_eq!(artist, None);
    let (artist, album) = folder_hint(&root.join("长夜电波/01.ac4"), std::slice::from_ref(&root));
    assert_eq!(album.as_deref(), Some("长夜电波"));
    assert_eq!(artist, None);
}

/// The scope is the user's album artist, then the tagged one, then the folder.
#[test]
fn group_key_scope_priority() {
    let key = |album, user, tag, path| album_group_key(album, user, tag, Path::new(path));
    assert_eq!(
        key("全集", None, Some("白鲸电台"), "/m/disc1/1.m4a"),
        key("全集", None, Some("白鲸电台"), "/m/disc2/2.m4a")
    );
    assert_ne!(
        key("Live", Some("甲"), Some("同一个"), "/m/甲/1.m4a"),
        key("Live", Some("乙"), Some("同一个"), "/m/乙/1.m4a")
    );
    assert_eq!(
        key("Language", Some("Sakuzyo"), None, "/m/A/1.m4a"),
        key("language", Some("sakuzyo"), Some("other"), "/m/B/2.m4a")
    );
    assert_ne!(
        key("Greatest Hits", None, None, "/m/甲/1.m4a"),
        key("Greatest Hits", None, None, "/m/乙/1.m4a")
    );
}

/// Artwork is evidence for merging, never for splitting.
#[test]
fn differing_covers_inside_one_album_do_not_split_it() {
    let rows: Vec<_> = (0..10)
        .map(|i| {
            let cover = if i < 6 { "A" } else { "B" };
            covered(
                &format!("/m/doriko/unformed/{i}.m4a"),
                &format!("曲{i}"),
                "doriko",
                "unformed",
                cover,
            )
        })
        .collect();
    let catalog = build_all(&rows);
    assert_eq!(catalog.albums.len(), 1);
    assert_eq!(catalog.albums[0].songs.len(), 10);
}

/// A compilation was once split by song artist into a dozen albums.
#[test]
fn a_compilation_stays_one_album() {
    let rows: Vec<_> = (0..8)
        .map(|i| {
            at(
                &format!("/m/合辑/eclipse/{i}.m4a"),
                &format!("曲{i}"),
                &format!("歌手{i}"),
                "eclipse III",
                None,
            )
        })
        .collect();
    let catalog = build_all(&rows);
    assert_eq!(catalog.albums.len(), 1);
    assert_eq!(catalog.albums[0].artist, AlbumArtist::Various);
    assert_eq!(catalog.albums[0].artist_from, Origin::Majority);
    assert_eq!(catalog.albums[0].songs.len(), 8);
    // Every singer still has a page, though none owns an album.
    assert_eq!(catalog.artists.len(), 8);
    assert!(
        catalog
            .artists
            .iter()
            .all(|a| a.albums == [0] && a.songs.len() == 1)
    );
}

/// Artist/Album/Song folders put a compilation's songs under each singer,
/// without an album artist tag; only the shared artwork ties them together.
#[test]
fn a_compilation_across_artist_folders_merges_by_cover() {
    let mut rows: Vec<_> = (0..8)
        .map(|i| {
            covered(
                &format!("/m/FELT/rs4/{i}.m4a"),
                &format!("曲{i}"),
                "FELT",
                "Rebirth Story 4",
                "same",
            )
        })
        .collect();
    rows.push(covered(
        "/m/舞花/rs4/a.m4a",
        "客串A",
        "舞花",
        "Rebirth Story 4",
        "same",
    ));
    rows.push(covered(
        "/m/NAGI/rs4/b.m4a",
        "客串B",
        "NAGI☆",
        "Rebirth Story 4",
        "same",
    ));
    let catalog = build_all(&rows);
    assert_eq!(catalog.albums.len(), 1);
    assert_eq!(catalog.albums[0].songs.len(), 10);
    assert_eq!(named(&catalog.albums[0].artist), "FELT");
}

/// Stray coverless files under another artist folder rejoin the album in the
/// folder of the same name.
#[test]
fn coverless_strays_merge_into_the_album_with_the_same_folder_name() {
    let mut rows: Vec<_> = (0..6)
        .map(|i| {
            covered(
                &format!("/m/doriko/doriko BEST 2008-2016/{i}.m4a"),
                &format!("曲{i}"),
                "初音ミク",
                "doriko BEST 2008-2016",
                "album",
            )
        })
        .collect();
    rows.push(at(
        "/m/初音ミク/doriko BEST 2008-2016/a.m4a",
        "last will",
        "初音ミク",
        "doriko BEST 2008-2016",
        Some("初音ミク"),
    ));
    rows.push(at(
        "/m/初音ミク/doriko BEST 2008-2016/b.m4a",
        "歌に形はないけれど",
        "初音ミク",
        "doriko BEST 2008-2016",
        None,
    ));
    let catalog = build_all(&rows);
    assert_eq!(catalog.albums.len(), 1);
    assert_eq!(catalog.albums[0].songs.len(), 8);
    assert_eq!(catalog.albums[0].cover.as_deref(), Some("album"));
}

#[test]
fn a_disc_suffix_is_stripped_for_grouping() {
    assert_eq!(
        strip_disc_suffix("Rebirth Story 5 Disc 1 SUN"),
        "Rebirth Story 5"
    );
    assert_eq!(strip_disc_suffix("全集 CD2"), "全集");
    assert_eq!(strip_disc_suffix("Album (Disc 2)"), "Album");
    assert_eq!(strip_disc_suffix("Rebirth Story 5"), "Rebirth Story 5");
    assert_eq!(strip_disc_suffix("Discovery"), "Discovery");
    assert_eq!(strip_disc_suffix("CD Player Blues"), "CD Player Blues");
    assert_eq!(strip_disc_suffix("Disc 1"), "Disc 1");
}

/// Discs whose names are written into the album tag become one album named
/// after the album, not after a disc.
#[test]
fn discs_named_in_the_album_tag_merge() {
    let rows = vec![
        covered(
            "/m/FELT/rs5/1.m4a",
            "A",
            "FELT",
            "Rebirth Story 5 Disc 1 SUN",
            "c",
        ),
        covered(
            "/m/FELT/rs5/2.m4a",
            "B",
            "FELT",
            "Rebirth Story 5 Disc 2 LUNA",
            "c",
        ),
        covered(
            "/m/FELT/rs5/3.m4a",
            "C",
            "FELT",
            "Rebirth Story 5 Disc 2 LUNA",
            "c",
        ),
    ];
    let catalog = build_all(&rows);
    assert_eq!(catalog.albums.len(), 1);
    assert_eq!(
        catalog.albums[0].title,
        Name::Named("Rebirth Story 5".into())
    );
}

#[test]
fn one_song_on_two_albums_is_listed_twice() {
    let rows = vec![
        covered("/m/甲/原盘/1.m4a", "招牌曲", "甲", "原盘", "A"),
        covered("/m/甲/精选集/1.m4a", "招牌曲", "甲", "精选集", "B"),
    ];
    let catalog = build_all(&rows);
    assert_eq!(catalog.albums.len(), 2);
    assert_eq!(catalog.songs.len(), 2);
    assert_eq!(catalog.artists.len(), 1);
    assert_eq!(catalog.artists[0].albums, [0, 1]);
}

/// With no artwork on either side, a shared folder name is no evidence: it
/// may be two singers' albums of the same name.
#[test]
fn coverless_on_both_sides_stays_apart() {
    let rows = vec![
        at(
            "/m/甲/greatest hits/1.m4a",
            "A",
            "甲",
            "Greatest Hits",
            None,
        ),
        at(
            "/m/乙/greatest hits/1.m4a",
            "B",
            "乙",
            "Greatest Hits",
            None,
        ),
    ];
    assert_eq!(build_all(&rows).albums.len(), 2);
}

#[test]
fn same_name_different_cover_stays_apart() {
    let rows = vec![
        covered("/m/甲/gh/1.m4a", "A", "甲", "Greatest Hits", "甲"),
        covered("/m/乙/gh/1.m4a", "B", "乙", "Greatest Hits", "乙"),
    ];
    assert_eq!(build_all(&rows).albums.len(), 2);
}

/// Sixty percent of the songs make an album its artist's.
#[test]
fn a_dominant_artist_owns_the_album() {
    let mut rows: Vec<_> = (0..8)
        .map(|i| {
            at(
                &format!("/m/FELT/rs4/{i}.m4a"),
                &format!("曲{i}"),
                "FELT",
                "Rebirth Story 4",
                None,
            )
        })
        .collect();
    rows.push(at(
        "/m/FELT/rs4/g1.m4a",
        "客串1",
        "Vivienne",
        "Rebirth Story 4",
        None,
    ));
    rows.push(at(
        "/m/FELT/rs4/g2.m4a",
        "客串2",
        "美歌",
        "Rebirth Story 4",
        None,
    ));
    let catalog = build_all(&rows);
    assert_eq!(catalog.albums.len(), 1);
    assert_eq!(named(&catalog.albums[0].artist), "FELT");
    assert_eq!(catalog.albums[0].artist_from, Origin::Majority);
}

/// Exactly at the threshold the album still has an owner; just under, it is a
/// compilation.
#[test]
fn the_majority_threshold_is_sixty_percent() {
    let album = |lead: usize, total: usize| {
        let rows: Vec<_> = (0..total)
            .map(|i| {
                let artist = if i < lead {
                    "lead".into()
                } else {
                    format!("guest{i}")
                };
                at(
                    &format!("/m/x/a/{i}.m4a"),
                    &format!("{i}"),
                    &artist,
                    "A",
                    None,
                )
            })
            .collect();
        build_all(&rows).albums[0].artist.clone()
    };
    assert_eq!(album(6, 10), AlbumArtist::Named("lead".into()));
    assert_eq!(album(5, 10), AlbumArtist::Various);
}

#[test]
fn same_album_name_in_different_folders_stays_apart() {
    let rows = vec![
        at("/m/甲/gh/1.m4a", "A", "甲", "Greatest Hits", None),
        at("/m/乙/gh/1.m4a", "B", "乙", "Greatest Hits", None),
    ];
    assert_eq!(build_all(&rows).albums.len(), 2);
}

#[test]
fn an_album_artist_tag_merges_across_folders() {
    let rows = vec![
        at("/m/disc1/1.m4a", "A", "甲", "全集", Some("白鲸电台")),
        at("/m/disc2/2.m4a", "B", "乙", "全集", Some("白鲸电台")),
    ];
    let catalog = build_all(&rows);
    assert_eq!(catalog.albums.len(), 1);
    assert_eq!(named(&catalog.albums[0].artist), "白鲸电台");
    assert_eq!(catalog.albums[0].artist_from, Origin::Tag);
}

#[test]
fn a_folder_fallback_is_marked_as_a_guess() {
    let row = with(
        at("/m/白鲸电台/长夜电波/1.m4a", "曲", "甲", "专辑", None),
        |info| {
            info.tags.artist = None;
            info.tags.album = None;
        },
    );
    let catalog = build_all(&[row]);
    let song = &catalog.songs[0];
    assert_eq!(song.artist, Name::Named("白鲸电台".into()));
    assert_eq!(song.artist_from, Origin::Folder);
    let album = &catalog.albums[song.album];
    assert_eq!(album.title, Name::Named("长夜电波".into()));
    assert_eq!(album.title_from, Origin::Folder);
}

/// Loose untagged files at the top of a library folder have no album and are
/// not stitched into one by their artwork.
#[test]
fn files_without_an_album_do_not_merge_by_artwork() {
    let loose = |path: &str| {
        with(covered(path, "x", "a", "unused", "same"), |info| {
            info.tags.album = None;
            info.tags.artist = None;
        })
    };
    let catalog = build_all(&[loose("/m/1.m4a"), loose("/m/2.m4a")]);
    assert!(catalog.albums.iter().all(|a| a.title == Name::Unknown));
    assert_eq!(catalog.albums.len(), 1, "one folder, one group");
    assert_eq!(catalog.albums[0].artist, AlbumArtist::Unknown);
}

// ---- Versions ---------------------------------------------------------------

fn release(path: &str, title: &str, codec: MediaCodec, duration_ms: u64) -> Row {
    with(covered(path, title, "甲", "Album", "c"), |info| {
        info.format = Some(format(codec, duration_ms));
    })
}

/// One song's AC-4, E-AC-3 and APAC releases are one song with three
/// versions, listed in codec order; none of them is dropped.
#[test]
fn releases_in_different_codecs_are_versions_of_one_song() {
    let rows = vec![
        release("/m/甲/Album/song.caf", "Song", MediaCodec::Apac, 200_000),
        release(
            "/m/甲/Album/song (Atmos).m4a",
            "Song (Dolby Atmos)",
            MediaCodec::Eac3,
            200_400,
        ),
        release("/m/甲/Album/song.m4a", "Song", MediaCodec::Ac4, 199_800),
    ];
    let catalog = build_all(&rows);
    assert_eq!(catalog.songs.len(), 1);
    let song = &catalog.songs[0];
    assert_eq!(song.title, "Song", "the plainest title names the song");
    let codecs: Vec<_> = song.versions.iter().map(|v| v.format.codec).collect();
    assert_eq!(
        codecs,
        [MediaCodec::Ac4, MediaCodec::Eac3, MediaCodec::Apac]
    );
    assert_eq!(song.versions[1].title, "Song (Dolby Atmos)");
    assert_eq!(
        catalog.albums[0].codecs,
        [MediaCodec::Ac4, MediaCodec::Eac3, MediaCodec::Apac]
    );
    assert_eq!(catalog.albums[0].versioned(&catalog), 1);
}

/// Same title but clearly different recordings stay apart.
#[test]
fn different_durations_are_different_songs() {
    let rows = vec![
        release("/m/甲/Album/a.m4a", "Song", MediaCodec::Ac4, 200_000),
        release(
            "/m/甲/Album/b.m4a",
            "Song (Extended)",
            MediaCodec::Ac4,
            320_000,
        ),
    ];
    assert_eq!(build_all(&rows).songs.len(), 2);
}

/// Contradicting track numbers mean two songs, whatever the titles say.
#[test]
fn different_track_numbers_are_different_songs() {
    let track = |row: Row, n| with(row, |info| info.tags.track = Some(n));
    let rows = vec![
        track(
            release("/m/甲/Album/a.m4a", "Intro", MediaCodec::Ac4, 60_000),
            1,
        ),
        track(
            release("/m/甲/Album/b.m4a", "Intro", MediaCodec::Ac4, 60_000),
            9,
        ),
    ];
    assert_eq!(build_all(&rows).songs.len(), 2);
}

/// Versions are found within an album, never across albums.
#[test]
fn versions_do_not_cross_albums() {
    let rows = vec![
        release("/m/甲/Album/a.m4a", "Song", MediaCodec::Ac4, 200_000),
        with(
            release("/m/甲/Best/a.m4a", "Song", MediaCodec::Eac3, 200_000),
            |info| {
                info.tags.album = Some("Best".into());
            },
        ),
    ];
    let catalog = build_all(&rows);
    assert_eq!(catalog.albums.len(), 2);
    assert_eq!(catalog.songs.len(), 2);
}

/// Copies of one stream are one version, the one in a library folder first;
/// a different stream with the same tags is a second version.
#[test]
fn only_identical_content_is_folded() {
    let id = |row: Row, id: &str, root: Option<i64>| Row {
        content_id: Some(id.into()),
        root: root.map(RootId),
        ..row
    };
    let rows = vec![
        id(
            release("/x/copy.m4a", "Song", MediaCodec::Ac4, 200_000),
            "c1-a",
            None,
        ),
        id(
            release("/m/甲/Album/song.m4a", "Song", MediaCodec::Ac4, 200_000),
            "c1-a",
            Some(1),
        ),
        id(
            release("/m/甲/Album/remaster.m4a", "Song", MediaCodec::Ac4, 200_000),
            "c1-b",
            Some(1),
        ),
    ];
    let catalog = build_all(&rows);
    assert_eq!(catalog.copies, 1);
    assert_eq!(catalog.songs.len(), 1);
    let versions = &catalog.songs[0].versions;
    assert_eq!(versions.len(), 2);
    let kept = versions.iter().find(|v| v.copies.len() == 1).unwrap();
    assert_eq!(kept.file.path, Path::new("/m/甲/Album/song.m4a"));
    assert_eq!(kept.copies[0].media, rows[0].media);
    assert_eq!(kept.copies[0].path, rows[0].path);
    for row in &rows {
        let (index, version) = catalog.version_for(row.media).unwrap();
        assert_eq!(index, 0);
        assert_eq!(version.content_id, row.content_id);
    }
}

#[test]
fn rows_without_a_supported_stream_are_not_listed() {
    let row = with(at("/m/a/b/1.m4a", "AAC", "a", "b", None), |info| {
        info.format = None;
    });
    let catalog = build_all(&[row]);
    assert!(catalog.songs.is_empty() && catalog.albums.is_empty());
}

#[test]
fn songs_follow_disc_and_track_and_albums_follow_artist_and_title() {
    let numbered = |path: &str, title: &str, album: &str, artist: &str, disc, track| {
        with(at(path, title, artist, album, None), |info| {
            info.tags.disc = disc;
            info.tags.track = track;
        })
    };
    let rows = vec![
        numbered("/m/b/B/3.m4a", "No number", "B", "beta", None, None),
        numbered("/m/b/B/2.m4a", "Two-one", "B", "beta", Some(2), Some(1)),
        numbered("/m/b/B/1.m4a", "One-two", "B", "beta", Some(1), Some(2)),
        numbered("/m/a/A/1.m4a", "Alpha", "A", "Alpha", Some(1), Some(1)),
    ];
    let catalog = build_all(&rows);
    let titles = |album: &Album| -> Vec<&str> {
        album
            .songs
            .iter()
            .map(|&s| catalog.songs[s].title.as_str())
            .collect()
    };
    assert_eq!(catalog.albums[0].title, Name::Named("A".into()));
    assert_eq!(
        titles(&catalog.albums[1]),
        ["One-two", "Two-one", "No number"]
    );
    assert!(catalog.songs.iter().all(|s| {
        catalog.albums[s.album]
            .songs
            .iter()
            .any(|&i| catalog.songs[i].title == s.title)
    }));
}

#[test]
fn title_keys_drop_trailing_notes_only() {
    assert_eq!(
        title_key("Winter Alice（冬日爱丽丝）"),
        title_key("Winter Alice")
    );
    assert_eq!(title_key("Song (Dolby Atmos)"), "song");
    assert_eq!(title_key("Alive ~rearranged~ (活着)"), "alive~rearranged~");
    assert_eq!(title_key("(Intro)"), "(intro)");
}

/// One hundred thousand rows in a thousand album folders, half of them with
/// a second-codec version. Prints how long a rebuild takes; the library
/// thread rebuilds at most every two seconds during a scan.
#[test]
#[ignore = "capacity measurement"]
fn capacity_one_hundred_thousand_rows() {
    let rows: Vec<Row> = (0..100_000u32)
        .map(|i| {
            let (album, track) = (i / 100, i % 100);
            let codec = if track % 2 == 0 {
                MediaCodec::Ac4
            } else {
                MediaCodec::Eac3
            };
            with(
                covered(
                    &format!("/m/Artist {}/Album {album}/{track}.m4a", album % 300),
                    &format!("Song {}", track / 2),
                    &format!("Artist {}", album % 300),
                    &format!("Album {album}"),
                    &format!("cover {album}"),
                ),
                |info| {
                    info.tags.track = Some(u16::try_from(track / 2 + 1).unwrap());
                    info.format = Some(format(codec, 200_000));
                },
            )
        })
        .collect();
    let started = std::time::Instant::now();
    let catalog = build_all(&rows);
    let elapsed = started.elapsed();
    assert_eq!(catalog.albums.len(), 1_000);
    assert_eq!(catalog.songs.len(), 50_000);
    assert!(catalog.songs.iter().all(|s| s.versions.len() == 2));
    eprintln!(
        "capacity: built {} albums, {} songs, {} artists from {} rows in {elapsed:?}",
        catalog.albums.len(),
        catalog.songs.len(),
        catalog.artists.len(),
        rows.len()
    );
}

#[test]
fn discs_same_album_artist_no_cover() {
    let c = build_all(&[
        at(
            "/m/A/01.m4a",
            "One",
            "Artist",
            "Test Disc 1",
            Some("Artist"),
        ),
        at(
            "/m/A/02.m4a",
            "Two",
            "Artist",
            "Test Disc 2",
            Some("Artist"),
        ),
    ]);
    assert_eq!(
        c.albums.len(),
        1,
        "albums={:?}",
        c.albums.iter().map(|a| &a.title).collect::<Vec<_>>()
    );
}

#[test]
fn album_votes_per_song() {
    let c = build_all(&[
        at("/m/A/01.m4a", "One", "A", "Test", None),
        with(at("/m/A/01.ec3", "One", "A", "Test", None), |i| {
            i.format = Some(format(MediaCodec::Eac3, 100_000));
        }),
        at("/m/A/02.m4a", "Two", "B", "Test", None),
    ]);
    assert_eq!(c.songs.len(), 2);
    assert_eq!(c.albums[0].artist, AlbumArtist::Various);
}

// ---- User edits ----------------------------------------------------------

use crate::library::overrides::{Favourites, Overrides, TrackMetadataPatch, TrackOverride};

fn identified(row: Row, id: &str) -> Row {
    Row {
        content_id: Some(id.into()),
        ..row
    }
}

fn album_artist_edit(ids: &[&str], name: &str) -> Overrides {
    ids.iter()
        .map(|id| {
            (
                (*id).to_owned(),
                TrackOverride::default().merged(&TrackMetadataPatch {
                    album_artist: Some(name.into()),
                    ..Default::default()
                }),
            )
        })
        .collect()
}

/// Once the user names one side's album artist, artwork no longer merges it.
#[test]
fn a_user_album_artist_blocks_the_automatic_merge() {
    let rows = vec![
        identified(
            covered("/m/甲/live/1.m4a", "A", "甲", "Live", "same"),
            "c1-a",
        ),
        identified(
            covered("/m/乙/live/1.m4a", "B", "乙", "Live", "same"),
            "c1-b",
        ),
    ];
    let roots = [PathBuf::from("/m")];
    let before = build_with(&rows, &roots, &Overrides::default(), &Favourites::default());
    assert_eq!(
        before.albums.len(),
        1,
        "same name and cover merge by default"
    );
    let after = build_with(
        &rows,
        &roots,
        &album_artist_edit(&["c1-a"], "甲"),
        &Favourites::default(),
    );
    assert_eq!(after.albums.len(), 2);
}

/// An edited album artist regroups the songs: that is how two folders of one
/// album are joined.
#[test]
fn a_user_album_artist_regroups_songs() {
    let rows = vec![
        identified(
            at("/m/Sakuzyo/lang/1.m4a", "A", "Sakuzyo", "Language", None),
            "c1-a",
        ),
        identified(
            at(
                "/m/Sakuzyo (削除)/lang/2.m4a",
                "B",
                "Sakuzyo (削除)",
                "Language",
                None,
            ),
            "c1-b",
        ),
    ];
    let roots = [PathBuf::from("/m")];
    let before = build_with(&rows, &roots, &Overrides::default(), &Favourites::default());
    assert_eq!(before.albums.len(), 2, "two folders stay apart by default");
    let after = build_with(
        &rows,
        &roots,
        &album_artist_edit(&["c1-a", "c1-b"], "Sakuzyo"),
        &Favourites::default(),
    );
    assert_eq!(after.albums.len(), 1);
    assert_eq!(after.albums[0].artist, AlbumArtist::Named("Sakuzyo".into()));
    assert_eq!(after.albums[0].artist_from, Origin::UserEdit);
}

/// An edit wins over the tag and is marked as the user's; a row without a
/// content ID cannot be edited and keeps its tags.
#[test]
fn an_edit_beats_the_tag_and_is_marked() {
    let rows = vec![
        identified(
            at("/m/x/a/1.m4a", "Tagged", "Artist", "Album", None),
            "c1-a",
        ),
        at("/m/x/a/2.m4a", "Unread", "Artist", "Album", None),
    ];
    let edits: Overrides = [(
        "c1-a".to_owned(),
        TrackOverride::default().merged(&TrackMetadataPatch {
            title: Some("Fixed".into()),
            track: Some(Some(3)),
            ..Default::default()
        }),
    )]
    .into_iter()
    .collect();
    let catalog = build_with(
        &rows,
        &[PathBuf::from("/m")],
        &edits,
        &Favourites::default(),
    );
    let fixed = catalog.songs.iter().find(|s| s.title == "Fixed").unwrap();
    assert_eq!(fixed.title_from, Origin::UserEdit);
    assert_eq!(fixed.track, Some(3));
    assert!(catalog.songs.iter().any(|s| s.title == "Unread"));
}

#[test]
fn cover_merge_respects_user_album_artists_in_any_row_order() {
    let mut rows = [
        identified(
            full("/m/a/1.m4a", "1", "A", "Live", Some("A"), Some("cover")),
            "c1-a",
        ),
        identified(
            full(
                "/m/b/2.m4a",
                "2",
                "D",
                "Live",
                Some("D"),
                Some("other cover"),
            ),
            "c1-b",
        ),
        identified(
            full("/m/c/3.m4a", "3", "C", "Live", Some("C"), Some("cover")),
            "c1-c",
        ),
    ];
    let edits = album_artist_edit(&["c1-b"], "A");
    let count = |rows: &[Row]| {
        build_with(rows, &[], &edits, &Favourites::default())
            .albums
            .len()
    };
    let tagged_first = count(&rows);
    rows.swap(0, 1);
    let edited_first = count(&rows);
    assert_eq!((tagged_first, edited_first), (2, 2));
}

#[test]
fn reordering_albums_keeps_artist_favourites_under_another_spelling() {
    let mut rows = [
        identified(at("/m/a/1.m4a", "1", "Muse", "A", Some("Muse")), "c1-a"),
        identified(at("/m/b/2.m4a", "2", "MUSE", "B", Some("MUSE")), "c1-b"),
    ];
    let mut favs = Favourites::default();
    let build = |rows: &[Row], favs: &Favourites| build_with(rows, &[], &Overrides::new(), favs);
    let first = build(&rows, &favs);
    assert_eq!(first.artists.len(), 1);
    favs.artists.insert(first.artists[0].name.clone());
    assert!(build(&rows, &favs).artists[0].favourite);
    Arc::make_mut(&mut rows[0].info).tags.album = Some("Z".to_owned());
    let second = build(&rows, &favs);
    assert_eq!(second.artists.len(), 1);
    assert_eq!(second.artist("Muse").unwrap().name, "MUSE");
    assert!(
        second.artists[0].favourite,
        "{:?} -> {:?}",
        first.artists, second.artists
    );
}

#[test]
fn watched_folder_totals_count_a_song_once_per_available_root() {
    let song = |path: &str, root, missing| {
        let mut row = at(path, "Track", "Artist", "Album", None);
        row.root = Some(RootId(root));
        row.content_id = Some("identical".to_owned());
        row.unavailable = missing;
        row
    };
    let catalog = build_all(&[
        song("/a/one", 1, false),
        song("/a/copy", 1, false),
        song("/b/copy", 2, false),
        song("/c/gone", 3, true),
    ]);
    assert_eq!(
        catalog.folder_counts,
        HashMap::from([(RootId(1), 1), (RootId(2), 1)])
    );
}
