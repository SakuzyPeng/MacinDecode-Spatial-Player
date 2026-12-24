//! Derived inventory of a managed folder; no renderer or database connection
//! enters this worker. One folder per [`Kind`]: the rules differ only in what a
//! file is called and which extension counts, so scanning, hashing, atomic
//! import and the missing/unreadable states are shared rather than copied.
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread::JoinHandle;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// One managed folder's rules.
///
/// `slug` names the derived things so they cannot drift apart: the worker thread
/// is `<slug>-catalog`, a staged import is `.<slug>-import-`, and the versioned
/// index in the library's `metadata` table is `<slug>-index-v1`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Kind {
    pub slug: &'static str,
    /// Matched case-insensitively.
    pub extension: &'static str,
    /// What one file is called, in the messages a user reads.
    pub noun: &'static str,
}
pub const SOFA: Kind = Kind {
    slug: "sofa",
    extension: "sofa",
    noun: "SOFA",
};
pub const HPTF: Kind = Kind {
    slug: "hptf",
    extension: "txt",
    noun: "AutoEq profile",
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    #[serde(with = "crate::playlist::native_path")]
    pub path: PathBuf,
    pub sha256: Option<String>,
    pub status: String,
}
impl Entry {
    pub fn is_missing(&self) -> bool {
        self.status == "missing"
    }

    pub fn selectable(&self) -> bool {
        self.status == "unverified"
    }

    /// Whether a filter leaves the file in. `term` is lowercase.
    pub fn matches(&self, term: &str) -> bool {
        let name = || self.path.display().to_string().to_lowercase();
        term.is_empty() || name().contains(term)
    }

    /// What a row says about the file; the page words it. `status` itself is
    /// a stored code, saved in the library's index, so it stays as it is.
    pub fn display_status(&self, active: bool) -> FileStatus<'_> {
        if self.selectable() {
            if active {
                FileStatus::InUse
            } else {
                FileStatus::Available
            }
        } else if self.is_missing() {
            FileStatus::Missing
        } else if self.status == "unreadable" {
            FileStatus::Unreadable
        } else {
            FileStatus::Other(&self.status)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStatus<'a> {
    InUse,
    Available,
    Missing,
    Unreadable,
    /// A code this build does not know, shown as stored.
    Other(&'a str),
}

/// What the catalog reports about itself. The page words it when it draws, so
/// it follows the interface language; an error is the worker's English text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Notice {
    #[default]
    None,
    Count(usize),
    Scanning,
    Error(String),
}

struct CatalogWorker {
    handle: JoinHandle<()>,
    importing: bool,
}

pub struct Catalog {
    pub kind: Kind,
    pub root: PathBuf,
    pub files: Vec<Entry>,
    pub notice: Notice,
    pub started: bool,
    worker: Option<CatalogWorker>,
    receiver: mpsc::Receiver<Result<(Vec<Entry>, Vec<PathBuf>)>>,
    sender: mpsc::Sender<Result<(Vec<Entry>, Vec<PathBuf>)>>,
    cancelled: Arc<AtomicBool>,
}
impl Catalog {
    pub fn new(kind: Kind, root: PathBuf) -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            kind,
            root,
            files: Vec::new(),
            notice: Notice::None,
            started: false,
            worker: None,
            receiver,
            sender,
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }
    pub fn busy(&self) -> bool {
        self.worker.is_some()
    }
    /// An import selects its result on completion. A rescan only updates the index.
    pub fn importing(&self) -> bool {
        self.worker.as_ref().is_some_and(|worker| worker.importing)
    }

    /// Forget a missing relative path, or all missing entries when no path is given.
    pub fn forget_missing(&mut self, path: Option<&Path>) -> bool {
        if self.busy() {
            return false; // The scan owns a snapshot of the previous index.
        }
        let before = self.files.len();
        self.files
            .retain(|entry| !entry.is_missing() || path.is_some_and(|path| path != entry.path));
        if self.files.len() == before {
            return false;
        }
        self.update_count();
        true
    }

    fn update_count(&mut self) {
        self.notice = Notice::Count(self.files.len());
    }

