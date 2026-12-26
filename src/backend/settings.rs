use std::collections::BTreeMap;

use super::HeadphoneCompensation;
use super::screen::ScreenSettings;
use super::{OutputDeviceSelection, SpatialBackendKind, SystemBed};
#[cfg(macinrender_output)]
use crate::decoder::BedSpeaker;
use crate::decoder::SceneSignature;
use crate::head_tracking::{HeadSource, OscSettings};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SpeakerRenderer {
    #[default]
    #[serde(rename = "saf-vbap")]
    SafVbap,
    #[serde(rename = "triple-balance")]
    TripleBalance,
}
impl SpeakerRenderer {
    pub const fn label(self) -> &'static str {
        match self {
            Self::SafVbap => "SAF VBAP",
            Self::TripleBalance => "Triple Balance",
        }
    }
}

/// Which renderer forms the headphone feed under software binaural output.
///
/// The binaural counterpart of [`SpeakerRenderer`]: both renderers write the
/// same two channels to the same stereo device, so the choice lives inside the
/// mode rather than beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BinauralRenderer {
    #[default]
    #[serde(rename = "saf-hrtf")]
    SafHrtf,
    /// `MacinRender`'s native room renderer: a modelled room around a fixed
    /// listening position, with personal HRIRs and 3DoF head rotation.
    #[serde(rename = "room")]
    Room,
}
#[allow(dead_code)]
impl BinauralRenderer {
    pub const ALL: [Self; 2] = [Self::SafHrtf, Self::Room];

    pub const fn label(self) -> &'static str {
        match self {
            Self::SafHrtf => "SAF HRTF",
            Self::Room => "Room",
        }
    }
}

/// Processing policy selected when a room session is created.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoomQuality {
    Realtime,
    #[default]
    Light,
}
#[allow(dead_code)]
impl RoomQuality {
    pub const ALL: [Self; 2] = [Self::Light, Self::Realtime];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Realtime => "Full acoustics (higher load)",
            Self::Light => "Light acoustics (lower load)",
        }
    }
}

/// How the objects of a programme enter the room.
///
/// One that comes in channels has speakers already and plays from those.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ObjectInput {
    /// Every object is a source of its own, wherever the Scene puts it.
    #[default]
    Direct,
    /// Triple Balance mixes them to a loudspeaker layout, and the room plays
    /// its speakers from where the package is calibrated for them.
    Speakers,
}

/// Whole dB relative to the selected package. Muting remembers the slider setting.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoomFieldLevel {
    pub db: i32,
    pub muted: bool,
}

impl RoomFieldLevel {
    pub const RANGE: std::ops::RangeInclusive<i32> = -30..=6;

    pub fn effective_db(self) -> Option<i32> {
        (!self.muted).then_some(self.db)
    }

    /// Linear gain in `[0.0, 2.0]` for `MacinRender` C ABI v1.53 `source_levels_json`.
    #[cfg(macinrender_output)]
    #[must_use]
    pub fn linear_gain(self) -> f64 {
        if self.muted {
            0.0
        } else if self.db == 0 {
            1.0
        } else {
            10.0_f64.powf(f64::from(self.db) / 20.0).clamp(0.0, 2.0)
        }
    }
}

/// Per-speaker (BS.2051 label) early/late room field override.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoomChannelOverride {
    pub early: RoomFieldLevel,
    pub late: RoomFieldLevel,
}

impl RoomChannelOverride {
    #[must_use]
    pub fn is_default(self) -> bool {
        self == Self::default()
    }

    #[must_use]
    pub fn clamped(mut self) -> Self {
        self.early.db = self
            .early
            .db
            .clamp(*RoomFieldLevel::RANGE.start(), *RoomFieldLevel::RANGE.end());
        self.late.db = self
            .late
            .db
            .clamp(*RoomFieldLevel::RANGE.start(), *RoomFieldLevel::RANGE.end());
        self
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoomLevels {
    pub early: RoomFieldLevel,
    pub late: RoomFieldLevel,
    /// Per-speaker overrides keyed by BS.2051 speaker label (e.g. `"M+030"`, `"U+045"`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub channels: BTreeMap<String, RoomChannelOverride>,
}

impl RoomLevels {
    #[must_use]
    pub fn channel(&self, label: &str) -> RoomChannelOverride {
        self.channels.get(label).copied().unwrap_or_default()
    }

    pub fn set_channel(&mut self, label: &str, ov: RoomChannelOverride) {
        let ov = ov.clamped();
        if ov.is_default() {
            self.channels.remove(label);
        } else {
            self.channels.insert(label.to_owned(), ov);
        }
    }

    pub fn normalize(&mut self) {
        for level in [&mut self.early, &mut self.late] {
            level.db = level
                .db
                .clamp(*RoomFieldLevel::RANGE.start(), *RoomFieldLevel::RANGE.end());
        }
        self.channels.retain(|_, ov| {
            *ov = ov.clamped();
            !ov.is_default()
        });
    }

    /// Build the C ABI v1.53 `source_levels_json` array for the active speaker layout.
    #[cfg(macinrender_output)]
    #[must_use]
    pub fn source_levels_json(&self, speakers: &[BedSpeaker]) -> Option<String> {
        if self.channels.is_empty() {
            return None;
        }
        let entries: Vec<_> = speakers
            .iter()
            .filter_map(|speaker| {
                let level = self
                    .channels
                    .get(speaker.label)
                    .or_else(|| speaker.alternate.and_then(|label| self.channels.get(label)))?;
                if level.is_default() {
                    return None;
                }
                Some(serde_json::json!({
                    "id": speaker.id,
                    "early_gain": level.early.linear_gain(),
                    "late_send_gain": level.late.linear_gain()
                }))
            })
            .collect();
        (!entries.is_empty()).then(|| serde_json::Value::Array(entries).to_string())
    }
}

/// How Scene distance becomes metres in the modelled room.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RoomScale {
    /// Each axis is mapped on its own, from the listener to the wall in that
    /// direction less the boundary clearance, so ±1 reaches the walls. The
    /// renderer's default (`metres_per_unit` 0).
    #[default]
    #[serde(rename = "automatic")]
    Automatic,
    /// One scale in every direction: `room_metres_per_unit` metres per unit.
    #[serde(rename = "fixed")]
    Fixed,
}
#[allow(dead_code)]
impl RoomScale {
    pub const ALL: [Self; 2] = [Self::Automatic, Self::Fixed];
    pub const fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::Fixed => "Fixed",
        }
    }
}

