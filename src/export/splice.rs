//! Streaming stereo WAV splicer for replacing time ranges of rendered binaural
//! audio before loudness analysis, FLAC/ALAC/AAC encoding and MP4/MOV muxing.
use std::{
    fs::File,
    io::{BufReader, Read as _, Seek as _, SeekFrom},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct BinauralSpliceSpec {
    pub path: PathBuf,
    /// Start frame on the binaural output clock (source time mapped to output sample rate).
    pub start_frame: u64,
    pub gain_db: f32,
    pub fade_ms: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SampleFormat {
    Pcm16,
    Pcm24,
    Pcm32,
    Float32,
    Float64,
}

impl SampleFormat {
    const fn bytes_per_sample(self) -> usize {
        match self {
            Self::Pcm16 => 2,
            Self::Pcm24 => 3,
            Self::Pcm32 | Self::Float32 => 4,
            Self::Float64 => 8,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct WavInfo {
    pub sample_rate: u32,
    pub frames: u64,
    data_offset: u64,
    format: SampleFormat,
}

fn read_u16(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}
fn read_u32(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}
fn read_u64(bytes: &[u8]) -> u64 {
    u64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ])
}

fn parse_fmt_chunk(
    path: &Path,
    file: &mut File,
    size: u64,
) -> Result<(SampleFormat, u16, u32, u16), String> {
    let len = usize::try_from(size.min(64)).unwrap_or(64);
    if len < 16 {
        return Err(format!("{}: truncated fmt chunk", path.display()));
    }
    let mut buf = vec![0u8; len];
    file.read_exact(&mut buf)
        .map_err(|e| format!("{}: truncated fmt chunk: {e}", path.display()))?;
    let mut tag = read_u16(&buf[0..2]);
    let channels = read_u16(&buf[2..4]);
    let sample_rate = read_u32(&buf[4..8]);
    let block_align = read_u16(&buf[12..14]);
    let bits = read_u16(&buf[14..16]);
    if tag == 0xFFFE {
        if len < 40 {
            return Err(format!(
                "{}: truncated WAVE_FORMAT_EXTENSIBLE fmt chunk",
                path.display()
            ));
        }
        let extension = read_u16(&buf[16..18]);
        if extension < 22 || 18 + u64::from(extension) > size {
            return Err(format!(
                "{}: invalid WAVE_FORMAT_EXTENSIBLE extension size {extension}",
                path.display()
            ));
        }
        // Only the standard WAVE subtype GUID embeds a format tag in the
        // low 16 bits. Check the remaining bytes in little-endian file order.
        if buf[26..40] != [0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71] {
            return Err(format!("{}: unsupported WAV subtype GUID", path.display()));
        }
        tag = read_u16(&buf[24..26]);
    }
    let sample_fmt = match (tag, bits) {
        (1, 16) => SampleFormat::Pcm16,
        (1, 24) => SampleFormat::Pcm24,
        (1, 32) => SampleFormat::Pcm32,
        (3, 32) => SampleFormat::Float32,
        (3, 64) => SampleFormat::Float64,
        _ => {
            return Err(format!(
                "{}: unsupported WAV sample format (tag={tag}, bits={bits})",
                path.display()
            ));
        }
    };
    Ok((sample_fmt, channels, sample_rate, block_align))
}

pub(crate) fn probe_wav(path: &Path) -> Result<WavInfo, String> {
    let mut file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let file_len = file
        .metadata()
        .map_err(|e| format!("{}: {e}", path.display()))?
        .len();
    let mut header = [0u8; 12];
    file.read_exact(&mut header)
        .map_err(|e| format!("{}: truncated WAV header: {e}", path.display()))?;
    let riff = &header[0..4];
    if (riff != b"RIFF" && riff != b"RF64" && riff != b"BW64") || &header[8..12] != b"WAVE" {
        return Err(format!(
            "{}: expected a RIFF/RF64 WAVE file",
            path.display()
        ));
    }
    let mut ds64_data_size: Option<u64> = None;
    let mut format: Option<(SampleFormat, u16, u32, u16)> = None;
    let mut data: Option<(u64, u64)> = None;

    while file.stream_position().map_err(|e| e.to_string())? + 8 <= file_len {
        let mut chunk = [0u8; 8];
        if file.read_exact(&mut chunk).is_err() {
            break;
        }
        let id = &chunk[0..4];
        let raw_size = u64::from(read_u32(&chunk[4..8]));
        let pos = file.stream_position().map_err(|e| e.to_string())?;
        let size = if id == b"data" && raw_size == u64::from(u32::MAX) {
            ds64_data_size.ok_or_else(|| {
                format!("{}: RF64/BW64 data chunk missing ds64 size", path.display())
            })?
        } else {
            raw_size
        };
        let padded = size.saturating_add(size & 1);
        match id {
            b"ds64" if size >= 24 => {
                let mut buf = [0u8; 24];
                file.read_exact(&mut buf)
                    .map_err(|e| format!("{}: truncated ds64 chunk: {e}", path.display()))?;
                ds64_data_size = Some(read_u64(&buf[8..16]));
            }
            b"fmt " => {
                format = Some(parse_fmt_chunk(path, &mut file, size)?);
            }
            b"data" => {
                data = Some((pos, size));
                break;
            }
            _ => {}
        }
        let next = pos.saturating_add(padded);
        if next > file_len {
            break;
        }
        file.seek(SeekFrom::Start(next))
            .map_err(|e| format!("{}: seek failed: {e}", path.display()))?;
    }

    let (sample_fmt, channels, sample_rate, block_align) =
        format.ok_or_else(|| format!("{}: missing WAV fmt chunk", path.display()))?;
    let (data_offset, data_bytes) =
        data.ok_or_else(|| format!("{}: missing WAV data chunk", path.display()))?;
    if channels != 2 {
        return Err(format!(
            "{}: expected stereo (2-channel) WAV, found {channels} channels",
            path.display()
        ));
    }
    let expected_align = u16::try_from(sample_fmt.bytes_per_sample() * 2).unwrap_or(0);
    if block_align != expected_align || expected_align == 0 {
        return Err(format!(
            "{}: unexpected WAV block align {block_align} (expected {expected_align})",
            path.display()
        ));
    }
    if data_offset.saturating_add(data_bytes) > file_len {
        return Err(format!(
            "{}: WAV data chunk extends past end of file",
            path.display()
        ));
    }
    if !data_bytes.is_multiple_of(u64::from(expected_align)) {
        return Err(format!(
            "{}: WAV data chunk ends in a partial stereo frame ({data_bytes} bytes, block align {expected_align})",
            path.display()
        ));
    }
    let frames = data_bytes / u64::from(expected_align);
    if frames == 0 {
        return Err(format!(
            "{}: WAV contains zero audio frames",
            path.display()
        ));
    }
    Ok(WavInfo {
        sample_rate,
        frames,
        data_offset,
        format: sample_fmt,
    })
}

struct OpenSplice {
    reader: BufReader<File>,
    info: WavInfo,
    start: u64,
    end: u64,
    gain: f32,
    fade_in_frames: u64,
    fade_out_frames: u64,
    next_wav_frame: u64,
    raw: Vec<u8>,
}

impl OpenSplice {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "validated nonnegative fade milliseconds fit in u64 frames"
    )]
    fn open(
        spec: &BinauralSpliceSpec,
        rate: u32,
        total_source_frames: u64,
    ) -> Result<Self, String> {
        let info = probe_wav(&spec.path)?;
        if info.sample_rate != rate {
            return Err(format!(
                "{}: sample rate {} Hz does not match binaural output {} Hz",
                spec.path.display(),
                info.sample_rate,
                rate
            ));
        }
        let end = spec.start_frame.saturating_add(info.frames);
        if end > total_source_frames {
            return Err(format!(
                "{}: splice range [{}..{}) exceeds source length {} frames at {} Hz",
                spec.path.display(),
                spec.start_frame,
                end,
                total_source_frames,
                rate
            ));
        }
        let file = File::open(&spec.path).map_err(|e| format!("{}: {e}", spec.path.display()))?;
        let fade = ((f64::from(spec.fade_ms.max(0.0)) * f64::from(rate)) / 1000.0).round() as u64;
        let max_fade = info.frames / 2;
        let fade_in_frames = if spec.start_frame == 0 {
            0
        } else {
            fade.min(max_fade)
        };
        let fade_out_frames = if end >= total_source_frames {
            0
        } else {
            fade.min(max_fade)
        };
        let gain = 10.0_f32.powf(spec.gain_db / 20.0);
        Ok(Self {
            reader: BufReader::with_capacity(128 * 1024, file),
            info,
            start: spec.start_frame,
            end,
            gain,
            fade_in_frames,
            fade_out_frames,
            next_wav_frame: u64::MAX,
            raw: Vec::new(),
        })
    }

    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "standard PCM/float to f32 conversion and cosine crossfade weight"
    )]
    fn blend_into(&mut self, global_start: u64, dst: &mut [f32]) -> Result<(), String> {
        let count = (dst.len() / 2) as u64;
        let global_end = global_start.saturating_add(count);
        let lo = global_start.max(self.start);
        let hi = global_end.min(self.end);
        if lo >= hi {
            return Ok(());
        }
        let wav_start = lo - self.start;
        let frames = usize::try_from(hi - lo).expect("chunk fits in usize");
        let bps = self.info.format.bytes_per_sample();
        let frame_bytes = bps * 2;
        if self.next_wav_frame != wav_start {
            let offset = self
                .info
                .data_offset
                .saturating_add(wav_start.saturating_mul(frame_bytes as u64));
            self.reader
                .seek(SeekFrom::Start(offset))
                .map_err(|e| format!("Seek binaural splice WAV: {e}"))?;
        }
        self.raw.resize(frames * frame_bytes, 0);
        self.reader
            .read_exact(&mut self.raw)
            .map_err(|e| format!("Read binaural splice WAV: {e}"))?;
        self.next_wav_frame = wav_start + frames as u64;

        let dst_offset = usize::try_from(lo - global_start).expect("offset fits in usize");
        let len_frames = self.info.frames;
        for i in 0..frames {
            let rel = wav_start + i as u64;
            let raw_base = i * frame_bytes;
            let mut lr = [0.0_f32; 2];
            for (ch, out) in lr.iter_mut().enumerate() {
                let s = &self.raw[raw_base + ch * bps..raw_base + (ch + 1) * bps];
                *out = decode_sample(self.info.format, s) * self.gain;
            }
            let mut weight = 1.0_f32;
            if self.fade_in_frames > 0 && rel < self.fade_in_frames {
                let phase = (rel as f64 + 0.5) / self.fade_in_frames as f64;
                weight = weight.min((0.5 * (1.0 - (std::f64::consts::PI * phase).cos())) as f32);
            }
            let tail = len_frames - 1 - rel;
            if self.fade_out_frames > 0 && tail < self.fade_out_frames {
                let phase = (tail as f64 + 0.5) / self.fade_out_frames as f64;
                weight = weight.min((0.5 * (1.0 - (std::f64::consts::PI * phase).cos())) as f32);
            }
            let idx = (dst_offset + i) * 2;
            dst[idx] = dst[idx].mul_add(1.0 - weight, lr[0] * weight);
            dst[idx + 1] = dst[idx + 1].mul_add(1.0 - weight, lr[1] * weight);
        }
        Ok(())
    }
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "standard PCM integer and f64 audio sample decoding to f32"
)]
fn decode_sample(format: SampleFormat, bytes: &[u8]) -> f32 {
    match format {
        SampleFormat::Pcm16 => f32::from(i16::from_le_bytes([bytes[0], bytes[1]])) / 32768.0,
        SampleFormat::Pcm24 => {
            let v = i32::from_le_bytes([0, bytes[0], bytes[1], bytes[2]]) >> 8;
            v as f32 / 8_388_608.0
        }
        SampleFormat::Pcm32 => {
            (f64::from(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
                / 2_147_483_648.0) as f32
        }
        SampleFormat::Float32 => f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
        SampleFormat::Float64 => f64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]) as f32,
    }
}

