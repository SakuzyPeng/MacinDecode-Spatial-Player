## The inline PoseBridge tools (src/posebridge/ui.rs, ui/device.rs,
## ui/calibration.rs) and the labels it draws from the posebridge modules.
## PoseBridge, BLE, USB, SAVE, CALSW and sensor register names are names.
## Device and worker errors, and the operation records the sensor library
## writes, come through as they are. Numbers arrive formatted.

pb-tab-device = Device setup
pb-tab-maintenance = Maintenance
pb-tab-magnetic = Magnetic calibration
pb-tab-diagnostics = Diagnostics
pb-phase-idle = Not connected
pb-phase-tracking = Connected · tracking

## Tracking.

pb-listening-direction = Listening direction
pb-mounting-check = Mounting check
pb-enhancement = Sensor-side enhancement
    .hint = Uses matched timestamps and gyro when reliable.
pb-smoothing = Smoothing · ms
pb-freeze-after = Freeze after · ms
pb-age-enhanced = Expiry uses host age and trusted mapped age. Fixed link and audio delay remain unknown.
pb-age-ordinary = Age starts at host reception. BLE may deliver samples in batches.
pb-enhancement-normal = Ordinary tracking
pb-enhancement-warming = Warming up sensor timing
pb-enhancement-predicting = Enhanced tracking
pb-enhancement-quiet = Enhanced · low rotational activity
pb-enhancement-missing-timestamp = Ordinary · device timestamps unavailable
pb-enhancement-missing-gyro = Ordinary · same-frame angular velocity unavailable
pb-enhancement-clock-unstable = Ordinary · device clock unstable
pb-enhancement-inconsistent = Ordinary · gyro/pose disagreement
pb-enhancement-impact = Ordinary · acceleration outside the prediction range
pb-enhancement-stale = Frozen · motion data expired
pb-enhancement-held = Orientation held

## The mounting check.

pb-mounting-intro = Which sensor axis points where cannot be read off the three combo boxes. Move, and each motion says which one it used.
pb-mounting-connect = Connect or reconnect the selected sensor with these settings to check its mounting.
pb-stop = Stop
pb-start = Start
pb-capturing = { $seconds } s · { $degrees }° about { $axis } · { $clean }% clean
pb-seconds = { $seconds } s
pb-not-counted = This motion was not counted. Repeat it.
pb-turned-correct = Turned { $axis }, as it should
pb-turned-reversed = Turned { $axis } the other way — was the motion reversed?
pb-turned-wrong = Turned { $axis }, not { $expected }
pb-mounting-agrees = All three motions agree with this mounting.
pb-mounting-describes = These motions describe { $mounting }.
pb-use-mounting = Use this mounting
pb-use-mounting-note = This changes the setting only. Disconnect and connect again for the sensor to be read with it.
pb-refused-changed = Tracking or device settings changed. Repeat all three motions.
pb-refused-small = That was too small to read. Move further and repeat it.
pb-refused-mixed = That turned about more than one axis. Move about one at a time and repeat it.
pb-unresolved-incomplete = Perform all three motions.
pb-unresolved-not-an-axis = A motion named an axis that is not X, Y or Z.
pb-unresolved-same-axis = Two motions named the same sensor axis. Repeat them one at a time.
pb-unresolved-left-handed = These three are left-handed. Check the motion directions and repeat.
pb-motion-nod = Nod
pb-motion-shake = Shake
pb-motion-tilt = Tilt
pb-motion-nod-instruction = Look up, then return to level.
pb-motion-shake-instruction = Turn to look left, then return to centre.
pb-motion-tilt-instruction = Tip your head toward your right shoulder, then return.
pb-angle-pitch = Pitch
pb-angle-yaw = Yaw
pb-angle-roll = Roll
pb-axis-right = Right
pb-axis-forward = Forward
pb-axis-up = Up
pb-choose-axis = Choose axis

## Closing while an operation runs.

pb-close-title = Finish device operation before quitting
pb-close-magnetic = Magnetic calibration may still be active. End it before quitting; this does not save calibration.
pb-end-and-quit = End calibration and quit
pb-close-waiting = Waiting for the device operation. Cancelling does not undo a command already sent.
pb-cancel-and-quit = Cancel operation and quit
pb-return = Return to player

## Formats and commands.

