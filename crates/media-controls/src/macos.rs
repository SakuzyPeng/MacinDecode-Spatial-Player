//! Main-thread `MediaPlayer` session. Objective-C owns the boxed receiver until
//! the last in-flight command releases it, even after deregistration.
use super::{Command, Playback, Track};
use raw_window_handle::HasWindowHandle;
use std::ffi::{CString, c_char, c_void};
use std::ptr::NonNull;
use std::time::Duration;

type Sink = Box<dyn Fn(Command) + Send + Sync>;

unsafe extern "C" {
    fn md_controls_create(
        context: *mut c_void,
        send: unsafe extern "C" fn(*const c_void, u8, f64),
        release: unsafe extern "C" fn(*mut c_void),
    ) -> *mut c_void;
    fn md_controls_track(
        session: *mut c_void,
        title: *const c_char,
        artist: *const c_char,
        album: *const c_char,
        png: *const u8,
        length: usize,
    );
    fn md_controls_update(
        session: *mut c_void,
        playing: bool,
        previous: bool,
        next: bool,
        seekable: bool,
        position: f64,
        duration: f64,
    );
    fn md_controls_clear(session: *mut c_void);
    fn md_controls_destroy(session: *mut c_void);
}

fn command(code: u8, seconds: f64) -> Option<Command> {
    Some(match code {
        0 => Command::Play,
        1 => Command::Pause,
        2 => Command::Toggle,
        3 => Command::Previous,
        4 => Command::Next,
        5 => Command::Backward,
        6 => Command::Forward,
        7 => Command::Seek(Duration::try_from_secs_f64(seconds).ok()?),
        _ => return None,
    })
}

unsafe extern "C" fn receive(context: *const c_void, code: u8, seconds: f64) {
    if let Some(command) = command(code, seconds) {
        // SAFETY: the handler keeps the session alive through this call.
        let send = unsafe { &*context.cast::<Sink>() };
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| send(command)));
    }
}

unsafe extern "C" fn release(context: *mut c_void) {
    // SAFETY: only the session's dealloc consumes this allocation, once.
    drop(unsafe { Box::from_raw(context.cast::<Sink>()) });
}

/// Owns one retain on the Objective-C session. `NonNull` keeps it on this thread.
pub struct Session(NonNull<c_void>);

impl Session {
    /// # Errors
    /// The application must register its controls on the main thread.
    pub fn attach(
        _: &impl HasWindowHandle,
        send: impl Fn(Command) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let context = Box::into_raw(Box::new(Box::new(send) as Sink)).cast::<c_void>();
        // SAFETY: the bridge takes ownership of context on success only.
        let session = unsafe { md_controls_create(context, receive, release) };
        NonNull::new(session).map(Self).ok_or_else(|| {
            // SAFETY: the bridge did not install a receiver.
            unsafe { release(context) };
            "Could not register macOS media controls".into()
        })
    }

    /// # Errors
    /// Embedded NULs cannot be represented by the bridge's C strings.
    pub fn set_track(&self, track: &Track<'_>) -> Result<(), String> {
        let text = |value: &str| CString::new(value).map_err(|e| e.to_string());
        let png = track.png.unwrap_or_default();
        // SAFETY: all inputs live through the call. The bridge copies them.
        unsafe {
            md_controls_track(
                self.0.as_ptr(),
                text(track.title)?.as_ptr(),
                text(track.artist)?.as_ptr(),
                text(track.album)?.as_ptr(),
                png.as_ptr(),
                png.len(),
            );
        }
        Ok(())
    }

    /// # Errors
    /// Kept consistent with the fallible Windows API.
    pub fn update(&self, state: Playback) -> Result<(), String> {
        // SAFETY: our retained session is live until Drop.
        unsafe {
            md_controls_update(
                self.0.as_ptr(),
                state.playing,
                state.previous,
                state.next,
                state.seek_from.is_some(),
                state.position.as_secs_f64(),
                state.duration.as_secs_f64(),
            );
        }
        Ok(())
    }

    pub fn clear(&self) {
        // SAFETY: our retained session is live until Drop.
        unsafe { md_controls_clear(self.0.as_ptr()) };
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: balances the retain returned by md_controls_create.
        unsafe { md_controls_destroy(self.0.as_ptr()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_playback_positions() {
        for value in [f64::NAN, f64::INFINITY, -1.] {
            assert_eq!(command(7, value), None);
        }
        assert_eq!(
            command(7, 1.125),
            Some(Command::Seek(Duration::from_millis(1125)))
        );
    }
}