    /// Rescan the folder, importing `imports` into it first, in order. The
    /// imported copies come back from [`Self::poll`] in the same order.
    pub fn refresh(&mut self, imports: Vec<PathBuf>, context: &eframe::egui::Context) {
        if self.busy() {
            return;
        }
        self.started = true;
        self.notice = Notice::Scanning;
        let (kind, root, previous, sender, cancelled, context) = (
            self.kind,
            self.root.clone(),
            self.files.clone(),
            self.sender.clone(),
            self.cancelled.clone(),
            context.clone(),
        );
        let importing = !imports.is_empty();
        match std::thread::Builder::new()
            .name(format!("{}-catalog", kind.slug))
            .spawn(move || {
                let result = import_and_scan(kind, &root, previous, &imports, &cancelled);
                let _ = sender.send(result);
                context.request_repaint();
            }) {
            Ok(handle) => self.worker = Some(CatalogWorker { handle, importing }),
            Err(error) => self.notice = Notice::Error(error.to_string()),
        }
    }
    pub fn poll(&mut self) -> Option<(Vec<Entry>, Vec<PathBuf>)> {
        let result = self.receiver.try_recv().ok()?;
        if let Some(worker) = self.worker.take() {
            let _ = worker.handle.join();
        }
        match result {
            Ok((entries, imported)) => {
                self.files.clone_from(&entries);
                self.update_count();
                Some((entries, imported))
            }
            Err(error) => {
                self.notice = Notice::Error(error.to_string());
                None
            }
        }
    }
    pub fn shutdown(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.handle.join();
        }
    }
}
impl Drop for Catalog {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub(crate) fn check(cancelled: &AtomicBool) -> Result<()> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("Managed folder operation cancelled".into());
    }
    Ok(())
}
pub(crate) fn copy_hash(
    input: &mut impl Read,
    output: &mut impl Write,
    cancelled: &AtomicBool,
) -> Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        check(cancelled)?;
        let size = input.read(&mut buffer)?;
        if size == 0 {
            break;
        }
        output.write_all(&buffer[..size])?;
        hash.update(&buffer[..size]);
    }
    Ok(format!("{:x}", hash.finalize()))
}
fn fingerprint(path: &Path, cancelled: &AtomicBool) -> Result<String> {
    copy_hash(&mut File::open(path)?, &mut std::io::sink(), cancelled)
}

fn import_and_scan(
    kind: Kind,
    root: &Path,
    previous: Vec<Entry>,
    sources: &[PathBuf],
    cancelled: &AtomicBool,
) -> Result<(Vec<Entry>, Vec<PathBuf>)> {
    let mut imported = Vec::with_capacity(sources.len());
    let result = (|| {
        for source in sources {
            imported.push(import_file(kind, root, source, cancelled)?);
        }
        scan(kind, root, previous, cancelled)
    })();
    match result {
        Ok(entries) => Ok((
            entries,
            imported.into_iter().map(|file| file.path).collect(),
        )),
        Err(mut error) => {
            for file in imported.into_iter().rev() {
                if let Some(sha256) = file.created_sha256
                    && let Err(rollback) = remove_imported_file(&file.path, &sha256)
                {
                    error = format!(
                        "{error}. Could not roll back {}: {rollback}",
                        file.path.display()
                    )
                    .into();
                }
            }
            Err(error)
        }
    }
}

fn remove_imported_file(path: &Path, sha256: &str) -> Result<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    // Cleanup also runs after cancellation. Leave edits made by another
    // program in place and report them with the original import error.
    if !metadata.is_file() || fingerprint(path, &AtomicBool::new(false))? != sha256 {
        return Err("The file changed after import".into());
    }
    fs::remove_file(path)?;
    Ok(())
}

