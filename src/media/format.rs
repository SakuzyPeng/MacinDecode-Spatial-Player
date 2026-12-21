//! A format summary read from container headers, without decoding.
//!
//! This is what a list row shows beside a title. It says what the container
//! *declares*; how a stream actually plays is decided by its first access unit
//! and shown in the playback status, and the inspection report wins wherever
//! the two disagree. A field that cannot be read without decoding stays `None`.

use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;

use macindecode_ac4_mp4::{
    AUDIO_SAMPLE_ENTRY_LEN, Ac4Mp4Metadata, BoxIter, HeaderTiming, Mp4Box, find_box, find_path,
    parse_edit_list, parse_header_timing, presentation_timing,
};
use serde::{Deserialize, Serialize};

use super::{MediaCodec, OpenedMedia, ec3, tags::Tags};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Container {
    Mp4,
    Caf,
    /// A bare `.ac4`, `.ec3` or `.eac3` stream.
    Raw,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Format {
    pub codec: MediaCodec,
    pub container: Container,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<u32>,
    /// The `data_rate` declared by an E-AC-3 sample entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_rate_kbps: Option<u16>,
    /// From the container. A bare stream has none until it is counted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    /// A speaker layout such as `5.1` or `7.1.4`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    /// Channels in that layout, LFE included.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channels: Option<u16>,
    /// Higher-order ambisonics instead of a speaker layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ambisonic_order: Option<u32>,
    /// E-AC-3 in MP4 whose `dec3` declares joint object coding.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub joc: bool,
    /// The object count `dec3` declares alongside JOC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub objects: Option<u16>,
    /// AC-4 presentations in the DSI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentations: Option<u16>,
}

impl Format {
    pub(crate) const fn new(codec: MediaCodec, container: Container) -> Self {
        Self {
            codec,
            container,
            sample_rate: None,
            data_rate_kbps: None,
            duration_ms: None,
            layout: None,
            channels: None,
            ambisonic_order: None,
            joc: false,
            objects: None,
            presentations: None,
        }
    }
}

/// Reads the summary of an opened file. Tags in a CAF `info` chunk come back
/// too; MP4 tags are read through [`super::tags`] from the same metadata.
pub fn probe(media: &Arc<OpenedMedia>) -> Result<(Format, Tags), String> {
    let codec = media.codec()?;
    if media.raw || media.raw_ec3 {
        let mut prefix = [0; 64];
        let count = media
            .read_at(0, &mut prefix)
            .map_err(|error| error.to_string())?;
        let prefix = &prefix[..count];
        let mut format = Format::new(codec, Container::Raw);
        format.sample_rate = if media.raw {
            raw_ac4_sample_rate(prefix)
        } else {
            raw_ec3_sample_rate(prefix)
        };
        return Ok((format, Tags::default()));
    }
    if media.caf || codec == MediaCodec::Apac {
        let container = if media.caf {
            Container::Caf
        } else {
            Container::Mp4
        };
        let mut format = apac(media, container)?;
        let tags = if media.caf {
            caf_info(media).unwrap_or_default()
        } else {
            Tags::default()
        };
        format.container = container;
        return Ok((format, tags));
    }
    let metadata = media.mp4_metadata()?;
    let format = match codec {
        MediaCodec::Ac4 => ac4_mp4(&metadata.bytes)?,
        MediaCodec::Eac3 => eac3_mp4(&metadata.bytes)?,
        MediaCodec::Apac => unreachable!("handled above"),
    };
    Ok((format, Tags::default()))
}

fn milliseconds(duration: u64, timescale: u32) -> Option<u64> {
    (timescale != 0).then(|| {
        u64::try_from(u128::from(duration) * 1000 / u128::from(timescale)).unwrap_or(u64::MAX)
    })
}

fn ac4_mp4(moov: &[u8]) -> Result<Format, String> {
    let metadata = Ac4Mp4Metadata::parse(moov).map_err(|error| error.to_string())?;
    let mut format = Format::new(MediaCodec::Ac4, Container::Mp4);
    let dsi = metadata.dsi();
    format.sample_rate = Some(dsi.base_sampling_frequency.hz());
    format.presentations = Some(dsi.n_presentations);
    let track = metadata.track();
    format.duration_ms = mp4_duration_ms(moov, &track.trak, &track.mdia, metadata.media_timing());
    Ok(format)
}

fn eac3_mp4(moov: &[u8]) -> Result<Format, String> {
    let mut format = Format::new(MediaCodec::Eac3, Container::Mp4);
    let Some((trak, mdia, entry, _)) = ec3::track(moov)? else {
        return Ok(format);
    };
    if let Some(mdhd) = find_box(mdia.payload, b"mdhd")
        && let Ok(timing) = parse_header_timing(*b"mdhd", mdhd.payload)
    {
        format.duration_ms = mp4_duration_ms(moov, &trak, &mdia, timing);
    }
    if let Some(dec3) = entry
        .payload
        .get(AUDIO_SAMPLE_ENTRY_LEN..)
        .and_then(|children| {
            BoxIter::new(children)
                .map_while(Result::ok)
                .find(|b| b.is(b"dec3"))
        })
        && let Some(declared) = Dec3::parse(dec3.payload)
    {
        format.sample_rate = declared.sample_rate;
        format.data_rate_kbps = declared.data_rate_kbps;
        format.layout = Some(declared.layout());
        format.channels = Some(declared.channels());
        format.joc = declared.joc;
        format.objects = declared.objects;
    }
    Ok(format)
}

/// Use the same presentation timeline as playback. An edit can trim the
/// track or add leading silence even when mdhd and stts both report zero.
fn mp4_duration_ms(
    moov: &[u8],
    trak: &Mp4Box<'_>,
    mdia: &Mp4Box<'_>,
    clock: HeaderTiming,
) -> Option<u64> {
    if let Some(elst) = find_path(trak.payload, &[*b"edts", *b"elst"]) {
        let mut edits = super::MP4_EDIT_BUFFER;
        let count = parse_edit_list(elst.payload, &mut edits).ok()?;
        if count > 0 {
            let mvhd = find_path(moov, &[*b"moov", *b"mvhd"])?;
            let movie = parse_header_timing(*b"mvhd", mvhd.payload).ok()?;
            let timing = presentation_timing(clock, movie.timescale, &edits[..count]).ok()?;
            return milliseconds(timing.presented_duration, clock.timescale);
        }
    }
    let duration = if clock.duration == 0 {
        let stts = find_path(mdia.payload, &[*b"minf", *b"stbl", *b"stts"])?;
        stts_duration(stts.payload)?
    } else {
        clock.duration
    };
    milliseconds(duration, clock.timescale).filter(|_| duration > 0)
}

/// The sum of a time-to-sample table: `(count, delta)` pairs after the full
/// box header and the entry count.
fn stts_duration(payload: &[u8]) -> Option<u64> {
    let count = u32::from_be_bytes(payload.get(4..8)?.try_into().ok()?);
    let entries = payload.get(8..)?.as_chunks::<8>().0;
    let mut total = 0u64;
    for entry in entries.get(..usize::try_from(count).ok()?)? {
        let (count, delta) = entry.split_at(4);
        let samples = u64::from(u32::from_be_bytes(count.try_into().ok()?));
        let delta = u64::from(u32::from_be_bytes(delta.try_into().ok()?));
        total = total.checked_add(samples.checked_mul(delta)?)?;
    }
    Some(total)
}

fn apac(media: &Arc<OpenedMedia>, container: Container) -> Result<Format, String> {
    let source = crate::apac::Source::new(media, Arc::new(|| false));
    let opened = apac_container::Media::open(source).map_err(|error| error.to_string())?;
    let track = opened.track();
    let mut format = Format::new(MediaCodec::Apac, container);
    // The container only accepts integral rates.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "apac-container validates the rate as a positive integer"
    )]
    let rate = track.sample_rate as u32;
    format.sample_rate = Some(rate);
    format.channels = u16::try_from(track.channels).ok();
    format.ambisonic_order = track.layout.ambisonic_order;
    if format.ambisonic_order.is_none() {
        format.layout = crate::apac::Layout::from_core(&track.layout, track.channels)
            .ok()
            .map(|layout| layout.name.to_owned());
    }
    format.duration_ms = u64::try_from(track.table.valid_frames)
        .ok()
        .and_then(|frames| milliseconds(frames, rate));
    Ok(format)
}

