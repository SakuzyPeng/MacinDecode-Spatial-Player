## Loudness normalization in the stage sidebar, playback bar, the Output
## & Mode page (src/app/leveling.rs), and Manage playlists → Measure loudness
## (src/playlist_ui/measurements.rs). LUFS and true-peak are unit names.
## Analysis errors come from the worker and stay as they are.

leveling-title = Loudness normalization
leveling-off = Off
leveling-wait = Wait
leveling-fast = Fast
leveling-target = Target loudness
leveling-headroom = True-peak headroom
leveling-boost = Maximum boost { $db } dB
leveling-measured = Measured loudness
leveling-peak = True peak
leveling-gain = Gain { $db } dB
leveling-off-note = Keep the original level
leveling-wait-note = Measure before playback
leveling-fast-note = Play first, then fade in the gain
leveling-description = Wait measures before playback. Fast starts at the original level and fades in the measured gain over one second. Peak protection starts once the gain is applied. Both use saved results from the first frame.
leveling-measurement = Measurement
leveling-route-windows = Reference speakers
leveling-route-objects = 7.1.4 for objects
leveling-route-system = Speaker signal
leveling-route-before = Before system spatialization
leveling-route-binaural = Binaural
leveling-route-facing = Facing forward
leveling-route-compensated = Facing forward with current HpTF

## The status line.

leveling-ready-next = Ready to measure the next track
leveling-measuring = Measuring track loudness…
leveling-measuring-percent = Measuring track loudness · { $percent }%…
leveling-result = { $summary } · Gain { $gain } dB
leveling-saved = Saved result
leveling-not-saved = Not saved ({ $error })
leveling-failed = Original level · { $message }

## Measure loudness, per playlist.

measure-loudness = Measure loudness
measure-cancel = Cancel
measure-start = Start
measure-note = Uses each engine's current settings. Saved measurements are skipped.
measure-tracks-outputs = { $tracks } tracks × { $outputs } outputs
measure-progress = { $completed }/{ $total } · { $cached } cached · { $failed } failed · { $state }
measure-running = { $count } running
measure-cancelled = Cancelled
measure-done = Done
measure-first-errors = First 20 errors
measure-show-errors = Show errors

leveling-reference = Reference levels
leveling-track = Current track
leveling-applied-gain = Applied gain
leveling-limit = Ceiling { $db } dBTP
