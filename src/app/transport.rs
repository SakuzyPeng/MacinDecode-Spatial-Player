//! The stage, playback bar and keyboard all control the same source clock.
use super::shell::Page;
use super::{
    DecodeMetrics, DecodePhase, Mutation, OutputPhase, PlaybackMode, PlayerApp, PlaylistStep,
    StatusLine, TimelineInteraction, egui, format_timestamp, tr,
};
use crate::shortcuts::{Action, Chord};

impl PlayerApp {
    pub(super) fn transport_state(&self) -> TransportState {
        let output_phase = self.output.snapshot().phase();
        let has_source = self.demo || self.cursor.is_some();
        let retry_failed_decode =
            self.decoder.snapshot().phase() == DecodePhase::Failed && has_source;
        #[cfg(macinrender_output)]
        let measuring = self.leveling.waiting;
        #[cfg(not(macinrender_output))]
        let measuring = false;
        let waiting = self.resume.is_some()
            || measuring
            || (self.playback_restore_pending && has_source && !retry_failed_decode);
        let can_toggle = (!has_source && self.selected_source().is_some())
            || waiting
            || self.output.snapshot().can_play()
            || (output_phase == OutputPhase::Ended && has_source)
            || retry_failed_decode;
        let playing = if waiting {
            self.playback_intent
        } else {
            self.output.snapshot().is_playing()
        };
        let can_previous = self.can_select_neighbor(PlaylistStep::Previous);
        let can_next = self.can_select_neighbor(PlaylistStep::Next);
        let (duration_frames, sample_rate, seekable) =
            self.decoder
                .snapshot()
                .metrics()
                .map_or((None, 0, false), |metrics| {
                    (
                        metrics.duration_frames(),
                        metrics.sample_rate(),
                        self.decoder.snapshot().phase() != DecodePhase::Failed
                            && metrics.has_seek_target(),
                    )
                });
        TransportState {
            output_phase,
            has_source,
            retry_failed_decode,
            waiting,
            can_toggle,
            playing,
            can_previous,
            can_next,
            duration_frames,
            sample_rate,
            seekable,
        }
    }

    /// Carry out what a transport control asked for: a button, a seek or a
    /// playback mode.
    pub(super) fn apply_transport(
        &mut self,
        action: Option<TransportAction>,
        timeline: &TimelineInteraction,
        selected_mode: PlaybackMode,
    ) {
        if self.effective_playback_mode() != selected_mode {
            if self.demo {
                self.demo_playback_mode = selected_mode;
            } else if let Some(id) = self
                .cursor
                .as_ref()
                .and_then(|c| c.playlist)
                .or(self.browse.playlist)
            {
                self.library.mutate(Mutation::Mode(id, selected_mode));
            }
            if !self.demo {
                self.shuffle_history.clear();
            }
        }

        self.timeline_dragging = timeline.dragging;
        if let Some(target_frame) = timeline.seek_target {
            self.seek_bounded(target_frame);
        }
        if let Some(action) = action {
            self.run_transport(action);
        }
    }

    /// The audio playhead is authoritative only for the current decoder epoch.
    /// While seeking, repeated jumps build on the last requested sample.
    pub(super) fn source_frame(&self, metrics: &DecodeMetrics) -> u64 {
        if self
            .output
            .is_configured_for_playback(self.decoder.request_id(), self.decoder.playback_epoch())
        {
            self.output.snapshot().playhead_frames()
        } else {
            metrics.target_frame()
        }
    }

    fn seek_bounded(&mut self, target: u64) {
        let Some(metrics) = self.decoder.snapshot().metrics() else {
            return;
        };
        let (Some(first), Some(end)) = (metrics.seekable_from_frame(), metrics.duration_frames())
        else {
            return;
        };
        let target = target.max(first).min(end);
        if target != self.source_frame(metrics) && self.decoder.validate_seek(target).is_ok() {
            self.seek_to_frame(target, metrics.sample_rate());
        }
    }

