//! Playback-only room variants for per-wall reflection gain and silent late fields.
use std::ffi::CString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use mradm_dsp::room::{loading::bounded_read, resources::RoomProfile};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub(super) struct PlaybackManifest {
    pub path: PathBuf,
    // The native load owns the arrays before this directory is dropped on the loader thread.
    _directory: Option<TempDir>,
    /// A custom room's default HRIR resolves at its original location.
    pub source_hrir: Option<CString>,
}

pub(super) fn playback_manifest(
    path: &str,
    early_db: Option<i32>,
    mute_late: bool,
) -> Result<PlaybackManifest> {
    let builtin = path
        .is_empty()
        .then(super::builtin_room::stage)
        .transpose()?;
    let source = match &builtin {
        Some(dir) => dir.path().join("room.json"),
        None => std::path::absolute(path)?,
    };
    if early_db == Some(0) && !mute_late {
        return Ok(PlaybackManifest {
            path: source,
            _directory: builtin,
            source_hrir: None,
        });
    }
    let root = source.parent().ok_or("Missing room directory")?;
    let external = builtin.is_none();
    let dir = match builtin {
        Some(dir) => dir,
        None => tempfile::Builder::new()
            .prefix("macindecode-room-")
            .tempdir()?,
    };
    let bytes = bounded_read(&source, None, 1 << 20)?;
    // Core selects and authenticates the original arrays, including speaker calibration.
    // Reuse them by hard link, or copy the bounded bytes for a room on another volume.
    let profile = RoomProfile::parse(&bytes, |name, size| {
        let original = root.join(name);
        let bytes = bounded_read(&original, Some(size), size)?;
        if external {
            let target = dir.path().join(name);
            stage_array(&original, &target, &bytes)
                .map_err(|_| mradm_dsp::Error::Io("Cannot stage a room component"))?;
        }
        Ok(bytes)
    })?;
    let mut manifest: Value = serde_json::from_slice(&bytes)?;
    if early_db != Some(0) {
        let energy = early_db.map_or(0., |db| 10f64.powf(f64::from(db) / 10.));
        if profile.surfaces.is_some() {
            for material in manifest["surface_model"]["materials"]
                .as_array_mut()
                .ok_or("Missing room materials")?
            {
                adjust_absorption(&mut material["absorption"], energy)?;
            }
        } else {
            for wall in manifest["absorption"]
                .as_array_mut()
                .ok_or("Missing wall absorption")?
            {
                adjust_absorption(wall, energy)?;
            }
        }
        if !profile.early_scatter.is_empty() {
            adjust_scatter(
                dir.path(),
                &mut manifest["assets"]["early_scatter"],
                &profile.early_scatter,
                energy.sqrt(),
            )?;
        }
    }
    if mute_late {
        manifest["late_energy"] = Value::from(0.0);
    }
    let source_hrir = if external {
        let hrir = root.join(profile.default_hrir);
        Some(CString::new(
            hrir.to_str().ok_or("Room HRIR requires a Unicode path")?,
        )?)
    } else {
        None
    };
    let (name, file) = private_file(dir.path(), "playback-room.json")?;
    serde_json::to_writer(file, &manifest)?;
    Ok(PlaybackManifest {
        path: dir.path().join(name),
        _directory: Some(dir),
        source_hrir,
    })
}

fn stage_array(source: &Path, target: &Path, bytes: &[u8]) -> io::Result<()> {
    // This directory is private. Multiple descriptors can reference one file.
    if !target.try_exists()? && fs::hard_link(source, target).is_err() {
        File::create_new(target)?.write_all(bytes)?;
    }
    Ok(())
}

/// Derived files must never overwrite a linked source. A deterministic name
/// also gives repeat preparations of the same tuning the same room identity.
fn private_file(dir: &Path, base: &str) -> io::Result<(String, File)> {
    let mut name = base.to_owned();
    loop {
        match File::create_new(dir.join(&name)) {
            Ok(file) => return Ok((name, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => name.insert(0, '_'),
            Err(error) => return Err(error),
        }
    }
}

fn adjust_absorption(bands: &mut Value, energy: f64) -> Result<()> {
    for band in bands
        .as_array_mut()
        .ok_or("Missing room absorption bands")?
    {
        let absorption = band.as_f64().ok_or("Invalid room absorption")?;
        *band = Value::from((1. - (1. - absorption) * energy).clamp(0., 1.));
    }
    Ok(())
}

fn adjust_scatter(dir: &Path, asset: &mut Value, samples: &[f32], amplitude: f64) -> Result<()> {
    let (name, mut file) = private_file(dir, "playback-early-scatter.f32")?;
    let mut hash = Sha256::new();
    let mut bytes = Vec::with_capacity(4096 * 4);
    for chunk in samples.chunks(4096) {
        bytes.clear();
        for &sample in chunk {
            #[allow(
                clippy::cast_possible_truncation,
                reason = "the room asset stores f32 PCM"
            )]
            let scaled = if amplitude == 0. {
                0.0_f32
            } else {
                (f64::from(sample) * amplitude) as f32
            };
            if !scaled.is_finite() {
                return Err("Early scatter gain exceeds the FIR sample range".into());
            }
            bytes.extend_from_slice(&scaled.to_le_bytes());
        }
        file.write_all(&bytes)?;
        hash.update(&bytes);
    }
    asset["file"] = Value::from(name);
    asset["sha256"] = Value::from(format!("{:x}", hash.finalize()));
    Ok(())
}
