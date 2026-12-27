## The Export Video window (src/app/export_window.rs, its inspector and timeline).
## What goes into the exported file stays English: its default title and file
## name, and anything drawn into the frames. Codec, colour and container names
## (HEVC, ProRes, Dolby Vision, HLG, Rec.709, AAC, ALAC, FLAC, MSAA, x265,
## ffmpeg) are names, and Az / El are the angle abbreviations the scene uses.
## Encoder and worker errors come through as they are.

export-window-title = Export Video — { $title }
export-video = Export Video

## Preview.

export-composition = Composition preview
export-headroom-full = Headroom { $headroom }× · 1:1
export-headroom-compressed = Headroom { $headroom }× · compressed, needs { $needed }×
export-hdr-requesting = Requesting HDR display…
export-sdr-preview = SDR preview · HDR levels unavailable
export-lyrics-page = Lyrics page
export-orbit-hint = Drag to orbit · Scroll to zoom
export-reading-duration = Reading source duration…
export-duration-unavailable = Source duration unavailable
export-preparing-preview = Preparing preview…
export-pan-start = Pan · Start
export-pan-end = Pan · End
export-cancel = Cancel
export-discard-angle = Discard this angle (Esc)
export-use-angle = Use this angle

## The footer.

export-choose = Choose…
export-show-in-explorer = Show in Explorer
export-reveal-in-finder = Reveal in Finder
export-video-filter = Video
export-replace = Replace video?
    .action = Replace
export-estimate = { $frames } frames · { $duration } · ~{ $size } MB
export-plus-original = + original audio
export-binaural-only = Binaural only
export-preparing = Preparing export…
export-stop = Stop
export-progress = { $stage } · { $frames } / { $total } frames
export-speed = { $speed }× realtime   ·   { $remaining }s remaining
export-complete = Export complete
export-confirm-angle = Confirm or cancel the angle before exporting.
export-unsupported-msaa = Unsupported MSAA. Change it in Output → Advanced encoder.
export-original-needs-full = Original audio requires a full source track.
export-preset-applied = { $preset } applied
export-mov-lossless = MOV lossless track · ALAC 24-bit

## Export stages the encoder thread reports. An encoder's own name shows as it is.

export-stage-measuring-both = Measuring Dolby Vision and stereo loudness
export-stage-measuring-dv = Measuring Dolby Vision
export-stage-measuring-loudness = Measuring stereo loudness
export-stage-encoder = Preparing encoder
export-stage-clip-history = Preparing clip history
export-stage-finalizing = Finalizing
export-stage-muxing = Muxing original audio
export-stage-complete = Complete

## HDR levels.

export-capped = { $value } → capped
    .hint = Peak caps this level. The stored value returns with a higher Peak.
export-lyric-white = Lyric white
export-credits-white = Credits white
export-cover-white = Cover white
export-lyric-highlight = Lyric highlight
export-stage-paper = Stage paper
export-meter-panel = Meter panel
export-link = Link
    .hint = Follow the stage paper.
export-objects-peak = Objects peak
export-trails-peak = Trails peak
export-meter-tips = Meter tips
export-rolloff = Highlight roll-off
export-rolloff-hue = Pure hue
    .note = Preserve hue as the strongest primary reaches Peak.
export-rolloff-luminance = True nit (warm glow)
    .note = Match luminance by adding white above Peak.

## The inspector's tabs and Scene page.

export-tab-scene = Scene
export-tab-color = Color & HDR
export-tab-output = Output
export-camera = Camera & motion
export-ortho = Ortho
export-persp = Persp
export-sync-camera = Sync from player
export-view-iso = Iso
export-view-back = Back
export-view-side = Side
export-view-top = Top
export-view-listener = POV
export-listener-note = The listener in the binaural track turns with this camera.
export-motion-static = Static
export-motion-sway = Sway
export-motion-orbit = 360° orbit
export-motion-pan = 2-point pan
export-drag-view = Drag the preview to set the view.
export-sway-yaw = Yaw ±°
export-sway-pitch = Pitch ±°
export-period = Period (s)
export-curve = Curve
export-curve-sine = Sine
export-curve-ease = Ease²
export-curve-linear = Linear
export-pitch-wave = Pitch wave °
export-clockwise = Clockwise
export-edit-start = Edit start
export-edit-end = Edit end
export-view = View
export-swap = Swap start & end
export-overlays = Stage overlays
export-objects-hidden = Hide objects is enabled on the lyrics display.
export-object-ids = Object IDs
    .hint = Show channel names or object numbers on the faces.
export-include-level = Include level
export-trails = Trails
    .hint = Trails and ground marks
export-meters = Meters
export-bottom = Bottom
export-right = Right
export-fast = Fast
export-hud = Title and timecode
export-room = Physical room
export-plan = Plan of the surroundings
export-loading-lyrics = Loading lyrics and cover…
export-lyrics-cover = Lyrics & cover
export-cover-badge = Cover in upper left
export-timing-offset = Export timing offset
export-static-line = Static line

## Color & HDR.

export-color-pipeline = Color pipeline
export-sdr-note = Rec.709 standard dynamic range. Switch to HDR to adjust paper white and highlight levels.
export-peak = Peak
export-paper = Paper
    .hint = Set stage and meter panel white together, in nits.
export-element-levels = HDR element levels
export-reset-levels = Reset levels

## Output.

export-presets = Quick export presets
export-preset-web = Web 1080p60 SDR
export-preset-dolby = 4K60 Dolby Vision
export-preset-vertical = Vertical 9:16
export-preset-master = ProRes 422 Master
export-video-format = Video format
export-resolution = Resolution
export-frame-rate = Frame rate
export-quality = Quality
export-quality-standard = Standard
export-quality-high = High
export-quality-archival = Archival
export-audio-track = Audio track
export-audio-binaural = Binaural
export-audio-original = Original
export-audio-dual = Dual
export-audio-video-only = Video only
export-demo-no-original = The demo has no original audio stream.
export-original-needs-full-range = Original and Dual require Full to preserve spatial audio across frame boundaries.
export-original-copied = Original audio is copied. The controls below affect only the binaural track.
export-original-only = Copy the original audio without re-encoding, normalization or headphone processing.
export-renderer = Renderer
export-codec = Codec
export-include-hptf = Include headphone HpTF
export-normalize = Normalize clip to −14 LUFS
export-track-1 = Track 1
export-track-2 = Track 2
export-default-track = Default
export-alternate-group = Alternate audio group
export-encoder-auto = Auto
export-advanced = Advanced encoder   ·   { $samples }× MSAA · { $encoder }
export-hardware-first = Auto · hardware first
export-external-x265 = External x265
export-browse = Browse…

## The timeline.

export-set-in = Set In
export-set-out = Set Out
export-set-hint = Use the current position as the trim point
export-previous-frame = Previous frame
export-next-frame = Next frame
export-play = Play
export-pause = Pause
export-play-hint = Play or pause the preview (Space)
export-reset = Reset
export-reset-hint = Return to the start of the range
export-clip = Clip
export-full = Full
export-duration = Dur { $duration }
export-reset-clip = Reset clip
export-in = In
export-out = Out
export-position-hint = { $seconds } s · Drag or enter seconds or mm:ss

export-settings = Export settings
export-file = Output file
export-projection = Projection
export-view-presets = View
export-meter-position = Position
export-meter-unit = Meter units
