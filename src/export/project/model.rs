//! Public v1 file format. Keep paths, units and defaults independent of the
//! player's private preference serialization. Unknown keys are errors.
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, de};
use serde_json::{Value, json};
use std::path::PathBuf;

use super::super::config;

/// One song, one output. All paths in this document are relative to the JSON file.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Project {
    #[serde(rename = "$schema")]
    pub _schema: Option<String>,
    /// Format version, currently 1.
    pub version: u8,
    /// Explicit settings.json to read once. Unspecified means built-in defaults.
    pub inherit: Option<PathBuf>,
    pub source: Source,
    pub output: Output,
    pub video: Option<Video>,
    pub audio: Option<Audio>,
    pub scene: Option<Scene>,
    /// In original song time. Each property continues until it is changed.
    #[serde(default)]
    pub timeline: Vec<Cue>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Source {
    /// ADM BWF or a media file supported by the player.
    pub path: PathBuf,
    /// By default .wav, .bwf, .rf64 and .bw64 select ADM.
    pub kind: Option<SourceKind>,
    /// Spatial track and embedded artwork for an ADM master.
    pub companion: Option<PathBuf>,
    /// Explicit image overrides embedded artwork.
    pub cover: Option<PathBuf>,
    /// Explicit LRC, LRCX, TTML or plain text commentary overrides embedded lyrics.
    pub lyrics: Option<PathBuf>,
    pub lyrics_offset_ms: Option<i32>,
    /// Optional separate bottom subtitle or commentary track shown alongside an embedded display.
    pub subtitles: Option<PathBuf>,
    pub subtitles_offset_ms: Option<i32>,
    pub title: Option<String>,
    pub artist: Option<String>,
}

/// Without start/end, export the whole song. An explicit range is always a
/// clip and can contain only a binaural track or no audio.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Output {
    /// A new .mp4 (HEVC) or .mov (`ProRes`) file.
    pub path: PathBuf,
    pub start: Option<Time>,
    pub end: Option<Time>,
}

/// MM:SS or MM:SS.sss from the first source sample. Up to three fractional digits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, JsonSchema)]
#[schemars(transparent)]
pub(super) struct Time(#[schemars(with = "String")] pub u64);

impl Time {
    pub(super) fn parse(text: &str) -> Result<Self, &'static str> {
        let err = "expected MM:SS or MM:SS.sss in original song time";
        let (m, rest) = text.split_once(':').ok_or(err)?;
        let (s, f) = rest
            .split_once('.')
            .map_or((rest, None), |(s, f)| (s, Some(f)));
        let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
        if !(1..=5).contains(&m.len())
            || !digits(m)
            || s.len() != 2
            || !digits(s)
            || s.as_bytes()[0] > b'5'
            || f.is_some_and(|x| !(1..=3).contains(&x.len()) || !digits(x))
        {
            return Err(err);
        }
        let ms = f
            .unwrap_or("")
            .bytes()
            .chain([b'0'; 3])
            .take(3)
            .fold(0, |v, c| v * 10 + u64::from(c - b'0'));
        Ok(Self(
            m.parse::<u64>().map_err(|_| err)? * 60_000
                + s.parse::<u64>().map_err(|_| err)? * 1000
                + ms,
        ))
    }
}

