//! Virtual speakers in the room. Objects are mixed to a loudspeaker layout
//! first, and the room then hears its speakers in their place: one fixed source
//! for each channel, where the room package is calibrated for it.

/// The layouts a room package can be calibrated for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeakerArray {
    SevenOneFour,
    NineOneSix,
    TwentyTwoTwo,
}

impl SpeakerArray {
    /// How many LFE channels it has.
    #[must_use]
    pub const fn lfes(self) -> usize {
        match self {
            Self::TwentyTwoTwo => 2,
            Self::SevenOneFour | Self::NineOneSix => 1,
        }
    }
}

/// A full-range speaker of an array.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArraySpeaker {
    /// The source that plays it in a room session.
    pub id: u64,
    pub label: &'static str,
    /// Nominal azimuth and elevation in degrees.
    pub angles: [f32; 2],
}

impl ArraySpeaker {
    /// Its direction in Scene coordinates.
    #[must_use]
    pub fn direction(self) -> [f32; 3] {
        let [azimuth, elevation] = self.angles.map(f32::to_radians);
        [
            -azimuth.sin() * elevation.cos(),
            azimuth.cos() * elevation.cos(),
            elevation.sin(),
        ]
    }
}

#[cfg(native_macinrender)]
pub use mix::SpeakerMix;

#[cfg(native_macinrender)]
mod mix {
    use super::{ArraySpeaker, SpeakerArray};
    use crate::{FIELD_SCREEN_REFERENCE, Frame, ObjectState, Plane, Update, raw, size};
    use mradm_dsp::triple_balance::{Layout, Position, panner};
    use mradm_render::live::{self, Role, field};
    use mradm_render::live_triple_balance::{Config, Renderer, Spread};
    use mradm_render::routing;
    use mradm_scene::layouts::{self, Geometry, Speaker};
    use std::ffi::CString;

    const POSITION: u64 = 1 << 2;

    impl SpeakerArray {
        const fn core_id(self) -> &'static str {
            match self {
                Self::SevenOneFour => "4+7+0",
                Self::NineOneSix => "9.1.6",
                Self::TwentyTwoTwo => "9+10+3",
            }
        }

