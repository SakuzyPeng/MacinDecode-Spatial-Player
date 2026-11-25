//! Bounded raw or MP4 access units, with sample-domain presentation timestamps.
use crate::media::{MediaCursor, OpenedMedia, ec3};
use macindecode_ac4_mp4::reader::{Mp4MetadataBytes, read_access_unit};
use macindecode_ac4_mp4::timeline::{
    parse_edit_list, parse_header_timing, presentation_media_span, presentation_sample_shift,
    presentation_timing, rescale_i64_round, rescale_u64_round,
};
use macindecode_ac4_mp4::{EditListEntry, SampleIter, SampleTable, find_box, find_path};
use openjoc_container::{RawEac3AccessUnit, RawEac3AccessUnitReader, cmaf::parse_ec3_specific_box};
use openjoc_eac3::{
    GENERAL_MAX_ACCESS_UNIT_BYTES, MAX_SYNCFRAME_BYTES, group_access_units, index_syncframes,
};
use std::io::BufReader;
use std::sync::Arc;

type Reader = BufReader<MediaCursor>;
pub(super) struct Input {
    pub(super) file: Arc<OpenedMedia>,
    metadata: Option<Arc<Mp4MetadataBytes>>,
}

impl Input {
    pub(super) fn new(file: Arc<OpenedMedia>) -> Result<Self, String> {
        let metadata = if file.is_raw_ec3() {
            None
        } else {
            Some(file.mp4_metadata()?)
        };
        Ok(Self { file, metadata })
    }

    pub(super) fn cursor(&self) -> Result<Cursor<'_>, String> {
        let reader = self.file.reader();
        let Some(metadata) = &self.metadata else {
            return Ok(Cursor::Raw(RawEac3AccessUnitReader::new(
                reader,
                MAX_SYNCFRAME_BYTES,
            )));
        };
        let bytes = &metadata.bytes;
        let (trak, mdia, entry, description) = ec3::track(bytes)?.ok_or("No E-AC-3 track")?;
        let data = entry.payload;
        if data.get(8..10) != Some(&[0, 0]) {
            return Err("Unsupported EC3SampleEntry version".into());
        }
        let children = data.get(28..).ok_or("Truncated EC3SampleEntry")?;
        let dec3 = find_box(children, b"dec3").ok_or("Missing dec3 configuration")?;
        let config = parse_ec3_specific_box(&children[dec3.offset..dec3.offset + dec3.total_len])
            .map_err(|e| e.to_string())?;
        if config.independent_substreams.len() != 1 {
            return Err("Multiple E-AC-3 programmes are unsupported".into());
        }
        let rate = u32::from_be_bytes(data[24..28].try_into().expect("checked sample entry")) >> 16;
        let movie_header = find_path(bytes, &[*b"moov", *b"mvhd"]).ok_or("Missing mvhd")?;
        let track_header = find_box(mdia.payload, b"mdhd").ok_or("Missing mdhd")?;
        let movie =
            parse_header_timing(*b"mvhd", movie_header.payload).map_err(|e| e.to_string())?;
        let track_clock =
            parse_header_timing(*b"mdhd", track_header.payload).map_err(|e| e.to_string())?;
        let mut edits = [EditListEntry {
            segment_duration: 0,
            media_time: 0,
            media_rate: (1, 0),
        }; 8];
        let count = find_path(trak.payload, &[*b"edts", *b"elst"])
            .map(|b| parse_edit_list(b.payload, &mut edits))
            .transpose()
            .map_err(|e| e.to_string())?
            .unwrap_or(0);
        let edits = &edits[..count];
        if !edits.is_empty()
            && (edits.iter().filter(|e| !e.is_empty_edit()).count() != 1
                || edits.last().is_some_and(EditListEntry::is_empty_edit))
        {
            return Err("Unsupported E-AC-3 MP4 edit sequence".into());
        }
        let timing =
            presentation_timing(track_clock, movie.timescale, edits).map_err(|e| e.to_string())?;
        let duration = rescale_u64_round(timing.presented_duration, track_clock.timescale, rate)
            .map_err(|e| e.to_string())?;
        let visible_start =
            presentation_media_span(rate, track_clock.timescale, movie.timescale, edits)
                .map_err(|e| e.to_string())?
                .map_or(0, |span| span.start_sample);
        let visible_start = i64::try_from(visible_start).map_err(|e| e.to_string())?;
        let shift = presentation_sample_shift(rate, track_clock.timescale, movie.timescale, edits)
            .map_err(|e| e.to_string())?
            .unwrap_or(0);
        let stbl =
            find_path(mdia.payload, &[*b"minf", *b"stbl"]).ok_or("Missing E-AC-3 sample table")?;
        let samples = SampleTable::parse(stbl.payload)
            .map_err(|e| e.to_string())?
            .iter();
        Ok(Cursor::Mp4 {
            reader,
            samples,
            description,
            rate,
            timescale: track_clock.timescale,
            shift,
            duration,
            visible_start,
            file_len: metadata.file_len,
            joc_hint: config.flag_ec3_extension_type_a,
        })
    }
}