/// The fields of an `EC3SpecificBox` the summary uses (ETSI TS 102 366 F.6).
#[derive(Debug, PartialEq, Eq)]
struct Dec3 {
    data_rate_kbps: Option<u16>,
    sample_rate: Option<u32>,
    /// Full-bandwidth channels of the first independent substream, plus
    /// those its dependent substreams add.
    main: u16,
    height: u16,
    lfe: u16,
    joc: bool,
    objects: Option<u16>,
}

impl Dec3 {
    fn parse(payload: &[u8]) -> Option<Self> {
        let mut bits = Bits::new(payload);
        let data_rate_kbps = u16::try_from(bits.read(13)?).ok().filter(|&rate| rate > 0);
        let independent = bits.read(3)? + 1;
        let mut first = None;
        for _ in 0..independent {
            let fscod = bits.read(2)?;
            bits.skip(5 + 1 + 1 + 3)?; // bsid, reserved, asvc, bsmod
            let acmod = bits.read(3)?;
            let lfeon = bits.read(1)?;
            bits.skip(3)?;
            let dependent = bits.read(4)?;
            let chan_loc = if dependent > 0 {
                bits.read(9)?
            } else {
                bits.skip(1)?;
                0
            };
            first.get_or_insert((fscod, acmod, lfeon, chan_loc));
        }
        let (fscod, acmod, lfeon, chan_loc) = first?;
        // Optional: seven reserved bits, the JOC flag, then its complexity.
        let joc = bits.read(8).is_some_and(|byte| byte & 1 == 1);
        let objects = if joc {
            bits.read(8).and_then(|n| u16::try_from(n).ok())
        } else {
            None
        };
        let main = [2, 1, 2, 3, 3, 4, 4, 5][usize::try_from(acmod).ok()?];
        // TS 102 366 Table F.6.1 numbers from the least significant bit:
        // Lc/Rc, Lrs/Rrs, Cs, Ts, Lsd/Rsd, Lw/Rw, Lvh/Rvh, Cvh, LFE2.
        let bit = |n: u32| chan_loc & (1 << n) != 0;
        let pair = |n: u32| if bit(n) { 2 } else { 0 };
        let single = |n: u32| u16::from(bit(n));
        Some(Self {
            data_rate_kbps,
            sample_rate: match fscod {
                0 => Some(48_000),
                1 => Some(44_100),
                2 => Some(32_000),
                _ => None,
            },
            main: main + pair(0) + pair(1) + single(2) + pair(4) + pair(5),
            height: single(3) + pair(6) + single(7),
            lfe: u16::from(lfeon == 1) + single(8),
            joc,
            objects,
        })
    }