pb-format-euler = Motion / Euler
pb-format-timestamp-euler = Timestamp + Euler
pb-format-timestamp-quaternion = Timestamp + quaternion
pb-format-gyro-quaternion = Timestamp + gyro + quaternion
pb-format-full-inertial = Timestamp + acceleration + gyro + quaternion · 20 Hz
pb-format-unknown = Unknown current format
pb-command-algorithm = Change fusion algorithm
    .effect = Changes six/nine-axis fusion and may change the reference direction. Verifies readback; no SAVE is sent.
pb-command-zero-yaw = Zero device yaw
    .effect = Requires six-axis mode; the player will not switch it automatically. Changes sensor reference without SAVE.
pb-command-angle-reference = Set device angle reference and save
    .effect = Sets the sensor's angle reference AND sends SAVE. Reference accuracy and power-cycle persistence require separate verification.
pb-command-accel = Calibrate accelerometer
    .effect = Keep the sensor level and motionless. Observed start/completion does not verify accuracy. No SAVE is sent.
pb-command-mag-start = Start magnetic calibration
    .effect = Starts magnetic calibration in the open session. It runs until you end it: turn the headset through every direction meanwhile. No SAVE is sent.
pb-command-mag-stop = End magnetic calibration
pb-command-save = Save current device settings
    .effect = Sends SAVE to the selected sensor. A sent command is not proof of power-cycle persistence.
pb-command-reset = Restore device defaults and save
    .effect = Restores and saves device defaults. This replaces the sensor configuration; readback verifies only known fields.
pb-command-other = Apply device settings
    .effect = Executes this operation on the selected sensor.

## Operation records and diagnostics. Values arrive as the library reports them.

pb-unknown = unknown
pb-operation-source = Source: { $source } · Operation { $id }
pb-operation-flags = Sent: { $sent } · Readback: { $readback } · Completion observed: { $completion }
pb-operation-persistence = Persistence: { $persistence }
pb-sensor-processing = Sensor processing
pb-connection-details = Connection details
pb-attitude = Sensor attitude: { $source }
pb-unavailable = Unavailable
pb-gyro = Head X/Y/Z gyro: { $x }, { $y }, { $z } °/s
pb-acceleration = Head X/Y/Z acceleration: { $x }, { $y }, { $z } g
pb-clock = Clock ready: { $ready } · drift { $drift } ppm
pb-excess = Estimated excess holding: { $milliseconds } ms
pb-prediction = Prediction: { $milliseconds } ms / { $degrees }° · gyro residual { $residual }°
pb-motion-samples = Motion samples: { $samples } · combined for presentation: { $combined } · history overruns: { $overruns }
pb-clock-note = Clock mapping cannot measure the unknown minimum link/fusion delay or audio output delay.
pb-host-age = Host reception age: { $milliseconds } ms
pb-acquisition = Acquisition: { $state }
pb-samples = Samples: { $rate } Hz · { $count } this session
pb-deliveries = Host deliveries: { $rate } Hz · { $total } total · up to { $frames } frames per delivery
pb-reconnects = Reconnects: { $reconnects } · Invalid poses: { $invalid }
pb-sample-clock = Sample clock: { $kind } · { $milliseconds } ms · epoch { $epoch }
pb-sample-time-unavailable = Device sample time: unavailable
pb-device-time-note = Device time is unsynchronized. Host age excludes sensor, USB/BLE and audio delay.
pb-configuration-valid = Configuration observation valid: { $valid } · firmware { $firmware }
pb-no-device-accessed = No device has been accessed.

## The connection bar and the Device page.

