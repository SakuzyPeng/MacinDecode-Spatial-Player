use super::*;
use crate::media::MediaSource;
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/openjoc")
        .join(name)
}

fn id_of(path: &Path) -> Result<String, IdError> {
    let media = MediaSource::new(path).open().unwrap();
    compute(&media, &mut || true)
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn boxed(kind: [u8; 4], payload: &[u8]) -> Vec<u8> {
    [
        u32::try_from(8 + payload.len())
            .unwrap()
            .to_be_bytes()
            .as_slice(),
        &kind,
        payload,
    ]
    .concat()
}

/// Top-level boxes of a file as `(kind, whole box)`.
fn top_level(bytes: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
    let mut boxes = Vec::new();
    let mut offset = 0;
    while offset < bytes.len() {
        let size = u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
        let kind = bytes[offset + 4..offset + 8].try_into().unwrap();
        boxes.push((kind, bytes[offset..offset + size].to_vec()));
        offset += size;
    }
    boxes
}

/// Rebuilds an MP4 with one `stco` entry: `udta` replaced by `udta` (or
/// dropped), `free` bytes of padding before `mdat`, and `moov` first or
/// last. The chunk offset follows `mdat`, as a remuxer's would.
fn remux(original: &[u8], udta: Option<&[u8]>, padding: usize, moov_first: bool) -> Vec<u8> {
    let boxes = top_level(original);
    let get = |kind: &[u8; 4]| boxes.iter().find(|(k, _)| k == kind).unwrap().1.clone();
    let (ftyp, mdat, moov) = (get(b"ftyp"), get(b"mdat"), get(b"moov"));
    let old_mdat = original.windows(4).position(|w| w == b"mdat").unwrap() - 4;
    let mut children = Vec::new();
    let mut offset = 8;
    while offset < moov.len() {
        let size = u32::from_be_bytes(moov[offset..offset + 4].try_into().unwrap()) as usize;
        let child = &moov[offset..offset + size];
        if &child[4..8] == b"udta" {
            if let Some(udta) = udta {
                children.extend(boxed(*b"udta", udta));
            }
        } else {
            children.extend_from_slice(child);
        }
        offset += size;
    }
    let free = if padding > 0 {
        boxed(*b"free", &vec![0; padding])
    } else {
        Vec::new()
    };
    let new_moov_len = 8 + children.len();
    let new_mdat = ftyp.len() + free.len() + if moov_first { new_moov_len } else { 0 };
    let delta = i64::try_from(new_mdat).unwrap() - i64::try_from(old_mdat).unwrap();
    let stco = children.windows(4).position(|w| w == b"stco").unwrap() + 4;
    let entry = stco + 8;
    let chunk = u32::from_be_bytes(children[entry..entry + 4].try_into().unwrap());
    let moved = u32::try_from(i64::from(chunk) + delta).unwrap();
    children[entry..entry + 4].copy_from_slice(&moved.to_be_bytes());
    let moov = boxed(*b"moov", &children);
    if moov_first {
        [ftyp, moov, free, mdat].concat()
    } else {
        [ftyp, free, mdat, moov].concat()
    }
}

fn original_udta(bytes: &[u8]) -> Vec<u8> {
    let start = bytes.windows(4).position(|w| w == b"udta").unwrap() - 4;
    let size = u32::from_be_bytes(bytes[start..start + 4].try_into().unwrap()) as usize;
    bytes[start + 8..start + size].to_vec()
}

#[test]
fn retagging_remuxing_and_moving_keep_the_id() {
    let dir = tempfile::tempdir().unwrap();
    let original = std::fs::read(fixture("edited-screen-joc.m4a")).unwrap();
    let base = id_of(&write(dir.path(), "a.m4a", &original)).unwrap();
    assert!(base.starts_with("c1-") && base.len() == 27, "{base}");

    let udta = original_udta(&original);
    let mut same_length = udta.clone();
    let last = same_length.len() - 1;
    same_length[last] ^= 0x20;
    let longer = [udta.as_slice(), &boxed(*b"free", &[0; 300])].concat();
    let variants = [
        (
            "same-length tag edit",
            remux(&original, Some(&same_length), 0, false),
        ),
        ("longer tags", remux(&original, Some(&longer), 0, false)),
        ("no tags", remux(&original, None, 0, false)),
        ("moov first", remux(&original, Some(&udta), 0, true)),
        (
            "free padding added",
            remux(&original, Some(&udta), 4096, false),
        ),
        (
            "moov first with padding",
            remux(&original, Some(&longer), 64, true),
        ),
    ];
    for (name, bytes) in variants {
        assert_ne!(bytes, original, "{name} must differ on disk");
        let path = write(dir.path(), &format!("{name}.m4a"), &bytes);
        assert_eq!(id_of(&path).unwrap(), base, "{name}");
    }
    let moved = dir.path().join("elsewhere");
    std::fs::create_dir(&moved).unwrap();
    let renamed = moved.join("renamed.m4a");
    std::fs::rename(dir.path().join("a.m4a"), &renamed).unwrap();
    assert_eq!(id_of(&renamed).unwrap(), base);
}

#[test]
fn a_change_anywhere_in_the_audio_changes_the_id() {
    let dir = tempfile::tempdir().unwrap();
    // An MP4 whose second of three access units differs in one byte.
    let original = std::fs::read(fixture("edited-screen-joc.m4a")).unwrap();
    let mdat = original.windows(4).position(|w| w == b"mdat").unwrap() + 4;
    let mut edited = original.clone();
    edited[mdat + 8192 + 4000] ^= 1;
    assert_ne!(
        id_of(&write(dir.path(), "a.m4a", &original)).unwrap(),
        id_of(&write(dir.path(), "b.m4a", &edited)).unwrap()
    );
    // A bare stream of equal length differing only at a quarter of the way
    // in, where a three-point sample would not look.
    let raw = std::fs::read(fixture("seek-history.ec3")).unwrap();
    let mut quarter = raw.clone();
    let at = raw.len() / 4 + 100;
    quarter[at] ^= 1;
    let a = id_of(&write(dir.path(), "a.ec3", &raw)).unwrap();
    let b = id_of(&write(dir.path(), "b.ec3", &quarter)).unwrap();
    assert_ne!(a, b);
    // The same file under another name is the same content.
    assert_eq!(id_of(&write(dir.path(), "c.eac3", &raw)).unwrap(), a);
}

#[test]
fn one_stream_in_two_containers_is_two_ids() {
    let dir = tempfile::tempdir().unwrap();
    let mp4 = std::fs::read(fixture("edited-joc.m4a")).unwrap();
    let mdat = mp4.windows(4).position(|w| w == b"mdat").unwrap() + 4;
    let raw = &mp4[mdat..mdat + 8192];
    assert_ne!(
        id_of(&write(dir.path(), "a.m4a", &mp4)).unwrap(),
        id_of(&write(dir.path(), "a.ec3", raw)).unwrap()
    );
}

#[test]
fn a_cancelled_read_yields_no_id() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        "a.ec3",
        &std::fs::read(fixture("seek-history.ec3")).unwrap(),
    );
    let media = MediaSource::new(&path).open().unwrap();
    assert_eq!(compute(&media, &mut || false), Err(IdError::Cancelled));
}

