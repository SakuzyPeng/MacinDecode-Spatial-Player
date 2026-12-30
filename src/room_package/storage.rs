//! Import the files the renderer resolves relative to a room or HRIR manifest.
//! Copy only the resources the selected package references.
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{MAX_MANIFEST_BYTES, RoomGeometry, manifest_text};
use crate::file_catalog::{check, copy_hash};

pub const DIRECTORY: &str = "rooms";
const MANIFEST: &str = "room.json";
const DISTANCE_INDEX: &str = "distance_index.json";
/// Core's upper bound for a room array or one indexed SOFA layer.
const MAX_ASSET_BYTES: u64 = 256 << 20;
/// A collection can occupy a single SOFA file. Core checks the individual layers.
const MAX_COLLECTION_BYTES: u64 = 1 << 30;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(PartialEq, Eq)]
struct Resource {
    source: PathBuf,
    bytes: u64,
    sha256: String,
}

impl Resource {
    fn copy_verified(
        &self,
        path: &Path,
        output: &mut impl Write,
        cancelled: &AtomicBool,
    ) -> Result<()> {
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_file() || metadata.len() != self.bytes {
            return Err(format!("Invalid room resource size or type: {}", path.display()).into());
        }
        let mut input = File::open(path)?.take(self.bytes + 1);
        if copy_hash(&mut input, output, cancelled)? != self.sha256 {
            return Err(format!("Room resource SHA-256 mismatch: {}", path.display()).into());
        }
        Ok(())
    }
}

#[derive(Default)]
struct Package {
    files: BTreeMap<PathBuf, Resource>,
    // Adding a default HRIR or a collection review changes how Core loads the room.
    absent: Vec<PathBuf>,
}

fn relative_path(value: &Value) -> Result<&Path> {
    let name = value.as_str().ok_or("Missing room resource file name")?;
    if name.contains(['\\', ':', '\0'])
        || name.split('/').any(|part| {
            matches!(part, "" | "." | "..") || (cfg!(windows) && part.ends_with(['.', ' ']))
        })
    {
        return Err(format!("Invalid room resource path: {name}").into());
    }
    Ok(Path::new(name))
}

/// Reject links in intermediate directories as well as in the resource itself.
fn resource_path(root: &Path, relative: &Path) -> io::Result<PathBuf> {
    let mut path = root.to_path_buf();
    for part in relative {
        path.push(part);
        if fs::symlink_metadata(&path)?.is_symlink() {
            return Err(io::Error::other(format!(
                "{} is a symbolic link",
                path.display()
            )));
        }
    }
    Ok(path)
}

fn is_sofa(path: &Path) -> Result<bool> {
    if !fs::metadata(path)?.is_file() {
        return Err(format!("Invalid HRIR file: {}", path.display()).into());
    }
    Ok(BufReader::new(File::open(path)?)
        .fill_buf()?
        .starts_with(b"\x89HDF\r\n\x1a\n"))
}

fn collection_review(manifest: &Value) -> Option<&'static str> {
    match manifest["schema"].as_str() {
        Some("mradm.hrtf-collection") => Some("provenance/source_nearfield_quality_report.json"),
        Some("mradm.sofa-bank") => Some("quality_report.json"),
        _ => None,
    }
}

impl Package {
    fn insert(&mut self, relative: &Path, resource: Resource) -> Result<()> {
        if let Some(previous) = self.files.insert(relative.to_owned(), resource)
            && previous != self.files[relative]
        {
            return Err(format!("Conflicting room resources at {}", relative.display()).into());
        }
        Ok(())
    }

    fn asset(&mut self, root: &Path, base: &Path, value: &Value, key: &str) -> Result<u64> {
        let relative = base.join(relative_path(&value[key])?);
        let source = resource_path(root, &relative)
            .map_err(|e| format!("Cannot read {}: {e}", root.join(&relative).display()))?;
        let bytes = value["bytes"]
            .as_u64()
            .filter(|n| (1..=MAX_ASSET_BYTES).contains(n))
            .ok_or("Invalid room resource size")?;
        let hash = value["sha256"]
            .as_str()
            .ok_or("Missing room resource SHA-256")?;
        self.insert(
            &relative,
            Resource {
                source,
                bytes,
                sha256: hash.to_ascii_lowercase(),
            },
        )?;
        Ok(bytes)
    }

    fn assets(&mut self, root: &Path, base: &Path, manifest: &Value) -> Result<()> {
        for value in manifest["assets"]
            .as_object()
            .ok_or("Missing package assets")?
            .values()
        {
            self.asset(root, base, value, "file")?;
        }
        Ok(())
    }

