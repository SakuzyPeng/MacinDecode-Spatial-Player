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

fn shift_offsets(boxes: &mut [u8], delta: i64) {
    let mut rest = boxes;
    while !rest.is_empty() {
        let item = macindecode_ac4_mp4::BoxIter::new(rest)
            .next()
            .unwrap()
            .unwrap();
        let (kind, header, size) = (item.box_type, item.header_len, item.total_len);
        let (current, tail) = rest.split_at_mut(size);
        rest = tail;
        let payload = &mut current[header..];
        match &kind {
            b"trak" | b"mdia" | b"minf" | b"stbl" => shift_offsets(payload, delta),
            b"stco" => {
                for slot in payload[8..].as_chunks_mut::<4>().0 {
                    let offset = u32::from_be_bytes(*slot);
                    slot.copy_from_slice(
                        &u32::try_from(i64::from(offset) + delta)
                            .unwrap()
                            .to_be_bytes(),
                    );
                }
            }
            b"co64" => {
                for slot in payload[8..].as_chunks_mut::<8>().0 {
                    let offset = u64::from_be_bytes(*slot);
                    slot.copy_from_slice(&offset.checked_add_signed(delta).unwrap().to_be_bytes());
                }
            }
            _ => {}
        }
    }
}

/// Rebuilds a single-mdat MP4 with new tags, padding and box order.
fn remux(original: &[u8], udta: Option<&[u8]>, padding: usize, moov_first: bool) -> Vec<u8> {
    let boxes = top_level(original);
    let get = |kind: &[u8; 4]| boxes.iter().find(|(k, _)| k == kind).unwrap().1.clone();
    let (ftyp, mdat, moov) = (get(b"ftyp"), get(b"mdat"), get(b"moov"));
    let old_mdat = macindecode_ac4_mp4::find_box(original, b"mdat")
        .unwrap()
        .offset;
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
    shift_offsets(&mut children, delta);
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
fn incomplete_sample_tables_never_identify_a_track() {
    let dir = tempfile::tempdir().unwrap();
    let original = std::fs::read(fixture("edited-screen-joc.m4a")).unwrap();
    for (field, offset, value) in [
        (b"udta", 0, *b"mvex"), // nonempty initial segment of a fragmented MP4
        (b"stsz", 12, 0u32.to_be_bytes()), // empty table
        (b"stsz", 8, u32::MAX.to_be_bytes()), // past EOF
        (b"stsc", 20, 2u32.to_be_bytes()), // wrong sample description
    ] {
        let mut bytes = original.clone();
        let at = bytes.windows(4).position(|w| w == field).unwrap() + offset;
        bytes[at..at + 4].copy_from_slice(&value);
        let path = write(dir.path(), "incomplete.m4a", &bytes);
        assert!(
            matches!(id_of(&path), Err(IdError::Unreadable(_))),
            "{field:?}"
        );
    }
}

#[test]
fn a_single_large_unit_can_be_cancelled_mid_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "audio.ec3", &vec![0; BLOCK_BYTES + 1]);
    let media = MediaSource::new(&path).open().unwrap();
    let mut calls = 0;
    let mut gate = || {
        calls += 1;
        calls == 1
    };
    let mut hash = Hasher::new(&mut gate);
    assert_eq!(
        hash.payload(&media, 0, media.file_len(), &mut vec![0; BLOCK_BYTES]),
        Err(IdError::Cancelled)
    );
    assert_eq!(calls, 2);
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
fn a_concurrent_write_cannot_mix_file_versions_in_a_content_id() {
    let dir = tempfile::tempdir().unwrap();
    let mut raw = std::fs::read(fixture("seek-history.ec3")).unwrap();
    raw.resize(BLOCK_BYTES + 1, 0);
    let path = write(dir.path(), "a.ec3", &raw);
    let media = MediaSource::new(&path).open().unwrap();
    #[cfg(target_os = "windows")]
    let expected = Ok(compute(&media, &mut || true).unwrap());
    #[cfg(not(target_os = "windows"))]
    let expected = Err(IdError::Changed);

    let mut blocks = 0;
    let result = compute(&media, &mut || {
        blocks += 1;
        if blocks == 2 {
            // Windows denies in-place writers while the read handle is open.
            // Elsewhere the next read must detect the length change.
            let write = std::fs::write(&path, b"changed");
            #[cfg(target_os = "windows")]
            assert_eq!(write.unwrap_err().raw_os_error(), Some(32)); // ERROR_SHARING_VIOLATION
            #[cfg(not(target_os = "windows"))]
            write.unwrap();
        }
        true
    });
    assert_eq!(blocks, 2);
    assert_eq!(result, expected);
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
/// (`MACINDECODE_AC4_TEST_MEDIA`, an AC-4 MP4 with one `mdat`).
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
