//! Persisted headphone compensation, including the two independently editable setups.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tuning {
    pub auto_trim: bool,
    pub bass_db: f32,
    pub tilt_db: f32,
}

impl Tuning {
    fn validate(&mut self) {
        for knob in [&mut self.bass_db, &mut self.tilt_db] {
            if !knob.is_finite() {
                *knob = 0.0;
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SharedProfile {
    pub profile: String,
    pub tuning: Tuning,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EarProfiles {
    pub left: String,
    pub right: String,
    pub tuning: Tuning,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HeadphoneCompensation {
    pub bypassed: bool,
    pub separate_ears: bool,
    pub shared: SharedProfile,
    pub pair: EarProfiles,
}

impl HeadphoneCompensation {
    pub fn ears(&self) -> [&str; 2] {
        if self.separate_ears {
            [&self.pair.left, &self.pair.right]
        } else {
            [&self.shared.profile; 2]
        }
    }

    pub fn ready(&self) -> bool {
        self.ears().iter().all(|path| !path.is_empty())
    }

    pub fn tuning(&self) -> &Tuning {
        if self.separate_ears {
            &self.pair.tuning
        } else {
            &self.shared.tuning
        }
    }

    pub fn tuning_mut(&mut self) -> &mut Tuning {
        if self.separate_ears {
            &mut self.pair.tuning
        } else {
            &mut self.shared.tuning
        }
    }

    pub fn paths_mut(&mut self) -> [&mut String; 3] {
        [
            &mut self.shared.profile,
            &mut self.pair.left,
            &mut self.pair.right,
        ]
    }

    pub fn validate(&mut self) {
        for path in self.paths_mut() {
            if path.contains('\0') {
                path.clear();
            }
        }
        self.shared.tuning.validate();
        self.pair.tuning.validate();
    }
}

/// Read the flat fields from a version 1 settings document. In that format
/// the primary path meant either "shared" or "left", depending on the mode.
#[derive(Default, Deserialize)]
#[serde(default)]
struct LegacyHeadphones {
    hptf_separate_ears: bool,
    hptf: String,
    hptf_right: Option<String>,
    hptf_auto_trim: bool,
    hptf_bass_db: f32,
    hptf_tilt_db: f32,
}

impl HeadphoneCompensation {
    pub fn from_v1(output: &serde_json::Value) -> serde_json::Result<Self> {
        let old = LegacyHeadphones::deserialize(output)?;
        let tuning = Tuning {
            auto_trim: old.hptf_auto_trim,
            bass_db: old.hptf_bass_db,
            tilt_db: old.hptf_tilt_db,
        };
        let pair = if old.hptf_separate_ears || old.hptf_right.is_some() {
            EarProfiles {
                left: old.hptf.clone(),
                right: old.hptf_right.unwrap_or_default(),
                tuning,
            }
        } else {
            EarProfiles::default()
        };
        let shared = if old.hptf_separate_ears {
            SharedProfile::default()
        } else {
            SharedProfile {
                profile: old.hptf,
                tuning,
            }
        };
        Ok(Self {
            bypassed: false,
            separate_ears: old.hptf_separate_ears,
            shared,
            pair,
        })
    }
}
