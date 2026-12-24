## The Head tracking page of the settings window (draw_head_page in src/app.rs)
## and the head puck in the scene header (src/app/head_puck.rs). AirPods and
## PoseBridge are names.

head-system = Head orientation is controlled by the system spatializer
head-orientation = Head orientation
head-euler = Orientation (Euler)
head-yaw = Yaw
head-pitch = Pitch
head-roll = Roll
head-preset-left = Left
head-preset-right = Right
head-preset-up = Up
head-preset-tilt = Tilt
head-recenter = Recenter
head-drag-hint = Drag for yaw and pitch · Shift+drag for roll · Double-click to recenter

## Where the orientation comes from: the full name, then the settings sidebar's tag.

head-source-automatic = Auto · AirPods / manual
head-source-manual = Manual
head-source-airpods = AirPods
head-source-posebridge = PoseBridge sensor
head-source-osc = OSC head tracker (/ypr)
head-source-off = Fixed orientation
head-tag-system = System
head-tag-automatic = Auto
head-tag-posebridge = PoseBridge
head-tag-osc = OSC
head-tag-off = Fixed

## The head preview's camera.

head-camera-iso = 3/4
head-camera-front = Front
head-camera-side = Side
head-camera-top = Top

## The tracker's state.

head-status-bridge-active = PoseBridge tracking
head-status-bridge-waiting = Connect a PoseBridge sensor
head-status-bridge-frozen = PoseBridge stale · orientation frozen
head-status-osc-waiting = Waiting for OSC /ypr
head-status-osc-active = OSC tracking
head-status-osc-frozen = OSC timed out · orientation frozen
head-status-osc-busy = UDP port in use · choose another port
head-status-osc-error = OSC input failed · retrying
head-status-fixed = Fixed orientation
head-status-held = Orientation held
head-status-held-key = Orientation held · { $key } to resume
head-status-system = Orientation controlled by the system
head-status-manual = Manual orientation
head-status-airpods = AirPods tracking
head-status-waiting = Waiting for AirPods · manual active
head-status-denied = Motion permission denied · manual active
head-status-disconnected = AirPods unavailable · manual active
head-status-missing-bundle = AirPods motion requires the packaged app · manual active

## OSC head tracking

head-osc-note = Dolby Atmos Renderer /ypr format
head-osc-port = UDP port
head-osc-format = /ypr ,fff · yaw, pitch and roll in degrees
head-osc-address = Listening address
head-osc-network = Allow network input
head-osc-network-note = All IPv4 interfaces until you quit
head-osc-network-hint = Use only on a trusted network. Send to this computer’s local IPv4 address
head-osc-expiry = Freeze the current orientation after this long without a valid /ypr message

## PoseBridge status in the Head tracking page.

head-bridge-output = To track a sensor, select { mode-software-binaural } or { mode-windows-passthrough }
head-bridge-scanning = Looking for devices…
head-bridge-inspecting = Reading device configuration…
head-bridge-operating = Applying a device operation…
head-bridge-magnetic = Reading the magnetic field · not tracking
head-bridge-stopping = Finishing…
head-bridge-failed = Device operation failed

## The puck. Angles arrive rounded to whole degrees.

head-angles = Yaw { $yaw }° · Pitch { $pitch }° · Roll { $roll }°
head-puck-hint-turnable = Drag to turn · double-click to recentre · right-click for the source
head-puck-hint-sensor = Double-click to recentre the sensor · right-click for the source
head-puck-key-recenter = { $key } recentre
head-puck-key-hold = { $key } hold
head-puck-key-turn = { $keys } turn, with Shift by 1°
head-puck-key-arrows = arrow keys turn, with Shift by 1°

head-view = Preview view
head-status = Tracking status
head-presets = Presets

head-preview-note = Where the preview looks from
head-manual-note = Turn the preview or adjust the sliders
head-airpods-note = Use headphone motion data
head-fixed-note = Face straight ahead

head-pose = Pose