impl<'de> Deserialize<'de> for Time {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        Self::parse(&text).map_err(de::Error::custom)
    }
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Video {
    /// [width, height] in pixels.
    pub size: Option<[u32; 2]>,
    pub fps: Option<u32>,
    pub samples: Option<u32>,
    /// HEVC uses Dolby Vision 8.4. `ProRes` uses HLG.
    pub hdr: Option<bool>,
    /// HDR peak in nits.
    pub peak: Option<u32>,
    pub levels: Option<Levels>,
    pub quality: Option<Quality>,
    pub software: Option<bool>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Levels {
    pub lyrics: Option<u32>,
    pub artwork: Option<u32>,
    pub stage: Option<u32>,
    pub panel: Option<u32>,
    pub linked: Option<bool>,
    pub sung: Option<u32>,
    pub objects: Option<u32>,
    pub trails: Option<u32>,
    pub tips: Option<u32>,
    pub rolloff: Option<Rolloff>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Audio {
    pub mode: Option<AudioMode>,
    /// Codec for the rendered stereo track only.
    pub codec: Option<Codec>,
    /// Track order and default selection are independent.
    pub first: Option<Track>,
    pub default: Option<Track>,
    /// Put dual audio tracks in Alternate Group 1 (default true, disabling the
    /// non-default track so local players do not mix both). Set false to leave
    /// both tracks enabled and ungrouped for ingest pipelines that skip disabled tracks.
    pub alternate_group: Option<bool>,
    pub renderer: Option<Renderer>,
    /// Custom SAF HRTF.
    pub sofa: Option<PathBuf>,
    pub room: Option<Room>,
    pub normalize: Option<bool>,
    /// Apply the headphone profiles from the inherited settings.
    pub headphones: Option<bool>,
    /// Replace time ranges of the rendered binaural track with pre-rendered
    /// stereo WAV files before loudness normalization and container muxing.
    pub binaural_splices: Option<Vec<BinauralSplice>>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct BinauralSplice {
    /// Stereo PCM or IEEE-float WAV file matching the binaural output sample rate.
    pub path: PathBuf,
    /// Original song start time where the WAV is spliced in (default 00:00).
    pub at: Option<Time>,
    /// Optional gain trim in dB applied to the spliced WAV (default 0).
    pub gain_db: Option<f32>,
    /// Raised-cosine crossfade duration in milliseconds at interior splice boundaries (default 5).
    pub fade_ms: Option<f32>,
}

/// Acoustic settings are constant for the whole render.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Room {
    pub manifest: Option<PathBuf>,
    pub hrir: Option<PathBuf>,
    pub quality: Option<RoomQuality>,
    pub early_db: Option<i32>,
    pub late_db: Option<i32>,
    pub mute_early: Option<bool>,
    pub mute_late: Option<bool>,
    pub metres_per_unit: Option<f64>,
    /// Direct object rendering or a virtual speaker layout.
    pub input: Option<RoomInput>,
}

/// Initial picture settings. Timed changes are in timeline[].scene.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Scene {
    /// Compact instrument colours need an ADM master with object names.
    pub palette: Option<Palette>,
    pub room: Option<bool>,
    pub posture: Option<Posture>,
    pub lyrics: Option<Layout>,
    /// Show the separate source.subtitles card at the bottom. Defaults to true when source.subtitles is set.
    pub subtitles: Option<bool>,
    pub subtitles_effect: Option<Effect>,
    pub cover: Option<Cover>,
    pub labels: Option<bool>,
    pub trails: Option<bool>,
    pub meters: Option<bool>,
    pub db: Option<bool>,
    pub hud: Option<bool>,
    pub plan: Option<bool>,
    pub readout: Option<Readout>,
    /// Fade objects where they overlap a physical lyric panel or album.
    pub fade_for_lyrics: Option<bool>,
    /// Hide the objects while a panel is embedded in the room.
    pub hide_objects: Option<bool>,
    pub pixel: Option<bool>,
    pub dark_screen: Option<bool>,
    pub karaoke: Option<bool>,
    pub translation: Option<Translation>,
    pub effect: Option<Effect>,
    pub projection: Option<Projection>,
    /// Fit exterior shots to the visible room or object bounds: false/"off",
    /// true/"global" (one scale for the whole path), or `"per_cue"` (per-segment
    /// framing that adapts to camera angles, room visibility and subtitles).
    pub auto_fit: Option<AutoFit>,
    /// Margin multiplier around fitted exterior bounds (default 1.05, range 1.0..1.5).
    pub fit_margin: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AutoFit {
    Off,
    Global,
    PerCue,
}

impl<'de> Deserialize<'de> for AutoFit {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl de::Visitor<'_> for Visitor {
            type Value = AutoFit;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a boolean or one of \"off\", \"global\", \"per_cue\"")
            }
            fn visit_bool<E: de::Error>(self, v: bool) -> Result<Self::Value, E> {
                Ok(if v { AutoFit::Global } else { AutoFit::Off })
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                match v {
                    "off" => Ok(AutoFit::Off),
                    "global" => Ok(AutoFit::Global),
                    "per_cue" => Ok(AutoFit::PerCue),
                    _ => Err(E::unknown_variant(v, &["off", "global", "per_cue"])),
                }
            }
        }
        d.deserialize_any(Visitor)
    }
}

