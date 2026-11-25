//! Select an unencrypted `EC3SampleEntry` from the audio track's stsd.
//! AC-4 selection runs first; an existing APAC track keeps its normal route.
use macindecode_ac4_mp4::{BoxIter, Mp4Box, find_box, find_path};

pub(crate) type Track<'a> = (Mp4Box<'a>, Mp4Box<'a>, Mp4Box<'a>, u32);

pub(crate) fn track(bytes: &[u8]) -> Result<Option<Track<'_>>, String> {
    let moov = find_box(bytes, b"moov").ok_or("Missing movie metadata")?;
    let mut selected = None;
    let mut multiple = false;
    let mut encrypted = false;
    for child in BoxIter::new(moov.payload) {
        let trak = child.map_err(|e| e.to_string())?;
        if !trak.is(b"trak") {
            continue;
        }
        let Some(mdia) = find_box(trak.payload, b"mdia") else {
            continue;
        };
        if find_box(mdia.payload, b"hdlr").is_none_or(|h| h.payload.get(8..12) != Some(b"soun")) {
            continue;
        }
        let Some(stsd) = find_path(mdia.payload, &[*b"minf", *b"stbl", *b"stsd"]) else {
            continue;
        };
        let entries = stsd
            .payload
            .get(8..)
            .ok_or("Truncated audio sample description")?;
        for (i, entry) in BoxIter::new(entries).enumerate() {
            let entry = entry.map_err(|e| e.to_string())?;
            if entry.is(b"apac") {
                return Ok(None);
            }
            if entry.is(b"enca")
                && entry
                    .payload
                    .get(28..)
                    .and_then(|children| find_path(children, &[*b"sinf", *b"frma"]))
                    .is_some_and(|b| b.payload == b"ec-3")
            {
                encrypted = true;
            }
            if entry.is(b"ec-3") {
                multiple |= selected.is_some();
                selected = Some((
                    trak.clone(),
                    mdia.clone(),
                    entry,
                    u32::try_from(i + 1).map_err(|e| e.to_string())?,
                ));
            }
        }
    }
    if multiple {
        return Err(
            "Multiple E-AC-3 tracks or sample descriptions require a track selection".into(),
        );
    }
    if selected.is_none() && encrypted {
        return Err("Encrypted E-AC-3 tracks are unsupported".into());
    }
    Ok(selected)
}

/// Annex J may start with an original-syntax AC-3 core. Verify the dependent
/// E-AC-3 header at its declared boundary before selecting this codec.
#[cfg(feature = "openjoc")]
pub(super) fn legacy_carrier(
    reader: &mut std::fs::File,
    prefix: &[u8],
    length: u64,
) -> std::io::Result<bool> {
    use openjoc_eac3::{StreamType, parse_syncframe_header};
    use std::io::{Read, Seek, SeekFrom};
    let Ok(core) = parse_syncframe_header(prefix) else {
        return Ok(false);
    };
    let offset = core.frame_size as u64;
    if core.sample_rate != 48_000 || length.saturating_sub(offset) < 8 {
        return Ok(false);
    }
    reader.seek(SeekFrom::Start(offset))?;
    let mut header = [0u8; 8];
    reader.read_exact(&mut header)?;
    Ok(parse_syncframe_header(&header).is_ok_and(|d| {
        d.stream_type == StreamType::Dependent
            && d.substream_id == 0
            && d.sample_rate == core.sample_rate
            && d.samples == core.samples
    }))
}