/// How many metres one unit of Scene distance spans under a fixed scale.
///
/// The range and the default are the renderer's own (`adm_room_config_t`):
/// outside it the renderer refuses the configuration rather than clamping.
pub const ROOM_METRES_PER_UNIT_DEFAULT: f64 = 1.5;
pub const ROOM_METRES_PER_UNIT_RANGE: std::ops::RangeInclusive<f64> = 0.01..=100.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SpeakerLayout {
    #[default]
    #[serde(rename = "7.1.4")]
    SevenOneFour,
    #[serde(rename = "8.1.4.4")]
    EightOneFourFour,
    #[serde(rename = "9.1.6")]
    NineOneSix,
    #[serde(rename = "22.2")]
    TwentyTwoTwo,
}
impl SpeakerLayout {
    #[cfg(target_os = "windows")]
    pub const ALL: [Self; 4] = [
        Self::SevenOneFour,
        Self::EightOneFourFour,
        Self::NineOneSix,
        Self::TwentyTwoTwo,
    ];
    #[cfg(not(target_os = "windows"))]
    pub const ALL: [Self; 3] = Self::ROOM;
    /// The layouts a room package can be calibrated for.
    pub const ROOM: [Self; 3] = [Self::SevenOneFour, Self::NineOneSix, Self::TwentyTwoTwo];
    pub const fn label(self) -> &'static str {
        match self {
            Self::SevenOneFour => "7.1.4",
            Self::EightOneFourFour => "8.1.4.4",
            Self::NineOneSix => "9.1.6",
            Self::TwentyTwoTwo => "22.2",
        }
    }
    #[cfg(macinrender_output)]
    pub const fn core_id(self) -> &'static str {
        match self {
            Self::SevenOneFour => "4+7+0",
            Self::EightOneFourFour => "8.1.4.4",
            Self::NineOneSix => "9.1.6",
            Self::TwentyTwoTwo => "9+10+3",
        }
    }
    /// The room's virtual speakers in this layout.
    #[cfg(macinrender_output)]
    pub const fn room_array(self) -> macindecode_macinrender::SpeakerArray {
        use macindecode_macinrender::SpeakerArray;
        match self {
            Self::SevenOneFour | Self::EightOneFourFour => SpeakerArray::SevenOneFour,
            Self::NineOneSix => SpeakerArray::NineOneSix,
            Self::TwentyTwoTwo => SpeakerArray::TwentyTwoTwo,
        }
    }
    pub const fn dynamic_budget(self) -> u32 {
        match self {
            Self::SevenOneFour | Self::EightOneFourFour => 0,
            Self::NineOneSix => 4,
            Self::TwentyTwoTwo => 11,
        }
    }
}

/// A setting at its default stays out of the file. The loudness cache is keyed
/// by the settings as they are written, so a new one must not change the rest.
fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent output switches, not one state machine: LFE routing, the \
              Control Center label assist and the headphone preamp policy answer to \
              different parts of the chain"
)]
pub struct OutputSettings {
    #[cfg(test)]
    #[serde(skip)]
    pub null_output: bool,
    pub mode: SpatialBackendKind,
    pub speaker_renderer: SpeakerRenderer,
    pub triple_balance_metadata_compatibility: bool,
    pub layout: SpeakerLayout,
    pub split_lfe: bool,
    pub atmos_label_assist: bool,
    pub binaural_renderer: BinauralRenderer,
    pub sofa: String,
    /// The room package (`room.json`) the room renderer models; empty uses the built-in
    /// 48 kHz balanced reference room v1 and its default SADIE II D1 HRIR.
    pub room: String,
    /// A SOFA file or a prepared HRIR package (`hrir.json`) for the room
    /// renderer; empty uses the HRIR the room package binds. The renderer
    /// prepares a SOFA itself when the session is created.
    pub room_hrir: String,
    pub room_quality: RoomQuality,
    #[serde(skip_serializing_if = "is_default")]
    pub room_objects: ObjectInput,
    /// The layout of the room's virtual speakers. The one of the system
    /// output is `layout`, and neither follows the other.
    #[serde(skip_serializing_if = "is_default")]
    pub room_speakers: SpeakerLayout,
    pub room_levels: RoomLevels,
    pub room_scale: RoomScale,
    /// The fixed scale, kept while the scale is automatic so that choosing
    /// a fixed one again returns to it.
    pub room_metres_per_unit: f64,
    /// Screen mapping for screen-referenced objects; room renderer only.
    pub room_screen: ScreenSettings,
    pub headphones: HeadphoneCompensation,
    pub native_device: OutputDeviceSelection,
    pub stereo_device: OutputDeviceSelection,
    pub head_source: HeadSource,
    pub osc: OscSettings,
    pub posebridge: crate::posebridge::Preferences,
}
impl Default for OutputSettings {
    fn default() -> Self {
        Self {
            #[cfg(test)]
            null_output: false,
            mode: SpatialBackendKind::Automatic,
            speaker_renderer: SpeakerRenderer::default(),
            triple_balance_metadata_compatibility: false,
            layout: SpeakerLayout::default(),
            split_lfe: true,
            atmos_label_assist: true,
            binaural_renderer: BinauralRenderer::default(),
            sofa: String::new(),
            room: String::new(),
            room_hrir: String::new(),
            room_quality: RoomQuality::default(),
            room_objects: ObjectInput::default(),
            room_speakers: SpeakerLayout::default(),
            room_levels: RoomLevels::default(),
            room_scale: RoomScale::default(),
            room_metres_per_unit: ROOM_METRES_PER_UNIT_DEFAULT,
            room_screen: ScreenSettings::default(),
            headphones: HeadphoneCompensation::default(),
            native_device: OutputDeviceSelection::SystemDefault,
            stereo_device: OutputDeviceSelection::SystemDefault,
            head_source: HeadSource::Automatic,
            osc: OscSettings::default(),
            posebridge: crate::posebridge::Preferences::default(),
        }
    }
}
impl OutputSettings {
    /// The binaural renderer and spatial endpoint remember separate devices.
    pub fn select_device(&mut self, selected: OutputDeviceSelection) {
        if self.mode.resolved() == SpatialBackendKind::SafBinaural {
            self.stereo_device = selected;
        } else {
            self.native_device = selected;
        }
    }