pb-no-device-selected = No device selected
pb-disconnect = Disconnect
pb-close-session = Close session
pb-cancel-operation = Cancel operation
pb-connect = Connect
pb-magnetic-active = Magnetic calibration may be active
pb-end-calibration = End calibration
pb-choose-output = Select PoseBridge and a supported output mode in Head tracking.
pb-choose-sensor-and-mounting = Choose a sensor and set its mounting in Device setup.
pb-sensor = Sensor
pb-bluetooth = Bluetooth LE
pb-usb = USB serial
pb-scan = Scan
pb-choose-device = Choose device
pb-remembered = Remembered: { $device }
pb-baud = Baud
pb-ble-throughput = Request higher BLE throughput (Windows 11+)
pb-mounting = Mounting
pb-mounting-axes = Sensor axes pointing toward head right, forward and up
pb-mounting-right-handed = Use a right-handed axis mapping.
pb-acquisition-section = Acquisition
pb-input-automatic = Read current stream format
pb-input-registers = Poll quaternion registers
pb-next-connection = Device selection and mounting take effect on the next connection.
pb-stream = Stream
pb-sample-rate = Sample rate
pb-output-format = Output format
pb-fusion = Fusion
pb-nine-axis = Nine-axis
pb-six-axis = Six-axis
pb-fusion-note = Nine-axis also uses the magnetometer. Applying a mode can change the sensor's reference direction.
pb-enhanced-data = Enhanced tracking data
pb-keeps-rate = { $format } · keeps the selected rate
pb-prepare-enhanced = Prepare enhanced data
pb-prepare-note = Stages the format and acquisition method until applied.
pb-read-settings = Read settings
pb-discard-edits = Discard edits
pb-apply-changes = Apply changes
pb-pending = { $count } pending
pb-device-value = ✓ Device value
pb-pending-change = • Pending change
pb-read-to-edit = Read settings to edit.
pb-disconnect-to-apply = Disconnect above to apply.
pb-apply-note = Apply writes and verifies; Flash save stays separate.
pb-readback-passed = Readback passed: { $settings }
pb-step-reading = Reading current settings
pb-step-verifying = Verifying all settings
pb-step-verified = All settings verified
pb-setting-rate = Sample rate
pb-setting-format = Output format
pb-setting-fusion = Fusion mode

## Maintenance.

pb-saved-settings = Saved device settings
pb-calibration-reference = Calibration and reference
pb-saved-note = These operations write the sensor's saved settings.
pb-calibration-note = No Flash write. Recenter above the preview.
pb-magnetic-calibration = Magnetic calibration…
pb-magnetic-own-page = Has its own page, which reads the field while it runs.
pb-device = Device: { $device }
pb-confirm = Confirm operation
pb-cancel = Cancel

## The Magnetic page.

