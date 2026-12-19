//! Ported from Shannon Player's `core/src/overrides.rs` tests (`41cec0c`).
use super::*;

fn set(field: impl FnOnce(&mut TrackOverride)) -> TrackOverride {
    let mut value = TrackOverride::default();
    field(&mut value);
    value
}

#[test]
fn an_override_emptied_by_a_patch_is_empty() {
    let value = set(|o| o.title = Some("Edited".into())).merged(&TrackMetadataPatch {
        title: Some(String::new()),
        ..Default::default()
    });
    assert!(value.is_empty(), "an empty override is removed, not stored");
}

/// Clearing a field reverts it; it does not set the title to nothing.
#[test]
fn blank_text_counts_as_no_override() {
    let value = TrackOverride::default().merged(&TrackMetadataPatch {
        title: Some("   ".into()),
        ..Default::default()
    });
    assert!(value.is_empty());
}

#[test]
fn a_merge_keeps_untouched_fields() {
    let value = set(|o| o.artist = Some("白鲸电台".into())).merged(&TrackMetadataPatch {
        album: Some("长夜电波".into()),
        ..Default::default()
    });
    assert_eq!(value.artist.as_deref(), Some("白鲸电台"));
    assert_eq!(value.album.as_deref(), Some("长夜电波"));
}

/// Leaving a field alone and clearing it are two intentions.
#[test]
fn a_merge_tells_untouched_from_cleared() {
    let value = set(|o| {
        o.artist = Some("Mine".into());
        o.album = Some("Mine too".into());
    });
    let value = value.merged(&TrackMetadataPatch {
        album: Some("Again".into()),
        ..Default::default()
    });
    assert_eq!(value.artist.as_deref(), Some("Mine"));
    let value = value.merged(&TrackMetadataPatch {
        artist: Some(String::new()),
        ..Default::default()
    });
    assert_eq!(value.artist, None, "clearing reverts that field");
    assert_eq!(value.album.as_deref(), Some("Again"), "the others stay");
    let value = value.merged(&TrackMetadataPatch {
        album: Some("  ".into()),
        ..Default::default()
    });
    assert!(value.is_empty(), "all reverted, nothing left");
}

#[test]
fn a_numeric_patch_tells_untouched_cleared_and_set_apart() {
    let untouched: TrackMetadataPatch = serde_json::from_str("{}").unwrap();
    let cleared: TrackMetadataPatch =
        serde_json::from_str(r#"{"disc":null,"track":null,"year":null}"#).unwrap();
    let changed: TrackMetadataPatch =
        serde_json::from_str(r#"{"disc":2,"track":7,"year":2023}"#).unwrap();
    assert_eq!(
        (untouched.disc, untouched.track, untouched.year),
        (None, None, None)
    );
    assert_eq!(
        (cleared.disc, cleared.track, cleared.year),
        (Some(None), Some(None), Some(None))
    );
    assert_eq!(
        (changed.disc, changed.track, changed.year),
        (Some(Some(2)), Some(Some(7)), Some(Some(2023)))
    );
}

#[test]
fn one_numeric_override_clears_without_touching_the_other() {
    let value = set(|o| {
        o.disc = Some(2);
        o.track = Some(7);
    })
    .merged(&TrackMetadataPatch {
        disc: Some(None),
        ..Default::default()
    });
    assert_eq!((value.disc, value.track), (None, Some(7)));
}

#[test]
fn a_stored_override_round_trips_through_json() {
    let value = set(|o| {
        o.album_artist = Some("Various".into());
        o.year = Some(1999);
    });
    let json = serde_json::to_string(&value).unwrap();
    assert_eq!(json, r#"{"album_artist":"Various","year":1999}"#);
    assert_eq!(serde_json::from_str::<TrackOverride>(&json).unwrap(), value);
}

#[test]
fn an_album_is_a_favourite_when_any_song_is_in_any_group() {
    let favourites = Favourites {
        album_groups: vec![["a", "b", "c"].map(String::from).into_iter().collect()],
        ..Default::default()
    };
    assert!(favourites.has_album(["b"]));
    assert!(favourites.has_album(["x", "c"]));
    assert!(!favourites.has_album(["x"]));
}
