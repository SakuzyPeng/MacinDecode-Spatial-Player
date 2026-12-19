//! Content ID `c1`: a hash of the selected audio track's coded data, so a
//! file keeps its identity when it is renamed, moved, retagged or remuxed
//! with a different box layout (`docs/PLAYLISTS.md`, "内容 ID").
//!
//! Every byte of the track is read. Sampling a few places would be cheaper,
//! but two versions of equal length can differ only where nothing was
//! sampled, and an ID decides where a user's edits and favourites go.
//!
//! **Frozen once released.** Changing an input, its order or the track
//! selection changes every ID; that needs a `c2` alongside this function,
//! never an edit to it.
//!
//! Inputs, in order, each variable-length field preceded by its length as a
//! big-endian `u64`:
//!
//! 1. the version tag `content-id-v1`;
//! 2. the container kind (`mp4`, `caf` or `raw`), so one stream in two
//!    containers is two tracks;
//! 3. the codec configuration: the `dac4` or `dec3` payload, the APAC magic
//!    cookie (and for CAF the `desc` chunk), nothing for a bare stream;
//! 4. the sample rate as a big-endian `u32` (zero for a bare stream);
//! 5. the unit count as a big-endian `u64`: access units, packets, or for a
//!    bare stream the file length;
//! 6. every unit's payload in table order, each with its length; a bare
//!    stream's bytes as one field.

use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;

use macindecode_ac4_mp4::{AUDIO_SAMPLE_ENTRY_LEN, Ac4Mp4Metadata, SampleTable, find_path};
use sha2::{Digest, Sha256};

use super::{MediaCodec, OpenedMedia, ec3};

const VERSION_TAG: &[u8] = b"content-id-v1";

/// Bytes read between two calls to the gate: the point where a scan can
/// pause for playback or stop.
pub const BLOCK_BYTES: usize = 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum IdError {
    /// The gate said stop.
    Cancelled,
    /// The file changed while it was read; try again later.
    Changed,
    /// Not a stream the player can select a track from.
    Unreadable(String),
}

/// Computes the content ID of an opened file. `gate` is called before each
/// block of about [`BLOCK_BYTES`]; it may block while playback needs the
/// disk and returns `false` to cancel. A partial read never yields an ID.
pub fn compute(
    media: &Arc<OpenedMedia>,
    gate: &mut dyn FnMut() -> bool,
) -> Result<String, IdError> {
    let mut hash = Hasher::new(gate);
    hash.field(VERSION_TAG);
    if media.is_mp4() {
        let metadata = media.mp4_metadata().map_err(IdError::Unreadable)?;
        // The movie's sample table can describe just an initial segment.
        // Never identify a fragmented track from that subset.
        if find_path(&metadata.bytes, &[*b"moov", *b"mvex"]).is_some() {
            return Err(IdError::Unreadable("Fragmented MP4".into()));
        }
    }
    if media.raw || media.raw_ec3 {
        raw(media, &mut hash)?;
    } else if media.caf || media.codec().map_err(IdError::Unreadable)? == MediaCodec::Apac {
        apac(media, &mut hash)?;
    } else {
        mp4(media, &mut hash)?;
    }
    let digest = hash.sha.finalize();
    let mut id = String::from("c1-");
    for byte in &digest[..12] {
        use std::fmt::Write as _;
        let _ = write!(id, "{byte:02x}");
    }
    Ok(id)
}

struct Hasher<'a> {
    sha: Sha256,
    gate: &'a mut dyn FnMut() -> bool,
    since_gate: usize,
}

impl<'a> Hasher<'a> {
    fn new(gate: &'a mut dyn FnMut() -> bool) -> Self {
        Self {
            sha: Sha256::new(),
            gate,
            since_gate: BLOCK_BYTES,
        }
    }

    fn field(&mut self, bytes: &[u8]) {
        self.sha.update((bytes.len() as u64).to_be_bytes());
        self.sha.update(bytes);
    }

    /// Asks the gate before the next block once a block's worth was read.
    fn pace(&mut self, bytes: usize) -> Result<(), IdError> {
        if self.since_gate >= BLOCK_BYTES {
            if !(self.gate)() {
                return Err(IdError::Cancelled);
            }
            self.since_gate = 0;
        }
        self.since_gate += bytes;
        Ok(())
    }

    /// Stream one length-prefixed field without allocating a sample-sized
    /// buffer. A single access unit can span several cancellation points.
    fn payload(
        &mut self,
        media: &OpenedMedia,
        mut offset: u64,
        mut size: u64,
        buffer: &mut [u8],
    ) -> Result<(), IdError> {
        if size == 0 || size > media.file_len().saturating_sub(offset) {
            return Err(IdError::Unreadable("Invalid audio sample range".into()));
        }
        self.sha.update(size.to_be_bytes());
        while size > 0 {
            let remaining = BLOCK_BYTES - self.since_gate % BLOCK_BYTES;
            let n = usize::try_from(size)
                .unwrap_or(usize::MAX)
                .min(remaining)
                .min(buffer.len());
            self.pace(n)?;
            let block = &mut buffer[..n];
            if media.read_at(offset, block).map_err(|e| read_error(&e))? != n {
                return Err(IdError::Changed);
            }
            self.sha.update(block);
            offset += n as u64;
            size -= n as u64;
        }
        Ok(())
    }
}

/// Any read error after a successful open: the stamp check inside
/// `read_at` reports a file that changed underneath.
fn read_error(error: &std::io::Error) -> IdError {
    if error.kind() == std::io::ErrorKind::InvalidData
        && error.to_string().contains("changed on disk")
    {
        IdError::Changed
    } else {
        IdError::Unreadable(error.to_string())
    }
}

