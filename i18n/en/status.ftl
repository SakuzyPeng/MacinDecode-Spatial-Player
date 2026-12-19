## The status line under the transport, and the library's own messages.
## Errors that arrive from workers are shown as they are, in English.

status-add-or-drop = Add or drop AC-4 / APAC / E-AC-3 media files
status-replaying = Replaying from the beginning
status-seeking-to = Seeking to { $time }
status-settings-applied = Audio settings applied
status-settings-unchanged = Audio settings unchanged: { $error }
status-restoring-output = Restoring previous output: { $error }
status-endpoint-restored = Compatible audio endpoint restored; resuming
status-endpoint-restored-blocked = Compatible endpoint restored, but playback cannot resume yet: { $error }
status-adapting-topology = Adapting output to a Scene topology change
status-switching-endpoint = Switching Windows audio endpoint
status-preparing-settings = Preparing audio settings
status-reconfiguring = Reconfiguring audio from the current playback position
status-applying-prepared = Applying prepared audio settings
status-playback-mode = Playback mode: { $mode }
status-demo-opening = Opening the built-in demo
status-demo-stopped = Stopped the built-in demo
status-opening = Opening { $name }
status-media-changed = Media changed; prepared from the beginning
status-finished-item = Finished item prepared from the beginning
status-position-lost = Saved position cannot be restored; prepared from the beginning
status-position-restored = Restored saved position

## The decoder's state.

decoder-source = Audio source
decoder-worker-unavailable = The Windows decode worker is unavailable
decoder-idle = Add or select an AC-4 / APAC / E-AC-3 media file
decoder-opening = Opening { $source }
decoder-seeking = Seeking { $source } to frame { $frame }
decoder-buffering = Decoder buffered { $buffered } / { $target } ms
decoder-ready = Decoder ready: { $objects } objects + { $lfe } LFE, { $buffered } ms buffered
decoder-ended = Decoded { $source } to end: { $units } AUs, { $milliseconds } ms of scene PCM
decoder-failed = Decode failed for { $source }: { $error }. Press Play to retry from the beginning.
decoder-unknown-error = unknown decode error

## Seek readiness, appended to a status line.

seek-indexing = { " · " }indexing seek map
seek-checkpoints = { " · " }preparing seek checkpoints
seek-unavailable = { " · " }seek unavailable: { $error }

## The audio output's state.

output-opening = Opening { $device }
output-ready = Windows Spatial Audio ready: { $reserved } of { $available } dynamic slots reserved
output-buffering = Buffering audio output at frame { $frame }
output-playing-queued = Spatial playback at frame { $frame }: { $queued } queued output frames, { $underruns } underruns
output-playing = Spatial playback at frame { $frame }: { $buffers } object buffers, { $underruns } underruns
output-paused = Spatial playback paused at { $frame } frames
output-ended = Spatial playback ended at frame { $frame }
output-failed = Spatial audio output failed: { $error }
output-unknown-error = unknown native output error

## The scene preview, worded so nobody reads the stage as audible.

preview-playing = Scene preview at frame { $frame } · no audio output
preview-paused = Scene preview paused at { $frame } frames · no audio output
preview-ended = Scene preview ended at frame { $frame }
preview-failed = Scene preview failed: { $error }
preview-unknown-error = unknown scene error
preview-ready = Scene preview ready: { $objects } objects, no audio output on this build

## The library.

library-loading = Loading library…
library-ready = Library ready
library-recovered = Storage available; repeat any failed playlist operation
library-moved-waiting =
    { $count ->
        [one] { $count } moved file needs a decision in Settings, Library folders
       *[other] { $count } moved files need a decision in Settings, Library folders
    }