impl JsonSchema for AutoFit {
    fn schema_name() -> String {
        "AutoFit".into()
    }
    fn json_schema(_: &mut schemars::r#gen::SchemaGenerator) -> schemars::schema::Schema {
        schemars::schema::Schema::Object(schemars::schema::SchemaObject {
            subschemas: Some(Box::new(schemars::schema::SubschemaValidation {
                any_of: Some(vec![
                    schemars::schema::SchemaObject {
                        instance_type: Some(schemars::schema::InstanceType::Boolean.into()),
                        ..Default::default()
                    }
                    .into(),
                    schemars::schema::SchemaObject {
                        instance_type: Some(schemars::schema::InstanceType::String.into()),
                        enum_values: Some(vec![json!("off"), json!("global"), json!("per_cue")]),
                        ..Default::default()
                    }
                    .into(),
                ]),
                ..Default::default()
            })),
            ..Default::default()
        })
    }
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Cue {
    pub at: Time,
    pub camera: Option<CameraAction>,
    pub head: Option<HeadAction>,
    pub binaural: Option<FollowAction>,
    pub scene: Option<SceneAction>,
}

/// Enter/leave listener view, move the exterior camera or turn the POV.
/// Duration is in seconds. Zero cuts immediately.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CameraAction {
    pub view: Option<View>,
    /// Exterior azimuth in degrees. Zero sees the listener's back.
    pub azimuth: Option<f32>,
    pub elevation: Option<f32>,
    /// Vertical size of the frame at the target plane. Smaller zooms in.
    pub height: Option<f32>,
    /// Automatically solve exterior height for this shot. Mutually exclusive with height.
    pub fit: Option<bool>,
    /// Camera target in world [x, y, z] coordinates.
    pub target: Option<[f32; 3]>,
    /// Independent POV yaw, pitch, roll and field of view in degrees.
    pub yaw: Option<f32>,
    pub pitch: Option<f32>,
    pub roll: Option<f32>,
    pub fov: Option<f32>,
    pub motion: Option<Motion>,
    /// One orbit or sway cycle, in seconds.
    pub period: Option<f64>,
    pub clockwise: Option<bool>,
    pub orbit_pitch: Option<f32>,
    /// [horizontal, vertical] amplitudes in degrees.
    pub sway: Option<[f32; 2]>,
    pub duration: Option<f64>,
    pub easing: Option<Easing>,
}

