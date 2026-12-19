//! Tags in an MP4 `moov/udta/meta/ilst`. Lyrics, export and the library read
//! them through this one module.
//!
//! Only what the file says is returned: a missing or unreadable item stays
//! `None` and is never filled from the file name here. Falling back is the
//! caller's decision, and the caller records that it fell back.

use macindecode_ac4_mp4::{BoxIter, find_box, find_path};
use serde::{Deserialize, Serialize};

/// Text items longer than this are not titles or names.
const MAX_TEXT_BYTES: usize = 8192;

/// One `data` payload of an `ilst` item, without its 8-byte type and locale
/// header, in file order.
pub struct Item<'a> {
    pub atom: [u8; 4],
    pub data: &'a [u8],
}

/// Every `data` payload under `ilst`, in file order. `moov` is the metadata
/// read by `OpenedMedia::mp4_metadata`.
pub fn items(moov: &[u8]) -> Vec<Item<'_>> {
    let Some(meta) = find_path(moov, &[*b"moov", *b"udta", *b"meta"])
        .or_else(|| find_path(moov, &[*b"moov", *b"meta"]))
    else {
        return Vec::new();
    };
    // `meta` is a full box: skip its version and flags.
    let Some(list) = meta.payload.get(4..).and_then(|p| find_box(p, b"ilst")) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for atom in BoxIter::new(list.payload).map_while(Result::ok) {
        for child in BoxIter::new(atom.payload)
            .map_while(Result::ok)
            .filter(|b| b.is(b"data"))
        {
            if let Some(data) = child.payload.get(8..) {
                found.push(Item {
                    atom: atom.box_type,
                    data,
                });
            }
        }
    }
    found
}

/// The descriptive tags the player shows. Serialized into `media_probe.tags`
/// with absent fields left out, so a later reader can tell "not in the file"
/// from any value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tags {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_total: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disc: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disc_total: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compilation: Option<bool>,
}

