# Headphone compensation (HpTF)

[简体中文](headphones.md) · **English** · [all of the manual](../MANUAL.en.md)

Takes the headphone's own response out of binaural monitoring. **Available in Software binaural only** —
and [the diagram at the top of Playback modes](playback.en.md) is the reason: system spatial audio and Windows object
passthrough hand a multichannel bed to the operating system, so the final two channels are never
formed on the player's side at all.

The compensation sits upstream of the output limiter, so a boosted band is still caught by the peak
ceiling, and switching profiles crossfades without interrupting playback.

## Loading a profile

Find your headphone model on the [AutoEq website](https://autoeq.app/) and download a parametric EQ
text profile, then choose **Import…** in **Settings → Headphones**. The player accepts AutoEq's `ParametricEQ.txt`
format. The file you pick is copied into the `hptf/` folder in the data directory and listed with the same states as
[a SOFA](playback.en.md#software-binaural-and-hrtfs).
In either list, click **Forget** beside a missing file to remove its entry, or **Clear missing** above the list to clear them all.

The profile list shows three rows at a time, with two profiles to a row in a wide window, and supports scrolling and filtering. The graph below plots the profile's response with the preamp and any applied automatic trim
folded in, so full scale is the top rule and you can see what it lifts and how much headroom is left.
During live edits with automatic trim enabled, the plot previews the common trim from the selected response peaks until the renderer confirms its value. When a curve still peaks above 0 dBFS, you can have the player trim further.

![Every line of the response graph: the solid one is what you hear, the dashed one the profile alone, and the paler one another profile under the pointer. The distance from 0 dBFS down to the curve is the headroom, and the bass above full scale is red.](../../assets/readme/hptf-response.svg)

The top of the graph names the profiles, with the compensation status at its right end. Each ear's name matches its curve colour. During playback, hover over a preamp or peak reading for the band count, preamp and automatic trim.

Hover over another profile to **overlay its original response on the current curve**. The main plot keeps its scale. A tooltip names the files and shows the full comparison if the preview exceeds that scale. When no profile is selected, the tooltip shows the preview curve. Playback continues with the current settings.

## One profile per ear

In **Software binaural** mode, choose **Bypass HpTF** in **Settings → Headphones** to bypass compensation for both ears. Choose **Apply HpTF** to hear the selected setup, including its Bass, Tilt and automatic trim, while playback continues.

**Shared** uses one file for both ears. **Separate ears** adds a cell for **Left ear** and one for **Right ear**, each with its current file. Select one, then choose its file from the list below. Compensation starts for both ears once the pair is complete. Each setup remembers its own files, Bass, Tilt and automatic trim. Within the separate setup, both ears share its adjustments and trim amount.

When upgrading from a saved separate-ear setup, the player restores its left and right files. Choose a shared file independently. If loading fails, the player restores the last accepted setup. You can edit the files while bypassed and switch compensation back on to listen.

## Checked band for band

The moment a file is read, the player checks it against the renderer's own reading of the same text —
type, frequency, gain, Q and preamp — and the panel says so if the two differ. Nothing has to be
playing, and the profile under the pointer is checked too.

## Bass and Tilt

Two knobs sit on top of a profile:

- **Bass** — a low shelf at 105 Hz, Q 0.70: the one behind AutoEq's own `--bass-boost`.
- **Tilt** — a straight slope through 1 kHz, up to ±2 dB/oct, measured to stay within 0.25 dB of
  straight.

**What they add is appended to the profile rather than merged into it:** the panel counts it
separately, draws the profile alone as a dashed line beside it, and turning both back to zero returns
the file exactly as written.

## Saving the result

**Save as…** writes the two together into `hptf/` as an ordinary profile, selects it and
returns the knobs to rest. A setting worth keeping becomes a file you can copy and share rather than
two numbers in the settings. With separate ears it writes one profile per ear and selects each on its
own ear (one file for both if both ears use the same profile).

## Pairing it with your SOFA

Which target a profile equalises towards is decided by the file and **is not recorded in it**, so the
player shows only the file name and the bands and preamp actually running.

Pair it with the reference field your SOFA was equalised to — a diffuse-field-equalised HRTF wants a
diffuse-field profile. The presets published in the [AutoEq repository](https://github.com/jaakkopasanen/AutoEq)
target Harman with an extra 6 dB of bass boost.
