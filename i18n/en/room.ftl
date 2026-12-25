## The Room renderer page (src/app/room_settings.rs) and the room geometry
## criteria it shows (src/room_package.rs). BS.1116-3, EBU Tech 3276, ITU-R,
## BS.2051 speaker labels, SHA-256 and SADIE II D1 are names. Numbers arrive
## already formatted, with their sign where it matters.

## Packages.

room-notice-importing = Importing room package…
room-notice-preparing-hrir = Preparing HRIR selection…
room-notice-imported = Imported { $name }
room-package-section = Room package
room-builtin-badge = Built-in · 48 kHz
room-custom-badge = Custom package
room-builtin-name = Balanced reference listening room v1
room-import = Import…
room-open-folder = Open folder
room-use-builtin = Use built-in
room-switch-note = Switching rooms works during playback.
room-filter-package = Room package
room-filter-hrir = SOFA, HRIR or multi-distance index
room-hrir = Room HRIR
room-hrir-builtin = Built-in SADIE II D1
room-hrir-default = Room package default
room-choose-hrir = Choose…
room-use-default = Room default
room-hrir-accepts = Accepts SOFA, prepared HRIR, or multi-distance index.

## Object input: objects enter the room as they are, or are mixed to virtual
## speakers first.

room-objects = Object input
    .hint = Direct uses each object's own position and distance in the room. Virtual speakers mixes the objects to fixed speakers with Triple Balance, and the room plays those. Head-locked objects then come from the speakers too. Programmes in discrete channels always keep their own layout. Changing this prepares a new output.
room-objects-direct = Direct
    .note = Each object from its own place
room-objects-speakers = Virtual speakers
    .note = Mixed to fixed speakers first
room-objects-discrete = Channels keep the source's { $layout }
room-array = Virtual speakers
    .note = Triple Balance, room only
    .hint = The speakers stand where the room package is calibrated for them. This layout is saved apart from the one in Speakers / System.
room-array-unused = Not used for direct objects
room-array-rate = 22.2 needs a 48 kHz programme
room-array-detail = Virtual speakers · { $layout }
room-array-step = Virtual speakers { $layout }
room-stage = Stage shows
    .note = Does not change the sound
    .hint = Speakers: what each virtual speaker plays after the mix, shown like a programme in discrete channels. Objects: their places and levels in the Scene.
room-stage-speakers = Speakers
room-stage-objects = Objects
room-stage-menu = Show virtual speakers

## Quality and scale.

room-quality = Room quality
room-scene-unit = Scene unit
    .hint = How many metres one unit of Scene distance spans in the room.
room-scale-automatic = Automatic
    .note = Each direction maps from listener to wall, less boundary clearance.
room-scale-short = Scales with the room
room-scale-fixed = Fixed
    .note = One distance in every direction; sources are kept inside the walls.
room-footer = Audio is resampled to the room's native rate when needed. Changing the room rate, quality, HRIR or scene units prepares a new output.

## Early and late fields.

room-direct-only = Direct only (Early & Late OFF)
room-overrides = Channels set apart: { $count }
room-global-only = Every channel follows the levels above
room-early = Early field
    .sub = Per bounce & early scatter
    .hint = Per reflection, relative to the room materials, up to full reflection. Also scales the room's early scatter.
room-late = Late field
    .sub = Reverberant tail energy
    .hint = Reverberant tail level relative to the room package.
room-apply-levels = Apply levels
room-revert = Revert
room-reset-levels = Reset levels
room-levels-changed = Changes not applied yet
room-levels-changed-note = Applying fades to the new levels
room-levels-applied = Levels applied
room-levels-applied-note = Changes wait here until they are applied
room-per-channel = Per-channel levels
room-link-lr = Link left and right
    .hint = The other side of the pair follows
