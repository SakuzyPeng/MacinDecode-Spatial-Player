//! A room package's geometry, as the settings page shows it.
//!
//! The room renderer models a shoebox room around a fixed listening position.
//! Its manifest (`room.json`, schema `mradm.room`) carries that geometry in the
//! clear beside the component hashes, so the page can say what room this is and
//! hold it against the room-geometry recommendations of ITU-R BS.1116-3 and
//! EBU Tech 3276 (with Supplement 1 for multichannel) without loading a single
//! filter.
//!
//! Only geometry is judged here. Whether the decay and the early reflections
//! meet the same documents is a measurement of the package's filters, which
//! `MacinRender`'s own acoustic check makes and reports; reading a nominal
//! reverberation time off the volume is the target, not the result, and is
//! drawn as one. Background noise, the operational room response and the
//! listening level depend on the headphones and the room the listener actually
//! sits in, so a model cannot claim them at all.

use std::io::Read;
use std::path::Path;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::i18n::tr;

pub mod storage;

pub const BUILTIN_MANIFEST: &str =
    include_str!("../assets/rooms/reference-7x6x3.2-v1-audition-48000/room.json");

/// A manifest is a few kilobytes of JSON; anything near this is not one.
const MAX_MANIFEST_BYTES: u64 = 1 << 20;

/// The reference volume `V0` of the nominal reverberation time.
const REFERENCE_VOLUME: f64 = 100.0;

/// How far either side of the nominal reverberation time the 200 Hz – 4 kHz
/// part of the tolerance mask reaches.
pub const REVERBERATION_TOLERANCE: f64 = 0.05;

/// A listener this close to the lateral centre line counts as on it.
const CENTRE_LINE_TOLERANCE: f64 = 0.01;

/// Room presets `MacinRender` publishes, by the SHA-256 of their manifest.
///
/// A manifest records the size and SHA-256 of every component it loads, and
/// the renderer checks them when it loads the room, so the manifest's own hash
/// names the whole package. Upstream keeps manifests LF on every platform for
/// exactly this. Add a preset here when upstream publishes one; a package that
/// is not listed is simply not recognised, never refused.
const KNOWN_PRESETS: [(&str, &str); 2] = [
    (
        "40495a7c441c77d4b430e7b97278a42ee53786707ecb585a91fafe6ce596bdec",
        "reference-7x6x3.2-corrected-v1",
    ),
    (
        "f727c031ff5f33c06473a81f3147d01d19cf6b65c71f1dd65ae3ceda1235f314",
        "reference-7x6x3.2-v1-audition-48000",
    ),
];

/// The elevations the Scene-unit fit is reported at: the ear-level ring, the
/// upper layers of 7.1.4 / 9.1.6 / 22.2, straight up, and 22.2's lower layer.
pub const FIT_ELEVATIONS: [i32; 5] = [0, 30, 45, 90, -30];

#[derive(Deserialize)]
struct Manifest {
    schema: String,
    version: u32,
    id: String,
    #[serde(default)]
    name: String,
    dimensions: [f64; 3],
    listener: [f64; 3],
    reference_distance: f64,
    minimum_distance: f64,
    boundary_clearance: f64,
    absorption: Option<[[f64; BANDS]; 6]>,
    surface_model: Option<SurfaceModel>,
    speaker_calibration: Option<CalibrationInfo>,
    #[serde(default)]
    sample_rate: u32,
}

#[derive(Deserialize)]
struct SurfaceModel {
    materials: Vec<Material>,
    faces: [Face; 6],
}
#[derive(Deserialize)]
struct Material {
    id: String,
    absorption: [f64; BANDS],
}
#[derive(Deserialize)]
struct Face {
    material: String,
    regions: Vec<serde::de::IgnoredAny>,
}
#[derive(Deserialize)]
struct CalibrationInfo {
    layouts: std::collections::BTreeMap<String, Vec<serde::de::IgnoredAny>>,
    spatial_lfe: Option<serde::de::IgnoredAny>,
}

/// Frequency bands the room model's absorption is given in.
pub const BANDS: usize = 8;

/// The room's six surfaces, in the order the manifest lists their absorption:
/// axis by axis (front–back, left–right, up), the wall at zero first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    Back,
    Front,
    Right,
    Left,
    Floor,
    Ceiling,
}