fn raw(media: &Arc<OpenedMedia>, hash: &mut Hasher<'_>) -> Result<(), IdError> {
    hash.field(b"raw");
    hash.field(&[]);
    hash.sha.update(0u32.to_be_bytes());
    let length = media.file_len();
    // The unit count, then the one field's length prefix: both are the
    // file length.
    hash.sha.update(length.to_be_bytes());
    hash.payload(media, 0, length, &mut vec![0; BLOCK_BYTES])
}

fn mp4(media: &Arc<OpenedMedia>, hash: &mut Hasher<'_>) -> Result<(), IdError> {
    let metadata = media.mp4_metadata().map_err(IdError::Unreadable)?;
    let moov = metadata.bytes.as_slice();
    // The track playback would select: AC-4 first, then E-AC-3 (APAC went
    // to `apac` already).
    let (stbl, config, entry, description) = match media.codec().map_err(IdError::Unreadable)? {
        MediaCodec::Ac4 => {
            let parsed =
                Ac4Mp4Metadata::parse(moov).map_err(|e| IdError::Unreadable(e.to_string()))?;
            let track = parsed.track();
            let config = track
                .sample_entry
                .dac4()
                .ok_or_else(|| IdError::Unreadable("Missing dac4".into()))?
                .payload;
            (
                track.stbl.payload,
                config,
                track.sample_entry.entry.payload,
                track.sample_entry.index,
            )
        }
        MediaCodec::Eac3 => {
            let (_, track_media, entry, index) = ec3::track(moov)
                .map_err(IdError::Unreadable)?
                .ok_or_else(|| IdError::Unreadable("No E-AC-3 track".into()))?;
            let stbl = find_path(track_media.payload, &[*b"minf", *b"stbl"])
                .ok_or_else(|| IdError::Unreadable("Missing sample table".into()))?;
            let config = entry
                .payload
                .get(AUDIO_SAMPLE_ENTRY_LEN..)
                .and_then(|children| macindecode_ac4_mp4::find_box(children, b"dec3"))
                .ok_or_else(|| IdError::Unreadable("Missing dec3".into()))?
                .payload;
            (stbl.payload, config, entry.payload, index)
        }
        MediaCodec::Apac => {
            return Err(IdError::Unreadable(
                "APAC goes through its container".into(),
            ));
        }
    };
    let table = SampleTable::parse(stbl).map_err(|e| IdError::Unreadable(e.to_string()))?;
    // AudioSampleEntry: the 16.16 sample rate ends its fixed fields.
    let rate = entry.get(24..28).map_or(0, |bytes| {
        u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) >> 16
    });
    if table.sample_count() == 0 {
        return Err(IdError::Unreadable("Empty audio sample table".into()));
    }
    hash.field(b"mp4");
    hash.field(config);
    hash.sha.update(rate.to_be_bytes());
    hash.sha
        .update(u64::from(table.sample_count()).to_be_bytes());
    let mut buffer = vec![0; BLOCK_BYTES];
    for unit in table.iter() {
        let unit = unit.map_err(|e| IdError::Unreadable(e.to_string()))?;
        if unit.sample_description_index != description {
            return Err(IdError::Unreadable(
                "Audio sample description changed".into(),
            ));
        }
        hash.payload(media, unit.offset, u64::from(unit.size), &mut buffer)?;
    }
    Ok(())
}

fn apac(media: &Arc<OpenedMedia>, hash: &mut Hasher<'_>) -> Result<(), IdError> {
    let source = crate::apac::Source::new(media, Arc::new(|| false));
    let mut opened =
        apac_container::Media::open(source).map_err(|e| IdError::Unreadable(e.to_string()))?;
    let caf = opened.container() == "caf";
    if opened.track().packet_count == 0 {
        return Err(IdError::Unreadable("Empty APAC packet table".into()));
    }
    let mut config = Vec::new();
    if caf {
        config.extend(
            caf_chunk(media, *b"desc")
                .ok_or_else(|| IdError::Unreadable("Missing CAF desc chunk".into()))?,
        );
    }
    config.extend_from_slice(&opened.track().cookie);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "apac-container validates the rate as a positive integer"
    )]
    let rate = opened.track().sample_rate as u32;
    hash.field(if caf { b"caf" } else { b"mp4" });
    hash.field(&config);
    hash.sha.update(rate.to_be_bytes());
    hash.sha.update(opened.track().packet_count.to_be_bytes());
    let mut cursor = opened.start();
    let mut packet = Vec::new();
    loop {
        hash.pace(packet.len().max(1))?;
        match opened.read_packet(&mut cursor, &mut packet) {
            Ok(Some(_)) => hash.field(&packet),
            Ok(None) => break,
            Err(error) => {
                let text = error.to_string();
                return Err(if text.contains("changed on disk") {
                    IdError::Changed
                } else {
                    IdError::Unreadable(text)
                });
            }
        }
    }
    Ok(())
}

/// The raw bytes of the first CAF chunk of `kind`, read through the opened
/// file so the stamp check covers them.
fn caf_chunk(media: &Arc<OpenedMedia>, kind: [u8; 4]) -> Option<Vec<u8>> {
    let mut cursor = media.cursor();
    cursor.seek(SeekFrom::Start(8)).ok()?;
    loop {
        let mut header = [0; 12];
        cursor.read_exact(&mut header).ok()?;
        let size = u64::try_from(i64::from_be_bytes(header[4..12].try_into().ok()?)).ok()?;
        if header[..4] == kind {
            let mut chunk = vec![0; usize::try_from(size.min(1024 * 1024)).ok()?];
            cursor.read_exact(&mut chunk).ok()?;
            return Some(chunk);
        }
        cursor
            .seek(SeekFrom::Current(i64::try_from(size).ok()?))
            .ok()?;
    }
}

#[cfg(test)]
mod tests;
