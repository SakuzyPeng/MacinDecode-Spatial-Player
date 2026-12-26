//! Small, versioned user preferences, independent of eframe's window storage.
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::app::{MeterReadout, RoomMatrixUiState};
use crate::backend::OutputSettings;
use crate::scene3d::camera::{Camera, CameraState};

mod migration;

pub const APP_ID: &str = "com.macinrender.macindecode-spatial-player";
const VERSION: u32 = 3;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LevelingMode {
    #[default]
    Off,
    Wait,
    Fast,
}

pub struct DataDirectory {
    pub path: PathBuf,
    /// Where the player kept its data under its previous application ID, for
    /// the default location only: an explicit directory has no predecessor.
    pub legacy: Option<PathBuf>,
    _lock: File,
}
impl DataDirectory {
    /// Runs before the GUI or any output stream is created.
    pub fn acquire() -> Result<Arc<Self>, String> {
        if let Some(path) = std::env::var_os("MACINDECODE_PLAYER_DATA_DIR") {
            return Self::at(path.into());
        }
        let path =
            eframe::storage_dir(APP_ID).ok_or("Cannot locate the application data directory")?;
        let legacy = eframe::storage_dir(migration::LEGACY_APP_ID);
        if let Some(legacy) = &legacy {
            migration::adopt(legacy, &path)?;
        }
        Self::open(path, legacy)
    }
    pub fn at(path: PathBuf) -> Result<Arc<Self>, String> {
        Self::open(path, None)
    }
    fn open(path: PathBuf, legacy: Option<PathBuf>) -> Result<Arc<Self>, String> {
        fs::create_dir_all(&path).map_err(|e| format!("Cannot create {}: {e}", path.display()))?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.join("player.lock"))
            .map_err(|e| format!("Cannot open application lock: {e}"))?;
        lock.try_lock().map_err(|e| {
            format!(
                "This data directory is already in use, or cannot be locked: {e}\n{}",
                path.display()
            )
        })?;
        for kind in [crate::file_catalog::SOFA, crate::file_catalog::HPTF] {
            fs::create_dir_all(path.join(kind.slug))
                .map_err(|e| format!("Cannot create the {} directory: {e}", kind.noun))?;
        }
        fs::create_dir_all(path.join(crate::room_package::storage::DIRECTORY))
            .map_err(|e| format!("Cannot create the rooms directory: {e}"))?;
        Ok(Arc::new(Self {
            path,
            legacy,
            _lock: lock,
        }))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent saved user preferences are not one state machine"
)]
pub struct AppPreferences {
    pub lyrics: crate::lyrics::Preferences,
    #[cfg(video_export)]
    pub video_export: crate::export::config::Config,
    #[cfg(not(video_export))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video_export: Option<serde_json::Value>,
    pub output: OutputSettings,
    pub language: crate::i18n::LanguagePreference,
    pub volume: f32,
    pub muted: bool,
    pub volume_leveling: LevelingMode,
    pub camera: CameraState,
    pub object_numbers: bool,
    /// Keep the saved LVL choice for measured footprint cores and trail sizes.
    #[serde(rename = "object_loudness")]
    pub dynamic_footprints: bool,
    /// Numeric readings above the stage objects and LFE cabinets.
    pub level_nameplates: bool,
    pub fade_silent_objects: bool,
    pub meter_bank: bool,
    /// Draw the room renderer's room when it forms the headphone feed.
    pub room_view: bool,
    /// Show the room's virtual speakers instead of the objects mixed to them.
    pub speakers_on_stage: bool,
    pub(crate) room_matrix: RoomMatrixUiState,
    pub meter_readout: MeterReadout,
    pub skins: crate::skin_library::Preferences,
    pub manual_head: [f32; 3],
    pub shortcuts: crate::shortcuts::Shortcuts,
    #[serde(with = "crate::playlist::native_path")]
    pub last_directory: PathBuf,
}
impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            lyrics: crate::lyrics::Preferences::default(),
            #[cfg(video_export)]
            video_export: crate::export::config::Config::default(),
            #[cfg(not(video_export))]
            video_export: None,
            output: OutputSettings::default(),
            language: crate::i18n::LanguagePreference::System,
            volume: 0.8,
            muted: false,
            volume_leveling: LevelingMode::Off,
            camera: Camera::default().state(),
            object_numbers: true,
            dynamic_footprints: true,
            level_nameplates: false,
            fade_silent_objects: true,
            meter_bank: false,
            room_view: true,
            speakers_on_stage: true,
            room_matrix: RoomMatrixUiState::default(),
            meter_readout: MeterReadout::Fast,
            skins: crate::skin_library::Preferences::default(),
            manual_head: [0.0; 3],
            shortcuts: crate::shortcuts::Shortcuts::default(),
            last_directory: PathBuf::new(),
        }
    }
}
impl AppPreferences {
    pub fn validated(mut self) -> Self {
        #[cfg(video_export)]
        self.video_export.validate();
        self.output = self.output.validated();
        self.volume = if self.volume.is_finite() {
            self.volume.clamp(0.0, 1.0)
        } else {
            0.8
        };
        self.camera = Camera::from_state(self.camera).state();
        for (i, value) in self.manual_head.iter_mut().enumerate() {
            let limit = if i == 1 { 85.0 } else { 180.0 };
            *value = if value.is_finite() {
                value.clamp(-limit, limit)
            } else {
                0.0
            };
        }
        self
    }
    /// Points managed files that settings still place in the previous data
    /// directory at their copies in this one.
    pub fn relocated(mut self, directory: &DataDirectory) -> Self {
        if let Some(legacy) = &directory.legacy {
            for path in
                std::iter::once(&mut self.output.sofa).chain(self.output.headphones.paths_mut())
            {
                migration::relocate(path, legacy, &directory.path);
            }
            let rooms = crate::room_package::storage::DIRECTORY;
            for path in [&mut self.output.room, &mut self.output.room_hrir] {
                migration::relocate(path, &legacy.join(rooms), &directory.path.join(rooms));
            }
        }
        self
    }
}