        /// Its channels in the order the panner writes them. A channel's source
        /// in the room is numbered from one in the same order.
        fn channels(self) -> &'static [Speaker] {
            &layouts::find(self.core_id(), &Geometry::Standard)
                .expect("built-in speaker layout")
                .speakers
        }

        pub fn speakers(self) -> impl Iterator<Item = ArraySpeaker> {
            (1..)
                .zip(self.channels())
                .filter(|(_, speaker)| !speaker.is_lfe)
                .map(|(id, speaker)| ArraySpeaker {
                    id,
                    label: speaker.label,
                    angles: [speaker.azimuth, speaker.elevation],
                })
        }

        /// How much of an object at this Scene position each of
        /// [`Self::speakers`] plays. Beyond the panner's reach it is as much as
        /// at the edge of that.
        pub fn gains(self, [x, y, z]: [f32; 3]) -> impl Iterator<Item = f32> {
            let layout = match self {
                Self::SevenOneFour => Layout::Seven,
                Self::NineOneSix => Layout::Nine,
                Self::TwentyTwoTwo => Layout::Room222,
            };
            let floor = if layout.has_floor() { -1.0 } else { 0.0 };
            let position = Position {
                x: x.clamp(-1.0, 1.0),
                y: y.clamp(-1.0, 1.0),
                z: z.clamp(floor, 1.0),
            };
            panner::point(position, 1.0, layout)
                .unwrap_or_default()
                .into_iter()
                .zip(self.channels())
                .filter(|(_, speaker)| !speaker.is_lfe)
                .map(|(gain, _)| gain)
        }
    }

    enum Feed {
        /// A speaker in this direction plays its share of the objects.
        Objects([f32; 3]),
        /// The source LFE that goes to this channel. Without one it is silent:
        /// the room takes its calibration only for a complete array.
        Lfe(Option<u64>),
    }

    struct Channel {
        label: CString,
        feed: Feed,
    }

    /// Mixes one generation of objects to an array. A session does that for
    /// itself; a picture of the speakers needs no more than this.
    pub struct SpeakerMix {
        panner: Renderer,
        objects: Vec<u64>,
        channels: Vec<Channel>,
        interleaved: Vec<f32>,
        planar: Vec<f32>,
    }

    impl SpeakerMix {
        /// `rate` is that of the source. LFE sources are in destination order.
        pub fn new(
            array: SpeakerArray,
            rate: u32,
            generation: u64,
            objects: &[u64],
            lfes: &[u64],
        ) -> Result<Self, String> {
            if array == SpeakerArray::TwentyTwoTwo && rate != 48_000 {
                return Err("22.2 virtual speakers need a programme at 48 kHz".into());
            }
            if lfes.len() > array.lfes() {
                return Err("The virtual speakers have fewer LFE channels than the source".into());
            }
            let mut panner = Renderer::new(&Config {
                layout_id: array.core_id().as_bytes(),
                geometry: Geometry::Standard,
                // The player's objects are points.
                spread: Spread::None,
                has_sofa: false,
                sample_rate: rate,
                split_power: false,
                smoothing_frames: 0,
            })
            .map_err(|error| text(&error))?;
            let elements: Vec<_> = objects
                .iter()
                .map(|&id| live::Element {
                    id,
                    role: Some(Role::Object),
                    speaker_label: &[],
                    object_id: &[],
                    has_position: false,
                    position: [0.0; 3],
                })
                .collect();
            panner
                .configure(generation, &elements)
                .map_err(|error| text(&error))?;
            let mut lfes = lfes.iter().copied();
            let mut speakers = array.speakers();
            let channels = array
                .channels()
                .iter()
                .map(|speaker| {
                    Ok(Channel {
                        label: crate::string(speaker.label)?,
                        feed: if speaker.is_lfe {
                            Feed::Lfe(lfes.next())
                        } else {
                            let speaker = speakers.next().expect("one for each channel");
                            Feed::Objects(speaker.direction())
                        },
                    })
                })
                .collect::<Result<_, String>>()?;
            Ok(Self {
                panner,
                objects: objects.to_vec(),
                channels,
                interleaved: Vec::new(),
                planar: Vec::new(),
            })
        }

        /// What the room is told to expect. The labels stay borrowed from here.
        pub(crate) fn elements(&self) -> Vec<raw::Element> {
            (1..)
                .zip(&self.channels)
                .map(|(id, channel)| {
                    let mut element = raw::Element {
                        size: size::<raw::Element>(),
                        role: 2,
                        id,
                        label: channel.label.as_ptr(),
                        ..Default::default()
                    };
                    if let Feed::Objects(place) = channel.feed {
                        element.role = 1;
                        element.has_position = 1;
                        [element.x, element.y, element.z] = place;
                    }
                    element
                })
                .collect()
        }

        /// What the full-range speakers play of the last frame.
        pub fn speakers(&self) -> impl Iterator<Item = Plane<'_>> {
            let frames = self.planar.len() / self.channels.len();
            (0..)
                .zip(&self.channels)
                .filter(|(_, channel)| matches!(channel.feed, Feed::Objects(_)))
                .map(move |(index, _)| Plane {
                    element: index as u64 + 1,
                    samples: &self.planar[index * frames..][..frames],
                })
        }

        /// Mix a frame and hand on the speakers' one. Call it once a frame: the
        /// panner moves on with every call.
        pub fn render<T>(
            &mut self,
            frame: &Frame<'_>,
            send: impl FnOnce(&Frame<'_>) -> Result<T, String>,
        ) -> Result<T, String> {
            self.mix_objects(frame)?;
            let frames = frame.duration as usize;
            let state = |id: u64| {
                let mut initial = frame.initial.iter();
                initial.find(|(element, _)| *element == id)
            };
            let mut planes = Vec::with_capacity(self.channels.len());
            let mut initial = Vec::with_capacity(self.channels.len());
            let mut updates = Vec::new();
            for (index, channel) in self.channels.iter().enumerate() {
                let element = index as u64 + 1;
                let playing = ObjectState {
                    active: true,
                    gain: 1.0,
                    ..ObjectState::default()
                };
                let (samples, own) = match channel.feed {
                    Feed::Objects(_) => (&self.planar[index * frames..][..frames], playing),
                    Feed::Lfe(None) => (&[][..], playing),
                    Feed::Lfe(Some(id)) => {
                        updates.extend(frame.updates.iter().filter_map(|u| lfe(u, id, element)));
                        let mut planes = frame.planes.iter();
                        (
                            planes
                                .find(|plane| plane.element == id)
                                .map_or(&[][..], |plane| plane.samples),
                            state(id).map_or(playing, |(_, state)| unplaced(*state)),
                        )
                    }
                };
                planes.push(Plane { element, samples });
                initial.push((element, own));
            }
            send(&Frame {
                planes: &planes,
                initial: &initial,
                updates: &updates,
                ..*frame
            })
        }

        /// Write the speakers' channels one after the other to `planar`.
        fn mix_objects(&mut self, frame: &Frame<'_>) -> Result<(), String> {
            let ours = |id: &u64| self.objects.contains(id);
            let planes: Vec<_> = frame
                .planes
                .iter()
                .filter(|plane| ours(&plane.element))
                .map(|plane| live::Plane {
                    element_id: plane.element,
                    has_signal: !plane.samples.is_empty(),
                    samples: plane.samples,
                })
                .collect();
            let initial: Vec<_> = frame
                .initial
                .iter()
                .filter(|(id, _)| ours(id))
                .map(|(id, state)| live::Entry {
                    element_id: *id,
                    state: live_state(state),
                })
                .collect();
            let mut updates: Vec<_> = frame
                .updates
                .iter()
                .filter(|update| ours(&update.element))
                .map(|update| live::Update {
                    element_id: update.element,
                    offset: update.offset,
                    ramp: update.ramp,
                    jump: update.ramp == 0 && update.changed & POSITION != 0,
                    changed: update.changed,
                    cleared: 0,
                    state: live_state(&update.state),
                })
                .collect();
            // The room sorts what it is sent. The panner wants it in order.
            updates.sort_by_key(|update| update.offset);
            let (frames, channels) = (frame.duration as usize, self.channels.len());
            self.interleaved.resize(frames * channels, 0.0);
            self.panner
                .render(
                    &live::FrameView {
                        generation: frame.generation,
                        duration: frame.duration,
                        planes: planes.as_slice(),
                        initial: &initial,
                        updates: &updates,
                        trace: &[],
                    },
                    &mut self.interleaved,
                )
                .map_err(|error| text(&error))?;
            self.planar.resize(frames * channels, 0.0);
            if frames > 0 {
                for (channel, samples) in self.planar.chunks_exact_mut(frames).enumerate() {
                    let mixed = self.interleaved[channel..].iter().step_by(channels);
                    for (sample, mixed) in samples.iter_mut().zip(mixed) {
                        *sample = *mixed;
                    }
                }
            }
            Ok(())
        }
    }

    fn live_state(state: &ObjectState) -> live::State {
        let mut live = live::State {
            valid_fields: field::ACTIVE | field::LINEAR_GAIN | field::HEAD_LOCKED,
            active: state.active,
            linear_gain: state.gain,
            head_locked: state.head_locked,
            ..live::State::default()
        };
        if let Some(position) = state.position {
            live.valid_fields |= field::POSITION;
            live.position = position;
        }
        if let Some(referenced) = state.screen_reference {
            live.valid_fields |= field::SCREEN_REFERENCE;
            live.screen_reference = referenced;
        }
        live
    }

    /// A position would take the subwoofer from its place in the array.
    fn unplaced(state: ObjectState) -> ObjectState {
        ObjectState {
            position: None,
            head_locked: false,
            screen_reference: None,
            ..state
        }
    }

    fn lfe(update: &Update, source: u64, element: u64) -> Option<Update> {
        let changed = update.changed & !(POSITION | FIELD_SCREEN_REFERENCE | field::HEAD_LOCKED);
        (update.element == source && changed != 0).then(|| Update {
            element,
            changed,
            state: unplaced(update.state),
            ..*update
        })
    }

    fn text(error: &routing::Error) -> String {
        let message = String::from_utf8_lossy(&error.message);
        if error.context.is_empty() {
            message.into_owned()
        } else {
            format!("{message} ({})", String::from_utf8_lossy(&error.context))
        }
    }
}
