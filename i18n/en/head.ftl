## The Head tracking page of the settings window (draw_head_page in src/app.rs)
## and the head puck in the scene header (src/app/head_puck.rs). AirPods and
## PoseBridge are names.

head-system = Head orientation is controlled by the system spatializer.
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
head-source-off = Fixed orientation
head-tag-system = System
head-tag-automatic = Auto
head-tag-posebridge = PoseBridge
head-tag-off = Fixed

## The head preview's camera.

head-camera-iso = 3/4 View
head-camera-front = Front
head-camera-side = Side
head-camera-top = Top

## The tracker's state.

head-status-bridge-active = PoseBridge tracking
head-status-bridge-waiting = Connect a PoseBridge sensor
head-status-bridge-frozen = PoseBridge stale · orientation frozen
head-status-fixed = Fixed orientation
head-status-held = Orientation held · H to resume
head-status-system = Orientation controlled by the system
head-status-manual = Manual orientation
head-status-airpods = AirPods tracking
head-status-waiting = Waiting for AirPods · manual active
head-status-denied = Motion permission denied · manual active
head-status-disconnected = AirPods unavailable · manual active
head-status-missing-bundle = AirPods motion requires the packaged app · manual active

## PoseBridge summary on the Head tracking page. The device window is separate.

head-bridge-output = To track a sensor, select { mode-software-binaural } or { mode-windows-passthrough }.
head-bridge-panel = Device panel…
head-bridge-recenter = Recenter listening direction
head-bridge-scanning = Looking for devices…
head-bridge-inspecting = Reading device configuration…
head-bridge-operating = Applying a device operation…
head-bridge-magnetic = Reading the magnetic field · not tracking
head-bridge-stopping = Finishing…
head-bridge-failed = Device operation failed

## The puck. Angles arrive rounded to whole degrees.

head-angles = Yaw { $yaw }° · Pitch { $pitch }° · Roll { $roll }°
head-puck-hint-turnable =
    Drag to turn · double-click to recentre · right-click for the source
    R recentre · H hold · arrow keys turn, with Shift by 1°
head-puck-hint-sensor =
    Double-click to recentre the sensor · right-click for the source
    R recentre · H hold

head-view = Preview view
head-status = Tracking status
head-presets = Presets

head-preview-note = Choose the view of the listener preview.
head-manual-note = Turn the preview or adjust the sliders.
head-airpods-note = Use headphone motion data.
head-fixed-note = Face straight ahead.

head-pose = Pose