#[derive(Serialize, Deserialize)]
struct Document {
    version: u32,
    preferences: AppPreferences,
}

pub struct PreferencesStore {
    path: PathBuf,
    writable: bool,
}
impl PreferencesStore {
    pub fn load(
        directory: &Path,
        legacy: AppPreferences,
    ) -> (Self, AppPreferences, Option<String>) {
        let path = directory.join("settings.json");
        let mut store = Self {
            path,
            writable: true,
        };
        if !store.path.exists() {
            let prefs = legacy.validated();
            let warning = store.save(&prefs).err();
            return (store, prefs, warning);
        }
        match read_document(&store.path) {
            Ok(prefs) => (store, prefs, None),
            Err(error) => {
                // A newer application's document is not corruption. Never roll
                // it back to an older backup or rewrite unknown fields.
                if error.starts_with("Unsupported preferences version") {
                    store.writable = false;
                    return (store, legacy.validated(), Some(error));
                }
                if let Ok(prefs) = read_document(&store.path.with_extension("json.bak")) {
                    let suffix = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_nanos();
                    let preserved = store.path.with_extension(format!("json.corrupt-{suffix}"));
                    if let Err(copy_error) = fs::copy(&store.path, &preserved) {
                        store.writable = false;
                        return (
                            store,
                            prefs,
                            Some(format!("{error}; backup loaded read-only: {copy_error}")),
                        );
                    }
                    // Do not rotate the corrupt primary over the good backup.
                    let result = store.write_primary(&prefs);
                    (
                        store,
                        prefs,
                        Some(format!(
                            "{error}; loaded the previous preferences; damaged file preserved.{}",
                            result.err().map_or(String::new(), |e| format!(" {e}"))
                        )),
                    )
                } else {
                    store.writable = false;
                    (
                        store,
                        legacy.validated(),
                        Some(format!(
                            "{error}; original preferences preserved. Saving is disabled until the file is repaired."
                        )),
                    )
                }
            }
        }
    }
    fn write_primary(&self, preferences: &AppPreferences) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(&Document {
            version: VERSION,
            preferences: preferences.clone().validated(),
        })
        .map_err(|e| e.to_string())?;
        atomic_write(&self.path, &bytes)
    }
    pub fn save(&mut self, preferences: &AppPreferences) -> Result<(), String> {
        if !self.writable {
            return Err("Preferences are read-only; the original file has been preserved".into());
        }
        if self.path.exists() {
            // Validate before rotating, so a damaged file cannot replace the backup.
            read_document(&self.path)?;
            let previous = fs::read(&self.path).map_err(|e| e.to_string())?;
            atomic_write(&self.path.with_extension("json.bak"), &previous)?;
        }
        self.write_primary(preferences)
    }
}

