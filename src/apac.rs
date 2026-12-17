//! APAC container input and the qualified Core Audio discrete channel orders.
//! Speaker angles follow the Apple geometry used by the output renderer.
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::Arc;

use apac_core::model::ChannelLayout;

#[cfg(all(test, feature = "decode"))]
pub(crate) mod test_media;

use crate::media::{MediaCursor, OpenedMedia};

pub(crate) struct Source {
    reader: MediaCursor,
    bytes: u64,
    cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl Source {
    pub(crate) fn new(
        media: &Arc<OpenedMedia>,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Self {
        Self {
            // Core seeks before each table entry and packet. A BufReader
            // would discard its 256 KiB read-ahead on each of those seeks.
            reader: media.cursor(),
            bytes: media.file_len(),
            cancelled,
        }
    }

    fn check(&self) -> io::Result<()> {
        if (self.cancelled)() {
            // Interrupted is retried by read_exact, so use a terminal error.
            Err(io::Error::other("APAC operation cancelled"))
        } else {
            Ok(())
        }
    }
}

impl Read for Source {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.check()?;
        self.reader.read(out)
    }
}
impl Seek for Source {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.check()?;
        self.reader.seek(position)
    }
}
impl apac_container::Source for Source {
    fn length(&mut self) -> io::Result<u64> {
        self.check()?;
        Ok(self.bytes)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Destination {
    Speaker {
        azimuth: f32,
        elevation: f32,
    },
    /// Semantic order, not Core Audio's numeric label: `CICP_13`'s LFE2/LFE3
    /// are the renderer's LFE1/LFE2 respectively.
    Lfe,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Channel {
    pub name: &'static str,
    #[cfg_attr(not(feature = "decode"), allow(dead_code))]
    pub destination: Destination,
}
const fn speaker(name: &'static str, azimuth: f32, elevation: f32) -> Channel {
    Channel {
        name,
        destination: Destination::Speaker { azimuth, elevation },
    }
}
const fn lfe(name: &'static str) -> Channel {
    Channel {
        name,
        destination: Destination::Lfe,
    }
}

/// Fixed full-range buses in the validated APAC channel order. Core's 7.1.4
/// WAVE order puts rear before side; APAC puts side before rear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FixedLayout {
    SevenOneFour,
    NineOneSix,
    TwentyTwoTwo,
}

#[cfg(feature = "decode")]
impl FixedLayout {
    pub(crate) fn labels(self) -> &'static [&'static std::ffi::CStr] {
        match self {
            Self::SevenOneFour => &[
                c"M+030", c"M-030", c"M+000", c"LFE1", c"M+090", c"M-090", c"M+135", c"M-135",
                c"U+045", c"U-045", c"U+135", c"U-135",
            ],
            Self::NineOneSix => &[
                c"M+030", c"M-030", c"M+000", c"LFE1", c"M+110", c"M-110", c"M+150", c"M-150",
                c"M+070", c"M-070", c"U+070", c"U-070", c"U+110", c"U-110", c"U+150", c"U-150",
            ],
            Self::TwentyTwoTwo => &[
                c"M+060", c"M-060", c"M+000", c"LFE1", c"M+135", c"M-135", c"M+030", c"M-030",
                c"M+180", c"LFE2", c"M+090", c"M-090", c"U+045", c"U-045", c"U+000", c"T+000",
                c"U+135", c"U-135", c"U+090", c"U-090", c"U+180", c"B+000", c"B+045", c"B-045",
            ],
        }
    }

    #[cfg(any(macinrender_output, test))]
    pub(crate) fn layout(self) -> Layout {
        let count = match self {
            Self::SevenOneFour => 12,
            Self::NineOneSix => 16,
            Self::TwentyTwoTwo => 24,
        };
        Layout::discrete(count).expect("known APAC speaker layout")
    }
}

#[cfg(feature = "decode")]
impl Destination {
    pub(crate) fn position(self) -> Option<[f32; 3]> {
        let Self::Speaker { azimuth, elevation } = self else {
            return None;
        };
        Some(crate::decoder::speaker_direction(azimuth, elevation))
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Layout {
    pub name: &'static str,
    pub channels: &'static [Channel],
}
impl Layout {
    pub(crate) fn from_core(layout: &ChannelLayout, count: u32) -> Result<Self, String> {
        if layout.ambisonic_order.is_some() || matches!(layout.tag >> 16, 190 | 191) {
            return Err("APAC HOA playback needs an ambisonic renderer; this player currently supports discrete channels".into());
        }
        let expected = ChannelLayout::discrete(count)
            .ok_or_else(|| format!("Unsupported APAC channel layout {:#010x}", layout.tag))?;
        if !layout.equivalent(&expected) {
            return Err(format!(
                "Unsupported APAC channel layout {:#010x}; channel count alone does not define speaker positions",
                layout.tag
            ));
        }
        Self::discrete(count)
    }

    #[cfg(feature = "decode")]
    pub(crate) fn speaker_labels(self) -> &'static [&'static std::ffi::CStr] {
        if let Some(array) = self.fixed_array() {
            return array.labels();
        }
        match self.channels.len() {
            1 => &[c"M+000"],
            2 => &[c"M+030", c"M-030"],
            6 => &[c"M+030", c"M-030", c"M+000", c"LFE1", c"M+110", c"M-110"],
            8 => &[
                c"M+030", c"M-030", c"M+000", c"LFE1", c"M+110", c"M-110", c"M+150", c"M-150",
            ],
            _ => unreachable!("validated APAC discrete layout"),
        }
    }

    pub(crate) fn fixed_array(self) -> Option<FixedLayout> {
        match self.name {
            "7.1.4" => Some(FixedLayout::SevenOneFour),
            "9.1.6" => Some(FixedLayout::NineOneSix),
            "22.2" => Some(FixedLayout::TwentyTwoTwo),
            _ => None,
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "qualified discrete channel orders are kept together for auditing"
    )]
    fn discrete(count: u32) -> Result<Self, String> {
        let (name, channels): (_, &[_]) = match count {
            1 => const { ("Mono", &[speaker("Mono", 0.0, 0.0)] as &[Channel]) },
            2 => {
                const {
                    (
                        "Stereo",
                        &[speaker("L", 30.0, 0.0), speaker("R", -30.0, 0.0)] as &[Channel],
                    )
                }
            }
            6 => {
                const {
                    (
                        "5.1",
                        &[
                            speaker("L", 30.0, 0.0),
                            speaker("R", -30.0, 0.0),
                            speaker("C", 0.0, 0.0),
                            lfe("LFE"),
                            speaker("Ls", 110.0, 0.0),
                            speaker("Rs", -110.0, 0.0),
                        ] as &[Channel],
                    )
                }
            }
            8 => {
                const {
                    (
                        "7.1",
                        &[
                            speaker("L", 30.0, 0.0),
                            speaker("R", -30.0, 0.0),
                            speaker("C", 0.0, 0.0),
                            lfe("LFE"),
                            speaker("Ls", 110.0, 0.0),
                            speaker("Rs", -110.0, 0.0),
                            speaker("Rls", 150.0, 0.0),
                            speaker("Rrs", -150.0, 0.0),
                        ] as &[Channel],
                    )
                }
            }
            12 => {
                const {
                    (
                        "7.1.4",
                        &[
                            speaker("L", 30.0, 0.0),
                            speaker("R", -30.0, 0.0),
                            speaker("C", 0.0, 0.0),
                            lfe("LFE"),
                            speaker("Ls", 110.0, 0.0),
                            speaker("Rs", -110.0, 0.0),
                            speaker("Rls", 150.0, 0.0),
                            speaker("Rrs", -150.0, 0.0),
                            speaker("Vhl", 45.0, 45.0),
                            speaker("Vhr", -45.0, 45.0),
                            speaker("Ltr", 135.0, 45.0),
                            speaker("Rtr", -135.0, 45.0),
                        ] as &[Channel],
                    )
                }
            }
            16 => {
                const {
                    (
                        "9.1.6",
                        &[
                            speaker("L", 30.0, 0.0),
                            speaker("R", -30.0, 0.0),
                            speaker("C", 0.0, 0.0),
                            lfe("LFE"),
                            speaker("Ls", 110.0, 0.0),
                            speaker("Rs", -110.0, 0.0),
                            speaker("Rls", 150.0, 0.0),
                            speaker("Rrs", -150.0, 0.0),
                            speaker("Lw", 60.0, 0.0),
                            speaker("Rw", -60.0, 0.0),
                            speaker("Vhl", 45.0, 45.0),
                            speaker("Vhr", -45.0, 45.0),
                            speaker("Ltm", 90.0, 45.0),
                            speaker("Rtm", -90.0, 45.0),
                            speaker("Ltr", 135.0, 45.0),
                            speaker("Rtr", -135.0, 45.0),
                        ] as &[Channel],
                    )
                }
            }
            24 => {
                const {
                    (
                        "22.2",
                        &[
                            speaker("Lw", 60.0, 0.0),
                            speaker("Rw", -60.0, 0.0),
                            speaker("C", 0.0, 0.0),
                            lfe("LFE2"),
                            speaker("Rls", 150.0, 0.0),
                            speaker("Rrs", -150.0, 0.0),
                            speaker("L", 30.0, 0.0),
                            speaker("R", -30.0, 0.0),
                            speaker("Cs", 180.0, 0.0),
                            lfe("LFE3"),
                            speaker("Lss", 90.0, 0.0),
                            speaker("Rss", -90.0, 0.0),
                            speaker("Vhl", 45.0, 45.0),
                            speaker("Vhr", -45.0, 45.0),
                            speaker("Vhc", 0.0, 30.0),
                            speaker("Ts", 0.0, 90.0),
                            speaker("Ltr", 135.0, 45.0),
                            speaker("Rtr", -135.0, 45.0),
                            speaker("Ltm", 90.0, 45.0),
                            speaker("Rtm", -90.0, 45.0),
                            speaker("Ctr", 180.0, 45.0),
                            speaker("Cb", 0.0, -15.0),
                            speaker("Lb", 45.0, -15.0),
                            speaker("Rb", -45.0, -15.0),
                        ] as &[Channel],
                    )
                }
            }
            _ => return Err("Unsupported APAC discrete layout".into()),
        };
        Ok(Self { name, channels })
    }
}

pub(crate) fn inspect(source: Source) -> Result<crate::inspection::FieldReport, String> {
    let media = apac_container::Media::open(source).map_err(|error| error.to_string())?;
    let track = media.track();
    let layout = Layout::from_core(&track.layout, track.channels);
    let layout_name = layout.as_ref().map_or_else(
        |_| {
            track
                .layout
                .name
                .clone()
                .unwrap_or_else(|| format!("{:#010x}", track.layout.tag))
        },
        |layout| layout.name.to_owned(),
    );
    let channels = layout.as_ref().map_or_else(
        |_| "See layout metadata".into(),
        |layout| {
            layout
                .channels
                .iter()
                .map(|ch| ch.name)
                .collect::<Vec<_>>()
                .join(" ")
        },
    );
    let (playback, array) = match layout {
        Ok(layout) => ("Discrete channel playback".into(), layout.fixed_array()),
        Err(error) => (error, None),
    };
    let mut fields = vec![
        ("Codec".into(), "Apple Positional Audio Codec (APAC)".into()),
        ("Container".into(), media.container().to_uppercase()),
        ("Sample rate".into(), format!("{} Hz", track.sample_rate)),
        (
            "Layout".into(),
            format!("{layout_name} · {} channels", track.channels),
        ),
        ("Channel order".into(), channels),
        ("Layout tag".into(), format!("{:#010x}", track.layout.tag)),
        ("Valid frames".into(), track.table.valid_frames.to_string()),
        (
            "Priming / remainder".into(),
            format!(
                "{} / {} frames",
                track.table.priming_frames, track.table.remainder_frames
            ),
        ),
        ("Packets".into(), track.packet_count.to_string()),
        ("Playback".into(), playback),
    ];
    if array == Some(FixedLayout::TwentyTwoTwo) {
        fields.push((
            "22.2 LFE".into(),
            "CICP_13 LFE2 / LFE3 → renderer LFE1 / LFE2".into(),
        ));
    }
    fields.push((
        "Metadata processing".into(),
        "DRC, loudness and scene/renderer metadata are not applied".into(),
    ));
    Ok(crate::inspection::FieldReport {
        summary: [
            format!("APAC · {} Hz", track.sample_rate),
            format!("{layout_name} · {} ch", track.channels),
            "Not applied".into(),
        ],
        fields,
    })
}