fn scan(kind: Kind, root: &Path, old: Vec<Entry>, cancelled: &AtomicBool) -> Result<Vec<Entry>> {
    if !fs::symlink_metadata(root)?.is_dir() {
        return Err(format!(
            "The {} folder must be a directory, not a symlink",
            kind.noun
        )
        .into());
    }
    let mut files: BTreeMap<_, _> = old
        .into_iter()
        .map(|mut entry| {
            entry.status = "missing".into();
            (entry.path.clone(), entry)
        })
        .collect();
    let mut directories = vec![root.to_path_buf()];
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(directory)? {
            check(cancelled)?;
            let entry = entry?;
            let file_type = entry.file_type()?;
            if file_type.is_dir() {
                directories.push(entry.path());
            }
            if !file_type.is_file()
                || !entry
                    .path()
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(kind.extension))
            {
                continue;
            }
            let relative = entry.path().strip_prefix(root)?.to_path_buf();
            let hash = fingerprint(&entry.path(), cancelled).ok();
            let status = if hash.is_some() {
                "unverified"
            } else {
                "unreadable"
            };
            files.insert(
                relative.clone(),
                Entry {
                    path: relative,
                    sha256: hash,
                    status: status.into(),
                },
            );
        }
    }
    check(cancelled)?;
    Ok(files.into_values().collect())
}
struct ImportedFile {
    path: PathBuf,
    /// Present only when this import created the destination.
    created_sha256: Option<String>,
}

