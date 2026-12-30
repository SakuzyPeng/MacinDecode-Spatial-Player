//! Both native renderers read their SOFA from disk. Share one lazily expanded
//! file so a renderer switch can reuse the native cache keyed by path and mtime.
use std::ffi::CString;
use std::io;
use std::sync::{Arc, Mutex, Weak};

use flate2::read::GzDecoder;
use tempfile::TempPath;

const D1: &[u8] = include_bytes!("../../../assets/hrtf/SADIE-II-D1-48k.sofa.gz");

#[derive(Default)]
pub struct BuiltinSofa {
    file: Mutex<Option<TempPath>>,
}

impl BuiltinSofa {
    /// The player holds this for its lifetime. Standalone native sessions also
    /// retain it so concurrent preparation and hot switches share the same file.
    pub fn shared() -> Arc<Self> {
        static CURRENT: Mutex<Weak<BuiltinSofa>> = Mutex::new(Weak::new());
        let mut current = CURRENT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(existing) = current.upgrade() {
            return existing;
        }
        let new = Arc::new(Self::default());
        *current = Arc::downgrade(&new);
        new
    }

    pub(super) fn path(&self) -> Result<CString, String> {
        let mut file = self
            .file
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if file.as_ref().is_none_or(|path| !path.is_file()) {
            *file = Some(
                Self::unpack()
                    .map_err(|e| format!("Cannot unpack the built-in SADIE II D1 SOFA: {e}"))?,
            );
        }
        super::string(
            file.as_ref()
                .expect("SOFA has been unpacked")
                .to_str()
                .ok_or("The built-in SOFA needs a Unicode temporary path")?,
        )
    }

    fn unpack() -> io::Result<TempPath> {
        let mut file = super::staging::create(|root| {
            tempfile::Builder::new()
                .prefix("macindecode-sadie-d1-")
                .suffix(".sofa")
                .tempfile_in(root)
        })?;
        io::copy(&mut GzDecoder::new(D1), &mut file)?;
        Ok(file.into_temp_path())
    }
}