impl Tags {
    /// The lyrics reader uses the first nonempty album artist as a fallback.
    /// Track artists still take precedence regardless of item order.
    pub fn from_items(items: &[Item<'_>]) -> Self {
        let mut tags = Self::default();
        for item in items {
            match &item.atom {
                b"\xa9nam" => set_text(&mut tags.title, item.data),
                b"\xa9ART" => set_text(&mut tags.artist, item.data),
                b"aART" if tags.album_artist.is_none() => {
                    set_text(&mut tags.album_artist, item.data);
                }
                b"\xa9alb" => set_text(&mut tags.album, item.data),
                b"\xa9gen" => set_text(&mut tags.genre, item.data),
                b"\xa9day" => {
                    if let Some(year) = text(item.data).and_then(|t| year(&t)) {
                        tags.year = Some(year);
                    }
                }
                b"trkn" => {
                    if let Some((number, total)) = pair(item.data) {
                        (tags.track, tags.track_total) = (number, total);
                    }
                }
                b"disk" => {
                    if let Some((number, total)) = pair(item.data) {
                        (tags.disc, tags.disc_total) = (number, total);
                    }
                }
                b"cpil" => {
                    if let [flag, ..] = item.data {
                        tags.compilation = Some(*flag != 0);
                    }
                }
                _ => {}
            }
        }
        tags
    }

    /// The track artist, or the album artist when the track has none.
    pub fn performer(&self) -> Option<&str> {
        self.artist.as_deref().or(self.album_artist.as_deref())
    }
}

fn text(data: &[u8]) -> Option<String> {
    if data.len() >= MAX_TEXT_BYTES {
        return None;
    }
    let text = std::str::from_utf8(data).ok()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn set_text(field: &mut Option<String>, data: &[u8]) {
    if let Some(value) = text(data) {
        *field = Some(value);
    }
}

/// `©day` holds a year or a full date (`2023`, `2023-05-01T00:00:00Z`).
fn year(text: &str) -> Option<u16> {
    let digits = text.get(..4)?;
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().filter(|year| *year > 0)
}

/// `trkn` and `disk`: two reserved bytes, the number, the total (and for
/// `trkn` two more reserved bytes). Zero means "not set".
fn pair(data: &[u8]) -> Option<(Option<u16>, Option<u16>)> {
    let number = u16::from_be_bytes([*data.get(2)?, *data.get(3)?]);
    let total = match (data.get(4), data.get(5)) {
        (Some(high), Some(low)) => u16::from_be_bytes([*high, *low]),
        _ => 0,
    };
    let set = |value: u16| (value != 0).then_some(value);
    Some((set(number), set(total)))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn atom(tag: [u8; 4], payload: &[u8]) -> Vec<u8> {
        [
            u32::try_from(8 + payload.len())
                .unwrap()
                .to_be_bytes()
                .as_slice(),
            &tag,
            payload,
        ]
        .concat()
    }

    pub(crate) fn data(tag: [u8; 4], value: &[u8]) -> Vec<u8> {
        atom(tag, &atom(*b"data", &[&[0; 8][..], value].concat()))
    }

    /// A `moov` with `udta/meta/ilst` holding `items`.
    pub(crate) fn moov(items: &[Vec<u8>]) -> Vec<u8> {
        let list = atom(*b"ilst", &items.concat());
        atom(
            *b"moov",
            &atom(*b"udta", &atom(*b"meta", &[&[0; 4][..], &list].concat())),
        )
    }

    #[test]
    fn reads_every_field_the_player_shows() {
        let bytes = moov(&[
            data(*b"\xa9nam", b" Night Signal "),
            data(*b"\xa9ART", "白鲸电台".as_bytes()),
            data(*b"aART", b"Various"),
            data(*b"\xa9alb", b"Long Night"),
            data(*b"\xa9gen", b"Indie"),
            data(*b"\xa9day", b"2023-05-01T00:00:00Z"),
            data(*b"trkn", &[0, 0, 0, 3, 0, 10, 0, 0]),
            data(*b"disk", &[0, 0, 0, 1, 0, 0]),
            data(*b"cpil", &[1]),
        ]);
        let tags = Tags::from_items(&items(&bytes));
        assert_eq!(
            tags,
            Tags {
                title: Some("Night Signal".into()),
                artist: Some("白鲸电台".into()),
                album_artist: Some("Various".into()),
                album: Some("Long Night".into()),
                genre: Some("Indie".into()),
                year: Some(2023),
                track: Some(3),
                track_total: Some(10),
                disc: Some(1),
                disc_total: None,
                compilation: Some(true),
            }
        );
        assert_eq!(tags.performer(), Some("白鲸电台"));
    }

    #[test]
    fn missing_or_unreadable_items_stay_empty() {
        let bytes = moov(&[
            data(*b"\xa9nam", b"   "),
            data(*b"\xa9ART", &[0xff, 0xfe]),
            data(*b"aART", b"Album Artist"),
            data(*b"\xa9day", b"May 2023"),
            data(*b"trkn", &[0, 0, 0, 0]),
            data(*b"\xa9alb", &vec![b'a'; MAX_TEXT_BYTES]),
        ]);
        let tags = Tags::from_items(&items(&bytes));
        assert_eq!(tags.title, None);
        assert_eq!(tags.artist, None);
        assert_eq!(tags.performer(), Some("Album Artist"));
        assert_eq!((tags.year, tags.track, tags.album), (None, None, None));
        assert_eq!(serde_json::to_string(&Tags::default()).unwrap(), "{}");
        assert!(items(&atom(*b"moov", &[])).is_empty());
    }

    #[test]
    fn meta_directly_under_moov_is_read_too() {
        let list = atom(*b"ilst", &data(*b"\xa9nam", b"Title"));
        let bytes = atom(*b"moov", &atom(*b"meta", &[&[0; 4][..], &list].concat()));
        assert_eq!(
            Tags::from_items(&items(&bytes)).title.as_deref(),
            Some("Title")
        );
    }
}