/// The first frame already displays labels and accepts keys. Read these
/// fields independently and leave error reporting and recovery to the worker.
pub fn startup_controls(
    directory: &Path,
) -> (crate::i18n::LanguagePreference, crate::shortcuts::Shortcuts) {
    let document = fs::read(directory.join("settings.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .unwrap_or_default();
    let prefs = &document["preferences"];
    (
        crate::i18n::LanguagePreference::deserialize(&prefs["language"]).unwrap_or_default(),
        crate::shortcuts::Shortcuts::deserialize(&prefs["shortcuts"]).unwrap_or_default(),
    )
}

pub(crate) fn read_document(path: &Path) -> Result<AppPreferences, String> {
    let bytes = fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let mut value: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("Invalid preferences: {e}"))?;
    let version = value
        .get("version")
        .and_then(serde_json::Value::as_u64)
        .ok_or("Invalid preferences: missing version")?;
    if !(1..=u64::from(VERSION)).contains(&version) {
        return Err(format!("Unsupported preferences version {version}"));
    }
    if version < 3
        && let Some(mode) = value.pointer_mut("/preferences/volume_leveling")
        && let Some(on) = mode.as_bool()
    {
        *mode = serde_json::Value::from(if on { "wait" } else { "off" });
    }
    let invalid = |error| format!("Invalid preferences: {error}");
    let legacy_headphones = if version == 1 {
        value
            .pointer("/preferences/output")
            .map(crate::backend::HeadphoneCompensation::from_v1)
            .transpose()
            .map_err(invalid)?
    } else {
        None
    };
    let mut document: Document = serde_json::from_value(value).map_err(invalid)?;
    if let Some(headphones) = legacy_headphones {
        document.preferences.output.headphones = headphones;
    }
    Ok(document.preferences.validated())
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or("Missing preferences directory")?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    file.write_all(bytes)
        .and_then(|()| file.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    file.persist(path)
        .map_err(|e| format!("Preferences were not saved: {e}"))?;
    #[cfg(unix)]
    File::open(parent)
        .and_then(|dir| dir.sync_all())
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_stage_settings_keep_their_footprints_and_start_without_nameplates() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        for enabled in [true, false] {
            let old = serde_json::json!({
                "version": 3,
                "preferences": {"object_loudness": enabled, "meter_bank": true}
            });
            fs::write(&file, old.to_string()).unwrap();
            let prefs = read_document(&file).unwrap();
            assert_eq!(prefs.dynamic_footprints, enabled);
            assert!(!prefs.level_nameplates);
            assert!(prefs.meter_bank);
        }
    }

    #[test]
    fn future_version_with_unknown_settings_never_rolls_back_to_an_old_backup() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, prefs, _) = PreferencesStore::load(dir.path(), AppPreferences::default());
        store.save(&prefs).unwrap();
        let future = br#"{"version":4,"preferences":{"output":{"mode":"FutureRenderer"}}}"#;
        std::fs::write(dir.path().join("settings.json"), future).unwrap();
        let (mut store, prefs, warning) =
            PreferencesStore::load(dir.path(), AppPreferences::default());
        assert!(
            warning
                .unwrap()
                .starts_with("Unsupported preferences version")
        );
        assert!(store.save(&prefs).is_err());
        assert_eq!(
            std::fs::read(dir.path().join("settings.json")).unwrap(),
            future
        );
    }
    #[test]
    fn the_language_is_saved_and_read_ahead_of_the_full_load() {
        use crate::i18n::{Language, LanguagePreference};
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(startup_controls(dir.path()).0, LanguagePreference::System);
        let (mut store, mut prefs, _) =
            PreferencesStore::load(dir.path(), AppPreferences::default());
        assert_eq!(prefs.language, LanguagePreference::System);
        prefs.language = LanguagePreference::Fixed(Language::SimplifiedChinese);
        store.save(&prefs).unwrap();
        assert_eq!(startup_controls(dir.path()).0, prefs.language);
        assert_eq!(
            read_document(&dir.path().join("settings.json"))
                .unwrap()
                .language,
            prefs.language
        );
        // Neither an unknown language nor a damaged file is an error here:
        // the full load decides what a damaged file means.
        let file = dir.path().join("settings.json");
        fs::write(
            &file,
            r#"{"version":3,"preferences":{"language":"tlh","muted":true}}"#,
        )
        .unwrap();
        assert_eq!(startup_controls(dir.path()).0, LanguagePreference::System);
        assert!(read_document(&file).unwrap().muted);
        fs::write(&file, b"{").unwrap();
        assert_eq!(startup_controls(dir.path()).0, LanguagePreference::System);
    }

    #[test]
    fn old_leveling_switch_migrates_without_opting_into_fast_start() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        for version in [1, 2] {
            for (enabled, expected) in [(false, LevelingMode::Off), (true, LevelingMode::Wait)] {
                fs::write(&file, serde_json::json!({"version":version,"preferences":{"volume_leveling":enabled}}).to_string()).unwrap();
                assert_eq!(read_document(&file).unwrap().volume_leveling, expected);
            }
        }
    }

    #[test]
    fn legacy_shared_and_separate_profiles_migrate_in_their_known_roles() {
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let migrate = |output: serde_json::Value| {
            fs::write(
                &file,
                json!({"version":1, "preferences":{"output":output}}).to_string(),
            )
            .unwrap();
            read_document(&file).unwrap().output.headphones
        };
        let shared = migrate(json!({"hptf":"both", "hptf_bass_db":2.5}));
        assert_eq!(shared.ears(), ["both"; 2]);
        assert!(shared.pair.left.is_empty());
        assert!((shared.shared.tuning.bass_db - 2.5).abs() < f32::EPSILON);
        let remembered = migrate(json!({"hptf":"both", "hptf_right":"right"}));
        assert_eq!(remembered.ears(), ["both"; 2]);
        assert_eq!(remembered.pair.left, "both");
        assert_eq!(remembered.pair.right, "right");
        let incomplete =
            migrate(json!({"hptf":"left", "hptf_separate_ears":true, "hptf_right":""}));
        assert_eq!(incomplete.ears(), ["left", ""]);
        assert!(!incomplete.ready());
        let split = migrate(
            json!({"hptf":"left", "hptf_right":"right", "hptf_separate_ears":true, "hptf_auto_trim":true}),
        );
        assert_eq!(split.ears(), ["left", "right"]);
        assert!(split.pair.tuning.auto_trim && split.shared.profile.is_empty());
        let (mut store, prefs, warning) =
            PreferencesStore::load(dir.path(), AppPreferences::default());
        assert!(warning.is_none());
        store.save(&prefs).unwrap();
        assert_eq!(read_document(&file).unwrap(), prefs);
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        assert_eq!(saved["version"], VERSION);
    }

    #[test]
    fn migration_backup_and_corruption_recovery_preserve_original() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = AppPreferences {
            volume: 0.37,
            ..Default::default()
        };
        let (mut store, loaded, warning) = PreferencesStore::load(dir.path(), legacy);
        assert!(warning.is_none());
        assert!((loaded.volume - 0.37).abs() < f32::EPSILON);
        store
            .save(&AppPreferences {
                volume: 0.6,
                ..loaded
            })
            .unwrap();
        fs::write(dir.path().join("settings.json"), b"interrupted").unwrap();
        let (_, recovered, warning) = PreferencesStore::load(dir.path(), AppPreferences::default());
        assert!((recovered.volume - 0.37).abs() < f32::EPSILON);
        assert!(warning.is_some());
        assert!(
            fs::read_dir(dir.path()).unwrap().any(|p| p
                .unwrap()
                .file_name()
                .to_string_lossy()
                .contains("corrupt"))
        );
    }
    #[test]
    fn invalid_preferences_without_backup_are_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, b"bad").unwrap();
        let (mut store, prefs, warning) =
            PreferencesStore::load(dir.path(), AppPreferences::default());
        assert!(warning.is_some());
        assert!(store.save(&prefs).is_err());
        assert_eq!(fs::read(path).unwrap(), b"bad");
    }
    #[test]
    fn settings_written_under_the_old_id_find_their_managed_copies() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("old");
        let current = dir.path().join("new");
        let directory = DataDirectory::open(current.clone(), Some(legacy.clone())).unwrap();
        let external = dir.path().join("Downloads").join("headphones.txt");
        let mut prefs = AppPreferences::default();
        prefs.output.sofa = legacy
            .join("sofa")
            .join("personal.sofa")
            .to_string_lossy()
            .into_owned();
        prefs.output.headphones.shared.profile = external.to_string_lossy().into_owned();
        let room = Path::new("rooms").join("studio").join("room.json");
        let distance = Path::new("rooms").join("bank").join("distance_index.json");
        prefs.output.room = legacy.join(&room).to_string_lossy().into_owned();
        prefs.output.room_hrir = legacy.join(&distance).to_string_lossy().into_owned();
        prefs.output.headphones.pair.right =
            legacy.join("hptf/right.txt").to_string_lossy().into_owned();
        prefs.output.headphones.pair.left =
            legacy.join("hptf/left.txt").to_string_lossy().into_owned();
        let prefs = prefs.relocated(&directory);
        assert_eq!(Path::new(&prefs.output.room), current.join(&room));
        assert_eq!(Path::new(&prefs.output.room_hrir), current.join(&distance));
        let mut external_room = prefs.clone();
        let original = dir.path().join("Downloads").join("room.json");
        external_room.output.room = original.to_string_lossy().into_owned();
        assert_eq!(
            Path::new(&external_room.relocated(&directory).output.room),
            original
        );
        assert_eq!(
            Path::new(&prefs.output.headphones.pair.right),
            current.join("hptf").join("right.txt")
        );
        assert_eq!(
            Path::new(&prefs.output.sofa),
            current.join("sofa").join("personal.sofa")
        );
        assert_eq!(Path::new(&prefs.output.headphones.shared.profile), external);
        assert_eq!(
            Path::new(&prefs.output.headphones.pair.left),
            current.join("hptf/left.txt")
        );
    }
    #[test]
    fn second_instance_cannot_acquire_same_directory() {
        let dir = tempfile::tempdir().unwrap();
        let first = DataDirectory::at(dir.path().into()).unwrap();
        assert!(DataDirectory::at(dir.path().into()).is_err());
        drop(first);
        assert!(DataDirectory::at(dir.path().into()).is_ok());
    }
}