pub(crate) struct BinauralSplicer {
    splices: Vec<OpenSplice>,
    cursor: u64,
    scratch: Vec<f32>,
}

impl BinauralSplicer {
    pub(crate) fn open(
        specs: &[BinauralSpliceSpec],
        rate: u32,
        start_frame: u64,
        total_source_frames: u64,
    ) -> Result<Option<Self>, String> {
        if specs.is_empty() {
            return Ok(None);
        }
        let mut splices = Vec::with_capacity(specs.len());
        for spec in specs {
            splices.push(OpenSplice::open(spec, rate, total_source_frames)?);
        }
        splices.sort_by_key(|s| s.start);
        for pair in splices.windows(2) {
            if pair[0].end > pair[1].start {
                return Err(format!(
                    "audio.binaural_splices: overlapping splice ranges [{}..{}) and [{}..{})",
                    pair[0].start, pair[0].end, pair[1].start, pair[1].end
                ));
            }
        }
        Ok(Some(Self {
            splices,
            cursor: start_frame,
            scratch: Vec::new(),
        }))
    }

    pub(crate) fn apply<'a>(&'a mut self, pcm: &'a [f32]) -> Result<&'a [f32], String> {
        let frames = (pcm.len() / 2) as u64;
        let start = self.cursor;
        let end = start.saturating_add(frames);
        self.cursor = end;
        let hits = self.splices.iter().any(|s| s.start < end && s.end > start);
        if !hits {
            return Ok(pcm);
        }
        self.scratch.clear();
        self.scratch.extend_from_slice(pcm);
        for splice in &mut self.splices {
            if splice.start < end && splice.end > start {
                splice.blend_into(start, &mut self.scratch)?;
            }
        }
        Ok(&self.scratch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn write_wav_f32(path: &Path, rate: u32, channels: u16, samples: &[f32]) {
        let data_bytes = u32::try_from(samples.len() * 4).unwrap();
        let mut f = File::create(path).unwrap();
        f.write_all(b"RIFF").unwrap();
        f.write_all(&(36 + data_bytes).to_le_bytes()).unwrap();
        f.write_all(b"WAVE").unwrap();
        f.write_all(b"fmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap();
        f.write_all(&3u16.to_le_bytes()).unwrap();
        f.write_all(&channels.to_le_bytes()).unwrap();
        f.write_all(&rate.to_le_bytes()).unwrap();
        let align = channels * 4;
        f.write_all(&(rate * u32::from(align)).to_le_bytes())
            .unwrap();
        f.write_all(&align.to_le_bytes()).unwrap();
        f.write_all(&32u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap();
        f.write_all(&data_bytes.to_le_bytes()).unwrap();
        f.write_all(bytemuck::cast_slice(samples)).unwrap();
    }

    fn write_wav_s24(path: &Path, rate: u32, frames: &[[i32; 2]]) {
        let data_bytes = u32::try_from(frames.len() * 6).unwrap();
        let mut f = File::create(path).unwrap();
        f.write_all(b"RIFF").unwrap();
        f.write_all(&(36 + data_bytes).to_le_bytes()).unwrap();
        f.write_all(b"WAVE").unwrap();
        f.write_all(b"fmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap();
        f.write_all(&2u16.to_le_bytes()).unwrap();
        f.write_all(&rate.to_le_bytes()).unwrap();
        f.write_all(&(rate * 6).to_le_bytes()).unwrap();
        f.write_all(&6u16.to_le_bytes()).unwrap();
        f.write_all(&24u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap();
        f.write_all(&data_bytes.to_le_bytes()).unwrap();
        for [l, r] in frames {
            f.write_all(&l.to_le_bytes()[..3]).unwrap();
            f.write_all(&r.to_le_bytes()[..3]).unwrap();
        }
    }

    #[test]
    fn probe_rejects_an_incomplete_stereo_frame_even_inside_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("partial.wav");
        write_wav_f32(&wav, 48_000, 2, &[0.5, -0.5, 0.25]);
        assert!(
            probe_wav(&wav)
                .unwrap_err()
                .contains("partial stereo frame")
        );
    }

    #[test]
    fn extensible_wav_requires_the_full_pcm_or_float_guid_and_extension() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("extensible.wav");
        write_wav_f32(&wav, 48_000, 2, &[0.5, -0.5]);
        let mut bytes = std::fs::read(&wav).unwrap();
        bytes[16..20].copy_from_slice(&40u32.to_le_bytes());
        bytes[20..22].copy_from_slice(&0xfffeu16.to_le_bytes());
        bytes.splice(
            36..36,
            [
                22, 0, 32, 0, 3, 0, 0, 0, // cbSize, valid bits, left and right
                3, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71,
            ],
        );
        let riff_size = u32::try_from(bytes.len() - 8).unwrap();
        bytes[4..8].copy_from_slice(&riff_size.to_le_bytes());
        let probe = |data: &[u8]| {
            std::fs::write(&wav, data).unwrap();
            probe_wav(&wav)
        };
        assert_eq!(probe(&bytes).unwrap().format, SampleFormat::Float32);
        bytes[44] = 1;
        assert_eq!(probe(&bytes).unwrap().format, SampleFormat::Pcm32);
        for index in [46, 59] {
            bytes[index] ^= 1;
            assert!(probe(&bytes).unwrap_err().contains("subtype GUID"));
            bytes[index] ^= 1;
        }
        for size in [21, 23] {
            bytes[36] = size;
            assert!(probe(&bytes).unwrap_err().contains("extension size"));
        }
    }

    #[test]
    fn splicer_replaces_prefix_with_smooth_tail_crossfade_and_keeps_rest_exact() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("intro.wav");
        // 100 frames at 48 kHz: L=+0.5, R=-0.5
        let intro: Vec<f32> = (0..100).flat_map(|_| [0.5_f32, -0.5_f32]).collect();
        write_wav_f32(&wav, 48_000, 2, &intro);

        let spec = BinauralSpliceSpec {
            path: wav,
            start_frame: 0,
            gain_db: 0.0,
            // 10 frames crossfade at the end boundary (start_frame == 0 has no fade-in)
            fade_ms: 10.0 / 48.0,
        };
        let mut splicer = BinauralSplicer::open(&[spec], 48_000, 0, 200)
            .unwrap()
            .unwrap();
        // Base rendered audio: L=0.1, R=0.2 across 200 frames, fed in two 100-frame chunks.
        let base_a: Vec<f32> = (0..100).flat_map(|_| [0.1_f32, 0.2_f32]).collect();
        let base_b: Vec<f32> = (0..100).flat_map(|_| [0.1_f32, 0.2_f32]).collect();

        let out_a = splicer.apply(&base_a).unwrap().to_vec();
        let out_b = splicer.apply(&base_b).unwrap().to_vec();

        // Start of intro has zero fade-in (start_frame == 0): exact splice value.
        assert!((out_a[0] - 0.5).abs() < 1e-6);
        assert!((out_a[1] + 0.5).abs() < 1e-6);
        // Frame 50 (interior): exact splice value.
        assert!((out_a[100] - 0.5).abs() < 1e-6);
        // Last frame of splice (frame 99): blended smoothly toward base (0.1, 0.2).
        assert!(out_a[198] > 0.1 && out_a[198] < 0.2);
        // Everything after splice boundary is untouched.
        assert!((out_b[0] - 0.1).abs() < 1e-6);
        assert!((out_b[1] - 0.2).abs() < 1e-6);
    }

    #[test]
    fn splicer_decodes_24bit_pcm_and_rejects_mismatched_rate_or_overlap() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("s24.wav");
        let half = 4_194_304_i32; // +0.5 in 24-bit signed
        write_wav_s24(&wav, 48_000, &[[half, -half]; 32]);

        let spec = BinauralSpliceSpec {
            path: wav.clone(),
            start_frame: 16,
            gain_db: 0.0,
            fade_ms: 0.0,
        };
        // Clip starting mid-splice at frame 24 reads frames 8..32 of the WAV.
        let mut splicer = BinauralSplicer::open(std::slice::from_ref(&spec), 48_000, 24, 128)
            .unwrap()
            .unwrap();
        let base = vec![0.0_f32; 32 * 2];
        let out = splicer.apply(&base).unwrap();
        assert!((out[0] - 0.5).abs() < 1e-5);
        assert!((out[1] + 0.5).abs() < 1e-5);
        // After frame 48 (24 frames into clip), back to base 0.0.
        assert!(out[24 * 2].abs() < 1e-6);

        // Wrong sample rate rejected.
        assert!(BinauralSplicer::open(std::slice::from_ref(&spec), 96_000, 0, 128).is_err());

        // Overlapping splices rejected.
        let overlap = BinauralSpliceSpec {
            path: wav,
            start_frame: 40,
            gain_db: 0.0,
            fade_ms: 0.0,
        };
        assert!(BinauralSplicer::open(&[spec, overlap], 48_000, 0, 128).is_err());
    }
}