#[test]
fn a_file_changed_while_read_yields_no_id() {
    let dir = tempfile::tempdir().unwrap();
    let raw = std::fs::read(fixture("seek-history.ec3")).unwrap();
    let path = write(dir.path(), "a.ec3", &raw);
    let media = MediaSource::new(&path).open().unwrap();
    let mut first = true;
    let result = compute(&media, &mut || {
        if first {
            first = false;
            // Rewrite with a different length before the first read.
            std::fs::write(&path, [raw.as_slice(), &[0]].concat()).unwrap();
        }
        true
    });
    assert_eq!(result, Err(IdError::Changed));
}

#[cfg(feature = "decode")]
#[test]
fn apac_in_caf_hashes_its_packets() {
    use crate::apac::test_media::{caf, fixtures, hex};
    let dir = tempfile::tempdir().unwrap();
    let fixture = fixtures()
        .into_iter()
        .find(|f| f["channels"] == 12)
        .unwrap();
    let cookie = hex(fixture["cookie"].as_str().unwrap());
    let packet = hex(fixture["first"].as_str().unwrap());
    let six = id_of(&write(dir.path(), "a.caf", &caf(&cookie, &packet, 6))).unwrap();
    let seven = id_of(&write(dir.path(), "b.caf", &caf(&cookie, &packet, 7))).unwrap();
    assert_ne!(six, seven);
    assert_eq!(
        id_of(&write(dir.path(), "c.caf", &caf(&cookie, &packet, 6))).unwrap(),
        six
    );
}

/// AC-4 has no committed fixture; this runs on a local file
/// (`MACINDECODE_AC4_TEST_MEDIA`, an AC-4 MP4 with its `moov` last and one
/// chunk offset table, as most encoders write).
#[test]
#[ignore = "needs MACINDECODE_AC4_TEST_MEDIA"]
fn ac4_in_mp4_survives_retagging_and_remuxing() {
    let source = std::env::var_os("MACINDECODE_AC4_TEST_MEDIA").expect("set the variable");
    let original = std::fs::read(source).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let base = id_of(&write(dir.path(), "a.m4a", &original)).unwrap();
    for (name, bytes) in [
        ("no tags", remux(&original, None, 0, false)),
        ("moov first", remux(&original, None, 128, true)),
    ] {
        let path = write(dir.path(), &format!("{name}.m4a"), &bytes);
        assert_eq!(id_of(&path).unwrap(), base, "{name}");
    }
}
