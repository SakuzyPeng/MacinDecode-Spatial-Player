use std::path::Path;

/// Resolve local paths and dispatch to the file manager off the UI thread.
pub(super) fn open_containing_folder(path: &Path) -> std::io::Result<()> {
    let path = std::path::absolute(path)?;
    #[cfg(windows)]
    let path = explorer_path(&path);
    if path.try_exists()? {
        return opener::reveal(&path).map_err(std::io::Error::other);
    }

    let folder = path.parent().ok_or(std::io::ErrorKind::NotFound)?;
    if !std::fs::metadata(folder)?.is_dir() {
        return Err(std::io::ErrorKind::NotADirectory.into());
    }
    opener::open(folder).map_err(std::io::Error::other)
}

/// The library stores canonical Windows paths. Explorer's shell namespace
/// accepts drive and UNC spellings rather than the filesystem's verbatim prefix.
#[cfg(windows)]
fn explorer_path(path: &Path) -> std::borrow::Cow<'_, Path> {
    use std::borrow::Cow;
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Component, Prefix};

    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Cow::Borrowed(path);
    };
    let (mut wide, skip) = match prefix.kind() {
        Prefix::VerbatimDisk(_) => (Vec::new(), r"\\?\".len()),
        Prefix::VerbatimUNC(..) => (vec![u16::from(b'\\'); 2], r"\\?\UNC\".len()),
        _ => return Cow::Borrowed(path),
    };
    wide.extend(path.as_os_str().encode_wide().skip(skip));
    Cow::Owned(OsString::from_wide(&wide).into())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn explorer_receives_native_drive_and_share_paths() {
        for (stored, expected) in [
            (r"\\?\C:\曲目, A\one.ec3", r"C:\曲目, A\one.ec3"),
            (r"\\?\UNC\server\share\two.ac4", r"\\server\share\two.ac4"),
            (r"\\server\share\two.ac4", r"\\server\share\two.ac4"),
        ] {
            assert_eq!(
                explorer_path(Path::new(stored)).as_ref(),
                Path::new(expected)
            );
        }
    }
}

/// Only use the OS trash. An unsupported volume must leave the file in place.
pub(super) fn move_to_trash(path: &Path) -> super::store::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        let mut context = trash::TrashContext::default();
        context.set_delete_method(DeleteMethod::NsFileManager);
        context.delete(path)?;
    }
    #[cfg(not(target_os = "macos"))]
    trash::delete(path)?;
    Ok(())
}
