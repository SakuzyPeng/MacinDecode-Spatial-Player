# Head tracking and listener orientation

[简体中文](head-tracking.md) · **English** · [all of the manual](../MANUAL.en.md)

**Per-object head tracking:** software binaural and Windows object passthrough follow
content-declared scene-relative and head-relative behaviour, including live changes. System spatial
output keeps your selected mode and shows its limitation for head-relative objects. Uninterpretable
policies use a scene-relative fallback with diagnostics.

![Head tracking in motion: the listener turns from side to side. The scene-relative object stays put while the arc to it opens and closes; the head-locked object swings around with the head while its arc stays exactly the same angle.](../../assets/readme/head-tracking.svg)

One arc breathes and one is rigid — **the one that breathes is the change your ears hear**.

**Listener orientation** is adjusted under **Settings → Head Tracking**, and where it comes from depends on the mode:

| Mode | Orientation from |
| --- | --- |
| Software binaural | AirPods head tracking (macOS, in a proper `.app` carrying the motion usage description), OSC, PoseBridge BLE/USB or manual |
| Windows object passthrough | OSC, PoseBridge BLE/USB or manual |
| System spatial audio | The operating system |

Connecting, mounting and calibrating a PoseBridge sensor is covered in [PoseBridge sensors](posebridge.en.md).

The **square orientation indicator** appears in the stage toolbar when the player controls the
listener's orientation. A small square marks the direction the listener faces, with forward at the top.
The number beside it gives the yaw. The **eye line** across the middle rises with pitch and tilts with roll.
Three colours — green while a sensor is arriving, grey when the orientation is
exactly what you last set, red when a sensor was asked for and is not arriving, leaving the
orientation wherever it was last seen. Hover for the three angles and the status, drag to turn,
double-click to recentre, right-click to change the source. In software binaural and Windows object passthrough
modes, you can also click **Recenter** in the toolbar or its `...` menu to reset the listening direction.
The **Head Tracking** settings page shows a 3D head preview. Drag it to adjust yaw and pitch,
hold `Shift` while dragging to adjust roll, or double-click to recenter. You can also enter angles
beside the preview. With OSC or PoseBridge selected, the preview and angles are read-only.
Use **Recenter** while tracking.

**Keys**, window-wide whenever nothing holds keyboard focus, and again only where the orientation is
this program's. These are the defaults, which you can [change](window.en.md#keyboard-shortcuts) under **Settings → Shortcuts**:

| Key | Does |
| --- | --- |
| `R` | Recentre, the same as the button |
| `H` | Hold the current orientation; press again to resume. The source and sensor connection stay unchanged |
| `←` `→` | Turn 5°, or 1° with `Shift` |
| `↑` `↓` | Look up or down 5°, or 1° with `Shift`, bounded at ±85° |

Arrow keys and dragging the indicator both select Manual, which is how you take the orientation back from AirPods.
With OSC or PoseBridge selected, these controls have no effect. Press `R` or double-click the indicator
in the stage toolbar to reset the sensor's reference orientation. There is no key for roll.
During tracking, dragging the scene in [the listener's view](scene.en.md#the-listeners-view) adjusts only the camera and keeps the selected source.

Hold lasts only for the current session and does not change the saved orientation source. The status
reads `Orientation held · H to resume`; the sensor keeps sampling, and resuming uses the same recenter
reference. Manual adjustment, recentering, changing the source, or switching to system spatial audio
releases the hold.

**Sound direction lags when you turn your head?** Rule out playback-chain latency first. Virtual
sound cards, virtual mixers and wireless headphones all add buffering. Compare against a wired
headset plugged straight into the sound card, then add the other devices back one at a time — that
separates chain latency from head-tracking response.

## OSC head tracking

1. Choose **Software binaural** or **Windows object passthrough**. Under **Settings → Head Tracking → Head orientation**, choose **OSC head tracker (/ypr)**.
2. Send a continuous UDP stream to `127.0.0.1:8000`. In the standalone PoseBridge client, enable **Dolby Atmos Renderer** under **Output**. If the port is busy, choose the same free port at both ends.
3. When the status reads **OSC tracking**, face forward and press `R` to set a local forward direction. Press `H` to hold the current orientation and again to resume.

For a phone or a second computer on a trusted network, turn on **Allow network input** and send to the player computer’s local IPv4 address.
The listening address `0.0.0.0` means all IPv4 interfaces. This option lasts until you quit. Use one sender per port.

Each UDP datagram carries one OSC message at `/ypr` with type tag `,fff` and yaw, pitch and roll in degrees.
The player uses the Dolby Atmos Renderer rotation convention and honours the sender’s forward direction from the first packet.
The displayed angles can differ for combined rotations. OSC bundles, other addresses and the separate PoseBridge protocol are ignored.

Smoothing defaults to 10 ms. After 100 ms without a valid packet, the orientation freezes until the next valid sample.
Both intervals are adjustable. Changing the source, address or port, or switching to system spatial audio releases the old socket
and clears the local forward direction. The player remembers the source, port and timing settings.
