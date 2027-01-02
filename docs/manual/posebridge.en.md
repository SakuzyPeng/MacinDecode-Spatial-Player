# PoseBridge sensors

[简体中文](posebridge.md) · **English** · [all of the manual](../MANUAL.en.md)

Choose **PoseBridge sensor** under **Settings → Head Tracking → Head orientation**. No separate bridge application is needed. BWT901BLECL5.0 BLE and USB inputs are supported on macOS and Windows.

**Head Tracking** then shows a read-only 3D listener with the live angles under it, beside the device, enhancement,
smoothing and expiry controls. The **Sensor** cell scans, connects and says what the sensor is doing.
The **PoseBridge tools** tabs below it cover mounting checks, device setup, maintenance, magnetic calibration and diagnostics.
Opening these tabs does not scan or connect to a device.

1. In **Device setup**, select Bluetooth LE or USB serial. Choose **Scan** in the **Sensor** cell, then choose your sensor from the **Device** menu.
   On macOS, BLE needs the packaged `.app` with its Bluetooth usage description; allow access on the first scan or
   connection.
2. Choose the sensor axes pointing toward head Right, Forward and Up. They must form a right-handed basis; check all three directions while wearing it.
3. Connect. The player reads the current format without changing device rate, output or calibration. Connection is manual on each application launch.
4. Use **Recenter** beside the tracking status. Initial connection and reconnection preserve the presented heading.

Switching to another orientation source or system spatial audio stops tracking. Choose PoseBridge and a supported playback mode to reconnect manually.
If a magnetic session is running, Head Tracking still offers controls to end calibration and close the session.

**Check the mounting by moving.** Once connected and tracking, open **Mounting check** and watch the 3D listener above it.
Press **Start** for Nod, Shake and
Tilt in turn; each gives a four-second window for one deliberate motion and a return — look up, turn
left, tip toward your right shoulder. Each motion physically turns about exactly one head axis, so the
axis it turns the pose about names the entry holding the sensor axis that motion really used, and three
motions name all three entries.

![The three motions of the mounting check. Nod is looking up: it turns about Right and reads as Pitch. Shake is looking left: it turns about Up and reads as Yaw. Tilt is tipping toward the right shoulder: it turns about Forward and reads as Roll.](../../assets/readme/mounting-check.svg)

Three outcomes. All three agreeing with the current setting is reported as checked. A disagreement is
reported as the mounting the motions describe, with **Use this mounting** to write it into the setting —
the setting only, so Disconnect and Connect again for it to take effect. Checking pauses until that
reconnection. Changing the device, connection session or sensor pose reference, or stopping tracking clears the
check. Starting a motion again immediately discards its previous result; cancellation or failure does
not restore it.

A motion under 20°, one that turned about more than one axis, one performed in the reverse direction
(the three come out left-handed)
and two motions landing on the same axis are each refused with the reason and repeated rather than
averaged in. The check never writes anything to the sensor.

**Nodding that shows up as a sideways tilt** means the sensor axes are wrong, which is exactly what **Mounting check** finds. Check again after
moving the sensor: nodding should change pitch, tilting sideways should change roll, and all three signs should be right. BLE and USB
device settings are saved separately.

Smoothing defaults to 10 ms (0–50 ms). Freeze after defaults to 100 ms (50–500 ms).
For a slow device (for example 10 Hz), explicitly raise its rate or choose a freeze threshold longer than its sample interval; the player never changes the rate automatically.
Expired input freezes the presented orientation. Diagnostics distinguishes samples, host deliveries and reception age.
Device clocks are unsynchronized; age excludes sensor, USB/BLE and audio delay. Faster polling does not remove BLE batching.

## Sensor-side enhancement

**Enhanced tracking**, beside the listener preview, is off by default. On, it uses the sensor's own timestamps and
the angular velocity measured in the same frame to carry each newly measured pose a little further along the turn it
is making, which takes back part of the delay on the way. Off is ordinary tracking.

The switch changes the player only — it never reconnects, writes the sensor or changes its rate — so it can be flipped
while listening to compare, and the change itself blends over 50 ms. The line under it always says what it is doing:
ordinary, warming up, enhanced, or why it fell back to ordinary tracking.