    pub(super) fn seek_to_frame(&mut self, target: u64, rate: u32) {
        self.resume = None;
        self.output.pause();
        match self.decoder.seek(target) {
            Ok(()) => {
                self.lyrics.follow_playback();
                self.playback_restore_pending = true;
                let time = format_timestamp(target, rate);
                self.status = StatusLine::notice(move || tr::status_seeking_to(time.as_str()));
            }
            Err(e) => {
                self.playback_restore_pending = false;
                if self.playback_intent {
                    self.output.play();
                }
                self.status = StatusLine::warning(e);
            }
        }
    }

    pub(super) fn run_transport(&mut self, action: TransportAction) {
        let state = self.transport_state();
        match action {
            TransportAction::Previous if state.can_previous => {
                self.select_neighbor(PlaylistStep::Previous);
            }
            TransportAction::Next if state.can_next => self.select_neighbor(PlaylistStep::Next),
            TransportAction::Backward | TransportAction::Forward if state.seekable => {
                if let Some(metrics) = self.decoder.snapshot().metrics() {
                    let at = self.source_frame(metrics);
                    let step = 5 * u64::from(metrics.sample_rate());
                    self.seek_bounded(if action == TransportAction::Forward {
                        at.saturating_add(step)
                    } else {
                        at.saturating_sub(step)
                    });
                }
            }
            TransportAction::Seek(position) if state.seekable => {
                // Round to the nearest source sample, including 44.1 kHz
                // tracks rendered through a 48 kHz device.
                let frames = (position.as_nanos() * u128::from(state.sample_rate) + 500_000_000)
                    / 1_000_000_000;
                self.seek_bounded(u64::try_from(frames).unwrap_or(u64::MAX));
            }
            // Test the intent, not the last output snapshot. Duplicate Play
            // or Pause commands can arrive before the audio thread catches up.
            TransportAction::Play if state.can_toggle && !self.playback_intent => {
                self.play_source(&state);
            }
            TransportAction::Pause if self.playback_intent => self.pause_source(),
            TransportAction::Toggle if state.can_toggle => {
                if self.playback_intent {
                    self.pause_source();
                } else {
                    self.play_source(&state);
                }
            }
            _ => {}
        }
    }

    fn pause_source(&mut self) {
        self.playback_intent = false;
        self.output.pause();
    }

    fn play_source(&mut self, state: &TransportState) {
        if !state.has_source {
            if let Some(id) = self.browse.saved.focus {
                self.play_browsed_entry(id);
            }
        } else if state.waiting {
            self.playback_intent = true;
        } else if state.retry_failed_decode {
            self.retry_current_source();
        } else if state.output_phase == OutputPhase::Ended {
            if state.can_next && !self.checkpoint.queued.is_empty() {
                // Queued when the last song was over.
                self.playback_intent = true;
                self.select_neighbor(PlaylistStep::Next);
            } else {
                self.replay_current_source();
            }
        } else {
            self.playback_intent = true;
            self.output.play();
        }
    }