impl Surface {
    pub const ALL: [Self; 6] = [
        Self::Back,
        Self::Front,
        Self::Right,
        Self::Left,
        Self::Floor,
        Self::Ceiling,
    ];

    /// The room axis this surface is perpendicular to.
    pub const fn axis(self) -> usize {
        self as usize / 2
    }

    /// Whether this surface lies at the far end of its axis rather than at zero.
    pub const fn at_far_end(self) -> bool {
        self as usize % 2 == 1
    }
}

/// The parts of a room package that describe the room rather than its filters.
///
/// Room coordinates are the renderer's: x is front–back, y left–right and z
/// up, in metres from a corner.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomGeometry {
    pub id: String,
    pub name: String,
    pub dimensions: [f64; 3],
    pub listener: [f64; 3],
    /// The distance at which propagation is unity gain.
    pub reference_distance: f64,
    /// Sources closer than this are pushed out to it.
    pub minimum_distance: f64,
    /// Sources are kept at least this far inside every wall.
    pub boundary_clearance: f64,
    /// Each surface's share of early-reflection energy absorbed, per band, in
    /// [`Surface::ALL`] order. A parameter of the hybrid room model, not a
    /// building material.
    pub absorption: [[f64; BANDS]; 6],
    pub treatment_regions: usize,
    pub calibrated_layouts: Vec<String>,
    pub spatial_lfe: bool,
    pub sample_rate: u32,
    /// Lower-case hex SHA-256 of the manifest's bytes.
    pub manifest_sha256: String,
}

/// One recommendation, held against this room.
#[derive(Debug, Clone, PartialEq)]
pub struct Criterion {
    /// Worded in the interface language: criteria are only built for the
    /// settings page, on the UI thread.
    pub label: String,
    /// The room's own numbers for it, so a reader can check the verdict.
    pub detail: String,
    pub met: bool,
}

/// How far a source can sit from the listener in one direction before the
/// renderer pulls it back inside the walls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reach {
    pub elevation: i32,
    pub metres: f64,
}

fn manifest_text(path: &Path) -> Result<String, String> {
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_MANIFEST_BYTES + 1).read_to_string(&mut text))
        .map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    if text.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("This file is too large to be a room manifest".into());
    }
    Ok(text)
}

impl RoomGeometry {
    pub fn read(path: &Path) -> Result<Self, String> {
        Self::parse(&manifest_text(path)?)
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let manifest: Manifest = serde_json::from_str(text)
            .map_err(|error| format!("This is not a room manifest: {error}"))?;
        if manifest.schema != "mradm.room" {
            return Err(format!(
                "This is a {} file, not a room manifest",
                manifest.schema
            ));
        }
        if manifest.version
            != if manifest.speaker_calibration.is_some() {
                2
            } else {
                1
            }
        {
            return Err(format!(
                "Room manifest version {} is not supported",
                manifest.version
            ));
        }
        let finite = |values: &[f64]| values.iter().all(|value| value.is_finite());
        // Match Core's room dimensions so a manifest cannot produce more
        // tiles or floor lines than the renderer's largest supported room.
        if manifest
            .dimensions
            .iter()
            .any(|side| !(1.0..=50.0).contains(side))
        {
            return Err("Room dimensions must each be between 1 and 50 m".into());
        }
        if !finite(&[
            manifest.reference_distance,
            manifest.minimum_distance,
            manifest.boundary_clearance,
        ]) || manifest.reference_distance <= 0.0
            || manifest.minimum_distance <= 0.0
            || manifest.boundary_clearance < 0.0
        {
            return Err("The room's distances must be positive".into());
        }
        let (absorption, treatment_regions) = match (manifest.absorption, manifest.surface_model) {
            (Some(walls), None) => (walls, 0),
            (None, Some(model)) => {
                let mut base = [[0.; BANDS]; 6];
                for (row, face) in base.iter_mut().zip(&model.faces) {
                    *row = model
                        .materials
                        .iter()
                        .find(|m| m.id == face.material)
                        .ok_or("Room surface references an unknown material")?
                        .absorption;
                }
                (base, model.faces.iter().map(|f| f.regions.len()).sum())
            }
            _ => return Err("Expected one room absorption model".into()),
        };
        if absorption
            .iter()
            .flatten()
            .any(|value| !(0.0..=1.0).contains(value))
        {
            return Err("The room's absorption must lie between 0 and 1".into());
        }
        if !finite(&manifest.listener)
            || manifest
                .listener
                .iter()
                .zip(manifest.dimensions)
                .any(|(position, side)| {
                    *position <= manifest.boundary_clearance
                        || *position >= side - manifest.boundary_clearance
                })
        {
            return Err("The listening position is not inside the room".into());
        }
        Ok(Self {
            id: manifest.id,
            name: manifest.name,
            dimensions: manifest.dimensions,
            listener: manifest.listener,
            reference_distance: manifest.reference_distance,
            minimum_distance: manifest.minimum_distance,
            boundary_clearance: manifest.boundary_clearance,
            absorption,
            treatment_regions,
            sample_rate: manifest.sample_rate,
            spatial_lfe: manifest
                .speaker_calibration
                .as_ref()
                .is_some_and(|c| c.spatial_lfe.is_some()),
            calibrated_layouts: manifest
                .speaker_calibration
                .map(|c| c.layouts.into_keys().collect())
                .unwrap_or_default(),
            manifest_sha256: format!("{:x}", Sha256::digest(text.as_bytes())),
        })
    }

