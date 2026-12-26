//! Playback commands shared with the UI. Only the platform modules touch
//! native handles. A session belongs to the application's main window.
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Play,
    Pause,
    Toggle,
    Previous,
    Next,
    Backward,
    Forward,
    Seek(Duration),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Playback {
    pub playing: bool,
    pub previous: bool,
    pub next: bool,
    pub position: Duration,
    pub duration: Duration,
    /// None until the decoder has a usable seek index.
    pub seek_from: Option<Duration>,
}

pub struct Track<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
    pub png: Option<&'a [u8]>,
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::Session;

#[cfg(windows)]
mod smtc;
#[cfg(windows)]
pub use smtc::Session;
