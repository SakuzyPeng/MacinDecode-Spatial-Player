## The message above the stage's table, and the library's own messages. A track
## that simply plays has none; its readings are in the diagnostics.
## Errors that arrive from workers are shown as they are, in English.

status-add-or-drop = Add or drop AC-4 / APAC / E-AC-3 media files
status-replaying = Replaying from the beginning
status-seeking-to = Seeking to { $time }
status-settings-unchanged = Audio settings unchanged: { $error }
status-restoring-output = Restoring previous output: { $error }
status-endpoint-restored = Compatible audio endpoint restored; resuming
status-endpoint-restored-blocked = Compatible endpoint restored, but playback cannot resume yet: { $error }
status-adapting-topology = Adapting output to a Scene topology change
status-switching-endpoint = Switching Windows audio endpoint
status-preparing-settings = Preparing audio settings
status-reconfiguring = Reconfiguring audio from the current playback position
status-applying-prepared = Applying prepared audio settings
status-demo-opening = Opening the built-in demo
status-opening = Opening { $name }
status-media-changed = Media changed; prepared from the beginning
status-finished-item = Finished item prepared from the beginning
status-position-lost = Saved position cannot be restored; prepared from the beginning

## The decoder's state.

decoder-source = Audio source
decoder-worker-unavailable = The Windows decode worker is unavailable
decoder-opening = Opening { $source }
decoder-buffering = Decoder buffered { $buffered } / { $target } ms
decoder-failed = Decode failed for { $source }: { $error }. Press Play to retry from the beginning.
decoder-unknown-error = unknown decode error

## Why the timeline of a track that plays cannot be moved.

seek-indexing = Seeking starts once the index is built
seek-no-point = No safe seek point was found in this track
seek-unavailable = Seeking is unavailable: { $error }

## The audio output's state.

output-opening = Opening { $device }
output-buffering = Buffering audio output
output-failed = Spatial audio output failed: { $error }
output-unknown-error = unknown native output error

## The scene preview, a stage without sound.

preview-silent = Scene preview only, no audio output
preview-failed = Scene preview failed: { $error }
preview-unknown-error = unknown scene error

## The library.

library-loading = Loading library…
library-ready = Library ready
library-recovered = Storage available; repeat any failed playlist operation
library-moved-waiting =
    { $count ->
        [one] { $count } moved file needs a decision in Settings, Library folders
       *[other] { $count } moved files need a decision in Settings, Library folders
    }
