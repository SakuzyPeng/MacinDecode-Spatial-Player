//! A launcher may remove its temporary directory while the player is still running.
//! Retry only the allocation of our own assets. Never recreate the launcher's path.
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

pub(super) fn create<T>(allocate: impl Fn(&Path) -> io::Result<T>) -> io::Result<T> {
    let root = tempfile::env::temp_dir();
    let first = match allocate(&root) {
        Ok(asset) => return Ok(asset),
        Err(error) => error,
    };
    if !matches!(
        first.kind(),
        ErrorKind::NotFound
            | ErrorKind::NotADirectory
            | ErrorKind::PermissionDenied
            | ErrorKind::ReadOnlyFilesystem
    ) {
        return Err(first);
    }

    #[cfg(windows)]
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join("Temp"))
    else {
        return Err(first);
    };
    #[cfg(not(windows))]
    let local = PathBuf::from("/tmp");
    if !local.is_absolute() || local == root {
        return Err(first);
    }
    allocate(&local).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("{first}. Temporary directory fallback failed: {error}"),
        )
    })
}

#[cfg(native_macinrender)]
pub(super) fn room_dir() -> io::Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    builder.prefix("macindecode-room-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    create(|root| builder.tempdir_in(root))
}
