# Playback modes

[简体中文](playback.md) · **English** · [all of the manual](../MANUAL.en.md)

Switch on the **Settings** page. **Picking the wrong one costs nothing** — mode changes are applied
live and do not interrupt decoding of the current track.

First, where the sound actually goes:

![Three playback paths. Windows object passthrough hands dynamic objects to the system; system spatial audio renders a speaker bed first and hands that over; Software binaural does HRTF, headphone compensation and limiting inside the player before producing two channels.](../../assets/readme/playback-paths.svg)

The picture settles something that otherwise takes several sentences: **the first two paths hand off
to the operating system before two channels exist**, so anything that acts on the final two channels
— [headphone compensation](headphones.en.md) does — can only exist in the third.

[Head tracking](head-tracking.en.md) and [PoseBridge sensors](posebridge.en.md) have pages of their own.

## The four modes

| Mode | Available on | What it does |
| --- | --- | --- |
| **Automatic** (default) | all | Object passthrough on Windows, system spatial audio on macOS |
| **Windows object passthrough** | Windows | Sends objects or discrete channels to Windows Spatial Audio. When dynamic slots run short, discrete channels use matching static speakers |
| **System spatial audio** | macOS / Windows | Discrete channels follow the input layout. Object audio uses the selected speaker bed. 7.1.4 and SAF VBAP by default. [Triple Balance](#speaker-renderer) is the alternative |
| **Software binaural** | macOS / Windows | SAF HRTF uses SADIE II D1 by default and accepts a personal SOFA. Room uses the built-in Balanced reference listening room v1 and accepts imported room packages. |

**Not sure which to pick?** To check that a file plays at all, switch to **Software binaural**: it only
needs ordinary headphones, and depends on neither a system setting nor how many object slots a device
can offer.

Windows object passthrough does have hard device requirements — see
[what Windows spatial audio needs](../../README.en.md#what-windows-spatial-audio-needs) in the README.

On Windows, **Settings → Output & Mode → Windows endpoint capabilities** lists each render endpoint’s active spatial format, native static mask, support for the complete 7.1.4 and 8.1.4.4 static beds, and maximum dynamic object count. The default endpoint is expanded. You can inspect these values without opening a file or starting playback. The default endpoint must confirm all 17 static channels before 8.1.4.4 appears under Speakers / System.

## Sections of the settings page

A green square in the sidebar marks the active renderer. You can inspect another renderer's settings before
switching to it. The sidebar and the selected section scroll independently.

| Playback mode | Renderer section |
| --- | --- |
| System spatial audio | Speakers / System |
| Software binaural | SAF HRTF or Room Renderer |
| Windows object passthrough | Object Passthrough (on supported platforms) |

## System spatial audio

Discrete 7.1.4, 9.1.6 and 22.2 programmes use their own layout automatically. Mono and stereo use the centre or front pair of a 5.1 bed, with the other channels silent. The Windows endpoint carries 7.1 in a 7.1.4 bed. Rare extended channels without a corresponding system speaker retain their nominal direction.

Object audio is rendered to a speaker bed first and then handed to the system. Under **Settings → Speakers / System**, choose the
bed's **Speaker layout** (7.1.4 by default) and the **Speaker renderer** that fills it. See [speaker renderer](#speaker-renderer).

**LFE routing** appears on macOS only and can be changed when SAF VBAP renders object audio to **22.2**. Otherwise it reads
Not applicable. **Equal-power copy** (the default) sends a lone audible LFE to both outputs at `1/√2` each. When both LFEs have
signal, each passes through at its original level. **Direct** always keeps the original channels.

**The macOS Control Center Dolby Atmos label only works with 7.1.4 system spatial audio output**; it
does not work with 9.1.6 or 22.2. **Control Center Atmos label** is on by default. Turning it off keeps system spatial
audio and system head tracking. It only changes how the system identifies the content. **The audio itself is rendered the same.**

## Speaker renderer

For object audio in system spatial audio, choose SAF VBAP (the default) or Triple Balance under **Settings → Speakers / System →
Speaker renderer**. Programmes in discrete channels always keep their own layout, and software binaural and Windows object
passthrough are not affected. Switching prepares a new output and then goes on from the current position. If that fails, the
previous settings stay.

**Layouts**: 7.1.4 by default, with 9.1.6 and 22.2 as the other choices. When the default Windows endpoint has all 17 static
channels you can also choose 8.1.4.4: back center, four height and four bottom speakers and one LFE, without using any dynamic
objects. If the endpoint changes to one that cannot carry a chosen 8.1.4.4, the player holds the position and keeps the layout.
Reconnect a compatible endpoint or choose another layout to go on from there, playing or paused as before.

**Speaker positions**: on macOS, SAF VBAP uses Apple's geometry and Triple Balance a standard one. On Windows both follow the
spatial sound active on the default endpoint. There is a preset for spatial sound off, Windows Sonic, Dolby Atmos for
Headphones and DTS Headphone:X. Home theater and unknown formats use the standard geometry. **System geometry** on the settings page says
which one is in use and why. The player leaves the system's spatial sound setting alone.

**Limits of Triple Balance**:

- You can choose it once the player has checked in the background that it plays the selected layout.
- Programmes with LFE and 22.2 output need 48 kHz.
- It has one LFE output. Two audible LFEs are combined as `(LFE1 + LFE2) / √2`, and a lone one keeps its original level.
- 7.1.4 and 9.1.6 have no lower layer, so objects below ear height cannot play there. Objects that move with the head
  cannot play in any layout. At such an object playback stops, and the warning on the stage gives its number, the sample frame and the reason.

**Metadata compatibility** lets Triple Balance play these programmes. The player limits positions to the bounds of the layout
and treats head-locked objects as fixed in the scene, so they no longer turn with your head. The source file and the scene view
keep the original metadata, and the sample rate and LFE limits still apply. The built-in demo has both kinds of object and is
checked before it starts.

## Software binaural and HRTFs

The built-in SADIE II D1 works out of the box. To use your own HRTF, pick a SOFA file in **Settings → SAF HRTF** —
it is copied into the `sofa/` folder in the app's data directory, so later you can select it straight
from the list.

Each file shows its state on the right: **available** can be selected, **Selected** is chosen but not running yet, and **in use** means
the binaural renderer has loaded it. **missing** and **unreadable** files cannot be selected. Loading failures show a specific error.

The SOFA list uses the space available in the window. It scrolls independently and opens at the selected file.

The first load takes longer for a larger file. After that, seeking, repeating and changing tracks reuse the prepared HRTF
as long as the output format is compatible.

### Room binaural

In **Settings → Output & Mode**, choose **Binaural** and **Room Renderer**. Click **Configure →** to manage room packages.

Room is MacinRender's native room renderer: a fixed listening position inside a modelled
room, rendered to two channels through personal HRIRs with 3DoF head rotation at the room's native sample rate.
**Room quality** defaults to **Light**, which uses shorter filters and fewer early reflections. **Full** retains the full filters.
The built-in room uses 48 kHz. Imported rooms support 48 or 96 kHz. Playback, loudness scans
and video export automatically resample channels and objects to the room's rate when needed.
For example, a 44.1 kHz APAC track can play in the built-in room. Seeking and progress follow
the original track, and the file stays unchanged. Switching to a room at a different rate prepares
a new output and resumes from the current position. Personal HRIR packages still need to be
compatible with the chosen room. A calibrated room with automatic mapping sends the 7.1.4, 9.1.6 or 22.2 APAC feeds to its measured virtual speakers. The room's reverberation plays out after the
programme ends. Choosing Room for the first time uses the built-in 48 kHz Balanced reference listening room v1 (7 × 6 × 3.2 m) and SADIE II D1. You can scroll
the **Room Renderer** page to reach the geometry and screen controls.

![The two object inputs from above. With Direct, sound reaches the listener from each object's position. With 7.1.4 virtual speakers, object 1 feeds front left, centre and both side surrounds. Object 2 feeds both side and both rear surrounds. Thicker dotted lines indicate higher gain.](../../assets/readme/room-input.svg)

- **Object input** — how objects enter the room. A programme in discrete channels always keeps its own layout, whatever is chosen here.
  - **Direct** (the default) plays each object from its own place, with its direction and distance part of the room's acoustics.
  - **Virtual speakers** mixes the objects to fixed speakers with Triple Balance, and the room renders those speakers, as if
    the programme played over loudspeakers in this listening room. The work depends mostly on the number of speakers, and hardly grows with the number of objects.
- **Virtual speakers** — the layout they are mixed to: 7.1.4 (the default), 9.1.6 or 22.2. It is for the room only and is saved
  apart from the one in **Speakers / System**. The speakers stand where the room package is calibrated for them, with its delays, levels and bass calibration applied.
  In a package without a calibration for the layout they stand at its nominal angles.
  - 7.1.4 and 9.1.6 have no lower layer, so an object below the ears plays from ear height. 22.2 has one, and plays programmes at 48 kHz only.
  - Head-locked objects play from the speakers too, and stay in the room when the head turns.
  - LFE bypasses the object mix. 7.1.4 and 9.1.6 combine two LFEs into one. In 22.2, a room with independent subwoofers splits a single LFE equally by power between them. A room with a shared bass channel receives that signal once at its original level.
- **Stage shows** — stands in for the scene unit while virtual speakers are in use. **Speakers** shows what each speaker plays after the mix:
  cubes with channel names and a meter bank in channel order, as for a programme in discrete channels. **Objects** shows
  the objects' own places and levels in the Scene. Changing the view does not change the sound.
  **Show virtual speakers** in the stage's **…** menu is the same choice, and an exported video follows it.
- **Room** — open **Room Renderer** in the sidebar to manage packages.
  Choose **Import…** and select the room's `room.json`. The manifest, its components and
  any bundled default HRIR are copied together into a subfolder of `rooms/`. Use **Open folder**
  to find it. You can move the original files after import. Importing the same package reuses its copy.
  Older selections still use their original paths until you import them. Select a managed `room.json`
  to switch rooms or use **Use built-in**, after the room's name, to return to the built-in room.
- Click **Choose…** under **Room HRIR** to select a SOFA file or a prepared `hrir.json` package. The player reads these files from their original paths.
  A multi-distance SOFA file can be up to 1 GiB. Each layer must cover the same measurement directions. A single-distance file can be up to 256 MiB.
  If the layers are in separate files, select the collection's `distance_index.json`. The player copies the index and its layers into a subfolder of
  `rooms/` in the background and uses the managed copy. Selecting the same collection again reuses its copy. Reselect an existing external index
  to import it. **Room default** restores the room's HRIR.
  While SAF HRTF is playing, you can also change or clear the Room HRIR in **Room Renderer** before switching renderers.
- **Early field** (the early reflections) and **Late field** each cover −30 to +6 dB relative to the room package.
  Early gain applies at each wall bounce (up to full reflection) and once to the spatial room's early scatter.
  Late gain adjusts the reverberant tail. The switch before each slider silences that field.
  With both off, the spatialized direct sound remains.
- Open **Per-channel levels**, choose the layout and layer, then switch each field on or off. A left speaker and its
  right one share a row, or have one each in a narrow window. Use the − and + buttons for 1 dB steps, drag the value
  or type it. An orange mark indicates a speaker with levels of its own, and its **Reset** returns them to 0 dB.
  **Link left and right** mirrors changes and resets to the other side of the pair. Discrete channels and virtual speakers
  take these levels by channel label. Direct objects follow the overall levels above.
- These edits stay in a draft. **Apply levels**, under the table, crossfades to them during playback. **Revert** drops
  them, and **Reset levels** restores every level to 0 dB and clears the mutes. The player remembers the applied levels
  across rooms and restarts.
- **Scene unit** — how Scene distance becomes metres in the room. **Automatic** (the default, and the
  renderer's own) maps each axis on its own from the listener: ±1 reaches the wall in that direction,
  kept the room's boundary clearance away from it, so sources stay inside and unit distance differs
  by direction. **Fixed** uses one scale in every direction, 0.01–100 m, 1.5 m by default; the value
  is kept while Automatic is chosen, so choosing Fixed again returns to it. Virtual speakers stand at fixed places and do not use it.
- **Room geometry** — the room's data and five geometry checks, read from the
  dimensions, listening position and distances in its `room.json`.
  - Under the room's name, whether this is a preset MacinRender publishes, recognised by
    the SHA-256 of `room.json`'s exact bytes. The manifest pins the hash of every component and the
    renderer checks them on load, so this one hash stands for the whole package. **Copy SHA-256** copies it
    for comparison with upstream's `SHA256SUMS`.
  - The size (front–back × left–right × height), floor area and volume, listening position,
    and the nominal reverberation time Tm = 0.25·(V/100 m³)^⅓ with its ±0.05 s window from
    200 Hz to 4 kHz — a target, not a measurement of the package.
  - **Absorption** — the share of early-reflection energy each of the six surfaces absorbs,
    averaged over its eight bands, or one number when they are all the same. A parameter of the
    hybrid room model, not a building material.
  - The room-geometry recommendations of ITU-R BS.1116-3 and EBU Tech 3276 (Supplement 1 for
    multichannel), each marked ✓ or × with the room's own numbers beside it: a multichannel floor
    area of 30–70 m²; 1.1·w/h ≤ l/h ≤ 4.5·w/h − 4; l/h < 3 and w/h < 3; no ratio within ±5 % of an
    integer; the listener on the left–right centre line (l is the longer side of the floor).
  - **Geometry only.** Decay and early reflections are for the package's own acoustic report to
    state; background noise, the operational room response and the listening level depend on the
    headphones and the room you actually sit in, which a model cannot claim.
  - **Scene unit in this room** — under Automatic, unit distance in each of the six directions
    (3.45 / 3.25 / 2.85 / 2.85 / 1.85 / 1.05 m front, back, left, right, up and down in the reference
    room) and the range it plays at against the room's reference distance (2.1 m in the reference
    room; about −4.3 to +6.0 dB). Under Fixed, whether a source at one Scene unit is pulled in by a
    wall, the ceiling or the floor at ear level, +30°, +45°, overhead and −30° (the renderer keeps
    sources 0.15 m inside every boundary, along their own direction), how far each direction
    reaches, and how loud unit distance plays. The reference room clears every wall at 1.5 m but
    plays about 2.9 dB above its reference; at 2.1 m the ceiling pulls overhead sources in.
- **Screen mapping** (collapsed) — objects carrying an AC-4 screen factor move from the
  **reference screen** they were mixed against onto the **reproduction screen** using the polar
  edge transform from BS.2127-1 §7.3.3. The room view applies the same transform. Mapping needs **Reproduction
  screen** switched on; **Reference screen** is the standard one (straight ahead, 58° wide, 1.78:1)
  unless set to Custom. Each screen takes polar coordinates (azimuth positive to the left,
  elevation, distance, angular width) or Cartesian ones (x right, y front, z up, width along X);
  switching converts to the same screen, and the four edges are shown live, or what the renderer
  would refuse about the geometry. Edits stay in a draft until **Apply**; **Revert** drops them;
  **Copy as JSON** copies `mradm.screen-config` v1 for `mradm --screen-config`.

A room change prepares in the background and crossfades during playback. Playback and preferences
keep the previous room until the renderer applies the change. A change requested while paused can
take effect on resume. A seek or the end of the programme can cancel a pending change before the
crossfade starts. Changing the object input, the layout of the virtual speakers, the HRIR, scene unit or screens prepares a new output.

## Loudness normalization

Choose a mode in the **Loudness** row on the playback bar or stage, or under **Settings → Output & Mode → Loudness normalization**.
The player remembers your choice. Normalization applies a single gain to each track to keep perceived loudness consistent between songs.

- **Off** (default) keeps the original level and disables automatic scans.
- **Wait** measures the whole track before playback and applies the gain from the first frame.
- **Fast** also uses saved results from the first frame. Without a result, playback starts at
  the original level. The gain fades in over one second after measurement. True-peak headroom
  is not guaranteed until the gain has fully taken effect.

The **Loudness** row shows integrated loudness (LUFS) before normalization. Hover over the reading to see
true peak (dBTP). Settings also shows playback gain and the measurement path. For APAC tracks the stage
shows saved results for the current output even with normalization off. Without a saved result it shows
**Not measured**. Selecting a track does not start a scan.

The target is **−18 LUFS**, with 1 dB of true-peak headroom and up to 12 dB of boost. These limits
can keep a track below target. One gain applies to all objects, channels and LFE for the whole track.
Master volume, mute, object meters and video export stay independent.

| Output | Signal measured |
|---|---|
| SAF HRTF and Room Renderer | Forward-facing binaural audio with the active headphone compensation |
| Speakers / System | Multichannel audio before system spatialization, with the selected speaker renderer or the source channel layout |
| Windows Object Passthrough | A reference SAF VBAP render to 7.1.4 for objects, or the source layout for discrete audio. Playback still passes objects directly to Windows |

The OS or device can change the final sound. Turning your head does not trigger a new scan.

Switch from Wait to Fast during a scan to start listening. Changing modes during playback
does not pause or seek. Switching off gradually restores the original level. If a scan
fails, playback continues at the original level and the settings page explains why.
While playing with normalization enabled, the player scans the playing playlist one track at a time
for the current output, starting with the next track even in Shuffle. Switching to a track being
measured keeps the scan in progress. Pausing prevents new automatic scans.
The library keeps separate results across restarts. Changes to a media file, SOFA dataset, headphone
compensation, room or speaker settings trigger a fresh scan when no matching result exists.

### Measuring a playlist in advance

On the playlists page, open **Manage playlists** and expand **Measure loudness** under a playlist. The current
output is selected by default. You can select **Speakers / System**, **SAF HRTF**, **Room Renderer**
and, on Windows, **Windows Object Passthrough** together. Set up each engine on the Settings page
first, then click **Start**. You can do this with normalization off, while stopped or while browsing a different list.

The count covers every track and output combination. Ten tracks and three outputs make 30 items.
Saved results are skipped. **running** counts tracks currently being measured in that batch.
You can leave the manager while several playlists are being measured. **Cancel** stops that batch
and keeps saved results. Click **Start** again to finish the remaining items.
**Show errors** lists up to 20 failures. If a render fails, the other outputs can still finish.

The player measures up to four tracks at once, including up to two Room renders. During playback
the limits drop to two tracks and one Room render. CPU availability and playback underruns may
reduce concurrency further. Quitting stops unfinished work.
