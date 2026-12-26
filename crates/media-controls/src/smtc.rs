//! Use the desktop window's SMTC, independent of the audio output backend.
use super::{Command, Playback, Track};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
        SystemMediaTransportControls as Controls, SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs as Pressed,
        SystemMediaTransportControlsTimelineProperties as Timeline,
    },
    Storage::Streams::{IRandomAccessStream, RandomAccessStreamReference},
    Win32::{
        Foundation::{HWND, RPC_E_CHANGED_MODE},
        System::WinRT::{
            BSOS_DEFAULT, CreateRandomAccessStreamOverStream, ISystemMediaTransportControlsInterop,
            RO_INIT_MULTITHREADED, RO_INIT_SINGLETHREADED, RoInitialize, RoUninitialize,
        },
        UI::Shell::SHCreateMemStream,
    },
    core::{HSTRING, Result as WinResult, factory},
};

// Balance WinRT initialization on the same thread, after the last COM release.
struct Apartment(PhantomData<Rc<()>>);

impl Apartment {
    fn new() -> WinResult<Self> {
        // SAFETY: respect an existing apartment and balance one successful call.
        unsafe {
            match RoInitialize(RO_INIT_SINGLETHREADED) {
                Err(e) if e.code() == RPC_E_CHANGED_MODE => RoInitialize(RO_INIT_MULTITHREADED)?,
                result => result?,
            }
        }
        Ok(Self(PhantomData))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Apartment cannot leave the initializing thread.
        unsafe { RoUninitialize() };
    }
}

pub struct Session {
    controls: Controls,
    buttons: i64,
    positions: Option<i64>,
    _apartment: Apartment,
}

fn button_action(button: Button) -> Option<Command> {
    Some(match button {
        Button::Play => Command::Play,
        Button::Pause => Command::Pause,
        Button::Previous => Command::Previous,
        Button::Next => Command::Next,
        Button::Rewind => Command::Backward,
        Button::FastForward => Command::Forward,
        _ => return None,
    })
}

fn span(value: Duration) -> TimeSpan {
    TimeSpan {
        Duration: i64::try_from(value.as_nanos() / 100).unwrap_or(i64::MAX),
    }
}

fn position(value: TimeSpan) -> Duration {
    Duration::from_nanos(
        u64::try_from(value.Duration)
            .unwrap_or(0)
            .saturating_mul(100),
    )
}

// The shell copies the PNG into a memory stream. No temp file, async write
// or wait on the window's COM apartment is needed.
fn thumbnail(png: &[u8]) -> Option<RandomAccessStreamReference> {
    u32::try_from(png.len()).ok()?;
    // SAFETY: checked length, valid bytes for the duration of the call.
    let memory = unsafe { SHCreateMemStream(Some(png)) }?;
    // SAFETY: memory is a live IStream, returned interface owns its reference.
    let stream: IRandomAccessStream =
        unsafe { CreateRandomAccessStreamOverStream(&memory, BSOS_DEFAULT) }.ok()?;
    RandomAccessStreamReference::CreateFromStream(&stream).ok()
}

impl Session {
    /// # Errors
    /// Returned if the window or Windows media controls are unavailable.
    pub fn attach(
        window: &impl HasWindowHandle,
        send: impl Fn(Command) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let handle = window.window_handle().map_err(|e| e.to_string())?;
        let RawWindowHandle::Win32(raw) = handle.as_raw() else {
            return Err("Expected a Win32 window".into());
        };
        Self::open(HWND(raw.hwnd.get() as *mut _), send).map_err(|e| e.to_string())
    }