    fn optional_path(&mut self, root: &Path, relative: &Path) -> Result<Option<PathBuf>> {
        match resource_path(root, relative) {
            Ok(path) => Ok(Some(path)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.absent.push(relative.to_owned());
                Ok(None)
            }
            Err(e) => Err(e.into()),
        }
    }

    fn text(&mut self, relative: &Path, source: PathBuf, text: &str) -> Result<()> {
        self.insert(
            relative,
            Resource {
                source,
                bytes: text.len() as u64,
                sha256: format!("{:x}", Sha256::digest(text.as_bytes())),
            },
        )
    }

    fn unpinned(
        &mut self,
        relative: &Path,
        source: PathBuf,
        maximum: u64,
        cancelled: &AtomicBool,
    ) -> Result<()> {
        let metadata = fs::symlink_metadata(&source)?;
        let bytes = metadata.len();
        if !metadata.is_file() || bytes > maximum {
            return Err(format!("Invalid HRIR resource size or type: {}", source.display()).into());
        }
        let mut input = File::open(&source)?.take(bytes + 1);
        let sha256 = copy_hash(&mut input, &mut io::sink(), cancelled)?;
        self.insert(
            relative,
            Resource {
                source,
                bytes,
                sha256,
            },
        )
    }

    fn default_hrir(&mut self, root: &Path, name: &Path, cancelled: &AtomicBool) -> Result<()> {
        let Some(path) = self.optional_path(root, name)? else {
            // Room-only packages can be used with a separately selected HRIR.
            return Ok(());
        };
        let relative = if path.is_dir() {
            name.join(DISTANCE_INDEX)
        } else {
            name.to_owned()
        };
        let source = resource_path(root, &relative)?;
        if is_sofa(&source)? {
            return self.unpinned(&relative, source, MAX_COLLECTION_BYTES, cancelled);
        }
        let text = manifest_text(&source)?;
        self.text(&relative, source, &text)?;
        let hrir: Value = serde_json::from_str(&text)?;
        let base = relative.parent().unwrap_or(Path::new(""));
        if hrir["schema"] == "mradm.hrir" {
            return self.assets(root, base, &hrir);
        }
        let review = collection_review(&hrir).ok_or("Unrecognised default HRIR package")?;
        self.distance_collection(root, base, &hrir, review, cancelled)
    }

    fn distance_collection(
        &mut self,
        root: &Path,
        base: &Path,
        manifest: &Value,
        review: &str,
        cancelled: &AtomicBool,
    ) -> Result<()> {
        let layers = manifest["layers"]
            .as_array()
            .filter(|layers| (2..=64).contains(&layers.len()))
            .ok_or("An HRIR distance collection must contain 2–64 layers")?;
        let mut bytes = 0;
        for layer in layers {
            bytes += self.asset(root, base, &layer["files"]["HRIR_DFEQ100"], "path")?;
            if bytes > MAX_COLLECTION_BYTES {
                return Err("HRIR distance layers exceed the 1 GiB collection limit".into());
            }
        }
        let review = base.join(review);
        if let Some(source) = self.optional_path(root, &review)? {
            self.unpinned(&review, source, MAX_MANIFEST_BYTES, cancelled)?;
        }
        Ok(())
    }

    fn matches(&self, directory: &Path, cancelled: &AtomicBool) -> bool {
        fs::symlink_metadata(directory).is_ok_and(|m| m.is_dir())
            && self.absent.iter().all(|name| {
                resource_path(directory, name).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
            })
            && self.files.iter().all(|(name, resource)| {
                resource_path(directory, name).is_ok_and(|path| {
                    resource
                        .copy_verified(&path, &mut io::sink(), cancelled)
                        .is_ok()
                })
            })
    }

    fn verify_sources(&self, cancelled: &AtomicBool) -> Result<()> {
        for resource in self.files.values() {
            resource.copy_verified(&resource.source, &mut io::sink(), cancelled)?;
        }
        Ok(())
    }

    fn write(&self, directory: &Path, cancelled: &AtomicBool) -> Result<()> {
        for (name, resource) in &self.files {
            check(cancelled)?;
            let path = directory.join(name);
            fs::create_dir_all(path.parent().ok_or("Missing room directory")?)?;
            let mut file = File::create_new(&path)?;
            resource.copy_verified(&resource.source, &mut file, cancelled)?;
            file.sync_all()?;
        }
        Ok(())
    }

