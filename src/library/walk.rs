//! Candidate files under a library folder.
//!
//! The walk follows no symbolic links (as `file_catalog::scan`) and skips
//! macOS package directories met on the way: a `.logicx` project or a
//! `.bundle` of samples shows as one file in Finder and is not where anyone
//! keeps music. A folder the user chose as the root itself is walked even
//! if it is a package. Candidates are picked by extension only; what a file
//! actually holds is decided by content later.
//!
//! The package list is ported from Shannon Player's `core/src/scan.rs`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::model::SUPPORTED_EXTENSIONS;

/// Directory extensions treated as packages on every platform: a project
/// copied from a Mac to Windows is still not a music folder. Only directory
/// forms belong here; single-file formats such as `.dmg` never match.
const PACKAGE_DIR_EXTS: &[&str] = &[
    // Bundles and applications.
    "app",
    "bundle",
    "framework",
    "plugin",
    "kext",
    "component",
    "pkg",
    "mpkg",
    "rtfd",
    "sparsebundle",
    // Audio plug-ins (an AU is a `.component`, above).
    "vst",
    "vst3",
    "aax",
    // DAW projects.
    "logicx",
    "logic",
    "band",
    // Media libraries hold databases, not audio.
    "musiclibrary",
    "photoslibrary",
    "tvlibrary",
    "aplibrary",
    "photolibrary",
    "imovielibrary",
    "theater",
];

fn has_extension(path: &Path, list: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| list.iter().any(|known| known.eq_ignore_ascii_case(e)))
}

/// Every candidate under `root`, in a stable order. `None` when cancelled.
/// A directory that cannot be read is skipped, not an error: one locked
/// folder must not hide the rest of the library.
pub fn candidates(root: &Path, cancelled: &AtomicBool) -> Option<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        if cancelled.load(Ordering::Acquire) {
            return None;
        }
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if !has_extension(&path, PACKAGE_DIR_EXTS) {
                    pending.push(path);
                }
            } else if kind.is_file() && has_extension(&path, &SUPPORTED_EXTENSIONS) {
                found.push(path);
            }
        }
    }
    found.sort();
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_symlinks_and_other_files_are_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Music");
        for folder in [
            "Album",
            "Album/Disc 2",
            "Project.logicx/Media",
            "Kit.BUNDLE",
        ] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        for file in [
            "Album/01.m4a",
            "Album/Disc 2/02.EC3",
            "Album/cover.jpg",
            "Album/notes.txt",
            "Project.logicx/Media/bounce.m4a",
            "Kit.BUNDLE/loop.caf",
            "loose.ac4",
        ] {
            fs::write(root.join(file), b"x").unwrap();
        }
        #[cfg(unix)]
        {
            let outside = dir.path().join("Outside");
            fs::create_dir(&outside).unwrap();
            fs::write(outside.join("elsewhere.m4a"), b"x").unwrap();
            std::os::unix::fs::symlink(&outside, root.join("Linked")).unwrap();
            std::os::unix::fs::symlink(outside.join("elsewhere.m4a"), root.join("link.m4a"))
                .unwrap();
        }
        let found = candidates(&root, &AtomicBool::new(false)).unwrap();
        let names: Vec<_> = found
            .iter()
            .map(|p| {
                p.strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert_eq!(names, ["Album/01.m4a", "Album/Disc 2/02.EC3", "loose.ac4"]);
    }

    #[test]
    fn a_package_chosen_as_the_root_is_walked() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Samples.bundle");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("a.caf"), b"x").unwrap();
        assert_eq!(candidates(&root, &AtomicBool::new(false)).unwrap().len(), 1);
        assert!(candidates(&root, &AtomicBool::new(true)).is_none());
    }
}
