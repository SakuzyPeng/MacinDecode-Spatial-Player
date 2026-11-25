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
use std::io::{BufReader, Seek, SeekFrom};
use std::sync::{Arc, OnceLock};

// Both OpenJOC readers group short syncframes into complete six-block AUs.
pub(super) const AU_SAMPLES: u64 = 6 * 256;

type Reader = BufReader<MediaCursor>;
pub(super) struct Input {
    pub(super) file: Arc<OpenedMedia>,
    metadata: Option<Arc<Mp4MetadataBytes>>,
    raw_index: OnceLock<RawIndex>,
}

// Offsets refer to the first I0 byte of an AU, independent of the raw
// reader's lookahead or BufReader's physical file position.
struct RawIndex {
    stride: u64,
    offsets: Vec<u64>,
    duration: u64,
}

impl RawIndex {
    fn record(&mut self, unit: u64, offset: u64) {
        if !unit.is_multiple_of(self.stride) {
            return;
        }
        if self.offsets.len() == 8192 {
            let mut keep = false;
            self.offsets.retain(|_| {
                keep = !keep;
                keep
            });
            self.stride *= 2;
        }
        if unit.is_multiple_of(self.stride) {
            self.offsets.push(offset);
        }
    }
}

impl Input {
    pub(super) fn new(file: Arc<OpenedMedia>) -> Result<Self, String> {
        let metadata = if file.is_raw_ec3() {
            None
        } else {
            Some(file.mp4_metadata()?)
        };
        Ok(Self {
            file,
            metadata,
            raw_index: OnceLock::new(),
        })
    }

    pub(super) fn raw_duration(&self) -> Option<u64> {
        self.raw_index.get().map(|index| index.duration)
    }

    pub(super) fn index_raw(&self, rate: u32, cancelled: impl Fn() -> bool) -> Result<u64, String> {
        let mut cursor = self.cursor()?;
        let mut index = RawIndex {
            stride: 32,
            offsets: Vec::new(),
            duration: 0,
        };
        let mut offset = 0_u64;
        while !cancelled() {
            let Some((packet, _)) = cursor.next(index.duration)? else {
                index.record(index.duration / AU_SAMPLES, offset);
                let duration = index.duration;
                let _ = self.raw_index.set(index);
                return Ok(duration);
            };
            if packet.unit.sample_rate != rate || u64::from(packet.unit.samples) != AU_SAMPLES {
                return Err("E-AC-3 timing changes during track".into());
            }
            index.record(index.duration / AU_SAMPLES, offset);
            offset = offset
                .checked_add(packet.bytes.len() as u64)
                .ok_or("Raw E-AC-3 offset overflow")?;
            index.duration = index
                .duration
                .checked_add(AU_SAMPLES)
                .ok_or("E-AC-3 duration overflow")?;
        }
        Err("Cancelled".into())
    }

    /// Position a fresh reader without decoding any skipped PCM.
    pub(super) fn cursor_at(
        &self,
        unit: u64,
        cancelled: &mut impl FnMut() -> bool,
    ) -> Result<Cursor<'_>, String> {
        let mut cursor = self.cursor()?;
        if unit == 0 {
            return Ok(cursor);
        }
        match &mut cursor {
            Cursor::Raw(reader) => {
                let index = self
                    .raw_index
                    .get()
                    .ok_or("Raw E-AC-3 index is not ready")?;
                let slot = usize::try_from(unit / index.stride).map_err(|e| e.to_string())?;
                let offset = index
                    .offsets
                    .get(slot)
                    .ok_or("Raw E-AC-3 seek outside index")?;
                let mut source = self.file.reader();
                source
                    .seek(SeekFrom::Start(*offset))
                    .map_err(|e| e.to_string())?;
                *reader = RawEac3AccessUnitReader::new(source, MAX_SYNCFRAME_BYTES);
                for _ in 0..unit % index.stride {
                    if cancelled() {
                        return Err("Cancelled".into());
                    }
                    reader
                        .next_access_unit()
                        .map_err(|e| e.to_string())?
                        .ok_or("Early E-AC-3 EOF")?;
                }
            }
            Cursor::Mp4 { samples, .. } => {
                for i in 0..unit {
                    if i % 1024 == 0 && cancelled() {
                        return Err("Cancelled".into());
                    }
                    samples
                        .next()
                        .transpose()
                        .map_err(|e| e.to_string())?
                        .ok_or("Early E-AC-3 MP4 EOF")?;
                }
            }
        }
        Ok(cursor)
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
    /// First packet contributing samples after the target, in decode order.
    /// Walk only MP4 descriptors, applying the same composition/edit timing
    /// as playback. A leading empty edit or overlapping PTS can move the AU.
    pub(super) fn target_unit(
        &self,
        target: i64,
        cancelled: &mut impl FnMut() -> bool,
    ) -> Result<u64, String> {
        let Self::Mp4 {
            samples,
            timescale,
            rate,
            shift,
            visible_start,
            ..
        } = self
        else {
            return Ok(target.cast_unsigned() / AU_SAMPLES);
        };
        let target = target.max(*visible_start);
        let mut count = 0;
        for info in samples.clone() {
            if count % 1024 == 0 && cancelled() {
                return Err("Cancelled".into());
            }
            let info = info.map_err(|e| e.to_string())?;
            let start = presentation_start(info.composition_time, *timescale, *rate, *shift)?;
            if start.saturating_add(AU_SAMPLES.cast_signed()) > target {
                return Ok(count);
            }
            count += 1;
        }
        Ok(count)
    }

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
                let start = presentation_start(info.composition_time, *timescale, *rate, *shift)?;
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

fn presentation_start(
    composition_time: i64,
    timescale: u32,
    rate: u32,
    shift: i64,
) -> Result<i64, String> {
    rescale_i64_round(composition_time, timescale, rate)
        .map_err(|e| e.to_string())?
        .checked_add(shift)
        .ok_or_else(|| "E-AC-3 MP4 timestamp overflow".into())
}

#[cfg(test)]
mod tests {
    use super::RawIndex;

    #[test]
    fn thinning_preserves_the_byte_offset_of_each_retained_raw_au() {
        let mut index = RawIndex {
            stride: 32,
            offsets: Vec::new(),
            duration: 0,
        };
        for unit in 0..600_000 {
            index.record(unit, unit * 1_700 + unit / 3);
        }
        assert!(index.stride > 32);
        assert!(index.offsets.len() <= 8192);
        for (slot, &offset) in index.offsets.iter().enumerate() {
            let unit = slot as u64 * index.stride;
            assert_eq!(offset, unit * 1_700 + unit / 3);
        }
    }
}