pb-mag-session = Magnetic session
pb-mag-before = Before
pb-mag-during = During
pb-mag-after = After
pb-mag-opening = Opening the session and reading the sensor…
pb-mag-intro-title = Before you start
pb-mag-starting = Starting calibration · verifying by readback…
pb-mag-ending = Ending calibration · verifying by readback…
pb-mag-calibrating = Calibrating
pb-mag-end-only = Ending is the only operation while it runs, and it never times out: quitting waits for an end verified by readback.
pb-mag-external = The sensor is calibrating, and this session did not start it
pb-mag-external-note = Its own procedure or another program is changing its calibration, so every sweep so far was discarded: they describe the device from before it.
pb-mag-external-end = Ending it here ends that calibration too.
pb-mag-no-fresh = No fresh readings are arriving.
pb-mag-reading = Reading the field · no calibration running
pb-mag-fill-grid = Turn the headset until the grid fills. What a calibration changes is judged against this sweep.
pb-mag-without-before = Starting without it leaves the sweep after with nothing to compare.
pb-mag-start = Start calibration…
pb-mag-turn-slowly = Turn it slowly through every direction, with the sensor on the headset and a metre clear of steel and electronics.
pb-mag-end-verified = End verified by readback
pb-mag-end-unverified = The sensor reports the calibration over, but not through an end this session verified.
pb-mag-sweep-again = Sweep the grid once more: only readings taken after the end can say what it changed.
pb-mag-save-sent = SAVE sent. Whether it survives a power cycle is not verified.
pb-mag-nothing-saved = Nothing has been saved.
pb-mag-save = Save current device settings…
pb-mag-again = Calibrate again…
pb-mag-then-check = Reconnect and check that the listening direction holds in the preview. Spread measures only the consistency of the readings.
pb-mag-mounting = Mounting: { $mounting }
pb-mag-headset-axes = The grid and every instruction are drawn in headset axes, so a wrong mounting points each one the wrong way.
pb-mag-check-mounting = Check mounting
pb-mag-still-active = Calibration may still be active on { $device }. Open a session to watch it and end it there, or end it in the bar above.
pb-mag-closing = Closing the session…
pb-mag-closing-note = PoseBridge ends a calibration this session started before it lets go of the sensor.
pb-mag-failed = The session failed.
pb-mag-closed = The session is closed.
pb-mag-cleanup-ended = Closing ended the calibration this session had started:
pb-mag-cleanup-tried = Closing tried to end the calibration this session had started:
pb-mag-end-once-more = End calibration once more, in the bar above: only an end verified by readback clears the warning.
pb-mag-sweep-summary = { $sweep } · { $covered } / { $cells } directions · spread { $spread }
pb-mag-centre-suffix = centre offset { $offset }
pb-mag-open = Open magnetic session
pb-mag-waiting = Waiting for the last operation to finish.
pb-mag-choose-sensor = Choose a sensor in the sensor menu.
pb-mag-mounting-first = Set the sensor mounting first: calibration guidance is drawn in headset axes.
pb-mag-explain = A magnetic session reads the field the sensor reports while you turn the headset, and draws which directions it has come from.
pb-mag-explain-tracking = Head tracking stops for the whole session. The listening direction holds where it was.
pb-mag-explain-runs = A calibration runs until you end it. Nothing times out, and quitting waits for an end verified by readback.
pb-mag-explain-saving = Nothing is saved on its own. Saving is a separate step after the end, and yours to confirm.
pb-mag-prepare = To prepare
pb-mag-prepare-headset = Leave the sensor on the headset. The drivers' magnets are calibrated in with it; calibrated alone, it is wrong again once remounted.
pb-mag-prepare-hands = Take the headset off and turn it slowly in your hands. A neck reaches too few directions.
pb-mag-prepare-distance = Keep a metre from steel furniture, monitor arms, speakers, phones and laptops, or they are calibrated in as if they were the Earth's field.
pb-mag-marker = The marker is the field as the headset sees it, so it moves against the headset. Follow the words to bring it into the outlined cell.
pb-mag-every-direction = Every direction has been read in this sweep.
pb-mag-collecting = Collecting readings: { $readings } so far. Turn slowly.
pb-mag-coverage = { $covered } / { $cells } directions · { $readings } readings
pb-mag-not-progress = Coverage shows which directions have readings.
pb-mag-spread = Spread
pb-mag-spread-before = Spread before
pb-mag-spread-after = Spread after
pb-mag-centre = Centre offset { $offset }
pb-mag-no-centre = No centre yet: the readings lie close to one plane. Turn about another axis as well.
pb-mag-no-before = There was no sweep before this calibration, so this one has nothing to be compared with.
pb-mag-compare-when = Before and after compare once both have read every direction: before { $before } / { $cells }, after { $after } / { $cells }.
pb-mag-centre-change = Centre offset { $before } → { $after }
pb-mag-centres-note = The centres say whether the device's own output changed: an offset that fell means it did. The spreads compare only if it did.
pb-mag-units-unavailable = Units unavailable ({ $error }): readings are in counts. Directions and spread are unaffected.
pb-mag-dropped = { $count } readings were dropped before the player read them.
pb-mag-latest = latest |B| { $field }
pb-mag-sensor-type = magnetometer type { $kind }
pb-mag-no-device = No device
pb-mag-counts = counts
## The grid's column labels: where the field comes from, around the headset.
pb-mag-back = Back
pb-mag-left = Left
pb-mag-forward = Forward
pb-mag-right = Right
## The sweep's next instruction, for a headset held in the hands.
pb-next-nod-up = Tip its front up
pb-next-nod-down = Tip its front down
pb-next-shake-left = Turn it to its left
pb-next-shake-right = Turn it to its right
pb-next-tilt-right = Roll it toward its right
pb-next-tilt-left = Roll it toward its left

pb-switch-source = Use PoseBridge →
pb-tools = PoseBridge tools
pb-connection = Transport
pb-check-result = Result
pb-retry = Retest
pb-pending-test = Ready
pb-link-data = Link telemetry
pb-measured = Actual rate
pb-age = Host age
pb-lead = Prediction
pb-drift = Clock drift
pb-settings-action = Device settings
pb-reset-check = Reset check
pb-reports = Operation log
pb-enhance-short = Enhanced
pb-smoothing-short = Smoothing
pb-expiry-short = Freeze after
pb-guide = Set the transport and mounting in Device setup.

pb-angular-velocity = Angular velocity
pb-accel-label = Acceleration
pb-delivery-label = Host delivery
pb-time-label = Sample clock

pb-mag-directions = Direction coverage
pb-mag-target = Next motion
pb-mag-environment = Surroundings
pb-mag-waiting-field = Waiting for readings
pb-mag-box = Target direction
pb-mag-point = Current field
pb-mag-follow = Turn as directed to bring the point into the box.
pb-mag-spread-hint = Lower values indicate more consistent field strength.

pb-mag-save-short = Save settings…

pb-angle-reference = Angle reference
pb-reference-warning = Changes the sensor reference and writes to Flash.
pb-fusion-summary = Nine-axis uses the magnetometer. Switching may change heading.
