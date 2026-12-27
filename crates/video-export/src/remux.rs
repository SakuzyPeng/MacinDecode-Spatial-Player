//! Finalize an already encoded movie with one untouched source audio track.
//! Only Original/Dual exports and the installer probe load GPAC.
use crate::bridge::load_bundled;
use std::{
    ffi::{CStr, CString, c_char, c_void},
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

// GPAC setup, progress callbacks and teardown are process-global.
static SESSION: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy)]
pub enum Format {
    /// Zero-based position among all trak boxes, as selected by the decoder.
    Ac4Mp4 {
        track_index: u32,
    },
    Ec3Mp4,
    ApacMp4,
    RawAc4,
    RawEc3,
}

pub trait Reader: Read + Seek + Send {}
impl<T: Read + Seek + Send> Reader for T {}

/// Use a seekable reader for ISO BMFF and syncframes. For CAF, the player
/// already has a validated packet reader and knows the priming/padding.
pub enum Source<'a> {
    File {
        format: Format,
        size: u64,
        reader: &'a mut dyn Reader,
    },
    Caf {
        cookie: &'a [u8],
        priming: u32,
        next: &'a mut (dyn FnMut() -> Result<Option<Vec<u8>>, String> + Send),
    },
}

#[derive(Clone, Copy)]
pub struct Layout {
    pub rate: u32,
    pub frames: u64,
    pub dual: bool,
    pub original_first: bool,
    pub original_default: bool,
    pub alternate_group: bool,
}

#[repr(C)]
struct Input {
    kind: u32,
    rate: u32,
    dual: u32,
    original_first: u32,
    original_default: u32,
    ac4_track_index: u32,
    alternate_group: u32,
    size: u64,
    frames: u64,
    opaque: *const c_void,
    read_at: unsafe extern "C" fn(*const c_void, u64, *mut u8, u32) -> i32,
    next_packet: unsafe extern "C" fn(*const c_void, *mut *const u8, *mut u32) -> i32,
    cookie: *const u8,
    cookie_size: u32,
    priming: u32,
}

struct Stream<'a> {
    source: Source<'a>,
    stop: &'a AtomicBool,
    position: Option<u64>,
    packet: Vec<u8>,
    error: Option<String>,
}

fn callback(
    opaque: *const c_void,
    action: impl FnOnce(&mut Stream<'_>) -> Result<(), String>,
) -> i32 {
    // SAFETY: mux holds the stream and all borrows until GPAC has closed.
    // No reader is shared with C between calls except the CAF packet below.
    let state = unsafe { &*opaque.cast::<Mutex<Stream<'_>>>() };
    let mut stream = state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if stream.error.is_some() || stream.stop.load(Ordering::Relaxed) {
        return -1;
    }
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| action(&mut stream))) {
        Ok(Ok(())) => 0,
        failure => {
            stream.error = Some(match failure {
                Ok(Err(e)) => e,
                _ => "Original audio reader failed".into(),
            });
            -1
        }
    }
}

unsafe extern "C" fn read_at(opaque: *const c_void, offset: u64, buf: *mut u8, len: u32) -> i32 {
    callback(opaque, |stream| {
        let Source::File { reader, .. } = &mut stream.source else {
            return Err("Not a byte stream".into());
        };
        if stream.position != Some(offset) {
            reader
                .seek(SeekFrom::Start(offset))
                .map_err(|e| e.to_string())?;
        }
        // SAFETY: the synchronous file callback supplies len writable bytes.
        let bytes = unsafe { std::slice::from_raw_parts_mut(buf, len as usize) };
        reader.read_exact(bytes).map_err(|e| e.to_string())?;
        stream.position = offset.checked_add(u64::from(len));
        Ok(())
    })
}

unsafe extern "C" fn next_packet(opaque: *const c_void, ptr: *mut *const u8, len: *mut u32) -> i32 {
    callback(opaque, |stream| {
        let Source::Caf { next, .. } = &mut stream.source else {
            return Err("Not a packet stream".into());
        };
        stream.packet = next()?.unwrap_or_default();
        let size = u32::try_from(stream.packet.len()).map_err(|e| e.to_string())?;
        // SAFETY: both out-pointers point to stack locals in import_caf.
        // The synchronous add_sample copies packet data before asking for more.
        unsafe {
            *ptr = stream.packet.as_ptr();
            *len = size;
        }
        Ok(())
    })
}

fn path_string(path: &Path) -> Result<CString, String> {
    CString::new(path.to_str().ok_or("Invalid export path")?).map_err(|e| e.to_string())
}

type Mux = unsafe extern "C" fn(
    *const Input,
    *const c_char,
    *const c_char,
    *const c_char,
    *mut c_char,
    u32,
) -> i32;

type CheckVideo = unsafe extern "C" fn(*const c_char, u64, u32, *mut c_char, u32) -> i32;