/// Positive yaw turns left, pitch up and roll toward the right shoulder.
/// The physical head and the camera use independent angles.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct HeadAction {
    pub yaw: Option<f32>,
    pub pitch: Option<f32>,
    pub roll: Option<f32>,
    pub duration: Option<f64>,
    pub easing: Option<Easing>,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct FollowAction {
    /// Fraction of the head rotation, from facing front (0) to full tracking (1).
    pub follow: f32,
    pub duration: Option<f64>,
    pub easing: Option<Easing>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct SceneAction {
    pub room: Option<bool>,
    pub posture: Option<Posture>,
    pub lyrics: Option<Layout>,
    /// Toggle the separate source.subtitles card with a smooth fade.
    pub subtitles: Option<bool>,
    pub cover: Option<Cover>,
    /// Labels and trails switch at the start of this cue.
    pub labels: Option<bool>,
    pub trails: Option<bool>,
    pub duration: Option<f64>,
    pub easing: Option<Easing>,
}

macro_rules! choices {
    ($($ty:ident { $($item:ident),* })*) => { $(
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
        #[serde(rename_all = "snake_case")]
        pub(super) enum $ty { $($item),* }
    )* };
}
choices! {
    SourceKind { Adm, Media }
    Quality { Standard, High, Archival }
    Rolloff { Hue, Luminance }
    AudioMode { VideoOnly, Binaural, Original, Dual }
    Track { Binaural, Original }
    Codec { Aac, Flac, Alac }
    Renderer { SafHrtf, Room }
    RoomQuality { Light, Realtime }
    Palette { Classic, Compact, Amber }
    Posture { Auto, Standing, Seated }
    Layout { Off, Subtitles, Screen, Wall, Page }
    Cover { Off, Badge, Wall, Screen, Layout }
    Translation { All, Current, None, Only }
    Effect { Cut, Type, Wipe, Glitch, Dissolve, Slide }
    Readout { Fast, Momentary }
    Projection { Orthographic, Perspective }
    View { Iso, Top, Back, Front, Side, Exterior, Listener }
    Motion { Static, Orbit, Sway, Pan }
    Easing { Linear, EaseIn, EaseOut, EaseInOut, Sine, Smootherstep }
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
pub(super) enum RoomInput {
    #[serde(rename = "direct")]
    Direct,
    #[serde(rename = "7.1.4")]
    SevenOneFour,
    #[serde(rename = "9.1.6")]
    NineOneSix,
    #[serde(rename = "22.2")]
    TwentyTwoTwo,
}

/// Emit the same property names and enum spellings the parser consumes.
/// Cross-event, media and renderer checks require the resolved project.
pub(super) fn schema() -> Value {
    let mut doc = json!(schemars::schema_for!(Project));
    doc["properties"]["version"]["const"] = json!(1);
    let defs = &mut doc["definitions"];
    for (name, key) in [
        ("Cue", "at"),
        ("Output", "start"),
        ("Output", "end"),
        ("BinauralSplice", "at"),
    ] {
        defs[name]["properties"][key]["pattern"] = json!(r"^[0-9]{1,5}:[0-5][0-9](\.[0-9]{1,3})?$");
    }
    for (name, key) in [
        ("Source", "path"),
        ("Source", "companion"),
        ("Source", "lyrics"),
        ("Source", "subtitles"),
        ("Source", "cover"),
        ("Output", "path"),
        ("Room", "manifest"),
        ("Room", "hrir"),
        ("Audio", "sofa"),
        ("BinauralSplice", "path"),
    ] {
        defs[name]["properties"][key]["minLength"] = json!(1);
    }
    defs["CameraAction"]["properties"]["target"]["items"] =
        json!({"type":"number","minimum":-2,"maximum":2});
    defs["CameraAction"]["properties"]["sway"]["items"] = json!([
        {"type":"number","minimum":-360,"maximum":360},
        {"type":"number","minimum":-89,"maximum":89}
    ]);
    let video = &mut defs["Video"]["properties"];
    video["size"]["enum"] = json!(config::SIZES);
    video["fps"]["enum"] = json!([30, 60, 120]);
    video["samples"]["enum"] = json!([4, 8]);
    video["peak"]["enum"] = json!([400, 600, 1000]);
    for key in ["size", "fps", "samples", "peak"] {
        video[key]["enum"].as_array_mut().unwrap().push(Value::Null);
    }
    for (name, fields, min, max) in [
        ("Room", &["early_db", "late_db"][..], -30., 6.),
        ("Room", &["metres_per_unit"], 0.01, 100.),
        (
            "Levels",
            &["lyrics", "artwork", "stage", "panel"],
            50.,
            203.,
        ),
        ("Levels", &["sung", "objects", "trails", "tips"], 80., 1000.),
        ("FollowAction", &["follow"], 0., 1.),
        (
            "CameraAction",
            &["azimuth", "yaw", "roll"],
            -360_000.,
            360_000.,
        ),
        ("HeadAction", &["yaw", "roll"], -360_000., 360_000.),
        ("CameraAction", &["elevation", "orbit_pitch"], -89., 89.),
        ("CameraAction", &["fov"], 45., 115.),
        ("CameraAction", &["height"], 0.35, 6.),
        ("Scene", &["fit_margin"], 1.0, 1.5),
        ("CameraAction", &["period"], 0.001, 6_000_000.),
        ("CameraAction", &["pitch"], -85., 85.),
        ("HeadAction", &["pitch"], -85., 85.),
        ("BinauralSplice", &["gain_db"], -36., 24.),
        ("BinauralSplice", &["fade_ms"], 0., 5_000.),
    ] {
        for &field in fields {
            let prop = &mut defs[name]["properties"][field];
            prop["minimum"] = json!(min);
            prop["maximum"] = json!(max);
        }
    }
    for action in ["CameraAction", "HeadAction", "SceneAction", "FollowAction"] {
        let prop = &mut defs[action]["properties"]["duration"];
        prop["minimum"] = json!(0);
        prop["maximum"] = json!(6_000_000);
    }
    require_any_of(defs);
    doc
}

fn require_any_of(defs: &mut Value) {
    for (name, keys) in [
        ("Cue", &["camera", "head", "scene", "binaural"][..]),
        ("HeadAction", &["yaw", "pitch", "roll"]),
        (
            "SceneAction",
            &[
                "room",
                "posture",
                "lyrics",
                "subtitles",
                "cover",
                "labels",
                "trails",
            ],
        ),
        (
            "CameraAction",
            &[
                "view",
                "motion",
                "azimuth",
                "elevation",
                "height",
                "fit",
                "target",
                "yaw",
                "pitch",
                "roll",
                "fov",
            ],
        ),
    ] {
        defs[name]["anyOf"] = json!(
            keys.iter()
                .map(|key| json!({"required":[key],"properties":{(*key):{"not":{"type":"null"}}}}))
                .collect::<Vec<_>>()
        );
    }
}
