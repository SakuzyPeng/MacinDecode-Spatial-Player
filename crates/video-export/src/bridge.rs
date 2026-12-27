use std::{
    ffi::{CStr, c_char, c_int, c_void},
    path::PathBuf,
    sync::Arc,
};

pub(super) type Handle = *mut c_void;
pub(super) type Read = unsafe extern "C" fn(Handle, *mut u8, c_int) -> c_int;
pub(super) type SendPacket = unsafe extern "C" fn(Handle, Handle, Handle, i64, i64) -> c_int;

#[repr(C)]
pub(super) struct Options {
    pub width: i32,
    pub height: i32,
    pub fps: i32,
    pub prores: i32,
    pub hdr: i32,
    pub dv_level: i32,
    pub audio_rate: i32,
    pub audio_codec: i32,
    pub faststart: i32,
    pub bitrate: i64,
}

macro_rules! api {
    ($($f:ident ($($arg:ty),*) -> $ret:ty;)*) => {
        pub(super) struct Api {
            _lib: libloading::Library,
            $(pub $f: unsafe extern "C" fn($($arg),*) -> $ret,)*
        }
        impl Api {
            pub fn load() -> Result<Arc<Self>,String> {
                let lib = load_bundled("writer")?;
            // SAFETY: signatures match the C bridge compiled by this crate, held by _lib.
                unsafe { Ok(Arc::new(Self {
                    $($f:*lib.get(concat!("writer_",stringify!($f),"\0").as_bytes()).map_err(|e|e.to_string())?,)*
                    _lib:lib,
                })) }
            }
        }
    };
}
api! {
    check_encoder(*const c_char)->c_int;
    probe(*const Options,*const c_char)->c_int;
    open(*const Options,*const c_char,*const c_char,*mut Handle)->c_int;
    open_audio(*const Options,*const c_char,*mut Handle)->c_int;
    free(Handle)->();
    error(c_int,*mut c_char,usize)->();
    metadata(Handle,i64,*const u8,usize)->c_int;
    video(Handle,*const u8,usize,i64)->c_int;
    audio(Handle,*const f32,usize)->c_int;
    finish(Handle,i64)->c_int;
    read_fragments(Handle,Read,SendPacket,c_int)->c_int;
    clone_packet(Handle,Handle)->Handle;
    free_packet(Handle)->();
    import(Handle,Handle,i64,i64)->c_int;
}

impl Api {
    pub fn check(&self, code: i32, action: &str) -> Result<(), String> {
        if code >= 0 {
            return Ok(());
        }
        let mut buf = [0; 256];
        // SAFETY: the writable buffer is initialized and large enough for av_strerror.
        unsafe {
            (self.error)(code, buf.as_mut_ptr(), buf.len());
        }
        let message = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy();
        Err(format!("{action}: {message}"))
    }
}

pub fn runtime() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let parent = exe.parent().ok_or("Cannot locate executable directory")?;
    let bundled = if cfg!(target_os = "macos") && parent.ends_with("Contents/MacOS") {
        return Ok(parent.join("../Frameworks/video-export"));
    } else {
        parent.join("video-export")
    };
    if bundled.is_dir() {
        return Ok(bundled);
    }
    let built = PathBuf::from(env!("VIDEO_EXPORT_DEV_RUNTIME"));
    let profile = built
        .ancestors()
        .nth(4)
        .ok_or("Unknown Cargo profile directory")?;
    if parent == profile || parent == profile.join("deps") {
        return Ok(built);
    }
    Err(format!(
        "The video export runtime is missing from {}",
        bundled.display()
    ))
}

/// Only the two bridges compiled with the application are entry points.
pub(super) fn load_bundled(stem: &str) -> Result<libloading::Library, String> {
    let path = runtime()?.join(format!(
        "{stem}.{}",
        if cfg!(windows) { "dll" } else { "dylib" }
    ));
    // SAFETY: Resolve private libraries by absolute path. On Windows restrict
    // further DLL resolution to the DLL directory and default search directories.
    #[cfg(windows)]
    let lib = unsafe { libloading::os::windows::Library::load_with_flags(&path, 0x1100) }
        .map(libloading::Library::from);
    #[cfg(not(windows))]
    let lib = unsafe { libloading::Library::new(&path) };
    lib.map_err(|e| format!("Load {}: {e}", path.display()))
}