    fn layout(&self) -> String {
        if self.height == 0 {
            format!("{}.{}", self.main, self.lfe)
        } else {
            format!("{}.{}.{}", self.main, self.lfe, self.height)
        }
    }

    const fn channels(&self) -> u16 {
        self.main + self.height + self.lfe
    }
}

struct Bits<'a> {
    data: &'a [u8],
    position: usize,
}

impl<'a> Bits<'a> {
    const fn new(data: &'a [u8]) -> Self {
        Self { data, position: 0 }
    }

    fn read(&mut self, count: u32) -> Option<u32> {
        let mut value = 0;
        for _ in 0..count {
            let byte = *self.data.get(self.position / 8)?;
            let bit = (byte >> (7 - self.position % 8)) & 1;
            value = (value << 1) | u32::from(bit);
            self.position += 1;
        }
        Some(value)
    }

    fn skip(&mut self, count: u32) -> Option<()> {
        self.read(count).map(|_| ())
    }
}

/// `ac4_toc` after the sync header: bitstream version, sequence counter,
/// the optional wait frames, then `fs_index` (Part 1, 4.2.3.1).
fn raw_ac4_sample_rate(prefix: &[u8]) -> Option<u32> {
    let mut bits = Bits::new(prefix);
    let sync = bits.read(16)?;
    if sync != 0xac40 && sync != 0xac41 {
        return None;
    }
    if bits.read(16)? == 0xffff {
        bits.skip(24)?;
    }
    let version = bits.read(2)?;
    if version == 3 {
        // variable_bits(2): groups of two bits plus a continuation flag.
        loop {
            bits.skip(2)?;
            if bits.read(1)? == 0 {
                break;
            }
        }
    }
    bits.skip(10)?; // sequence_counter
    if bits.read(1)? == 1 {
        let wait = bits.read(3)?;
        if wait > 0 {
            bits.skip(2)?;
        }
    }
    Some(if bits.read(1)? == 1 { 48_000 } else { 44_100 })
}