pub(super) enum Cursor<'a> {
    Raw(RawEac3AccessUnitReader<Reader>),
    Mp4 {
        reader: Reader,
        samples: SampleIter<'a>,
        description: u32,
        rate: u32,
        timescale: u32,
        shift: i64,
        duration: u64,
        visible_start: i64,
        file_len: u64,
        joc_hint: bool,
    },
}

impl Cursor<'_> {
    pub(super) fn duration(&self) -> Option<u64> {
        match self {
            Self::Raw(_) => None,
            Self::Mp4 { duration, .. } => Some(*duration),
        }
    }

    pub(super) fn visible_start(&self) -> i64 {
        match self {
            Self::Raw(_) => 0,
            Self::Mp4 { visible_start, .. } => *visible_start,
        }
    }

    pub(super) fn joc_hint(&self) -> bool {
        matches!(self, Self::Mp4 { joc_hint: true, .. })
    }

    pub(super) fn next(
        &mut self,
        codec_start: u64,
    ) -> Result<Option<(RawEac3AccessUnit, i64)>, String> {
        self.next_before(codec_start, None)
    }

    pub(super) fn next_before(
        &mut self,
        codec_start: u64,
        input_end: Option<i64>,
    ) -> Result<Option<(RawEac3AccessUnit, i64)>, String> {
        match self {
            Self::Raw(reader) => {
                let start = i64::try_from(codec_start).map_err(|e| e.to_string())?;
                Ok(reader
                    .next_access_unit()
                    .map_err(|e| e.to_string())?
                    .map(|au| (au, start)))
            }
            Self::Mp4 {
                reader,
                samples,
                description,
                rate,
                timescale,
                shift,
                file_len,
                ..
            } => {
                let Some(info) = samples.next().transpose().map_err(|e| e.to_string())? else {
                    return Ok(None);
                };
                let start = rescale_i64_round(info.composition_time, *timescale, *rate)
                    .map_err(|e| e.to_string())?
                    .checked_add(*shift)
                    .ok_or("E-AC-3 MP4 timestamp overflow")?;
                if input_end.is_some_and(|end| start >= end) {
                    return Ok(None);
                }
                if info.sample_description_index != *description {
                    return Err("E-AC-3 sample description changed".into());
                }
                if info.size as usize > GENERAL_MAX_ACCESS_UNIT_BYTES {
                    return Err("Oversized E-AC-3 access unit".into());
                }
                let mut bytes = Vec::new();
                read_access_unit(reader, info, *file_len, &mut bytes).map_err(|e| e.to_string())?;
                let frames = index_syncframes(&bytes).map_err(|e| e.to_string())?;
                let units = group_access_units(&frames).map_err(|e| e.to_string())?;
                let [unit] = units.as_slice() else {
                    return Err("Expected one complete E-AC-3 access unit per MP4 sample".into());
                };
                if unit.sample_rate != *rate {
                    return Err("MP4 and E-AC-3 sample rates disagree".into());
                }
                Ok(Some((
                    RawEac3AccessUnit {
                        bytes,
                        frames,
                        unit: *unit,
                    },
                    start,
                )))
            }
        }
    }
}