    #[cfg_attr(not(all(target_os = "macos", macinrender_output)), allow(dead_code))]
    pub fn atmos_label_applicable(&self, scene: Option<&SceneSignature>) -> bool {
        #[cfg(test)]
        if self.null_output {
            return false;
        }
        self.mode.resolved() == SpatialBackendKind::SystemSpatial
            && self.system_layout(scene) == SystemBed::Immersive(SpeakerLayout::SevenOneFour)
    }
    /// Headphone compensation applies to the two-channel feed this player
    /// renders itself. The system-spatial and Windows passthrough paths hand a
    /// bed to the operating system, which forms the final stereo signal where
    /// we cannot filter it, so the control is unavailable rather than silent.
    #[cfg_attr(
        not(macinrender_output),
        allow(
            dead_code,
            reason = "only the renderer-backed build forms a headphone feed to compensate"
        )
    )]
    pub fn hptf_applicable(&self) -> bool {
        self.mode.resolved() == SpatialBackendKind::SafBinaural
    }
    #[cfg(macinrender_output)]
    pub fn hptf_request(&self) -> super::HptfRequest {
        if !self.hptf_applicable() || self.headphones.bypassed || !self.headphones.ready() {
            return super::HptfRequest::default();
        }
        let [left, right] = self.headphones.ears();
        super::HptfRequest {
            settings: macindecode_macinrender::HptfSettings {
                profile: left.to_owned(),
                right: self.headphones.separate_ears.then(|| right.to_owned()),
                auto_trim: self.headphones.tuning().auto_trim,
            },
            adjustment: self.hptf_adjustment(),
        }
    }

    /// The selected tuning is also used to preview or save a setup while bypassed.
    pub fn hptf_adjustment(&self) -> crate::hptf_profile::Adjustment {
        let tuning = self.headphones.tuning();
        crate::hptf_profile::Adjustment {
            bass_db: f64::from(tuning.bass_db),
            tilt_db_per_octave: f64::from(tuning.tilt_db),
        }
        .clamped()
    }
    /// Whether the room renderer is the one forming the headphone feed.
    pub fn room_selected(&self) -> bool {
        self.mode.resolved() == SpatialBackendKind::SafBinaural
            && self.binaural_renderer == BinauralRenderer::Room
    }
    /// The layout that objects are mixed to on their way into the room.
    pub fn virtual_speakers(&self) -> Option<SpeakerLayout> {
        (self.room_selected() && self.room_objects == ObjectInput::Speakers)
            .then_some(self.room_speakers)
    }
    /// The virtual speakers that play this programme. One in channels has its
    /// own speakers and keeps those.
    pub fn speakers_for(&self, scene: Option<&SceneSignature>) -> Option<SpeakerLayout> {
        self.virtual_speakers()
            .filter(|_| scene.and_then(SystemBed::from_scene).is_none())
    }
    /// Metres per Scene unit as the renderer takes it: `None` is automatic.
    /// Speakers are calibrated where the automatic scale puts them.
    pub fn room_fixed_scale(&self) -> Option<f64> {
        match self.room_scale {
            RoomScale::Fixed if self.room_objects == ObjectInput::Direct => {
                Some(self.room_metres_per_unit)
            }
            RoomScale::Fixed | RoomScale::Automatic => None,
        }
    }
    /// The speakers in the room that take a level of their own: those of a
    /// programme in channels, or the virtual ones that play its objects.
    #[cfg(macinrender_output)]
    pub(super) fn room_channels<'a>(
        &self,
        scene: Option<&'a SceneSignature>,
    ) -> std::borrow::Cow<'a, [BedSpeaker]> {
        if let Some(layout) = self.speakers_for(scene) {
            let speakers = layout.room_array().speakers();
            return speakers
                .map(|speaker| BedSpeaker {
                    id: speaker.id,
                    label: speaker.label,
                    alternate: None,
                })
                .collect();
        }
        scene.map_or(&[][..], |scene| &scene.bed_speakers).into()
    }
    /// Whether a running room session has the same levels for both programmes.
    /// They are bound to its sources, and only a new session can move them.
    #[cfg(macinrender_output)]
    pub(super) fn same_room_channels(
        &self,
        previous: &SceneSignature,
        next: &SceneSignature,
    ) -> bool {
        if self.room_levels.channels.is_empty() {
            return true;
        }
        let [previous, next] = [previous, next].map(|scene| self.room_channels(Some(scene)));
        previous == next
            || self.room_levels.source_levels_json(&previous)
                == self.room_levels.source_levels_json(&next)
    }
    pub fn validated(mut self) -> Self {
        // A settings file copied from Windows remains usable on Apple SpatialMixer.
        if !cfg!(target_os = "windows") && self.layout == SpeakerLayout::EightOneFourFour {
            self.layout = SpeakerLayout::SevenOneFour;
        }
        if !SpeakerLayout::ROOM.contains(&self.room_speakers) {
            self.room_speakers = SpeakerLayout::default();
        }
        self.room_levels.normalize();
        self.osc.validate();
        self.posebridge.validate();
        if !self.head_source.available() {
            self.head_source = HeadSource::Manual;
        }
        if !self.mode.supported() {
            self.mode = SpatialBackendKind::Automatic;
        }
        if self.sofa.contains('\0') {
            self.sofa.clear();
        }
        self.headphones.validate();
        for path in [&mut self.room, &mut self.room_hrir] {
            if path.contains('\0') {
                path.clear();
            }
        }
        self.room_metres_per_unit = if self.room_metres_per_unit.is_finite() {
            self.room_metres_per_unit.clamp(
                *ROOM_METRES_PER_UNIT_RANGE.start(),
                *ROOM_METRES_PER_UNIT_RANGE.end(),
            )
        } else {
            ROOM_METRES_PER_UNIT_DEFAULT
        };
        self.room_screen = self.room_screen.validated();
        for device in [&mut self.native_device, &mut self.stereo_device] {
            if let OutputDeviceSelection::EndpointId(id) = device
                && (id.is_empty() || id.contains('\0'))
            {
                *device = OutputDeviceSelection::SystemDefault;
            }
        }
        self
    }
    pub fn room_sound_changed(&self, other: &Self) -> bool {
        self.room != other.room
            || self.room_levels.early.effective_db() != other.room_levels.early.effective_db()
            || self.room_levels.late.effective_db() != other.room_levels.late.effective_db()
            || self.room_levels.channels != other.room_levels.channels
    }

    pub fn uses_triple_balance(&self) -> bool {
        self.mode.resolved() == SpatialBackendKind::SystemSpatial
            && self.speaker_renderer == SpeakerRenderer::TripleBalance
    }

    pub fn demo_incompatibility(&self) -> Option<&'static str> {
        if !self.uses_triple_balance() || self.triple_balance_metadata_compatibility {
            return None;
        }
        #[cfg(macinrender_output)]
        {
            super::macinrender::demo_incompatibility(self.layout)
        }
        #[cfg(not(macinrender_output))]
        {
            None
        }
    }

    pub fn system_layout(&self, scene: Option<&SceneSignature>) -> SystemBed {
        scene
            .and_then(SystemBed::from_scene)
            .unwrap_or(SystemBed::Immersive(self.layout))
    }

    /// Windows presents a single LFE endpoint. Triple Balance also has one
    /// input bus, irrespective of the number of speakers in the output bed.
    pub fn offers_lfe_routing(&self) -> bool {
        cfg!(target_os = "macos")
            && self.mode.resolved() == SpatialBackendKind::SystemSpatial
            && self.speaker_renderer == SpeakerRenderer::SafVbap
            && self.layout == SpeakerLayout::TwentyTwoTwo
    }

    #[cfg(any(macinrender_output, test))]
    pub fn needs_rebuild(&self, other: &Self) -> bool {
        self.needs_rebuild_for(other, None)
    }
    pub fn needs_rebuild_for(&self, other: &Self, scene: Option<&SceneSignature>) -> bool {
        self.mode.resolved() != other.mode.resolved()
            || (self.mode.resolved() == SpatialBackendKind::SystemSpatial
                && scene.and_then(SystemBed::from_scene).is_none()
                && (self.layout != other.layout
                    || self.speaker_renderer != other.speaker_renderer
                    || (self.uses_triple_balance() && self.triple_balance_metadata_compatibility != other.triple_balance_metadata_compatibility)
                    || (self.offers_lfe_routing()
                        && self.split_lfe != other.split_lfe)))
            // Quality, HRIR, scale, screens and the speakers that objects are
            // mixed to are fixed at room session creation.
            || (self.mode.resolved() == SpatialBackendKind::SafBinaural
                && (self.binaural_renderer != other.binaural_renderer
                    || (self.binaural_renderer == BinauralRenderer::Room
                        && (self.room_quality != other.room_quality
                            || self.virtual_speakers() != other.virtual_speakers()
                            || self.room_hrir != other.room_hrir
                            || (self.room_hrir.is_empty() && self.room.is_empty() != other.room.is_empty())
                            || self.room_screen != other.room_screen
                            || self.room_fixed_scale().map(f64::to_bits)
                                != other.room_fixed_scale().map(f64::to_bits)))))
            || self.native_device != other.native_device
            || self.stereo_device != other.stereo_device
    }
    #[cfg(macinrender_output)]
    pub fn renderer(&self) -> macindecode_macinrender::RendererSettings {
        self.renderer_for(None)
    }

    #[cfg(macinrender_output)]
    pub fn renderer_for(
        &self,
        scene: Option<&SceneSignature>,
    ) -> macindecode_macinrender::RendererSettings {
        let direct = (self.mode.resolved() == SpatialBackendKind::SystemSpatial)
            .then(|| scene.and_then(SystemBed::from_scene))
            .flatten();
        macindecode_macinrender::RendererSettings {
            endpoint_geometry: None,
            binaural: self.mode.resolved() == SpatialBackendKind::SafBinaural,
            speaker_renderer: if direct.is_none() && self.uses_triple_balance() {
                macindecode_macinrender::SpeakerRenderer::TripleBalance
            } else {
                macindecode_macinrender::SpeakerRenderer::SafVbap
            },
            layout: direct
                .unwrap_or(SystemBed::Immersive(self.layout))
                .core_id()
                .into(),
            sofa: if self.mode.resolved() == SpatialBackendKind::SafBinaural {
                self.sofa.clone()
            } else {
                String::new()
            },
            split_lfe: direct.is_none() && self.offers_lfe_routing() && self.split_lfe,
            room: self
                .room_selected()
                .then(|| macindecode_macinrender::RoomSettings {
                    manifest: self.room.clone(),
                    hrir: self.room_hrir.clone(),
                    early_db: self.room_levels.early.effective_db(),
                    late_db: self.room_levels.late.effective_db(),
                    source_levels_json: self
                        .room_levels
                        .source_levels_json(&self.room_channels(scene)),
                    quality: match self.room_quality {
                        RoomQuality::Realtime => macindecode_macinrender::RoomQuality::Realtime,
                        RoomQuality::Light => macindecode_macinrender::RoomQuality::Light,
                    },
                    metres_per_unit: self.room_fixed_scale(),
                    screens: self
                        .room_screen
                        .maps()
                        .then(|| self.room_screen.config_json()),
                    speakers: self.virtual_speakers().map(SpeakerLayout::room_array),
                }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_windows_static_bed_keeps_other_preferences_on_all_platforms() {
        let saved: OutputSettings =
            serde_json::from_str(r#"{"layout":"8.1.4.4","speaker_renderer":"triple-balance"}"#)
                .unwrap();
        assert_eq!(saved.layout, SpeakerLayout::EightOneFourFour);
        assert_eq!(serde_json::to_value(&saved).unwrap()["layout"], "8.1.4.4");
        let restored = saved.validated();
        assert_eq!(
            restored.layout,
            if cfg!(target_os = "windows") {
                SpeakerLayout::EightOneFourFour
            } else {
                SpeakerLayout::SevenOneFour
            }
        );
        assert_eq!(restored.speaker_renderer, SpeakerRenderer::TripleBalance);
        assert!(!restored.offers_lfe_routing());
    }

    #[test]
    fn lfe_routing_is_available_only_for_independent_system_outputs() {
        for layout in SpeakerLayout::ALL {
            for speaker_renderer in [SpeakerRenderer::SafVbap, SpeakerRenderer::TripleBalance] {
                let settings = OutputSettings {
                    mode: SpatialBackendKind::SystemSpatial,
                    layout,
                    speaker_renderer,
                    ..Default::default()
                };
                let offered = cfg!(target_os = "macos")
                    && layout == SpeakerLayout::TwentyTwoTwo
                    && speaker_renderer == SpeakerRenderer::SafVbap;
                assert_eq!(settings.offers_lfe_routing(), offered);
                assert_eq!(
                    settings.needs_rebuild(&OutputSettings {
                        split_lfe: !settings.split_lfe,
                        ..settings.clone()
                    }),
                    offered
                );
                #[cfg(macinrender_output)]
                assert_eq!(settings.renderer().split_lfe, offered);
            }
        }
    }
    #[test]
    fn speaker_renderer_preference_migrates_and_only_rebuilds_speaker_output() {
        let old: OutputSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(old.speaker_renderer, SpeakerRenderer::SafVbap);
        assert!(!old.triple_balance_metadata_compatibility);
        let mut before = OutputSettings {
            mode: SpatialBackendKind::SystemSpatial,
            ..old
        };
        let mut after = before.clone();
        after.speaker_renderer = SpeakerRenderer::TripleBalance;
        after.triple_balance_metadata_compatibility = true;
        let mut strict = after.clone();
        strict.triple_balance_metadata_compatibility = false;
        assert!(after.needs_rebuild(&strict));
        let reloaded: OutputSettings =
            serde_json::from_str(&serde_json::to_string(&after).unwrap()).unwrap();
        assert_eq!(reloaded.speaker_renderer, SpeakerRenderer::TripleBalance);
        assert!(reloaded.triple_balance_metadata_compatibility);
        assert!(before.needs_rebuild(&after) && after.needs_rebuild(&before));
        before.mode = SpatialBackendKind::SafBinaural;
        after.mode = SpatialBackendKind::SafBinaural;
        assert!(!before.needs_rebuild(&after));
        #[cfg(macinrender_output)]
        assert_eq!(
            before.renderer(),
            after.renderer(),
            "a saved speaker choice must not change headphone rendering"
        );
    }
    #[test]
    fn room_settings_migrate_and_rebuild_only_what_a_room_session_fixes() {
        // Settings written before the room renderer existed keep SAF HRTF.
        let old: OutputSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(old.binaural_renderer, BinauralRenderer::SafHrtf);
        assert_eq!(old.room_quality, RoomQuality::Light);
        assert_eq!(old.room_levels, RoomLevels::default());
        assert!(old.room.is_empty() && old.room_hrir.is_empty());
        // The scale starts automatic, the renderer's own default, and keeps
        // the fixed value for when a fixed scale is chosen.
        assert_eq!(old.room_scale, RoomScale::Automatic);
        assert_eq!(old.room_fixed_scale(), None);
        assert_eq!(
            old.room_metres_per_unit.to_bits(),
            ROOM_METRES_PER_UNIT_DEFAULT.to_bits()
        );

        let saf = OutputSettings {
            mode: SpatialBackendKind::SafBinaural,
            ..old
        };
        let room = OutputSettings {
            binaural_renderer: BinauralRenderer::Room,
            room: "rooms/studio-a/room.json".into(),
            ..saf.clone()
        };
        let reloaded: OutputSettings =
            serde_json::from_str(&serde_json::to_string(&room).unwrap()).unwrap();
        assert_eq!(reloaded, room);
        assert!(saf.needs_rebuild(&room) && room.needs_rebuild(&saf));

        // The room itself is switched under a running session.
        let mut other_room = room.clone();
        other_room.room = "rooms/studio-b/room.json".into();
        assert!(!room.needs_rebuild(&other_room));
        // Quality, HRIR, and scale are fixed when the session is created.
        let realtime = OutputSettings {
            room_quality: RoomQuality::Realtime,
            ..room.clone()
        };
        let reloaded: OutputSettings =
            serde_json::from_str(&serde_json::to_string(&realtime).unwrap()).unwrap();
        assert_eq!(reloaded.room_quality, RoomQuality::Realtime);
        assert!(room.needs_rebuild(&realtime) && realtime.needs_rebuild(&room));
        assert!(!saf.needs_rebuild(&OutputSettings {
            room_quality: RoomQuality::Realtime,
            ..saf.clone()
        }));
        let mut hrir = room.clone();
        hrir.room_hrir = "hrir/personal/hrir.json".into();
        assert!(room.needs_rebuild(&hrir));
        let mut scale = room.clone();
        scale.room_scale = RoomScale::Fixed;
        assert!(room.needs_rebuild(&scale));
        // The fixed value is the session's only under a fixed scale.
        let mut kept = room.clone();
        kept.room_metres_per_unit = 2.0;
        assert!(!room.needs_rebuild(&kept));
        let mut fixed = scale.clone();
        fixed.room_metres_per_unit = 2.0;
        assert!(scale.needs_rebuild(&fixed));
        let mut screen = room.clone();
        screen.room_screen.reproduction_enabled = true;
        assert!(room.needs_rebuild(&screen));

        // A room choice saved while another mode plays changes nothing audible.
        let mut speakers = room.clone();
        speakers.mode = SpatialBackendKind::SystemSpatial;
        let mut speakers_saf = speakers.clone();
        speakers_saf.binaural_renderer = BinauralRenderer::SafHrtf;
        speakers_saf.room_metres_per_unit = 3.0;
        assert!(!speakers.needs_rebuild(&speakers_saf));
        assert!(!speakers.room_selected());
    }

    #[test]
    fn field_levels_survive_reload_and_only_audible_changes_switch_rooms() {
        let mut room = OutputSettings {
            mode: SpatialBackendKind::SafBinaural,
            binaural_renderer: BinauralRenderer::Room,
            ..Default::default()
        };
        let original = room.clone();
        room.room_levels.early = RoomFieldLevel {
            db: -3,
            muted: true,
        };
        room.room_levels.late.db = 4;
        let saved = serde_json::to_string(&room).unwrap();
        let restored: OutputSettings = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored, room);
        assert_eq!(restored.validated().room_levels, room.room_levels);
        assert!(original.room_sound_changed(&room));
        assert!(!original.needs_rebuild(&room));
        #[cfg(macinrender_output)]
        {
            let native = room.renderer().room.unwrap();
            assert_eq!((native.early_db, native.late_db), (None, Some(4)));
        }
        let mut edited = room.clone();
        edited.room_levels.early.db = -8;
        assert!(!edited.room_sound_changed(&room));
        edited.room_levels.early.db = -300;
        edited.room_levels.late.db = 100;
        let checked = edited.validated();
        assert_eq!(checked.room_levels.early.db, -30);
        assert_eq!(checked.room_levels.late.db, 6);
    }

    #[test]
    fn room_playback_uses_the_builtin_or_the_selected_package() {
        let mut settings = OutputSettings {
            mode: SpatialBackendKind::SafBinaural,
            ..OutputSettings::default()
        };
        settings.binaural_renderer = BinauralRenderer::Room;
        #[cfg(macinrender_output)]
        assert!(settings.renderer().room.unwrap().manifest.is_empty());
        let builtin = settings.clone();
        settings.room = "rooms/studio-a/room.json".into();
        assert!(builtin.needs_rebuild(&settings));
        #[cfg(macinrender_output)]
        {
            let room = settings.renderer().room.expect("a room session");
            assert_eq!(room.manifest, "rooms/studio-a/room.json");
            assert!(room.hrir.is_empty());
            assert_eq!(room.quality, macindecode_macinrender::RoomQuality::Light);
            assert_eq!(room.metres_per_unit, None);
            assert_eq!(room.screens, None);
            settings.room_scale = RoomScale::Fixed;
            settings.room_screen.reproduction_enabled = true;
            settings.room_quality = RoomQuality::Realtime;
            let room = settings.renderer().room.expect("a room session");
            assert_eq!(room.quality, macindecode_macinrender::RoomQuality::Realtime);
            assert_eq!(room.metres_per_unit, Some(ROOM_METRES_PER_UNIT_DEFAULT));
            assert_eq!(
                room.screens,
                settings
                    .room_screen
                    .maps()
                    .then(|| settings.room_screen.config_json())
            );
            // The same choice under speakers renders no room.
            settings.mode = SpatialBackendKind::SystemSpatial;
            assert_eq!(settings.renderer().room, None);
        }
    }

    #[test]
    fn virtual_speakers_belong_to_the_room_and_leave_other_settings_as_written() {
        let usual = OutputSettings {
            mode: SpatialBackendKind::SafBinaural,
            binaural_renderer: BinauralRenderer::Room,
            room_scale: RoomScale::Fixed,
            ..Default::default()
        };
        // The loudness cache is keyed by this text.
        let text = serde_json::to_string(&usual).unwrap();
        assert!(!text.contains("room_objects") && !text.contains("room_speakers"));
        let mixed = OutputSettings {
            room_objects: ObjectInput::Speakers,
            room_speakers: SpeakerLayout::NineOneSix,
            ..usual.clone()
        };
        let text = serde_json::to_string(&mixed).unwrap();
        assert_eq!(
            serde_json::from_str::<OutputSettings>(&text).unwrap(),
            mixed
        );
        assert_eq!(usual.virtual_speakers(), None);
        assert_eq!(mixed.virtual_speakers(), Some(SpeakerLayout::NineOneSix));
        assert_eq!(mixed.speakers_for(None), mixed.virtual_speakers());
        // They stand where the automatic scale puts them.
        assert!(usual.room_fixed_scale().is_some() && mixed.room_fixed_scale().is_none());
        assert!(usual.needs_rebuild(&mixed) && mixed.needs_rebuild(&usual));
        let wider = OutputSettings {
            room_speakers: SpeakerLayout::TwentyTwoTwo,
            ..mixed.clone()
        };
        assert!(mixed.needs_rebuild(&wider));
        // A layout that waits for its turn, and the one of the system output.
        let waiting = OutputSettings {
            room_speakers: SpeakerLayout::TwentyTwoTwo,
            ..usual.clone()
        };
        assert!(!usual.needs_rebuild(&waiting));
        let system = OutputSettings {
            layout: SpeakerLayout::TwentyTwoTwo,
            ..mixed.clone()
        };
        assert!(!mixed.needs_rebuild(&system));
        for elsewhere in [
            OutputSettings {
                binaural_renderer: BinauralRenderer::SafHrtf,
                ..mixed.clone()
            },
            OutputSettings {
                mode: SpatialBackendKind::SystemSpatial,
                ..mixed.clone()
            },
        ] {
            assert_eq!(elsewhere.virtual_speakers(), None);
            assert!(!elsewhere.needs_rebuild(&OutputSettings {
                room_objects: ObjectInput::Direct,
                ..elsewhere.clone()
            }));
        }
        let stored = r#"{"room_objects":"speakers","room_speakers":"8.1.4.4"}"#;
        let stored: OutputSettings = serde_json::from_str(stored).unwrap();
        assert_eq!(
            stored.validated().room_speakers,
            SpeakerLayout::SevenOneFour
        );
    }

    #[cfg(macinrender_output)]
    #[test]
    fn levels_of_single_channels_reach_the_virtual_speakers() {
        use macindecode_macinrender::SpeakerArray;
        let mut settings = OutputSettings {
            mode: SpatialBackendKind::SafBinaural,
            binaural_renderer: BinauralRenderer::Room,
            room_objects: ObjectInput::Speakers,
            ..Default::default()
        };
        let mut side = RoomChannelOverride::default();
        side.late.muted = true;
        settings.room_levels.set_channel("M-090", side);
        let objects = SceneSignature::new(1, 0, None, vec![40, 41], Some(7));
        let room = settings.renderer_for(Some(&objects)).room.unwrap();
        assert_eq!(room.speakers, Some(SpeakerArray::SevenOneFour));
        let json = room.source_levels_json.unwrap();
        let levels: serde_json::Value = serde_json::from_str(&json).unwrap();
        let side = SpeakerArray::SevenOneFour
            .speakers()
            .find(|speaker| speaker.label == "M-090")
            .unwrap();
        assert_eq!(
            levels,
            serde_json::json!([{"id": side.id, "early_gain": 1.0, "late_send_gain": 0.0}])
        );
        // Whatever the objects are called, the speakers stay the same ones.
        let others = SceneSignature::new(2, 0, None, vec![1, 2, 3], None);
        assert!(settings.same_room_channels(&objects, &others));
        // A programme in channels has its own. This stereo one has no sides.
        let mut stereo = SceneSignature::new(1, 0, None, vec![1, 2], None);
        stereo.bed_speakers = [(1, "M+030"), (2, "M-030")]
            .map(|(id, label)| BedSpeaker {
                id,
                label,
                alternate: None,
            })
            .to_vec();
        assert!(!settings.same_room_channels(&objects, &stereo));
        let room = settings.renderer_for(Some(&stereo)).room.unwrap();
        assert_eq!(room.source_levels_json, None);
        settings.room_objects = ObjectInput::Direct;
        let room = settings.renderer_for(Some(&objects)).room.unwrap();
        assert_eq!((room.speakers, room.source_levels_json), (None, None));
    }

    #[test]
    fn stored_room_settings_are_not_trusted() {
        let mut settings = OutputSettings {
            room: "room\0.json".into(),
            room_hrir: "hrir\0.json".into(),
            room_metres_per_unit: f64::NAN,
            ..OutputSettings::default()
        };
        settings = settings.validated();
        assert!(settings.room.is_empty() && settings.room_hrir.is_empty());
        assert_eq!(
            settings.room_metres_per_unit.to_bits(),
            ROOM_METRES_PER_UNIT_DEFAULT.to_bits()
        );
        for (stored, kept) in [(0.0, 0.01_f64), (1_000.0, 100.0), (2.5, 2.5)] {
            settings.room_metres_per_unit = stored;
            assert_eq!(
                settings.clone().validated().room_metres_per_unit.to_bits(),
                kept.to_bits()
            );
        }
    }

    #[test]
    fn defaults_and_layout_catalog_are_fixed() {
        let settings = OutputSettings::default();
        assert_eq!(settings.layout.label(), "7.1.4");
        assert!(settings.split_lfe);
        #[cfg(target_os = "windows")]
        assert_eq!(
            SpeakerLayout::ALL.map(SpeakerLayout::label),
            ["7.1.4", "8.1.4.4", "9.1.6", "22.2"]
        );
        #[cfg(not(target_os = "windows"))]
        assert_eq!(
            SpeakerLayout::ALL.map(SpeakerLayout::label),
            ["7.1.4", "9.1.6", "22.2"]
        );
        assert!(serde_json::from_str::<SpeakerLayout>("\"5.1\"").is_err());
    }

    #[test]
    fn headphone_setups_round_trip_independently_and_hot_swap() {
        let before: OutputSettings = serde_json::from_str("{}").unwrap();
        assert!(!before.headphones.ready());
        let mut settings = before.clone();
        let h = &mut settings.headphones;
        h.shared.profile = "shared.txt".into();
        h.shared.tuning.auto_trim = true;
        h.shared.tuning.bass_db = 2.5;
        h.separate_ears = true;
        assert_eq!(h.ears(), ["", ""]);
        h.pair.left = "left.txt".into();
        assert!(!h.ready());
        h.pair.right = "right.txt".into();
        h.pair.tuning.tilt_db = -1.0;
        assert!(h.ready());
        h.bypassed = true;
        let saved = serde_json::to_string(&settings).unwrap();
        let mut restored: OutputSettings = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored, settings);
        assert!(!before.needs_rebuild(&restored));
        restored.headphones.separate_ears = false;
        assert_eq!(restored.headphones.ears(), ["shared.txt"; 2]);
        assert_eq!(
            restored.headphones.tuning(),
            &settings.headphones.shared.tuning
        );
        restored.headphones.separate_ears = true;
        assert_eq!(restored.headphones.ears(), ["left.txt", "right.txt"]);
        assert_eq!(
            restored.headphones.tuning(),
            &settings.headphones.pair.tuning
        );
        restored.headphones.pair.right.push('\0');
        restored.headphones.shared.profile.push('\0');
        let h = restored.validated().headphones;
        assert!(h.shared.profile.is_empty() && !h.ready());
    }

    #[cfg(macinrender_output)]
    #[test]
    fn bypass_and_incomplete_pairs_send_no_profiles_adjustment_or_trim() {
        let mut settings = OutputSettings {
            mode: SpatialBackendKind::SafBinaural,
            ..Default::default()
        };
        settings.headphones.shared.profile = "shared".into();
        settings.headphones.pair.left = "left".into();
        settings.headphones.pair.right = "right".into();
        for separate in [false, true] {
            settings.headphones.separate_ears = separate;
            settings.headphones.tuning_mut().auto_trim = true;
            settings.headphones.tuning_mut().bass_db = 3.0;
            let enabled = settings.hptf_request();
            assert!(enabled.settings.auto_trim);
            assert!(!enabled.settings.is_off() && !enabled.adjustment.is_flat());
            settings.headphones.bypassed = true;
            assert_eq!(
                settings.hptf_request(),
                super::super::HptfRequest::default()
            );
            settings.headphones.bypassed = false;
            assert_eq!(settings.hptf_request(), enabled);
        }
        settings.headphones.pair.right.clear();
        assert_eq!(
            settings.hptf_request(),
            super::super::HptfRequest::default()
        );
        settings.headphones.pair.right = "right".into();
        settings.headphones.pair.left.clear();
        assert_eq!(
            settings.hptf_request(),
            super::super::HptfRequest::default()
        );
    }

    #[test]
    fn only_the_renderer_owned_headphone_feed_can_be_compensated() {
        let mut settings = OutputSettings::default();
        for (mode, applicable) in [
            (SpatialBackendKind::SafBinaural, true),
            // The bed goes to the operating system, which forms the final two
            // channels where this player cannot filter them.
            (SpatialBackendKind::SystemSpatial, false),
            (SpatialBackendKind::WindowsSpatialAudio, false),
        ] {
            settings.mode = mode;
            assert_eq!(
                settings.hptf_applicable(),
                applicable,
                "{} should{} accept headphone compensation",
                mode.label(),
                if applicable { "" } else { " not" }
            );
        }
    }

    #[test]
    fn old_settings_enable_assist_and_toggle_does_not_rebuild_audio() {
        let before: OutputSettings = serde_json::from_str("{}").unwrap();
        assert!(before.atmos_label_assist);
        let mut after = before.clone();
        after.atmos_label_assist = false;
        assert!(!before.needs_rebuild(&after));
        let saved = serde_json::to_string(&after).unwrap();
        assert!(
            !serde_json::from_str::<OutputSettings>(&saved)
                .unwrap()
                .atmos_label_assist
        );
        after.mode = SpatialBackendKind::SystemSpatial;
        after.layout = SpeakerLayout::TwentyTwoTwo;
        assert!(!after.atmos_label_applicable(None));
        after.layout = SpeakerLayout::NineOneSix;
        assert!(!after.atmos_label_applicable(None));
        after.layout = SpeakerLayout::SevenOneFour;
        assert!(after.atmos_label_applicable(None));
        assert!(!after.atmos_label_assist);
    }
}