    fn open(hwnd: HWND, send: impl Fn(Command) + Send + Sync + 'static) -> WinResult<Self> {
        let apartment = Apartment::new()?;
        let factory = factory::<Controls, ISystemMediaTransportControlsInterop>()?;
        // SAFETY: attach holds the main window handle throughout this call.
        let controls: Controls = unsafe { factory.GetForWindow(hwnd) }?;
        controls.SetIsEnabled(false)?;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        let seek = Arc::new(send);
        let press = Arc::clone(&seek);
        let buttons = controls.ButtonPressed(&TypedEventHandler::<Controls, Pressed>::new(
            move |_, args| {
                if let Some(action) = button_action(args.ok()?.Button()?) {
                    press(action);
                }
                Ok(())
            },
        ))?;
        let mut session = Self {
            controls,
            buttons,
            positions: None,
            _apartment: apartment,
        };
        session.positions = Some(session.controls.PlaybackPositionChangeRequested(
            &TypedEventHandler::<Controls, PlaybackPositionChangeRequestedEventArgs>::new(
                move |_, args| {
                    seek(Command::Seek(position(
                        args.ok()?.RequestedPlaybackPosition()?,
                    )));
                    Ok(())
                },
            ),
        )?);
        Ok(session)
    }

    /// # Errors
    /// Returned if Windows rejects a display property or the update itself.
    pub fn set_track(&self, track: &Track<'_>) -> Result<(), String> {
        self.display(track).map_err(|e| e.to_string())
    }

    fn display(&self, track: &Track<'_>) -> WinResult<()> {
        let display = self.controls.DisplayUpdater()?;
        display.ClearAll()?;
        display.SetType(MediaPlaybackType::Music)?;
        let music = display.MusicProperties()?;
        music.SetTitle(&HSTRING::from(track.title))?;
        music.SetArtist(&HSTRING::from(track.artist))?;
        music.SetAlbumTitle(&HSTRING::from(track.album))?;
        if let Some(cover) = track.png.and_then(thumbnail) {
            let _ = display.SetThumbnail(&cover);
        }
        display.Update()
    }

    /// # Errors
    /// Returned if the media transport service cannot update the session.
    pub fn update(&self, state: Playback) -> Result<(), String> {
        self.publish(state).map_err(|e| e.to_string())
    }

    fn publish(&self, state: Playback) -> WinResult<()> {
        let controls = &self.controls;
        controls.SetIsPreviousEnabled(state.previous)?;
        controls.SetIsNextEnabled(state.next)?;
        controls.SetIsFastForwardEnabled(state.seek_from.is_some())?;
        controls.SetIsRewindEnabled(state.seek_from.is_some())?;
        let timeline = Timeline::new()?;
        timeline.SetStartTime(TimeSpan::default())?;
        timeline.SetEndTime(span(state.duration))?;
        timeline.SetMinSeekTime(span(state.seek_from.unwrap_or_default()))?;
        timeline.SetMaxSeekTime(span(
            state.seek_from.map_or(Duration::ZERO, |_| state.duration),
        ))?;
        timeline.SetPosition(span(state.position))?;
        controls.UpdateTimelineProperties(&timeline)?;
        controls.SetPlaybackStatus(if state.playing {
            MediaPlaybackStatus::Playing
        } else {
            MediaPlaybackStatus::Paused
        })?;
        controls.SetIsEnabled(true)
    }

    pub fn clear(&self) {
        let _ = self.controls.SetPlaybackStatus(MediaPlaybackStatus::Closed);
        let _ = self.controls.SetIsEnabled(false);
        if let Ok(display) = self.controls.DisplayUpdater() {
            let _ = display.ClearAll();
            let _ = display.Update();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.controls.RemoveButtonPressed(self.buttons);
        if let Some(token) = self.positions {
            let _ = self.controls.RemovePlaybackPositionChangeRequested(token);
        }
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timelines_use_one_hundred_nanosecond_ticks() {
        let seconds = Duration::from_millis(5125);
        assert_eq!(span(seconds).Duration, 51_250_000);
        assert_eq!(position(span(seconds)), seconds);
        assert_eq!(position(TimeSpan { Duration: -1 }), Duration::ZERO);
        assert_eq!(button_action(Button::Rewind), Some(Command::Backward));
        assert_eq!(button_action(Button::FastForward), Some(Command::Forward));
    }
}