/// The `bsi` of the first syncframe (TS 102 366, E.1.2.2).
fn raw_ec3_sample_rate(prefix: &[u8]) -> Option<u32> {
    let mut bits = Bits::new(prefix);
    if bits.read(16)? != 0x0b77 {
        return None;
    }
    bits.skip(2 + 3 + 11)?; // strmtyp, substreamid, frmsiz
    match bits.read(2)? {
        0 => Some(48_000),
        1 => Some(44_100),
        2 => Some(32_000),
        _ => match bits.read(2)? {
            0 => Some(24_000),
            1 => Some(22_050),
            2 => Some(16_000),
            _ => None,
        },
    }
}

/// The largest `info` chunk read. Titles and names are small; anything
/// larger is not the chunk this summary is for.
const MAX_INFO_BYTES: u64 = 64 * 1024;

/// Tags from a CAF `info` chunk: a count, then that many NUL-terminated UTF-8
/// key/value pairs. Only the chunk headers are read on the way.
fn caf_info(media: &Arc<OpenedMedia>) -> Option<Tags> {
    let mut cursor = media.cursor();
    cursor.seek(SeekFrom::Start(8)).ok()?;
    let length = media.file_len();
    loop {
        let mut header = [0; 12];
        cursor.read_exact(&mut header).ok()?;
        let size = i64::from_be_bytes(header[4..12].try_into().ok()?);
        if &header[..4] == b"info" {
            let size = u64::try_from(size).ok().filter(|s| *s <= MAX_INFO_BYTES)?;
            let mut chunk = vec![0; usize::try_from(size).ok()?];
            cursor.read_exact(&mut chunk).ok()?;
            return Some(info_tags(&chunk));
        }
        // A data chunk of unknown size runs to the end of the file.
        let size = u64::try_from(size).ok()?;
        let next = cursor.stream_position().ok()?.checked_add(size)?;
        if next >= length {
            return None;
        }
        cursor.seek(SeekFrom::Start(next)).ok()?;
    }
}

