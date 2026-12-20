## The Room renderer page (src/app/room_settings.rs) and the room geometry
## criteria it shows (src/room_package.rs). BS.1116-3, EBU Tech 3276, ITU-R,
## BS.2051 speaker labels, SHA-256 and SADIE II D1 are names. Numbers arrive
## already formatted, with their sign where it matters.

## Packages.

room-notice-importing = Importing room package…
room-notice-preparing-hrir = Preparing HRIR selection…
room-notice-imported = Imported { $name }
room-package-section = Room Package & HRIR
room-builtin-badge = Built-in · 48 kHz
room-custom-badge = Custom package
room-builtin-name = Balanced reference listening room v1
room-import = Import room package…
room-open-folder = Open rooms folder
room-use-builtin = Use built-in room
room-switch-note = Switching rooms works during playback.
room-filter-package = Room package
room-filter-hrir = SOFA, HRIR or multi-distance index
room-hrir = Room HRIR
room-hrir-builtin = Built-in SADIE II D1
room-hrir-default = Room package default
room-choose-hrir = Choose HRIR…
room-use-default = Use room default
room-hrir-accepts = Accepts SOFA, prepared HRIR, or multi-distance index.

## Quality and scale.

room-quality = Room quality
room-quality-light = Light acoustics (lower load)
    .note = Reduces CPU use with shorter filters and fewer early reflections.
room-quality-realtime = Full acoustics (higher load)
    .note = Full room filters with staggered reflection updates.
room-scene-section = Scene Unit & Room Geometry
room-scene-unit = Scene unit
    .hint = How many metres one unit of Scene distance spans in the room.
room-reset = Reset
room-scale-automatic = Automatic
    .note = Each direction maps from listener to wall, less boundary clearance.
room-scale-fixed = Fixed
    .note = One distance in every direction; sources are kept inside the walls.
room-footer = Audio is resampled to the room’s native rate when needed. Changing the room rate, quality, HRIR or scene units prepares a new output.

## Early and late fields.

room-levels-section = Early & Late Field Controls
room-direct-only = Direct only (Early & Late OFF)
room-overrides = { $count } ch overrides
room-global-only = Global only
room-global-fields = Global acoustic fields
    .note = Toggle either field off directly for dry auditioning, or trim -30..+6 dB
room-early = Early reflections
    .sub = Per bounce & early scatter
    .enable = Enable early reflections
    .hint = Per reflection, relative to the room materials, up to full reflection. Also scales the room’s early scatter.
room-late = Late field
    .sub = Reverberant tail energy
    .enable = Enable late field
    .hint = Reverberant tail level relative to the room package.
room-apply-levels = Apply levels
room-revert = Revert
room-reset-levels = Reset levels
room-per-channel = Per-channel Early / Late
room-link-lr = Link L/R pairs
    .hint = Adjusting a left or right speaker automatically mirrors its symmetric pair.
room-bed-note = Bed speakers by BS.2051 label · dynamic objects follow global
room-layout-tab = { $layout } ({ $channels } ch)
room-layer-all = All
room-layer-mid = Mid
room-layer-upper = Upper
room-layer-bottom = Bottom
room-overrides-note = Overrides are keyed by BS.2051 speaker label (shared across layouts). LFE bypasses room reflections.
room-lfe-note = { $layout } · { $channels } full-range + { $lfe }
room-speaker-table = Speaker table
room-column-speaker = Speaker
room-column-early = Early
room-column-late = Late
room-column-reset = Reset
room-reset-speaker = Reset speaker to unity

## Screens.

room-screen-mapping = Screen mapping
    .note = Move screen-referenced objects onto reproduction screen
room-reproduction = Reproduction screen
    .hint = The screen this programme is watched on. Screen-referenced objects move from the reference screen onto it; everything else stays where it is.
room-reference = Reference screen
    .hint = The screen the programme was mixed against. Standard is the ITU-R reference: straight ahead, 58° wide, 1.78:1.
room-reference-standard = Standard (ITU-R 58°)
room-reference-custom = Custom
room-apply = Apply
room-copy-json = Copy as JSON
    .hint = mradm.screen-config v1, the form MacinRender's --screen-config option reads
room-not-applied = Not applied yet.
room-screens-match = The reproduction screen matches the reference, so nothing moves.
room-screens-note = Applies only to screen-referenced objects. Screens are fixed for an output, so applying prepares a new one.
room-coordinates = Coordinates
room-polar = Polar
room-cartesian = Cartesian
room-aspect-ratio = Aspect ratio
    .hint = Width over height.