    fn publish(
        &self,
        root: &Path,
        source: &Path,
        manifest: &str,
        name: &str,
        cancelled: &AtomicBool,
        validate: impl Fn(&Path) -> std::result::Result<(), String>,
    ) -> Result<PathBuf> {
        let root = std::path::absolute(root)?;
        let parent = source.parent().ok_or("Missing package directory")?;
        // Accept an intact managed package under a folder the user has renamed.
        let canonical_root = fs::canonicalize(&root)?;
        if source.file_name().is_some_and(|file| file == manifest)
            && parent
                .parent()
                .is_some_and(|p| fs::canonicalize(p).is_ok_and(|p| p == canonical_root))
            && self.matches(parent, cancelled)
        {
            validate(source)?;
            return Ok(std::path::absolute(source)?);
        }
        let slug: String = name
            .chars()
            .take(48)
            .map(|c| {
                if c.is_alphanumeric() || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let checksum = &self.files[Path::new(manifest)].sha256;
        let stem = format!("{}-{}", slug.trim_matches('-'), &checksum[..12]);
        for index in 1_u32.. {
            check(cancelled)?;
            let destination = if index == 1 {
                root.join(&stem)
            } else {
                root.join(format!("{stem}-{index}"))
            };
            match fs::symlink_metadata(&destination) {
                Ok(_) if self.matches(&destination, cancelled) => {
                    self.verify_sources(cancelled)?;
                    validate(&destination.join(manifest))?;
                    return Ok(destination.join(manifest));
                }
                Ok(_) => continue,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
            let stage = tempfile::Builder::new()
                .prefix(".room-import-")
                .tempdir_in(&root)?;
            self.write(stage.path(), cancelled)?;
            check(cancelled)?;
            validate(&stage.path().join(manifest))?;
            check(cancelled)?;
            match fs::rename(stage.path(), &destination) {
                Ok(()) => return Ok(destination.join(manifest)),
                // Another import may have published the package since the lookup.
                Err(_) if self.matches(&destination, cancelled) => {
                    return Ok(destination.join(manifest));
                }
                Err(e) if fs::symlink_metadata(&destination).is_err() => return Err(e.into()),
                Err(_) => {}
            }
        }
        Err("Too many packages with the same name".into())
    }
}

pub fn import(root: &Path, source: &Path, cancelled: &AtomicBool) -> Result<PathBuf> {
    if !fs::symlink_metadata(root)?.is_dir() || !fs::symlink_metadata(source)?.is_file() {
        return Err("Select a regular room manifest and directory".into());
    }
    let parent = source.parent().ok_or("Missing room package directory")?;
    let text = manifest_text(source)?;
    let geometry = RoomGeometry::parse(&text)?;
    let manifest: Value = serde_json::from_str(&text)?;
    let mut package = Package::default();
    package.text(Path::new(MANIFEST), source.to_owned(), &text)?;
    package.assets(parent, Path::new(""), &manifest)?;
    let calibration = &manifest["speaker_calibration"];
    if let Some(fir) = calibration.get("lfe_fir") {
        package.asset(parent, Path::new(""), fir, "file")?;
    }
    if let Some(spatial_lfe) = calibration.get("spatial_lfe") {
        for channel in ["LFE1", "LFE2"] {
            package.asset(parent, Path::new(""), &spatial_lfe[channel]["fir"], "file")?;
        }
    }
    package.default_hrir(parent, relative_path(&manifest["default_hrir"])?, cancelled)?;
    package.publish(root, source, MANIFEST, &geometry.id, cancelled, |_| Ok(()))
}

/// Returns the managed index for a multi-file collection. Standalone SOFA
/// files and prepared HRIRs are read from their original paths.
pub fn import_hrir(
    root: &Path,
    source: &Path,
    cancelled: &AtomicBool,
    validate: impl Fn(&Path) -> std::result::Result<(), String>,
) -> Result<Option<PathBuf>> {
    check(cancelled)?;
    let metadata = fs::symlink_metadata(source)?;
    if !metadata.is_file() || metadata.len() > MAX_COLLECTION_BYTES {
        return Err("Select a regular HRIR file of at most 1 GiB".into());
    }
    if is_sofa(source)? {
        validate(source)?;
        return Ok(None);
    }
    if metadata.len() > MAX_MANIFEST_BYTES {
        return Err("HRIR manifest exceeds 1 MiB".into());
    }
    let text = manifest_text(source)?;
    let manifest: Value = serde_json::from_str(&text)?;
    if manifest["schema"] == "mradm.hrir" {
        validate(source)?;
        return Ok(None);
    }
    let review = collection_review(&manifest).ok_or("Unrecognised HRIR manifest schema")?;
    if !fs::symlink_metadata(root)?.is_dir() {
        return Err("Invalid HRIR import directory".into());
    }
    let parent = source.parent().ok_or("Missing HRIR collection directory")?;
    let name = parent
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("HRIR");
    let mut package = Package::default();
    package.text(Path::new(DISTANCE_INDEX), source.to_owned(), &text)?;
    package.distance_collection(parent, Path::new(""), &manifest, review, cancelled)?;
    package
        .publish(root, source, DISTANCE_INDEX, name, cancelled, validate)
        .map(Some)
}

#[cfg(test)]
mod tests;