fn info_tags(chunk: &[u8]) -> Tags {
    let mut tags = Tags::default();
    let Some(strings) = chunk.get(4..) else {
        return tags;
    };
    let mut parts = strings.split(|b| *b == 0);
    while let (Some(key), Some(value)) = (parts.next(), parts.next()) {
        let (Ok(key), Ok(value)) = (std::str::from_utf8(key), std::str::from_utf8(value)) else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        let number = || {
            value
                .split('/')
                .next()
                .and_then(|n| n.trim().parse::<u16>().ok())
                .filter(|n| *n > 0)
        };
        match key.to_ascii_lowercase().as_str() {
            "title" => tags.title = Some(value.to_owned()),
            "artist" => tags.artist = Some(value.to_owned()),
            "album" => tags.album = Some(value.to_owned()),
            "genre" => tags.genre = Some(value.to_owned()),
            "year" | "recorded date" => {
                tags.year = tags.year.or_else(|| {
                    value
                        .get(..4)
                        .filter(|y| y.bytes().all(|b| b.is_ascii_digit()))
                        .and_then(|y| y.parse().ok())
                });
            }
            "track number" => tags.track = number(),
            _ => {}
        }
    }
    tags
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Packs `(value, width)` fields most significant bit first.
    fn pack(fields: &[(u32, u32)]) -> Vec<u8> {
        let mut bits = Vec::new();
        for &(value, width) in fields {
            bits.extend((0..width).rev().map(|i| (value >> i) & 1 == 1));
        }
        bits.chunks(8)
            .map(|c| {
                c.iter()
                    .enumerate()
                    .fold(0u8, |byte, (i, &on)| byte | (u8::from(on) << (7 - i)))
            })
            .collect()
    }

    /// One independent substream at 48 kHz: bsid 16, then `acmod`, LFE on.
    fn substream(acmod: u32, dependent: u32, chan_loc: u32) -> Vec<(u32, u32)> {
        let mut fields = vec![
            (0, 2),
            (16, 5),
            (0, 1),
            (0, 1),
            (0, 3),
            (acmod, 3),
            (1, 1),
            (0, 3),
        ];
        fields.push((dependent, 4));
        fields.push(if dependent > 0 { (chan_loc, 9) } else { (0, 1) });
        fields
    }

    #[test]
    fn dec3_declares_layout_objects_and_rate() {
        // One dependent substream adds Lrs/Rrs; the JOC extension declares 16.
        let dec3 = Dec3::parse(&[0x18, 0x00, 0x20, 0x0f, 0x02, 0x02, 0x01, 0x10]).unwrap();
        assert_eq!(dec3.sample_rate, Some(48_000));
        assert_eq!(dec3.data_rate_kbps, Some(768));
        assert_eq!((dec3.layout().as_str(), dec3.channels()), ("7.1", 8));
        assert!(dec3.joc);
        assert_eq!(dec3.objects, Some(16));
    }

    #[test]
    fn dec3_channel_location_bits_distinguish_floor_height_and_lfe() {
        for (bit, expected) in [
            "7.1", "7.1", "6.1", "5.1.1", "7.1", "7.1", "5.1.2", "5.1.1", "5.2",
        ]
        .into_iter()
        .enumerate()
        {
            let mut fields = vec![(640, 13), (0, 3)];
            fields.extend(substream(7, 1, 1 << bit));
            assert_eq!(Dec3::parse(&pack(&fields)).unwrap().layout(), expected);
        }
    }

    #[test]
    fn dec3_without_the_extension_is_plain_channels() {
        let mut fields = vec![(384, 13), (0, 3)];
        fields.extend(substream(7, 0, 0));
        let dec3 = Dec3::parse(&pack(&fields)).unwrap();
        assert_eq!((dec3.layout().as_str(), dec3.channels()), ("5.1", 6));
        assert!(!dec3.joc);
        assert_eq!(dec3.objects, None);
    }

    #[test]
    fn raw_streams_declare_their_sample_rate() {
        // AC-4 sync and frame size, then version 2, a 10-bit sequence counter,
        // no wait frames and fs_index 1 (48 kHz).
        assert_eq!(
            raw_ac4_sample_rate(&[0xac, 0x40, 0x01, 0x00, 0b1000_0000, 0b0000_0100, 0]),
            Some(48_000)
        );
        assert_eq!(
            raw_ac4_sample_rate(&[0xac, 0x40, 0x01, 0x00, 0b1000_0000, 0b0000_0000, 0]),
            Some(44_100)
        );
        // E-AC-3 sync, independent substream 0, fscod 1.
        assert_eq!(
            raw_ec3_sample_rate(&[0x0b, 0x77, 0x00, 0x00, 0b0100_0000]),
            Some(44_100)
        );
        assert_eq!(raw_ec3_sample_rate(&[0x0b, 0x76, 0, 0, 0]), None);
    }

    #[test]
    fn stts_entries_add_up() {
        let mut stts = vec![0; 4];
        stts.extend(2u32.to_be_bytes());
        for (count, delta) in [(10u32, 1536u32), (1, 512)] {
            stts.extend(count.to_be_bytes());
            stts.extend(delta.to_be_bytes());
        }
        assert_eq!(stts_duration(&stts), Some(15_872));
        assert_eq!(stts_duration(&stts[..stts.len() - 1]), None);
        assert_eq!(stts_duration(&[0; 3]), None);
    }

    #[test]
    fn caf_info_strings_become_tags() {
        let mut chunk = 5u32.to_be_bytes().to_vec();
        for (key, value) in [
            ("title", "Night Signal"),
            ("artist", "白鲸电台"),
            ("album", "Long Night"),
            ("year", "2023"),
            ("track number", "3/10"),
        ] {
            chunk.extend_from_slice(key.as_bytes());
            chunk.push(0);
            chunk.extend_from_slice(value.as_bytes());
            chunk.push(0);
        }
        let tags = info_tags(&chunk);
        assert_eq!(tags.title.as_deref(), Some("Night Signal"));
        assert_eq!(tags.artist.as_deref(), Some("白鲸电台"));
        assert_eq!(tags.album.as_deref(), Some("Long Night"));
        assert_eq!((tags.year, tags.track), (Some(2023), Some(3)));
    }

    #[test]
    fn a_caf_info_chunk_is_found_between_other_chunks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.caf");
        let mut bytes = b"caff\x00\x01\x00\x00".to_vec();
        let chunk = |kind: &[u8; 4], body: &[u8]| {
            [
                kind.as_slice(),
                &i64::try_from(body.len()).unwrap().to_be_bytes(),
                body,
            ]
            .concat()
        };
        bytes.extend(chunk(b"desc", &[0; 32]));
        bytes.extend(chunk(b"info", b"\x00\x00\x00\x01title\x00Song\x00"));
        bytes.extend(chunk(b"data", &[0; 16]));
        std::fs::write(&path, bytes).unwrap();
        let media = super::super::MediaSource::new(&path).open().unwrap();
        assert_eq!(caf_info(&media).unwrap().title.as_deref(), Some("Song"));
    }

    fn probe_file(path: &std::path::Path) -> (Format, Tags) {
        probe(&super::super::MediaSource::new(path).open().unwrap()).unwrap()
    }

    fn fixture(name: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/openjoc")
            .join(name)
    }

    #[test]
    fn bare_e_ac_3_reports_its_rate_and_no_duration() {
        for (name, rate) in [
            ("32000-2ch.ec3", 32_000),
            ("44100-2ch.ec3", 44_100),
            ("48000-6ch.ec3", 48_000),
        ] {
            let (format, tags) = probe_file(&fixture(name));
            assert_eq!(
                (format.codec, format.container),
                (MediaCodec::Eac3, Container::Raw)
            );
            assert_eq!(format.sample_rate, Some(rate), "{name}");
            assert_eq!(format.duration_ms, None);
            assert_eq!(tags, Tags::default());
        }
    }

    #[test]
    fn e_ac_3_in_mp4_reports_what_dec3_declares() {
        let (format, _) = probe_file(&fixture("edited-joc.m4a"));
        assert_eq!(
            (format.codec, format.container),
            (MediaCodec::Eac3, Container::Mp4)
        );
        assert_eq!(format.sample_rate, Some(48_000));
        // Both tracks present 96 silent frames followed by 1000 media frames.
        // Their unedited media durations differ (zero and 4608 frames).
        let (longer, _) = probe_file(&fixture("edited-screen-joc.m4a"));
        let presented_ms = Some(1096 * 1000 / 48_000);
        assert_eq!(format.duration_ms, presented_ms);
        assert_eq!(longer.duration_ms, presented_ms);
        // Its dec3 declares a 5.1 core and no JOC extension.
        assert_eq!(format.layout.as_deref(), Some("5.1"));
        assert!(!format.joc);
    }

    #[cfg(feature = "decode")]
    #[test]
    fn apac_reports_layout_and_duration_in_caf_and_mp4() {
        use crate::apac::test_media::{caf, fixtures, hex};
        let dir = tempfile::tempdir().unwrap();
        let fixture = fixtures()
            .into_iter()
            .find(|f| f["channels"] == 12)
            .unwrap();
        let path = dir.path().join("a.caf");
        std::fs::write(
            &path,
            caf(
                &hex(fixture["cookie"].as_str().unwrap()),
                &hex(fixture["first"].as_str().unwrap()),
                6,
            ),
        )
        .unwrap();
        let (format, _) = probe_file(&path);
        assert_eq!(
            (format.codec, format.container),
            (MediaCodec::Apac, Container::Caf)
        );
        assert_eq!(
            (format.layout.as_deref(), format.channels),
            (Some("7.1.4"), Some(12))
        );
        let rate = u64::from(format.sample_rate.unwrap());
        assert_eq!(format.duration_ms, Some((6 * 1024 - 500) * 1000 / rate));

        let data: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/apac-mp4.json")).unwrap();
        let path = dir.path().join("a.mp4");
        std::fs::write(&path, hex(data["hex"].as_str().unwrap())).unwrap();
        let (format, _) = probe_file(&path);
        assert_eq!(
            (format.codec, format.container),
            (MediaCodec::Apac, Container::Mp4)
        );
        assert_eq!(format.layout.as_deref(), Some("9.1.6"));
    }
}