room-azimuth = Azimuth
    .hint = Of the screen's centre; positive is to the left.
room-elevation = Elevation
    .hint = Of the screen's centre; positive is up.
room-distance = Distance
    .hint = From the listener to the screen's centre, in Scene units.
room-width = Width
    .angle = The angle the screen spans, seen from the listener.
    .along-x = Along X, in Scene units.
room-x-hint = Of the screen's centre; positive is to the right.
room-y-hint = Of the screen's centre; positive is to the front.
room-z-hint = Of the screen's centre; positive is up.
room-spans = Spans azimuth { $right }° to { $left }°, elevation { $bottom }° to { $top }°

## Geometry.

room-geometry-title = BS.1116-3 · EBU Tech 3276 room geometry
room-passed = { $passed } / { $total } passed
room-clears-walls = Clears all walls
room-pulled = Pulled ({ $count })
room-unit-clear = Unit distance clear
room-pulled-in = Pulled in by walls
room-dimensions = Dimensions
room-lwh = L × W × H
room-floor-area = Floor area
room-volume = Volume
room-acoustic-volume = Acoustic volume
room-clearance = Clearance
room-details = Room geometry details
room-geometry-only = Geometry only. Decay and early reflections are for the package's acoustic report to state; background noise, room response and listening level belong to the headphones and the room you listen in.
room-unit-in-room = Scene unit in this room
room-ear-level = ear level
room-overhead = overhead
room-unit-clears-every-wall = At { $metres } m, unit distance clears every wall
room-unit-pulled = At { $metres } m, the walls pull in unit distance at { $directions }
room-clear-up-to = Clear up to { $reaches }
    .hint = The farthest a source can sit in that direction, at its worst azimuth, before the renderer moves it inside the walls along its own direction.
room-unit-gain = Unit distance plays { $gain } dB against the room's { $reference } m reference
room-unit-gain-range = Unit distance plays { $far } to { $near } dB against the room's { $reference } m reference
room-automatic-reach = Automatic: unit distance reaches each wall, { $clearance } m short of it
room-wall-front = Front
room-wall-back = Back
room-wall-left = Left
room-wall-right = Right
room-wall-up = Up
room-wall-down = Down

## Room facts.

room-fact-room = Room
room-fact-package = Package
    .hint = Recognised by the SHA-256 of room.json, byte for byte. The manifest pins the hash of every component, and the renderer checks them when it loads the room.
room-published = ✓ Published preset { $id }
room-not-published = Not a published preset
room-copy = Copy
room-fact-size = Size
    .hint = Front–back × left–right × height
room-fact-listener = Listener
    .hint = From the room's corner: front–back, left–right, height
room-fact-floor-volume = Floor · volume
room-fact-absorption = Absorption
    .hint = The share of early-reflection energy each surface absorbs in the room model, averaged over its eight bands. A parameter of the hybrid model, not a building material.
room-treatment-regions = { $count } local treatment regions
room-uniform-absorption = { $value } on every surface and band
room-surface-back = back
room-surface-front = front
room-surface-right = right
room-surface-left = left
room-surface-floor = floor
room-surface-ceiling = ceiling
room-fact-calibration = Speaker calibration
room-fact-tm = Nominal Tm
    .hint = 0.25 · (V / 100 m³)^⅓, the centre of the BS.1116-3 / EBU Tech 3276 tolerance mask; the range is its 200 Hz – 4 kHz part. A target for the package's decay, not a measurement of it.

## Room geometry criteria.

room-criterion-floor-area = Floor area 30–70 m² for multichannel
room-criterion-height-ratios = l/h < 3 and w/h < 3
room-criterion-integer = No ratio within ±5 % of an integer
room-criterion-centre = Listener on the left–right centre line
room-criterion-near-integer = { $ratio } is { $percent } % from { $integer }
room-criterion-off-centre = { $metres } m off centre

room-quality-short-light = Light
room-quality-short-full = Full

room-unit-scale = m/unit

room-matrix-layout = Matrix layout
room-matrix-layer = Speaker layer

room-acoustics = Nominal Tm & absorption
room-criteria = Room criteria
room-ratios = Ratios
room-heights = Height ratios
room-integer = Integer ratios
room-centre = Centre
