## The main window (src/app.rs): header, scene, meter bank and transport.

## Header.

header-output-device = Output device
header-audio-settings = Audio settings
header-visual-settings = Visual settings
header-demo = Demo
header-about = About
device-system-default = System default
device-system-default-with = System default · { $device }
device-output-unavailable = Spatial output unavailable
device-preferred-unavailable = Preferred unavailable · { $device }
device-default-suffix = { $device } · default
device-static-dynamic = { $fixed } static + { $dynamic } dynamic · fixed orientation
device-dynamic-slots = { $slots } dynamic-object slots available
device-select-scene = Select a decoded scene to activate
device-default-too-small = System default cannot provide { $required } dynamic objects
device-too-small = Needs { $required } dynamic objects; endpoint provides { $available }

## Playback modes as the interface names them. The backend keeps its own
## English labels for the text it writes on its threads.

mode-automatic = Automatic
mode-windows-passthrough = Windows object passthrough
mode-system-spatial = System spatial audio
mode-software-binaural = Software binaural
mode-automatic-short = Auto
mode-windows-passthrough-short = Objects
mode-system-spatial-short = System
mode-software-binaural-short = Binaural

## The source sidebar.

sidebar-source = Source
sidebar-bitstream-info = Bitstream info
sidebar-loading-playlist = Loading playlist…
sidebar-retry = Retry

## The scene header.

scene-title = Object scene
scene-stand-up = Stand up
scene-sit-down = Sit down
scene-panel = Panel
scene-panel-hint = Show or hide the lyrics inspector
scene-export-short = Export…
scene-export = Export Video…
scene-diagnostics = Playback diagnostics
scene-options-warning = Scene options · output compatibility warning
scene-options = Scene options and diagnostics
scene-recenter = Recenter
scene-recenter-hint = Recenter listening direction
scene-fallback-objects = { $count } object(s) use fixed-scene fallback · see diagnostics
scene-head-unsupported = This output cannot keep individual sounds attached to your head.
scene-use-binaural = Use software binaural

## Reference-frame counts beside the scene title.

count-scene = Scene relative
count-scene-short = Scene
count-scene-hint = Objects fixed in the scene at the current playback position, including unspecified policies and scene-relative fallbacks. Includes objects beyond the view limit; excludes LFE.
count-head = Head locked
count-head-short = Head
count-head-hint = Objects with a head-relative policy at the current playback position. Includes objects beyond the view limit; excludes LFE.
count-silent = Silent
count-silent-hint = Objects with sustained zero post-gain samples in the selected meter window. Counts only the objects the view can draw; excludes LFE. Their gain rings stay on the floor.

## The stage.

stage-more-not-shown = +{ $count } more not shown
camera-iso = ISO
camera-top = TOP
camera-back = BACK
camera-side = SIDE
camera-listener = POV
camera-listener-hint-turns = Drag to turn the view and the sound together. Release to keep that direction. Double-click to face front
camera-listener-hint-tracking = The camera follows your head. Drag to adjust the view while sound keeps following the sensor. Double-click to realign
camera-listener-hint-view = Drag to look around. Release to keep that direction. Double-click to face front
camera-reset = RESET
camera-next-hint = { $key } goes to the next view
camera-view = View
camera-to-perspective = Switch to perspective projection
camera-to-orthographic = Switch to orthographic projection

## The metric strip above the stage.

metric-objects = Objects
metric-presentation = presentation { $index }
metric-lfe = LFE
metric-lfe-channel = Channel 0
metric-position = Position
metric-position-ready = READY
metric-position-wait = WAIT
metric-oamd-pending = OAMD pending
metric-updates = { $count } in-frame updates
metric-buffer = Buffer
metric-buffer-offline = Scene FIFO offline
metric-buffer-frames = { $buffered } / { $capacity } frames
phase-unavailable = Unavailable
phase-idle = Idle
phase-opening = Opening
phase-seeking = Seeking
phase-buffering = Buffering
phase-ready = Ready
phase-end-of-stream = End of stream
phase-failed = Failed

## The meter bank.

bank-title = Meter bank
bank-unit-hint = Showing { $current }

    Click for { $other }
bank-fast = dBFS, a 30 ms window with meter ballistics — the same reading the scene draws.
bank-momentary = LUFS-M, 400 ms momentary channel loudness for the scene and meter bank.
bank-legend = tick = gain · line = peak · red = clip
bank-nothing = Nothing playing
bank-beyond-limit = +{ $count } beyond the view limit
bank-lfe-hint = { $name } · independent low-frequency channel
bank-row-channel = Channel { $label } · element { $element }
bank-row-object = Object { $label } · element { $element }
bank-row-levels = peak { $peak } { $unit } · gain { $gain } dB
bank-row-clipped = clipped: a sample reached full scale

## The transport.

transport-previous = Previous playlist item
transport-next = Next playlist item
transport-backward = Back 5 seconds
transport-forward = Forward 5 seconds
transport-play = Play
transport-pause = Pause
transport-mute = Mute
transport-unmute = Unmute
transport-volume = Volume: { $percent }%
transport-openjoc-hint = Experimental third-party E-AC-3 decoder
transport-play-once = Play once
transport-play-once-hint = Play the demo once, then stop
playback-sequential = Sequential
playback-repeat-one = Repeat one
playback-repeat-all = Repeat all
playback-shuffle = Shuffle
playback-sequential-hint = Play the list once, then stop
playback-repeat-one-hint = Repeat the current item
playback-repeat-all-hint = Repeat the entire playlist
playback-shuffle-hint = Choose a different item at random