type ReplaceAudio = unsafe extern "C" fn(
    *const Input,
    *const c_char,
    *const c_char,
    *const c_char,
    *const c_char,
    *mut c_char,
    u32,
) -> i32;

fn library() -> Result<libloading::Library, String> {
    let lib = load_bundled("remux")?;
    // SAFETY: these signatures match the bundled remux.c bridge.
    let abi = unsafe {
        lib.get::<unsafe extern "C" fn() -> u32>(b"remux_abi\0")
            .map_err(|e| e.to_string())?()
    };
    if abi != 16 {
        return Err(format!("Unsupported GPAC ABI {abi}"));
    }
    // SAFETY: remux_bridge_version matches the bundled remux.c bridge.
    let bridge = unsafe {
        lib.get::<unsafe extern "C" fn() -> u32>(b"remux_bridge_version\0")
            .map_err(|_| "Outdated video-export remux bridge (rebuild runtime)".to_owned())?(
        )
    };
    if bridge != 4 {
        return Err(format!("Unsupported remux bridge version {bridge}"));
    }
    Ok(lib)
}

pub fn verify_runtime() -> Result<(), String> {
    library().map(drop)
}

/// Check the existing video's presentation timeline against the replacement
/// audio range, in source samples. This does not open an encoder.
pub fn check_video(video: &Path, frames: u64, rate: u32) -> Result<(), String> {
    let path = path_string(video)?;
    let _guard = SESSION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let lib = library()?;
    // SAFETY: the versioned bridge borrows the path and error buffer for
    // this synchronous call only. The buffer is zeroed and NUL-terminated.
    let check =
        unsafe { lib.get::<CheckVideo>(b"remux_check_video\0") }.map_err(|e| e.to_string())?;
    let mut error = [0 as c_char; 512];
    let result = unsafe {
        check(
            path.as_ptr(),
            frames,
            rate,
            error.as_mut_ptr(),
            error.len() as u32,
        )
    };
    if result == 0 {
        return Ok(());
    }
    let message = unsafe { CStr::from_ptr(error.as_ptr()) }.to_string_lossy();
    Err(format!("Video preflight failed ({result}): {message}"))
}

/// Both paths must be distinct, disposable scratch files. Only the caller
/// can publish a verified result to the user's destination.
pub fn mux<'a>(
    video: &Path,
    output: &Path,
    source: Source<'a>,
    layout: Layout,
    stop: &'a AtomicBool,
) -> Result<(), String> {
    if video == output || layout.rate == 0 || layout.frames == 0 {
        return Err("Invalid original-track request".into());
    }
    let directory = path_string(output.parent().ok_or("Missing output directory")?)?;
    let video = path_string(video)?;
    let output = path_string(output)?;
    let _guard = SESSION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if stop.load(Ordering::Relaxed) {
        return Err("Export cancelled".into());
    }
    let lib = library()?;
    // SAFETY: the function belongs to the loaded versioned bridge, which
    // stays loaded through all calls, including error cleanup.
    let remux = unsafe { lib.get::<Mux>(b"remux_original\0") }.map_err(|e| e.to_string())?;
    // Wire tags follow the enum in remux.c.
    let (kind, ac4_track_index, size, cookie, priming) = match &source {
        Source::File { format, size, .. } => {
            let (tag, index) = match *format {
                Format::Ac4Mp4 { track_index } => (0, track_index),
                Format::Ec3Mp4 => (1, 0),
                Format::ApacMp4 => (2, 0),
                Format::RawAc4 => (3, 0),
                Format::RawEc3 => (4, 0),
            };
            (tag, index, *size, &[][..], 0)
        }
        Source::Caf {
            cookie, priming, ..
        } => (5, 0, 0, *cookie, *priming),
    };
    let state = Mutex::new(Stream {
        source,
        stop,
        position: None,
        packet: Vec::new(),
        error: None,
    });
    let input = Input {
        kind,
        ac4_track_index,
        rate: layout.rate,
        frames: layout.frames,
        size,
        dual: layout.dual.into(),
        original_first: layout.original_first.into(),
        original_default: layout.original_default.into(),
        alternate_group: layout.alternate_group.into(),
        cookie: cookie.as_ptr(),
        cookie_size: u32::try_from(cookie.len()).map_err(|e| e.to_string())?,
        priming,
        opaque: std::ptr::from_ref(&state).cast(),
        read_at,
        next_packet,
    };
    let mut error = [0 as c_char; 512];
    // SAFETY: input, paths and callbacks live until the synchronous call
    // returns. The bridge bounds and NUL-terminates its error message.
    let result = unsafe {
        remux(
            &input,
            video.as_ptr(),
            directory.as_ptr(),
            output.as_ptr(),
            error.as_mut_ptr(),
            error.len() as u32,
        )
    };
    if stop.load(Ordering::Relaxed) {
        return Err("Export cancelled".into());
    }
    if let Some(e) = state
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .error
    {
        return Err(e);
    }
    if result == 0 {
        return Ok(());
    }
    // SAFETY: error starts zeroed and the bridge preserves its final NUL.
    let message = unsafe { CStr::from_ptr(error.as_ptr()) }.to_string_lossy();
    Err(format!("Original audio mux failed ({result}): {message}"))
}