    /// The published preset this package is byte for byte, if any.
    pub fn known_preset(&self) -> Option<&'static str> {
        KNOWN_PRESETS
            .iter()
            .find(|(sha256, _)| *sha256 == self.manifest_sha256)
            .map(|(_, id)| *id)
    }

    /// A surface's absorption averaged over the bands.
    #[allow(clippy::cast_precision_loss, reason = "the band count is eight")]
    pub fn mean_absorption(&self, surface: Surface) -> f64 {
        self.absorption[surface as usize].iter().sum::<f64>() / BANDS as f64
    }

    /// Whether every surface absorbs the same in every band.
    pub fn uniform_absorption(&self) -> bool {
        let first = self.absorption[0][0];
        self.absorption
            .iter()
            .flatten()
            .all(|value| value.to_bits() == first.to_bits())
    }

    pub fn floor_area(&self) -> f64 {
        self.dimensions[0] * self.dimensions[1]
    }

    pub fn volume(&self) -> f64 {
        self.floor_area() * self.dimensions[2]
    }

    /// `Tm = 0.25 (V / V0)^(1/3)` seconds: the reverberation time both
    /// documents centre their tolerance mask on.
    pub fn nominal_reverberation(&self) -> f64 {
        0.25 * (self.volume() / REFERENCE_VOLUME).cbrt()
    }

    /// Length, width and height in the documents' sense: length is the longer
    /// side of the floor, whichever way the listener faces.
    fn proportions(&self) -> (f64, f64, f64) {
        let [front, side, height] = self.dimensions;
        (front.max(side), front.min(side), height)
    }

    pub fn criteria(&self) -> [Criterion; 5] {
        let (length, width, height) = self.proportions();
        let area = self.floor_area();
        let (l_h, w_h, l_w) = (length / height, width / height, length / width);
        let (lower, upper) = (1.1 * w_h, 4.5 * w_h - 4.0);
        let near_integer = [("l/w", l_w), ("l/h", l_h), ("w/h", w_h)]
            .into_iter()
            .filter_map(|(name, ratio)| {
                let integer = ratio.round();
                let off = (ratio - integer).abs() / integer;
                (integer >= 1.0 && off < 0.05).then(|| {
                    tr::room_criterion_near_integer(
                        format!("{integer}"),
                        format!("{:.1}", off * 100.0),
                        format!("{name} {ratio:.2}"),
                    )
                })
            })
            .collect::<Vec<_>>();
        let off_centre = (self.listener[1] - self.dimensions[1] / 2.0).abs();
        [
            Criterion {
                label: tr::room_criterion_floor_area(),
                detail: format!("{area:.1} m²"),
                met: (30.0..=70.0).contains(&area),
            },
            Criterion {
                label: "1.1·w/h ≤ l/h ≤ 4.5·w/h − 4".to_owned(),
                detail: format!("{lower:.2} ≤ {l_h:.2} ≤ {upper:.2}"),
                met: lower <= l_h && l_h <= upper,
            },
            Criterion {
                label: tr::room_criterion_height_ratios(),
                detail: format!("l/h {l_h:.2} · w/h {w_h:.2}"),
                met: l_h < 3.0 && w_h < 3.0,
            },
            Criterion {
                label: tr::room_criterion_integer(),
                detail: if near_integer.is_empty() {
                    format!("l/w {l_w:.2} · l/h {l_h:.2} · w/h {w_h:.2}")
                } else {
                    near_integer.join(" · ")
                },
                met: near_integer.is_empty(),
            },
            Criterion {
                label: tr::room_criterion_centre(),
                detail: tr::room_criterion_off_centre(format!("{off_centre:.2}")),
                met: off_centre <= CENTRE_LINE_TOLERANCE,
            },
        ]
    }

    /// The farthest a source can sit in each of [`FIT_ELEVATIONS`], at its
    /// worst azimuth, before the walls pull it in.
    pub fn reach(&self) -> [Reach; FIT_ELEVATIONS.len()] {
        let [x, y, z] = self.listener;
        let [front, side, height] = self.dimensions;
        let clearance = self.boundary_clearance;
        let around = x.min(front - x).min(y).min(side - y) - clearance;
        let above = height - z - clearance;
        let below = z - clearance;
        FIT_ELEVATIONS.map(|elevation| {
            let (sin, cos) = f64::from(elevation).to_radians().sin_cos();
            let mut metres = f64::INFINITY;
            if cos > 1e-9 {
                metres = metres.min(around / cos);
            }
            if sin.abs() > 1e-9 {
                metres = metres.min(if sin > 0.0 { above } else { below } / sin.abs());
            }
            Reach { elevation, metres }
        })
    }

    /// How far one Scene unit reaches in each direction under automatic
    /// mapping (`metres_per_unit` 0): from the listener to that wall, less
    /// the boundary clearance. Room axes run x to the front and y to the left.
    pub fn wall_reach(&self) -> [(Surface, f64); 6] {
        let [x, y, z] = self.listener;
        let [front, side, height] = self.dimensions;
        let clearance = self.boundary_clearance;
        [
            (Surface::Front, front - clearance - x),
            (Surface::Back, x - clearance),
            (Surface::Left, side - clearance - y),
            (Surface::Right, y - clearance),
            (Surface::Ceiling, height - clearance - z),
            (Surface::Floor, z - clearance),
        ]
    }

    /// How much louder than the room's unity reference a source at one Scene
    /// unit plays, before any wall moves it.
    pub fn unit_distance_gain_db(&self, metres_per_unit: f64) -> f64 {
        20.0 * (self.reference_distance / metres_per_unit.max(self.minimum_distance)).log10()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The geometry of `MacinRender`'s reference preset,
    /// `reference-7x6x3.2-corrected-v1`, as its manifest states it.
    const REFERENCE: &str = r#"{
        "schema": "mradm.room", "version": 1, "kind": "hybrid-shoebox-v1",
        "id": "reference-7x6x3.2-corrected-v1",
        "name": "Corrected reference listening room", "sample_rate": 48000,
        "dimensions": [7.0, 6.0, 3.2], "listener": [3.4, 3.0, 1.2],
        "speed_of_sound": 344.02, "reference_distance": 2.1,
        "minimum_distance": 0.25, "boundary_clearance": 0.15,
        "absorption": [[0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94],
                       [0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94],
                       [0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94],
                       [0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94],
                       [0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94],
                       [0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94, 0.94]],
        "assets": {}
    }"#;

    fn room(dimensions: [f64; 3], listener: [f64; 3]) -> RoomGeometry {
        RoomGeometry {
            dimensions,
            listener,
            ..RoomGeometry::parse(REFERENCE).unwrap()
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 5e-3
    }

    #[test]
    fn the_reference_preset_meets_every_geometric_criterion() {
        let room = RoomGeometry::parse(REFERENCE).unwrap();
        assert_eq!(room.name, "Corrected reference listening room");
        assert!(close(room.floor_area(), 42.0) && close(room.volume(), 134.4));
        assert!(close(room.nominal_reverberation(), 0.276));
        for criterion in room.criteria() {
            assert!(criterion.met, "{criterion:?}");
        }
        assert_eq!(room.criteria()[1].detail, "2.06 ≤ 2.19 ≤ 4.44");
    }

    #[test]
    fn the_published_reference_manifest_is_recognised_byte_for_byte() {
        let published = BUILTIN_MANIFEST;
        let room = RoomGeometry::parse(published).unwrap();
        assert_eq!(
            room.known_preset(),
            Some("reference-7x6x3.2-v1-audition-48000")
        );
        assert_eq!(room.calibrated_layouts, ["22.2", "7.1.4", "9.1.6"]);
        assert_eq!(room.sample_rate, 48_000);
        let bits = |values: [f64; 3]| values.map(f64::to_bits);
        assert_eq!(bits(room.dimensions), bits([7.0, 6.0, 3.2]));
        assert_eq!(bits(room.listener), bits([3.4, 3.0, 1.2]));
        // The same room with one byte changed is no longer that package, even
        // though it still reads as the same geometry.
        let edited = RoomGeometry::parse(&published.replacen('\n', "\r\n", 1)).unwrap();
        assert_eq!(edited.known_preset(), None);
        assert_eq!(bits(edited.dimensions), bits(room.dimensions));
        assert_ne!(edited.manifest_sha256, room.manifest_sha256);
        // Nor does a room that merely shares the id.
        let impostor = REFERENCE.replace("reference-7x6x3.2-corrected-v1", &room.id);
        assert_eq!(RoomGeometry::parse(&impostor).unwrap().known_preset(), None);
    }

    #[test]
    fn calibrated_zoned_room_exposes_layouts_and_treatment_count() {
        let mut doc: serde_json::Value = serde_json::from_str(REFERENCE).unwrap();
        let absorption = doc.as_object_mut().unwrap().remove("absorption").unwrap();
        doc["version"] = 2.into();
        doc["surface_model"] = serde_json::json!({"materials":[{"id":"base","absorption":absorption[0]}],
            "faces":(0..6).map(|_|serde_json::json!({"material":"base","regions":[{"material":"base"}]})).collect::<Vec<_>>()});
        doc["speaker_calibration"] = serde_json::json!({"version":1,"layouts":{"9.1.6":[]}});
        let room = RoomGeometry::parse(&doc.to_string()).unwrap();
        assert_eq!(room.calibrated_layouts, ["9.1.6"]);
        assert_eq!(room.treatment_regions, 6);
        assert_eq!(room.sample_rate, 48000);
    }

    #[test]
    fn absorption_is_read_per_surface_in_manifest_order() {
        let room = RoomGeometry::parse(REFERENCE).unwrap();
        assert!(room.uniform_absorption());
        assert!(close(room.mean_absorption(Surface::Ceiling), 0.94));
        // The fifth row is the floor: z at zero.
        let mut floor = room.clone();
        floor.absorption[4] = [0.1, 0.1, 0.1, 0.1, 0.3, 0.3, 0.3, 0.3];
        assert!(!floor.uniform_absorption());
        assert!(close(floor.mean_absorption(Surface::Floor), 0.2));
        assert!(close(floor.mean_absorption(Surface::Front), 0.94));
        assert_eq!(
            Surface::ALL.map(|surface| (surface.axis(), surface.at_far_end())),
            [
                (0, false),
                (0, true),
                (1, false),
                (1, true),
                (2, false),
                (2, true)
            ]
        );
    }

    #[test]
    fn each_criterion_fails_on_the_room_that_breaks_it() {
        // Too small a floor for a multichannel room.
        assert!(!room([6.0, 4.8, 2.8], [3.0, 2.4, 1.2]).criteria()[0].met);
        // Long and low: l/h above both its bound and 3.
        let corridor = room([10.0, 4.0, 2.4], [5.0, 2.0, 1.2]).criteria();
        assert!(!corridor[1].met && !corridor[2].met);
        // w/h of 1.94 is within 5 % of 2.
        let near_two = room([9.0, 7.0, 3.6], [4.3, 3.5, 1.2]).criteria();
        assert!(!near_two[3].met);
        assert!(near_two[3].detail.starts_with("w/h 1.94 is 2.8 % from 2"));
        // A square floor is the integer ratio 1.
        assert!(!room([6.0, 6.0, 2.8], [3.0, 3.0, 1.2]).criteria()[3].met);
        // Off the centre line.
        assert!(!room([7.0, 6.0, 3.2], [3.4, 2.8, 1.2]).criteria()[4].met);
    }

    #[test]
    fn height_ratio_limits_follow_the_language_and_require_both_ratios_below_three() {
        use crate::i18n::{Language, with_language};

        let boundary = room([9.0, 6.0, 3.0], [4.5, 3.0, 1.2]);
        for (language, label) in [
            (Language::English, "l/h < 3 and w/h < 3"),
            (Language::SimplifiedChinese, "l/h < 3 且 w/h < 3"),
        ] {
            let criteria = with_language(language, || boundary.criteria());
            assert_eq!(criteria[2].label, label);
            assert!(!criteria[2].met);
        }
    }

    #[test]
    fn length_is_the_longer_side_whichever_way_the_listener_faces() {
        let deep = room([7.0, 6.0, 3.2], [3.4, 3.0, 1.2]).criteria();
        let wide = room([6.0, 7.0, 3.2], [3.0, 3.5, 1.2]).criteria();
        assert_eq!(deep[1].detail, wide[1].detail);
    }

    #[test]
    fn the_reach_is_set_by_the_nearest_wall_floor_or_ceiling() {
        let reach = RoomGeometry::parse(REFERENCE).unwrap().reach();
        let metres = reach.map(|reach| reach.metres);
        // 3.0 m to the side walls, 2.0 m to the ceiling, 1.2 m to the floor,
        // each less the 0.15 m clearance.
        for (got, want) in metres.into_iter().zip([2.85, 3.291, 2.616, 1.85, 2.1]) {
            assert!(close(got, want), "{metres:?}");
        }
    }

    #[test]
    fn unit_distance_gain_is_measured_against_the_reference_distance() {
        let room = RoomGeometry::parse(REFERENCE).unwrap();
        assert!(close(room.unit_distance_gain_db(2.1), 0.0));
        assert!(close(room.unit_distance_gain_db(1.5), 2.923));
        // Closer than the minimum, a source is pushed out to it.
        assert!(close(
            room.unit_distance_gain_db(0.01),
            room.unit_distance_gain_db(0.25)
        ));
    }

    #[test]
    fn a_manifest_that_is_not_a_room_is_refused_with_a_reason() {
        for (text, reason) in [
            ("{}".to_owned(), "not a room manifest"),
            (
                REFERENCE.replace("mradm.room\"", "mradm.hrir\""),
                "mradm.hrir file",
            ),
            (
                REFERENCE.replace("\"version\": 1", "\"version\": 2"),
                "version 2",
            ),
            (
                REFERENCE.replace("[7.0, 6.0, 3.2]", "[7.0, 0.0, 3.2]"),
                "dimensions",
            ),
            (
                REFERENCE.replace("[3.4, 3.0, 1.2]", "[3.4, 6.0, 1.2]"),
                "listening position",
            ),
            (REFERENCE.replacen("0.94", "1.2", 1), "absorption"),
        ] {
            let error = RoomGeometry::parse(&text).unwrap_err();
            assert!(error.contains(reason), "{error}");
        }
    }

    #[test]
    fn reading_stops_at_the_size_of_a_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("room.json");
        std::fs::write(&path, REFERENCE).unwrap();
        assert!(RoomGeometry::read(&path).is_ok());
        let padded = format!(
            "{REFERENCE}{}",
            " ".repeat(usize::try_from(MAX_MANIFEST_BYTES).unwrap())
        );
        std::fs::write(&path, padded).unwrap();
        assert!(RoomGeometry::read(&path).unwrap_err().contains("too large"));
    }

    #[test]
    fn dimensions_outside_the_renderer_range_cannot_reach_the_preview() {
        for dimensions in ["[51.0, 6.0, 3.2]", "[7.0, 6000.0, 3.2]", "[7.0, 6.0, 0.9]"] {
            let manifest = REFERENCE.replace("[7.0, 6.0, 3.2]", dimensions);
            assert!(
                RoomGeometry::parse(&manifest)
                    .unwrap_err()
                    .contains("between 1 and 50 m")
            );
        }
    }
}
