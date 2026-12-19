//! The user's corrections to a song's metadata, and their favourites.
//!
//! Ported from Shannon Player, `core/src/overrides.rs` and the favourite model
//! of `core/src/collections.rs`, at commit `41cec0c`, with their tests. The
//! original's reasoning holds here unchanged:
//!
//! 1. **Keyed by content ID** (`media::content_id`). The ID survives moving,
//!    renaming and retagging a file, so an edit is not lost by tidying a
//!    folder. An album's key is derived from its members and changes when they
//!    change, so an album edit is written as one record per song.
//! 2. **Only edited fields are stored.** `None` means "use the file's value",
//!    so a field nobody touched still follows a better tag found on a rescan.
//! 3. **Audio files are never written.** Edits live in the library database.
//!
//! What differs: Spatial also edits the year and the genre, and the legacy
//! JSON loader is gone (the library has always kept these in SQLite).
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Deserializer, Serialize};

/// One song's corrections. A `None` field uses the scanned value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackOverride {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// Regroups the song: two folders of one album become one album when their
    /// album artists agree.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disc: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track: Option<u16>,
}

/// One edit request.
///
/// Modelled apart from [`TrackOverride`]: a stored value has two states,
/// overridden or not, while a patch has three, untouched, reverted or set.
/// Text uses the empty string to revert; numbers use a nested `Option`, which
/// serde maps as absent = untouched, `null` = revert, a number = set.
#[allow(
    clippy::option_option,
    reason = "absent, null and a number are the three states the patch has to carry"
)]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackMetadataPatch {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub year: Option<Option<u16>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub disc: Option<Option<u16>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub track: Option<Option<u16>>,
}

/// serde reads both an absent field and an explicit `null` as the outer
/// `None`; a patch has to tell them apart.
#[allow(
    clippy::option_option,
    reason = "the outer level is whether the field was present"
)]
fn deserialize_double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

impl TrackMetadataPatch {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl TrackOverride {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Blank text means "no override": clearing a field reverts it rather
    /// than setting a title to nothing.
    fn normalized(mut self) -> Self {
        for slot in [
            &mut self.title,
            &mut self.artist,
            &mut self.album,
            &mut self.album_artist,
            &mut self.genre,
        ] {
            *slot = slot
                .take()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty());
        }
        self
    }

    /// Merge a patch, field by field: absent keeps, empty text or `null`
    /// reverts, a value sets. Three states are what let a user revert one
    /// field without reverting the rest.
    #[must_use]
    pub fn merged(mut self, patch: &TrackMetadataPatch) -> Self {
        let text = |slot: &mut Option<String>, value: &Option<String>| {
            if let Some(value) = value {
                *slot = Some(value.trim().to_owned()).filter(|v| !v.is_empty());
            }
        };
        text(&mut self.title, &patch.title);
        text(&mut self.artist, &patch.artist);
        text(&mut self.album, &patch.album);
        text(&mut self.album_artist, &patch.album_artist);
        text(&mut self.genre, &patch.genre);
        for (slot, value) in [
            (&mut self.year, patch.year),
            (&mut self.disc, patch.disc),
            (&mut self.track, patch.track),
        ] {
            if let Some(value) = value {
                *slot = value;
            }
        }
        self.normalized()
    }
}

/// Every override, by content ID.
pub type Overrides = HashMap<String, TrackOverride>;

/// The user's favourites. The three kinds are kept apart because their keys
/// are not the same kind of thing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Favourites {
    /// Songs, by content ID.
    pub tracks: HashSet<String>,
    /// Albums, each as the content IDs of all its songs when it was added.
    /// The group's boundary matters: unfavouriting an album whose songs are
    /// partly missing must remove the whole group, or the missing songs bring
    /// the favourite back when they return.
    pub album_groups: Vec<HashSet<String>>,
    /// Artists, by name: nothing steadier names an artist, so renaming one
    /// loses the favourite. The original records the same limit.
    pub artists: HashSet<String>,
}

impl Favourites {
    /// An album counts as a favourite when any of its songs is in any group.
    /// "Any" rather than "all": an album gains and loses songs, and neither
    /// should drop the favourite.
    pub fn has_album<'a>(&self, content_ids: impl IntoIterator<Item = &'a str>) -> bool {
        let ids: Vec<&str> = content_ids.into_iter().collect();
        self.album_groups
            .iter()
            .any(|group| ids.iter().any(|id| group.contains(*id)))
    }
}

#[cfg(test)]
mod tests;