/// Keep track 1 video from `video` untouched while replacing all audio tracks
/// with an optional encoded binaural MP4/MOV and/or an original spatial track.
/// The output must be a new path. Publish it only after verification.
pub fn replace_audio<'a>(
    video: &Path,
    binaural: Option<&Path>,
    output: &Path,
    original: Option<(Source<'a>, Layout)>,
    stop: &'a AtomicBool,
) -> Result<(), String> {
    // Reject every occupied name, including dangling symlinks and hard links
    // to any input. Never hand GPAC a caller-supplied destination to truncate.
    match output.symlink_metadata() {
        Ok(_) => return Err(format!("Output already exists: {}", output.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("Check {}: {e}", output.display())),
    }
    let parent = output
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let scratch = tempfile::Builder::new()
        .prefix(".remux-")
        .tempfile_in(parent)
        .map_err(|e| format!("Create remux scratch file: {e}"))?
        .into_temp_path();
    write_replacement(video, binaural, &scratch, original, stop)?;
    scratch
        .persist_noclobber(output)
        .map_err(|e| format!("Save {}: {e}", output.display()))
}

fn write_replacement<'a>(
    video: &Path,
    binaural: Option<&Path>,
    output: &Path,
    original: Option<(Source<'a>, Layout)>,
    stop: &'a AtomicBool,
) -> Result<(), String> {
    if let Some((_, layout)) = &original
        && (layout.rate == 0 || layout.frames == 0 || layout.dual != binaural.is_some())
    {
        return Err("Invalid original-track request".into());
    }
    let directory = path_string(output.parent().ok_or("Missing output directory")?)?;
    let video = path_string(video)?;
    let binaural = binaural.map(path_string).transpose()?;
    let output = path_string(output)?;
    let _guard = SESSION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if stop.load(Ordering::Relaxed) {
        return Err("Export cancelled".into());
    }
    let lib = library()?;
    // SAFETY: the function belongs to the loaded versioned bridge, which
    // stays loaded through all calls, including error cleanup.
    let replace =
        unsafe { lib.get::<ReplaceAudio>(b"remux_replace_audio\0") }.map_err(|e| e.to_string())?;
    let mut state_slot = None;
    let mut input_slot = None;
    if let Some((source, layout)) = original {
        let (kind, ac4_track_index, size, cookie, priming) = match &source {
            Source::File { format, size, .. } => {
                let (tag, index) = match *format {
                    Format::Ac4Mp4 { track_index } => (0, track_index),
                    Format::Ec3Mp4 => (1, 0),
                    Format::ApacMp4 => (2, 0),
                    Format::RawAc4 => (3, 0),
                    Format::RawEc3 => (4, 0),
                };
                (tag, index, *size, &[][..], 0)
            }
            Source::Caf {
                cookie, priming, ..
            } => (5, 0, 0, *cookie, *priming),
        };
        let state = Box::new(Mutex::new(Stream {
            source,
            stop,
            position: None,
            packet: Vec::new(),
            error: None,
        }));
        let opaque = std::ptr::from_ref(state.as_ref()).cast();
        input_slot = Some(Input {
            kind,
            ac4_track_index,
            rate: layout.rate,
            frames: layout.frames,
            size,
            dual: layout.dual.into(),
            original_first: layout.original_first.into(),
            original_default: layout.original_default.into(),
            alternate_group: layout.alternate_group.into(),
            cookie: cookie.as_ptr(),
            cookie_size: u32::try_from(cookie.len()).map_err(|e| e.to_string())?,
            priming,
            opaque,
            read_at,
            next_packet,
        });
        state_slot = Some(state);
    }
    let mut error = [0 as c_char; 512];
    let result = unsafe {
        replace(
            input_slot
                .as_ref()
                .map_or(std::ptr::null(), std::ptr::from_ref),
            video.as_ptr(),
            binaural.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
            directory.as_ptr(),
            output.as_ptr(),
            error.as_mut_ptr(),
            error.len() as u32,
        )
    };
    if stop.load(Ordering::Relaxed) {
        return Err("Export cancelled".into());
    }
    if let Some(state) = state_slot
        && let Some(e) = state
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .error
    {
        return Err(e);
    }
    if result == 0 {
        return Ok(());
    }
    let message = unsafe { CStr::from_ptr(error.as_ptr()) }.to_string_lossy();
    Err(format!("Audio remux failed ({result}): {message}"))
}