    /// The keys for playback, for the volume, for the view of the stage and
    /// for the pages.
    pub(super) fn transport_shortcuts(&mut self, ctx: &egui::Context) {
        if self.timeline_dragging {
            return;
        }
        // Playlist rows keep focus after a double-click. Only text entry needs
        // the keyboard to itself here, and no more of it than it has a use
        // for. read_keys handles menus and modals.
        let typing = ctx.text_edit_focused();
        let keys = self.preferences.shortcuts;
        let view = self.shell.page == Page::Stage && self.camera_available();
        let change = &mut self.key_change;
        let actions = ctx.input_mut(|input| {
            let mut actions = Vec::new();
            input.events.retain(|event| {
                let egui::Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    repeat,
                    modifiers,
                } = event
                else {
                    return true;
                };
                let chord = Chord::from_event(*key, *physical_key, *modifiers);
                if typing && chord.belongs_to_text() {
                    return true;
                }
                let asked = keys.asked(*key, *physical_key, *modifiers);
                let Some((action, _)) = asked.filter(|(action, _)| answers(*action, view)) else {
                    return true;
                };
                if Page::of(action).is_some() {
                    // The page may begin with a field, which is not to get
                    // the rest of this press.
                    change.spend(*key, *physical_key);
                }
                // A key held down repeats, and only the volume goes on.
                if !repeat || matches!(action, Action::VolumeDown | Action::VolumeUp) {
                    actions.push(action);
                }
                false
            });
            actions
        });
        for action in actions {
            self.run_shortcut(action, ctx);
            ctx.request_repaint();
        }
    }

    fn run_shortcut(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::VolumeDown | Action::VolumeUp => {
                let up = action == Action::VolumeUp;
                super::step_volume(&mut self.volume, &mut self.muted, up);
                self.volume_shown = Some(ctx.input(|input| input.time) + VOLUME_SHOWN);
            }
            Action::Mute => super::toggle_mute(&mut self.volume, &mut self.muted),
            Action::NextView => {
                let next = self.camera.next_preset();
                self.apply_camera_choice(Some(next), ctx);
            }
            action => {
                if let Some(command) = command(action) {
                    self.run_transport(command);
                } else if let Some(page) = Page::of(action) {
                    self.shell.follow_key(page);
                }
            }
        }
    }
}

/// How long the volume button shows the number that a key has set, in seconds.
const VOLUME_SHOWN: f64 = 1.2;

/// Whether a key is read here and not with the listener's. The one for the
/// view is left alone where there is none to change.
fn answers(action: Action, view: bool) -> bool {
    match action {
        Action::VolumeDown | Action::VolumeUp | Action::Mute => true,
        Action::NextView => view,
        action => command(action).is_some() || Page::of(action).is_some(),
    }
}

/// What an action asks of the transport, if it is one of its own.
pub(super) const fn command(action: Action) -> Option<TransportAction> {
    match action {
        Action::PlayPause => Some(TransportAction::Toggle),
        Action::Backward => Some(TransportAction::Backward),
        Action::Forward => Some(TransportAction::Forward),
        Action::Previous => Some(TransportAction::Previous),
        Action::Next => Some(TransportAction::Next),
        _ => None,
    }
}

/// What the transport controls can do right now.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent facts about the playback state, read together"
)]
pub(super) struct TransportState {
    output_phase: OutputPhase,
    has_source: bool,
    retry_failed_decode: bool,
    waiting: bool,
    pub can_toggle: bool,
    pub playing: bool,
    pub can_previous: bool,
    pub can_next: bool,
    pub duration_frames: Option<u64>,
    pub sample_rate: u32,
    pub seekable: bool,
}

pub(super) use macindecode_media_controls::Command as TransportAction;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::Shortcuts;
    use egui::{Key, Modifiers};

    #[test]
    fn modified_keys_preserve_head_controls_and_text_shortcuts() {
        let shortcut = |key, modifiers| {
            let asked = Shortcuts::default().asked(key, None, modifiers);
            asked.and_then(|(action, _)| command(action))
        };
        for modifiers in [Modifiers::NONE, Modifiers::SHIFT] {
            assert_eq!(shortcut(Key::ArrowRight, modifiers), None);
            assert_eq!(shortcut(Key::ArrowLeft, modifiers), None);
        }
        assert_eq!(
            shortcut(Key::ArrowLeft, Modifiers::COMMAND),
            Some(TransportAction::Previous)
        );
        assert_eq!(
            shortcut(Key::ArrowRight, Modifiers::COMMAND),
            Some(TransportAction::Next)
        );
        for key in [Key::J, Key::K, Key::Space, Key::L] {
            for modifiers in [Modifiers::ALT, Modifiers::SHIFT, Modifiers::COMMAND] {
                assert_eq!(shortcut(key, modifiers), None);
            }
        }
    }
}