room-bed-note = Channels and virtual speakers by BS.2051 label · direct objects follow global
room-layout-tab = { $layout } ({ $channels } ch)
room-layer-all = All
room-layer-mid = Mid
room-layer-upper = Upper
room-layer-bottom = Bottom
room-overrides-note = Kept by BS.2051 speaker label, shared by the layouts. LFE bypasses room reflections.
room-lfe-note = { $channels } full-range + { $lfe }
room-column-speaker = Speaker
room-side-left = Left and centre
room-side-right = Right
room-column-early = Early
room-column-late = Late
room-reset-speaker = Reset speaker to unity

## Screens.

room-screen-mapping = Screen mapping
    .note = Moves screen-referenced objects onto the screen
room-reproduction = Reproduction screen
    .hint = The screen this programme is watched on. Screen-referenced objects move from the reference screen onto it; everything else stays where it is.
room-reproduction-note = The screen it is watched on
room-reference = Reference screen
    .hint = The screen the programme was mixed against. Standard is the ITU-R reference: straight ahead, 58° wide, 1.78:1.
room-reference-note = The screen it was mixed on
room-reference-standard = Standard 58°
room-reference-custom = Custom
room-apply = Apply
room-copy-json = Copy as JSON
    .hint = mradm.screen-config v1, the form MacinRender's --screen-config option reads
room-not-applied = Not applied yet
room-screens-applied = Screens applied
room-screens-match = Both screens match, so nothing moves
room-screens-note = For screen-referenced objects. Applying prepares a new output
room-coordinates = Coordinates
room-coordinates-note = What the numbers below are in
room-polar = Polar
room-cartesian = Cartesian
room-aspect-ratio = Aspect ratio
    .hint = Width over height
room-azimuth = Azimuth
    .hint = Of the screen's centre; positive is to the left
room-elevation = Elevation
    .hint = Of the screen's centre; positive is up
room-distance = Distance
    .hint = From the listener to the screen's centre, in Scene units
room-width = Width
    .angle = The angle the screen spans, seen from the listener
    .along-x = Along X, in Scene units
room-x-hint = Of the screen's centre; positive is to the right
room-y-hint = Of the screen's centre; positive is to the front
room-z-hint = Of the screen's centre; positive is up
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
    .hint = The farthest a source can sit in that direction, at its worst azimuth, before the renderer moves it inside the walls along its own direction.
room-details = Room geometry
room-geometry-only = Geometry only. Decay and early reflections are for the package's acoustic report to state; background noise, room response and listening level belong to the headphones and the room you listen in.
room-unit-in-room = Scene unit in this room
room-ear-level = ear level
room-overhead = overhead
room-unit-clears-every-wall = At { $metres } m, unit distance clears every wall
room-unit-pulled = At { $metres } m, the walls pull in unit distance at { $directions }
room-unit-gain = Unit distance plays { $gain } dB against the room's { $reference } m reference
room-unit-gain-range = Unit distance plays { $far } to { $near } dB against the room's { $reference } m reference
room-unit-gain-title = Unit distance gain
room-automatic-reach = Automatic: unit distance reaches each wall, { $clearance } m short of it
room-wall-front = Front
room-wall-back = Back
room-wall-left = Left
room-wall-right = Right
room-wall-up = Up
room-wall-down = Down

## Room facts.

room-fact-room = Room
room-published = ✓ Published preset { $id }
room-not-published = Not a published preset
room-fact-package-hint = Recognised by the SHA-256 of room.json, byte for byte. The manifest pins the hash of every component, and the renderer checks them when it loads the room.
room-copy = Copy SHA-256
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
    .note = Shorter filters, lower CPU use
room-quality-short-full = Full
    .note = Full room filters

room-unit-scale = Metres per unit

room-matrix-layout = Matrix layout
room-matrix-layer = Speaker layer
room-matrix-layer-note = Filters the table only

room-criteria = Room criteria
room-ratios = Ratios
room-heights = Height ratios
room-integer = Integer ratios
room-centre = Centre
