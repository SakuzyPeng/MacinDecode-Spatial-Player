//! Local lyrics and artwork. All times are on the original media clock.
//! A document is immutable and can be shared with an independent export.
pub mod fonts;
pub mod layout;
pub mod motion;
pub mod paint;
mod source;
mod style;
mod ttml;
use serde::{Deserialize, Serialize};
pub use source::{Assets, Loader, TrackArtwork};
use std::ops::Range;
use std::path::{Path, PathBuf};
pub use style::{Effect, Lift, Mode, Style, Translation};

// Applies to each rendered line as well as each input line. Translations at
// the same timestamp are joined before shaping.
const MAX_LINE_BYTES: usize = 16_384;
const MAX_LINES: usize = 50_000;
const MAX_DOCUMENT_BYTES: usize = 4 * 1024 * 1024;
pub const FILE_EXTENSIONS: &[&str] = &["lrc", "lrcx", "ttml", "txt"];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    #[serde(with = "crate::playlist::native_path")]
    pub song: PathBuf,
    #[serde(with = "crate::playlist::native_path")]
    pub file: PathBuf,
    pub offset: i32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub switch_ms: u16,
    pub style: Style,
    #[serde(with = "crate::playlist::native_path")]
    pub folder: PathBuf,
    pub links: Vec<Link>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            style: Style::default(),
            switch_ms: 620,
            folder: PathBuf::new(),
            links: Vec::new(),
        }
    }
}
impl Preferences {
    pub fn set_file(&mut self, song: PathBuf, file: PathBuf) {
        let offset = self.link(&song).map_or(0, |l| l.offset);
        self.update(Link { song, file, offset });
    }
    pub fn link(&self, path: &Path) -> Option<&Link> {
        self.links.iter().find(|l| l.song == path)
    }
    pub fn update(&mut self, link: Link) {
        self.links.retain(|l| l.song != link.song);
        if !link.file.as_os_str().is_empty() || link.offset != 0 {
            self.links.push(link);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimedSpan {
    /// Scalar indices in the original line, not byte offsets.
    pub chars: Range<usize>,
    pub start: i64,
    /// An open-ended final word fills immediately at its start (end == start).
    pub end: i64,
}

#[derive(Clone, Copy)]
enum WordEnds {
    /// LRC boundaries also define the next onset. Reject a broken sequence.
    Boundaries,
    /// TTML intervals may extend into the next line of a duet.
    Intervals,
}

#[derive(Debug, Default)]
pub struct LyricLine {
    pub start: i64,
    pub end: Option<i64>,
    pub text: String,
    pub translation: String,
    pub spans: Vec<TimedSpan>,
}

#[derive(Debug, Default)]
pub struct LyricsDocument {
    pub lines: Vec<LyricLine>,
    pub timed: bool,
    pub offset: i64,
    /// In display order, with the original indices for timing and hit testing.
    /// Empty stamps still close a cue, but take up no space in a list.
    nonempty: Vec<usize>,
    has_translations: bool,
}

pub fn milliseconds(frame: u64, rate: u32) -> i64 {
    i64::try_from(u128::from(frame) * 1000 / u128::from(rate.max(1))).unwrap_or(i64::MAX)
}

fn timestamp(s: &str) -> Option<i64> {
    let (min, rest) = s.split_once(':')?;
    let (sec, part) = rest.split_once(['.', ':']).unwrap_or((rest, ""));
    if min.len() > 5 || sec.len() > 2 || !part.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let seconds = sec.parse::<u8>().ok()?;
    if seconds >= 60 {
        return None;
    }
    let fraction = part
        .bytes()
        .chain([b'0'; 3])
        .take(3)
        .fold(0_i64, |v, c| v * 10 + i64::from(c - b'0'));
    Some(i64::from(min.parse::<u32>().ok()?) * 60_000 + i64::from(seconds) * 1000 + fraction)
}

fn tag(s: &str) -> Option<(i64, &str)> {
    let close = match s.as_bytes().first()? {
        b'[' => b']',
        b'<' => b'>',
        _ => return None,
    };
    let end = s.as_bytes().iter().take(24).position(|&c| c == close)?;
    let (clock, rest) = (s.get(1..end)?, s.get(end + 1..)?);
    Some((timestamp(clock)?, rest))
}

/// A final stamp closes the preceding span. It does not start a blank
/// sentence. A stamp on a line by itself *does* start an instrumental gap.
fn content(mut s: &str, start: i64, mut at: i64) -> LyricLine {
    let mut line = LyricLine {
        start,
        ..Default::default()
    };
    let mut count = 0;
    let mut segment = 0;
    let mut valid = at >= start;
    while !s.is_empty() {
        if let Some((time, rest)) = tag(s) {
            // Repeated boundaries within one word form one singing unit.
            if time == at {
                s = rest;
                continue;
            }
            valid &= time >= at;
            if count > segment {
                if time > at {
                    line.spans.push(TimedSpan {
                        chars: segment..count,
                        start: at,
                        end: time,
                    });
                } else {
                    valid = false;
                }
            }
            segment = count;
            at = time;
            s = rest;
        } else {
            let c = s.chars().next().unwrap();
            line.text.push(c);
            count += 1;
            s = &s[c.len_utf8()..];
        }
    }
    if count == segment && at > start && valid {
        line.end = Some(at);
    }
    if count > segment && (segment > 0 || at > start) {
        line.spans.push(TimedSpan {
            chars: segment..count,
            start: at,
            end: i64::MAX,
        });
    }
    // A line with just an end stamp is line-timed. Keep a single word
    // with a distinct onset so it can stay unlit during the leading rest.
    if !valid || matches!(line.spans.as_slice(), [only] if only.start == start) {
        line.spans.clear();
    }
    line
}

fn translation_prefix(s: &str) -> (bool, &str) {
    if let Some(rest) = s
        .strip_prefix("[tr:")
        .and_then(|s| s.split_once(']'))
        .map(|v| v.1)
    {
        (true, rest.trim_start())
    } else if let Some(rest) = s.strip_prefix('♪') {
        (true, rest.trim_start())
    } else {
        (false, s)
    }
}

impl LyricsDocument {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        Self::read(bytes, false).ok()
    }

    /// Sniff XML in embedded lyrics too. A named TTML file must parse as
    /// TTML, even if it is damaged before the opening tag.
    fn read(bytes: &[u8], require_ttml: bool) -> Result<Self, String> {
        if bytes.len() > MAX_DOCUMENT_BYTES {
            return Err("lyrics exceed 4 MiB".into());
        }
        let text = if let Some((codec, skip)) = encoding_rs::Encoding::for_bom(bytes) {
            codec
                .decode_without_bom_handling_and_without_replacement(&bytes[skip..])
                .ok_or("invalid Unicode lyrics")?
        } else if let Ok(utf) = std::str::from_utf8(bytes) {
            std::borrow::Cow::Borrowed(utf)
        } else {
            encoding_rs::GBK
                .decode_without_bom_handling_and_without_replacement(bytes)
                .ok_or("cannot decode lyrics")?
        };
        let text = text.trim_end_matches('\0');
        if text.contains('\0') {
            return Err("unexpected NUL in lyrics".into());
        }
        if require_ttml || ttml::looks_like(text) {
            return ttml::parse(text);
        }
        Self::lrc_or_plain(text).ok_or_else(|| "no usable lyrics or line limit exceeded".into())
    }

    fn lrc_or_plain(text: &str) -> Option<Self> {
        let mut plain = Vec::new();
        let mut parsed = Vec::new();
        let mut offset = 0;
        let mut budget = 8 * 1024 * 1024;
        for raw in text
            .split(['\n', '\r'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if raw.len() > MAX_LINE_BYTES || plain.len() >= MAX_LINES {
                return None;
            }
            let mut s = raw;
            let mut starts = Vec::new();
            let mut word_tag = false;
            while let Some((time, rest)) = tag(s) {
                word_tag |= !starts.is_empty() && s.starts_with('<');
                starts.push(time);
                if starts.len() > 128 {
                    return None;
                }
                s = rest;
            }
            if starts.is_empty() {
                if let Some(field) = s.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                    if let Some((k, v)) = field.split_once(':')
                        && k.eq_ignore_ascii_case("offset")
                    {
                        offset = v.trim().parse::<i32>().map_or(0, i64::from);
                    }
                } else if !s.starts_with('[') {
                    plain.push(LyricLine {
                        text: s.to_owned(),
                        ..Default::default()
                    });
                }
                continue;
            }
            let (translation, body) = translation_prefix(s.trim());
            // Angle brackets mark words. Consecutive square stamps are
            // repetitions unless the text itself contains a timed boundary.
            let mut first_word = None;
            if starts.len() > 1
                && (word_tag
                    || body
                        .match_indices(['[', '<'])
                        .any(|(i, _)| tag(&body[i..]).is_some()))
            {
                first_word = starts.last().copied();
                starts.truncate(1);
            }
            if starts.len() * body.len() > budget {
                return None;
            }
            budget -= starts.len() * body.len();
            for time in starts {
                if parsed.len() >= MAX_LINES {
                    return None;
                }
                parsed.push((translation, content(body, time, first_word.unwrap_or(time))));
            }
        }
        if parsed.is_empty() {
            return Self::from_lines(plain, false, 0);
        }
        Self::merge(parsed, offset, WordEnds::Boundaries)
    }
    fn merge(mut parsed: Vec<(bool, LyricLine)>, offset: i64, words: WordEnds) -> Option<Self> {
        parsed.sort_by_key(|(tr, line)| (line.start, line.text.is_empty(), *tr));
        let mut lines: Vec<LyricLine> = Vec::new();
        for (_, line) in parsed {
            if let Some(prev) = lines.last_mut()
                && prev.start == line.start
            {
                if !line.text.is_empty() && prev.text != line.text && prev.translation != line.text
                {
                    let separator = if prev.translation.is_empty() {
                        ""
                    } else {
                        "  "
                    };
                    if prev.translation.len() + separator.len() + line.text.len() > MAX_LINE_BYTES {
                        return None;
                    }
                    prev.translation.push_str(separator);
                    prev.translation.push_str(&line.text);
                }
            } else {
                lines.push(line);
            }
        }
        let mut next = None;
        for line in lines.iter_mut().rev() {
            if let Some(t) = next {
                line.end = Some(line.end.map_or(t, |v| v.min(t)));
            }
            next = Some(line.start);
            if let Some(last) = line.spans.last_mut()
                && last.end == i64::MAX
            {
                // With no closing stamp or following cue we know the onset
                // but have no duration to interpolate over.
                last.end = line.end.unwrap_or(last.start);
            }
            if let Some(end) = line.end {
                match words {
                    WordEnds::Intervals => line.spans.retain_mut(|s| {
                        s.end = s.end.min(end);
                        s.start < s.end
                    }),
                    WordEnds::Boundaries
                        if line.spans.iter().any(|s| s.end > end || s.start >= s.end) =>
                    {
                        line.spans.clear();
                    }
                    WordEnds::Boundaries => {}
                }
            }
        }
        Self::from_lines(lines, true, offset)
    }
    fn from_lines(lines: Vec<LyricLine>, timed: bool, offset: i64) -> Option<Self> {
        let nonempty: Vec<_> = (0..lines.len())
            .filter(|&i| !lines[i].text.is_empty())
            .collect();
        if nonempty.is_empty() {
            return None;
        }
        Some(Self {
            has_translations: lines.iter().any(|l| !l.translation.is_empty()),
            lines,
            nonempty,
            timed,
            offset,
        })
    }
    pub fn at(&self, ms: i64) -> Option<usize> {
        let i = self
            .lines
            .partition_point(|line| line.start <= ms)
            .checked_sub(1)?;
        let line = &self.lines[i];
        (self.timed && !line.text.is_empty() && line.end.is_none_or(|end| ms < end)).then_some(i)
    }
    fn started(&self, ms: i64) -> usize {
        self.nonempty
            .partition_point(|&i| self.lines[i].start <= ms)
    }
    /// Hold the last line across a rest and show the first before it starts.
    /// The active cue still comes from `at`.
    pub fn context_line(&self, ms: i64) -> usize {
        self.nonempty
            .get(self.started(ms).saturating_sub(1))
            .copied()
            .unwrap_or(0)
    }
    pub fn clock(&self, media_ms: i64, adjust: i32) -> i64 {
        media_ms
            .saturating_add(self.offset)
            .saturating_add(i64::from(adjust))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn merged_translation_obeys_the_line_limit_including_separators() {
        let first = "a".repeat(MAX_LINE_BYTES / 2);
        let second = "b".repeat(MAX_LINE_BYTES / 2 - 2);
        let mut text = format!("[00:00]song\n[00:00]{first}\n[00:00]{second}");
        let doc = LyricsDocument::parse(text.as_bytes()).unwrap();
        assert_eq!(doc.lines[0].translation.len(), MAX_LINE_BYTES);
        text.push('b');
        assert!(LyricsDocument::parse(text.as_bytes()).is_none());
    }

    #[test]
    fn repeats_translations_credits_and_gaps() {
        let d=LyricsDocument::parse("\u{feff}[offset:+200]\r[00:00.00-1]credit\r[00:03.0]\r[00:01.00]♪ 译文\r[00:01.000][00:05]歌詞\r[00:05][tr:zh-Hans]翻译".as_bytes()).unwrap();
        assert_eq!(d.lines.len(), 3);
        assert_eq!(d.at(d.clock(800, 0)), Some(0));
        assert_eq!(d.lines[0].text, "歌詞");
        assert_eq!(d.lines[0].translation, "译文");
        assert_eq!(d.at(3000), None);
        assert_eq!(d.lines[2].translation, "翻译");
        assert!(d.lines[0].spans.is_empty());
        assert_eq!(milliseconds(66_150, 44100), 1500);
    }
    #[test]
    fn square_and_angle_spans_with_and_without_tail() {
        let d=LyricsDocument::parse("[00:03]甲<00:03.4>乙\n[00:05]next[00:06]\n[00:01]最初[00:01.30]の[00:02.030]歌[00:02.9]".as_bytes()).unwrap();
        assert_eq!(d.lines[0].text, "最初の歌");
        assert_eq!(
            d.lines[0].spans[1],
            TimedSpan {
                chars: 2..3,
                start: 1300,
                end: 2030
            }
        );
        assert_eq!(d.at(2900), None);
        assert_eq!(d.lines[1].spans[1].end, 5000);
        assert!(d.lines[2].spans.is_empty());
        assert_eq!(d.at(6000), None);
    }
    #[test]
    fn cue_and_first_word_have_separate_clocks() {
        for text in [
            "[00:01]<00:02>A<00:03>B<00:04>",
            "[00:01] <00:02>A<00:03>B<00:04>",
            "[00:01][00:02]A[00:03]B[00:04]",
        ] {
            let doc = LyricsDocument::parse(text.as_bytes()).unwrap();
            assert_eq!(doc.lines.len(), 1);
            let line = &doc.lines[0];
            assert_eq!((line.start, line.end), (1000, Some(4000)));
            assert_eq!(line.text, "AB");
            assert_eq!(line.spans[0].start, 2000);
            assert_eq!(line.spans[0].end, 3000);
        }
        let doc = LyricsDocument::parse(b"[00:01]<00:02>A\n[00:04][00:08]B [chorus]").unwrap();
        assert_eq!(doc.lines.len(), 3);
        let first = &doc.lines[0].spans[0];
        assert_eq!((first.start, first.end), (2000, 4000));
        assert_eq!(doc.lines[2].text, "B [chorus]");
        assert_eq!(doc.lines[2].start, 8000);
    }

    #[test]
    fn adjacent_equal_stamps_form_a_single_syllable() {
        let d = LyricsDocument::parse(b"[00:01]a[00:01]b[00:02]c[00:03]").unwrap();
        assert_eq!(d.lines[0].spans[0].chars, 0..2);
    }
    #[test]
    fn decoding_and_bad_tags() {
        assert!(LyricsDocument::parse(b"[00:00.00-1]credit").is_none());
        assert!(LyricsDocument::parse(b"[au:composer]\n[00:01]").is_none());
        let d = LyricsDocument::parse(&[0xd6, 0xd0, 0xce, 0xc4]).unwrap();
        assert!(!d.timed);
        assert_eq!(d.lines[0].text, "中文");
        let d = LyricsDocument::parse(b"[00:05]a[00:04]b\n[00:03]c").unwrap();
        assert_eq!(d.lines[1].text, "ab");
        assert!(d.lines[1].spans.is_empty());
    }
}