- **What it needs** — timestamps and angular velocity from the device, which is the **0xA4** format; see
  [Preparing enhanced data](#preparing-enhanced-data). Without either it stays ordinary.
- **When it starts** — after warming up: at least 8 samples spanning 300 ms, on a stable device clock.
- **How far it reaches** — at most 25 ms and 5° per sample, followed by the same Smoothing as before.
- **When it holds back** — while the sensor is nearly still: angular velocity and pose change both under 1°/s for
  500 ms, and close to 1 g where acceleration is reported. A head at rest does not shimmer.
- **When it falls back** — when integrated angular velocity and the measured pose disagree by more than 5°,
  acceleration leaves 0.5–1.5 g, timestamps are missing or the device clock is unstable.

While enhanced, **Freeze after** judges a sample by the larger of two ages: how long ago the host received it, and how
old the device clock says it is. The second catches the samples that sat waiting when BLE delivers a batch at once. On
expiry the presented orientation freezes immediately, prediction and smoothing included. Recenter and the mounting
check always read unpredicted measurements. Audio uses the orientation published by the tracker. POV applies
additional smoothing to the picture.

## Changing device settings

Changes to rate, output format and fusion in **Device setup** start as a draft.

1. Press **Read settings** at the bottom to read what the device has now.
2. Choose new values. Under each name, a green **✓ Device value** says that the value matches the device's readback and
   an orange **• Pending change** that it is still to be written. The menus mark the device's own value with ✓, and the
   bottom row counts what is pending. This works while tracking too.
3. Stop tracking with **Disconnect** in the **Sensor** cell.
4. Press **Apply changes** at the bottom. The player reads the device again, writes only what you changed, checks each
   write, then verifies the whole configuration.
5. **Connect** again by hand.

Settings changed elsewhere after the read, a cancellation and a partial write are each reported as such; an unfinished
change is never shown as done. **Discard edits** throws the draft away and does not undo anything already written.
Switching between nine- and six-axis fusion can move the sensor's reference direction. **Apply changes** writes these
settings only: it does not calibrate, zero or save to Flash. The **Maintenance** tab does that.

## Preparing enhanced data

The timestamps and angular velocity that enhancement needs come with a different output format.
**Prepare enhanced data** puts the verified **0xA4** format (timestamp, angular velocity, quaternion) into the draft
without touching the rate, and once the write succeeds switches acquisition to **Read current stream format**. It
changes the draft only: apply it with **Apply changes** as above, then **Connect**.

A device already sending acceleration in the Motion format still shows it under **Diagnostics**, but without timestamps
nothing is predicted.

## Diagnostics

**Diagnostics** shows the measured rate, host age, prediction and clock drift above the motion and connection details.

**Sensor processing** is what enhancement works from:

- The attitude source actually in use (a native quaternion, converted Euler angles and so on), and angular velocity
  and acceleration in head axes.
- Whether the device clock is ready, and its drift in ppm. The player lines the device clock up with the host's over the
  last 10 seconds: one bin per second, each keeping only the sample that arrived fastest. Drift is estimated from five
  bins on, and beyond ±5000 ppm the clock counts as unstable.
- **Estimated excess holding** — how much longer this sample took to arrive than the fastest recent one: the delay that
  batching adds. **It is not end-to-end listening latency.** Fixed sensor fusion, USB/BLE transport and audio output
  delay cannot be measured here, and queued audio frames are not passed off as that measurement.
- How far the last prediction reached in milliseconds and degrees, the residual between integrated angular velocity and
  the pose, and the counts of samples, coalesced samples and history overruns.

**Connection details** is the connection itself: the reception age, the sample and delivery rates (with the most frames
one delivery carried), reconnects and invalid poses, the device's sample clock, firmware, and the result of the last
device operation.

## Calibration, zeroing and saving

These live on the **Maintenance** tab. Each opens a confirmation dialog saying what it will do, and none
of them joins **Apply changes**.

- **Calibration and reference** — nothing here saves to Flash. **Zero yaw** needs six-axis mode, which the player
  will not switch to for you; **Accelerometer** calibrates with the sensor level and still.
- **Saved device settings** and **Angle reference** — these write what the device keeps, and their buttons are in the
  warning colour: **Save settings**, **Restore defaults** and **Set and save**.
- **Magnetic calibration…** leads to the **Magnetic** tab below, since magnetic calibration does not start here.

**Connect** again by hand afterwards. Results are reported as sent, read back, completion observed and persistence.
Those say the command arrived and the register changed — not that a calibration is accurate, nor that it survives a
power cycle.

Magnetic calibration has to be ended explicitly. Quitting before that is held back, even with the window minimized or
covered, and the window comes back to show why. There **End and quit** ends the calibration, and Escape returns to
the player.

## Magnetic calibration

Open **Head Tracking → PoseBridge tools → Magnetic** to preview the empty grid. **Open magnetic session** starts reading,
and the session holds the sensor exclusively, so head tracking stops for as long as it lasts and the listening
direction holds where it was (playback carries on). The button in the **Sensor** cell reads **Close session** meanwhile. The session
reads the field the sensor reports five times a second, writes nothing by itself, and draws where the readings have
come from on a grid of 48 cells: 12 columns of heading, forward in the middle and behind at both edges, by 4 rows of
elevation, with the horizon across the middle. Every cell holds the same share of the sphere, so a full grid means
every direction was read. A cell deepens with readings up to six and then stops: coverage is not progress, and no
number on the page is a verdict on the sensor's calibration.

![The magnetic coverage grid enlarged: twelve columns of heading from behind through left, forward and right to behind again, by four rows of elevation split at +30°, 0° and −30°. Read cells deepen with their readings up to six. The outlined empty cell is the target, the small square just left of it is the latest reading, and underneath are the next motion, Turn it to its left, and the count of directions read.](../../assets/readme/magnetic-grid.svg)

The grid is drawn in headset axes, so the page needs a right-handed mounting and will not open a session without one
— a wrong mounting would turn every instruction around. **Check mounting** leads to the three motions
above.

Leave the sensor on the headset, take the headset off and turn it slowly in your hands: the drivers' magnets are
calibrated in with the sensor, and a neck reaches too few directions. Keep a metre from steel furniture, monitor arms,
speakers, phones and laptops, or they are calibrated in as if they were the Earth's field.

The indicator follows the sensor through three sweeps of the same grid.

1. **Before.** Turn the headset until the grid fills. This sweep is what the calibration is judged against; starting
   without it leaves nothing to compare. **Start calibration…** confirms and starts one.
2. **During.** The session row shows elapsed time. Choose **End calibration** to stop.
   It never times out, and quitting waits for an end verified by readback.
3. **After.** Sweep once more: only readings taken after the end can say what the calibration changed. Once both the
   before and after sweeps have read every direction, the page compares them — the spread of the field's strength
   between directions, and the centre each sweep's directions are measured from. A centre that moved toward zero says
   the device applies the calibration to its own output; only then do the spreads compare.

**Chase the outlined cell.** One cell is outlined, the nearest direction not read yet, and a small square marks where
the latest reading falls. **Next motion**, beside the grid, names the motion that brings the reading there: tip the front
up or down, turn it left or right, roll it left or right. The square is the field as the headset sees it, and the
field holds still, so the square moves *against* the headset — follow the words, not the square. An instruction stays
a moment before another replaces it, so two nearly equal motions do not flicker. When the readings lie close to one
plane, as a headset only ever turned about one axis leaves them, the page says so: no centre can be fitted through a
ring, and the rows that axis cannot reach stay empty. The spread is shown against two reference marks, 3 % and 8 %, which are
provisional for now.

![Following an instruction: the field is an arrow fixed in the room, 50° right of where the headset first faces. After turning the headset 30° to its left, as Turn it to its left asks, the field has not moved and its bearing from the headset is 80°; in the grid row below, the square has moved one column right, into the outlined cell.](../../assets/readme/magnetic-turn.svg)

**Nothing is saved on its own.** After an end the page says whether it was verified by readback.
**Save settings…** is a separate confirmation, and a sent SAVE is not proof that it survives a power
cycle. **Close session** ends the session at any stage; a calibration the session started is ended on the way out,
but the warning in the **Sensor** cell stays until an **End calibration** is verified by readback. If the sensor reports a
calibration the session did not start, every sweep so far is discarded. Disabled buttons say why beneath them.
Afterwards, connect and check that the listening direction holds: the spread says only that the readings agree with
one another.
Once queued, a start, end or save operation guards quitting until its outcome is reported, or it is explicitly
cancelled and session cleanup finishes. After a session fails, **End calibration** reconnects to the original device
to try ending it. A read-only session with no pending operation or calibration warning allows quitting directly.
On macOS, run the packaged `.app` with its Bluetooth usage description and allow access on the first scan/connection.
