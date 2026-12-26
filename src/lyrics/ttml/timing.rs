//! Resolve media time before quantizing to the player's millisecond clock.
//! In particular, sequences of NTSC frames must not round once per word.
use super::{attr, error};
use roxmltree::Node;

#[derive(Clone, Copy)]
pub(super) struct Clock {
    nominal: u32,
    fps: f64,
    subframes: u32,
    ticks: f64,
    apple: bool,
}

fn digits(s: &str) -> Option<u32> {
    s.bytes()
        .all(|c| c.is_ascii_digit())
        .then(|| s.parse().ok())?
}

fn decimal(s: &str) -> Option<f64> {
    if let Some((whole, part)) = s.split_once('.') {
        if part.is_empty() || !part.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        digits(whole)?;
    } else {
        digits(s)?;
    }
    s.parse().ok()
}

fn positive(value: &str) -> Option<u32> {
    digits(value).filter(|&n| n > 0)
}

impl Clock {
    pub fn new(root: Node<'_, '_>) -> Result<Self, String> {
        if attr(root, "timeBase").is_some_and(|v| !matches!(v, "media" | "smpte"))
            || attr(root, "dropMode").is_some_and(|v| v != "nonDrop")
        {
            return Err(error(root, "expected media time or non-drop frame time"));
        }
        let number = |key: &str, default| {
            attr(root, key).map_or(Ok(default), |s| {
                positive(s).ok_or_else(|| error(root, &format!("invalid {key}")))
            })
        };
        let nominal = number("frameRate", 30)?;
        let subframes = number("subFrameRate", 1)?;
        let mut fps = f64::from(nominal);
        if let Some(rate) = attr(root, "frameRateMultiplier") {
            let mut fields = rate.split_ascii_whitespace();
            let numerator = fields.next().and_then(positive);
            let denominator = fields.next().and_then(positive);
            let (Some(n), Some(d), None) = (numerator, denominator, fields.next()) else {
                return Err(error(root, "invalid frameRateMultiplier"));
            };
            fps *= f64::from(n) / f64::from(d);
        }
        let ticks = if attr(root, "tickRate").is_some() {
            f64::from(number("tickRate", 1)?)
        } else if attr(root, "frameRate").is_some() {
            fps * f64::from(subframes)
        } else {
            1.
        };
        let apple = attr(root, "timing").is_some()
            || root
                .namespaces()
                .any(|ns| ns.uri().contains("apple.com/") || ns.uri().contains("amll"));
        Ok(Self {
            nominal,
            fps,
            subframes,
            ticks,
            apple,
        })
    }

    fn clock_time(self, s: &str) -> Option<f64> {
        let mut parts = s.split(':');
        let first = digits(parts.next()?)?;
        let second = parts.next()?;
        let (hours, mins, seconds) = match parts.next() {
            Some(third) => (first, digits(second).filter(|&m| m < 60)?, third),
            None => (0, first, second),
        };
        let mut time = f64::from(hours) * 3600. + f64::from(mins) * 60.;
        if let Some(frames) = parts.next() {
            if parts.next().is_some() {
                return None;
            }
            let (frames, fraction) = frames.split_once('.').unwrap_or((frames, "0"));
            let frame = digits(frames).filter(|&n| n < self.nominal)?;
            let sub = digits(fraction).filter(|&n| n < self.subframes)?;
            time += f64::from(digits(seconds).filter(|&s| s < 60)?)
                + (f64::from(frame) + f64::from(sub) / f64::from(self.subframes)) / self.fps;
        } else {
            time += decimal(seconds).filter(|&s| s < 60.)?;
        }
        Some(time)
    }

    fn seconds(self, s: &str) -> Option<f64> {
        if s.contains(':') {
            return self.clock_time(s);
        }
        for (unit, factor) in [
            ("ms", 0.001),
            ("h", 3600.),
            ("m", 60.),
            ("s", 1.),
            ("f", 1. / self.fps),
            ("t", 1. / self.ticks),
        ] {
            if let Some(value) = s.strip_suffix(unit) {
                return Some(decimal(value)? * factor);
            }
        }
        // Some lyric writers serialize seconds without a suffix.
        decimal(s)
    }

    pub fn resolve(self, node: Node<'_, '_>, parent: Window, base: f64) -> Result<Window, String> {
        let read = |key| {
            node.attribute(key)
                .map(|s| {
                    self.seconds(s.trim())
                        .filter(|&v| v <= 1e9)
                        .ok_or_else(|| error(node, &format!("invalid {key} time")))
                })
                .transpose()
        };
        let begin = read("begin")?;
        let end = read("end")?;
        let duration = read("dur")?;
        // Apple's lyric clocks, including their short MM:SS form, are
        // absolute even under an already timed verse or line. Offset
        // expressions such as 250ms still count from the container.
        let absolute = |key| {
            node.attribute(key).is_some_and(|raw| {
                let colons = raw.matches(':').count();
                colons == 1 || (self.apple && colons > 0)
            })
        };
        let start = begin.map_or(base, |t| if absolute("begin") { t } else { base + t });
        let end = end.map(|t| if absolute("end") { t } else { base + t });
        let end = earliest(end, duration.map(|span| start + span));
        if end.is_some_and(|e| e < start) {
            return Err(error(node, "end precedes begin"));
        }
        Ok(Window {
            start: start.max(parent.start),
            end: earliest(end, parent.end),
            anchored: begin.is_some(),
            bounded: end.is_some(),
        })
    }
}

fn earliest(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        _ => a.or(b),
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "bounded TTML media times in seconds"
)]
pub(super) fn ms(seconds: f64) -> i64 {
    (seconds * 1000.).round() as i64
}

#[derive(Clone, Copy, Default)]
pub(super) struct Window {
    pub start: f64,
    pub end: Option<f64>,
    pub anchored: bool,
    pub bounded: bool,
}

impl Window {
    pub fn empty(self) -> bool {
        self.end.is_some_and(|e| e <= self.start)
    }
    pub fn timed(self) -> bool {
        self.anchored || self.bounded
    }
    pub fn finish(self, intrinsic: Option<f64>) -> Option<f64> {
        if self.bounded {
            self.end
        } else {
            earliest(self.end, intrinsic)
        }
    }
}

/// In a parallel container children share the parent's zero. In a sequence
/// each timed element starts its own clock at the preceding sibling's end.
pub(super) struct Children {
    window: Window,
    sequence: bool,
    cursor: Option<f64>,
    latest: Option<f64>,
}

impl Children {
    pub fn new(node: Node<'_, '_>, window: Window) -> Result<Self, String> {
        let sequence = match node.attribute("timeContainer") {
            None | Some("par") => false,
            Some("seq") => true,
            Some(_) => return Err(error(node, "timeContainer must be par or seq")),
        };
        Ok(Self {
            window,
            sequence,
            cursor: Some(window.start),
            latest: None,
        })
    }

    pub fn next(&self, node: Node<'_, '_>, clock: Clock) -> Result<Window, String> {
        let base = self
            .cursor
            .ok_or_else(|| error(node, "previous sequential cue needs an end or dur"))?;
        clock.resolve(node, self.window, base)
    }
    pub fn advance(&mut self, end: Option<f64>) {
        if self.sequence {
            self.cursor = end;
        }
        if let Some(e) = end {
            self.latest = Some(self.latest.map_or(e, |t| t.max(e)));
        }
    }
    pub fn end(self) -> Option<f64> {
        self.window.finish(self.latest)
    }
}