fn import_file(
    kind: Kind,
    root: &Path,
    source: &Path,
    cancelled: &AtomicBool,
) -> Result<ImportedFile> {
    if !fs::symlink_metadata(root)?.is_dir() || !fs::symlink_metadata(source)?.is_file() {
        return Err(format!("Select a regular {} file and directory", kind.noun).into());
    }
    let name = source.file_name().ok_or("Missing file name")?;
    if !source
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(kind.extension))
    {
        return Err(format!("Select a .{} file", kind.extension).into());
    }
    let mut staged = tempfile::Builder::new()
        .prefix(format!(".{}-import-", kind.slug).as_str())
        .suffix(".tmp")
        .tempfile_in(root)?;
    let hash = copy_hash(&mut File::open(source)?, &mut staged, cancelled)?;
    staged.as_file().sync_all()?;
    let mut target = root.join(name);
    for index in 0_u32.. {
        check(cancelled)?;
        if let Ok(metadata) = fs::symlink_metadata(&target) {
            if metadata.is_file()
                && fingerprint(&target, cancelled).is_ok_and(|existing| existing == hash)
            {
                return Ok(ImportedFile {
                    path: target,
                    created_sha256: None,
                });
            }
        } else {
            match staged.persist_noclobber(&target) {
                Ok(_) => {
                    return Ok(ImportedFile {
                        path: target,
                        created_sha256: Some(hash),
                    });
                }
                Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                    staged = error.file;
                }
                Err(error) => return Err(error.error.into()),
            }
        }
        let mut next = source.file_stem().unwrap_or(name).to_os_string();
        next.push(format!("-{}-{index}.{}", &hash[..12], kind.extension));
        target = root.join(next);
    }
    Err("Too many file name collisions".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_preserves_conflicts_and_index_marks_missing() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("SOFA 文件");
        fs::create_dir(&root).unwrap();
        let source = directory.path().join("个人.sofa");
        fs::write(&source, b"first").unwrap();
        let cancelled = AtomicBool::new(false);
        let first = import_file(SOFA, &root, &source, &cancelled).unwrap().path;
        assert_eq!(
            first,
            import_file(SOFA, &root, &source, &cancelled).unwrap().path
        );
        fs::write(&source, b"second").unwrap();
        assert_ne!(
            first,
            import_file(SOFA, &root, &source, &cancelled).unwrap().path
        );
        assert_eq!(fs::read(&first).unwrap(), b"first");
        let files = scan(SOFA, &root, Vec::new(), &cancelled).unwrap();
        assert_eq!(files.len(), 2);
        for file in &files {
            assert!(file.selectable());
            assert_eq!(file.display_status(false), FileStatus::Available);
            assert_eq!(file.display_status(true), FileStatus::InUse);
        }
        fs::remove_file(first).unwrap();
        let rescanned = scan(SOFA, &root, files, &cancelled).unwrap();
        let missing = rescanned
            .iter()
            .find(|file| file.status == "missing")
            .unwrap();
        assert!(!missing.selectable());
        assert_eq!(missing.display_status(true), FileStatus::Missing);
        let available = rescanned.iter().find(|file| file.selectable()).unwrap();
        assert_eq!(available.display_status(true), FileStatus::InUse);
        cancelled.store(true, Ordering::Relaxed);
        assert!(import_file(SOFA, &root, &source, &cancelled).is_err());
        assert!(fs::read_dir(&root).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".sofa-import-")
        }));
    }

    #[test]
    fn forgetting_only_changes_missing_records_in_an_idle_catalog() {
        let dir = tempfile::tempdir().unwrap();
        let mut catalog = Catalog::new(HPTF, dir.path().to_owned());
        let entry = |path: &str, status: &str| Entry {
            path: path.into(),
            sha256: None,
            status: status.into(),
        };
        catalog.files = vec![
            entry("ok.txt", "unverified"),
            entry("locked.txt", "unreadable"),
            entry("gone.txt", "missing"),
        ];
        assert!(!catalog.forget_missing(Some(Path::new("ok.txt"))));
        assert!(!catalog.forget_missing(Some(Path::new("locked.txt"))));
        assert!(catalog.forget_missing(None));
        assert_eq!(catalog.files.len(), 2);
        assert!(!catalog.forget_missing(None));
        catalog.files.push(entry("gone.txt", "missing"));
        catalog.refresh(Vec::new(), &eframe::egui::Context::default());
        assert!(!catalog.forget_missing(None));
        assert_eq!(catalog.files.len(), 3);
    }

    #[test]
    fn each_folder_takes_only_its_own_extension_and_stages_under_its_own_slug() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("hptf");
        fs::create_dir(&root).unwrap();
        let cancelled = AtomicBool::new(false);

        let profile = directory.path().join("Sony MDR-MV1 ParametricEQ.txt");
        fs::write(&profile, b"Preamp: -4.1 dB").unwrap();
        let imported = import_file(HPTF, &root, &profile, &cancelled).unwrap().path;
        assert_eq!(imported.extension().unwrap(), "txt");
        // A SOFA dropped into the profile folder is not a profile, and the
        // reverse holds too: neither folder silently adopts the other's files.
        let hrir = directory.path().join("personal.sofa");
        fs::write(&hrir, b"hrir").unwrap();
        assert!(import_file(HPTF, &root, &hrir, &cancelled).is_err());
        assert!(import_file(SOFA, &root, &profile, &cancelled).is_err());
        fs::copy(&hrir, root.join("personal.sofa")).unwrap();
        let files = scan(HPTF, &root, Vec::new(), &cancelled).unwrap();
        assert_eq!(files.len(), 1, "only the profile is inventoried");

        // A second, differing profile of the same name takes the slug's suffix
        // rather than overwriting the first.
        fs::write(&profile, b"Preamp: -3.0 dB").unwrap();
        let second = import_file(HPTF, &root, &profile, &cancelled).unwrap().path;
        assert_ne!(imported, second);
        assert_eq!(fs::read(&imported).unwrap(), b"Preamp: -4.1 dB");
        assert_eq!(scan(HPTF, &root, Vec::new(), &cancelled).unwrap().len(), 2);
    }

    #[test]
    fn a_failed_batch_removes_new_files_and_can_be_retried() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("hptf");
        fs::create_dir(&root).unwrap();
        let existing = root.join("existing.txt");
        let sources =
            ["existing.txt", "left.txt", "right.txt"].map(|name| directory.path().join(name));
        fs::write(&existing, b"Preamp: -2 dB").unwrap();
        fs::copy(&existing, &sources[0]).unwrap();
        fs::write(&sources[1], b"Preamp: -3 dB").unwrap();
        let cancelled = AtomicBool::new(false);

        assert!(import_and_scan(HPTF, &root, Vec::new(), &sources, &cancelled).is_err());
        assert_eq!(fs::read(&existing).unwrap(), b"Preamp: -2 dB");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);

        fs::write(&sources[2], b"Preamp: -5 dB").unwrap();
        let (entries, paths) =
            import_and_scan(HPTF, &root, Vec::new(), &sources, &cancelled).unwrap();
        assert_eq!(
            paths,
            [existing, root.join("left.txt"), root.join("right.txt")]
        );
        assert_eq!(entries.len(), 3);
        assert!(entries.iter().all(Entry::selectable));
    }
}
