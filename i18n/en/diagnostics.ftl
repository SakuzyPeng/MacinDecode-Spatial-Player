## The stage's diagnostics (src/app/diagnostics.rs), on screen and as copied text.
## Container names (raw AC-4, ISO BMFF, APAC / CAF…), the endpoint name, the
## Atmos helper status and output errors come from the decoder and the output
## as data and stay as they are.

diag-title = Playback diagnostics

## Content tracking.

diag-content-tracking = Content tracking
diag-scene-head = Scene / head relative
diag-unspecified = Unspecified · scene default
diag-unsupported = Unsupported · scene fallback
diag-issue = Object { $element }: { $issue }
diag-issue-reserved-operation = Reserved headphone operation mode { $value }
diag-issue-reserved-object = Reserved object headphone mode { $value }
diag-issue-missing-global = Missing global tracking control
diag-issue-unbound = No associated audio group
diag-issue-conflicting = Audio groups specify conflicting content policies
diag-issue-unknown = Unrecognized content tracking policy

## The decoder.

diag-section-decoder = Decoder
diag-container = Container
diag-not-connected = Not connected
# DecodeContainer::Generated: the demo is synthesised, not decoded.
diag-container-demo = built-in demo
diag-decoder-session = Decoder session
diag-scene-elements = Scene elements
diag-scene-elements-value = { $objects } objects + { $lfe } LFE
diag-decoded = Decoded AUs / frames
diag-scene-buffer = Scene buffer

## The output.

diag-section-output = Output
diag-backend-policy = Backend policy
diag-spatial-stream = Spatial stream
diag-endpoint = Endpoint
diag-dynamic-objects = Dynamic objects
diag-dynamic-objects-value = { $active } active / { $reserved } reserved / { $max } max
diag-scene-objects = Scene objects
diag-scene-objects-value = { $active } active / { $total } total
diag-clock = Playback clock
diag-queued = Queued output frames
diag-not-reported = Not reported
diag-playhead = Playhead, in frames
diag-render-updates = Render updates / frames
diag-object-buffers = Object buffers / positions
diag-underruns = Underruns
diag-atmos-helper = Atmos label helper

## Output phases.

diag-phase-unavailable = Unavailable
diag-phase-idle = Idle
diag-phase-initializing = Initializing
diag-phase-ready = Ready
diag-phase-playing = Playing
diag-phase-paused = Paused
diag-phase-ended = End of stream
diag-phase-failed = Failed

## Playback clocks.

diag-clock-unknown = Unavailable
diag-clock-callback = Callback estimate
diag-clock-system-media = System media clock
diag-clock-preview = Scene preview clock

## What the selected policy outputs, in the tip of its row.

diag-availability-automatic = Windows object passthrough / macOS system spatial audio
diag-availability-windows = Dynamic objects, discrete speakers and one static LFE
diag-availability-system = Speaker bed through the system spatializer
diag-availability-binaural = Stereo headphone output with SAF HRTF or Room
diag-error = Error: { $error }
