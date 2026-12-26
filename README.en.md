# MacinDecode Spatial Player

[简体中文](README.md) · **English**

A desktop app for **opening, inspecting and playing AC-4, APAC and E-AC-3 spatial audio files**. It brings its
own AC-4 and APAC decoders and includes OpenJOC as an experimental third-party E-AC-3 decoder. It sends decoded audio
objects to system spatial audio or to a software binaural renderer, while drawing those objects live
in a 3D scene in the middle of the window.

The project used to be called **MacinDecode AC-4 Player**; it was renamed once it stopped playing only
AC-4. Your playlists and settings come along on first launch — see
[upgrading from the old name](#upgrading-from-macindecode-ac-4-player).

![Illustrative spatial scene: orange audio objects orbit the listener, leaving fading position trails.](assets/readme/spatial-orbit.svg)

> This is not a general-purpose music player: it handles AC-4 / APAC / E-AC-3 `.m4a` and `.mp4`,
> raw `.ac4`, `.ec3` and `.eac3`, and APAC `.caf`, and does not play MP3, AAC or FLAC.

This page covers installing, getting started and building. **For what everything in the window is
telling you and what each setting does, see the [user manual](docs/MANUAL.en.md)**
([简体中文](docs/MANUAL.md)).

## Contents

- [What you can do with it](#what-you-can-do-with-it)
- [Getting the app](#getting-the-app)
- [Five steps to your first playback](#five-steps-to-your-first-playback)
- [Choosing a playback mode](#choosing-a-playback-mode)
- [Platform support](#platform-support)
- [What Windows spatial audio needs](#what-windows-spatial-audio-needs)
- [FAQ](#faq)
- [Known limits](#known-limits)
- [Building from source](#building-from-source)
- [Decoding and rendering components](#decoding-and-rendering-components)
- [Documentation](#documentation)
- [License](#license)

Default builds include [PoseBridge BLE/USB head tracking and device controls](docs/MANUAL.en.md#posebridge-sensors)
and can receive [OSC `/ypr` from external trackers](docs/MANUAL.en.md#osc-head-tracking).

## What you can do with it

- **Play immersive AC-4 and APAC multichannel.** Windows uses spatial-audio object passthrough, macOS uses system spatial
  audio, and both platforms can switch to software binaural rendering over ordinary headphones.
- **See what is inside a file.** Container, presentation, object count, LFE channel, bit rate and
  more — no playback required.
- **Keep several playlists.** Create, rename, reorder, drag, copy or move items between lists. Close
  the app and it comes back to the same track and position, paused.
- **Browse the library by album, song and artist.** Tags and covers come from the files; compilations,
  discs and same-named albums are grouped by rule. Each file has its own row. Compare versions,
  manage copies and add a selection to a playlist.
- **Fix tags and keep favourites.** Correct a wrong or missing tag in the player; the edit lives in the
  library and the audio file is never written. Songs, albums and artists can be favourites. Both survive
  renaming and moving the files. See the [manual](docs/MANUAL.en.md#edit-info).
- **Watch the scene in 3D.** Every audio object moves in space as playback advances, from any angle
  you like. One dBFS / LUFS-M button controls the scene and meter readings for all objects and LFE channel 0.
- **Diagnose problems.** The stage's **Status** tab shows buffering, decode and output state and copies it in one click, so you can
  tell a file problem from a device problem.
- **Play the built-in demo.** Click the **Built-in demo** tile on the Albums page and something is playing without a file of
  any kind — immersive AC-4 material is hard to come by. It loops by default, supports pause and
  playing once, and restores your file's saved position paused when stopped. It is synthesised in
  real time and never passes through the decoder, so it exercises the output path but says nothing
  about decoding; see [the manual](docs/MANUAL.en.md#the-built-in-demo).
- **Use it in English or Simplified Chinese.** The interface follows your system language by default.
  You can switch languages without restarting. See [Interface language](docs/MANUAL.en.md#interface-language).

Supported files include ordinary MP4/M4A with AC-4, APAC or E-AC-3, raw AC-4, raw E-AC-3 and APAC CAF. AC-4 playback supports **Full A-JOC** objects, native stereo, 5.1 and 5.1.4 beds supported by Core, and the compatible stereo mix of IMS.
APAC supports mono, stereo, 5.1, 7.1, 7.1.4, 9.1.6 and 22.2 with frame-exact seeking; HOA playback is not yet supported.
System spatial audio follows the discrete input layout. A 22.2 track uses 22.2 automatically, with both LFE channels kept separate on macOS.
See [APAC multichannel playback](docs/MANUAL.en.md#apac-multichannel-playback).

**Experimental third-party E-AC-3 playback** uses [a fork of OpenJOC](https://github.com/SakuzyPeng/OpenJOC/tree/ae8edb718308513eb520af114bfccf0ee23f2597). Playback status and track details show the selected mode. Supported 48 kHz JOC tracks play as reconstructed objects with separate LFE. The player relaxes object binding checks for two known cases. One requires an opaque `warp=3` trim element and a proper subset of the deviations in OpenJOC's compatibility profile. The other is a legacy Flat 7.1 presentation with a 1,312-sample OAMD offset. The decoder uses that offset to schedule object updates in the current or following access unit. The **Object binding** field in Details marks the binding as player-relaxed and reports that OpenJOC has not validated the mapping from reconstructed PCM rows to OAMD dynamic objects. Ordinary E-AC-3 plays as channels. If the first access unit cannot bind JOC objects, the entire track plays its independent I0 presentation (usually 5.1), with the reason shown in Details. A later decoder failure reports the access unit and time. Channel and I0 seeks warm the filters with the preceding access unit. JOC object playback can also start near the target when consecutive packets fully update the objects. For inherited mixing coefficients or ramps spanning frames, the player restores an in-memory checkpoint. A first seek beyond the indexed region can take longer. The [user manual](docs/MANUAL.en.md#e-ac-3-playback-experimental-third-party) explains the three playback modes.

For object audio, choose SAF VBAP or Triple Balance under **Speakers → Speaker renderer** in system spatial mode. With either renderer, use **Speaker layout** to select 7.1.4, 9.1.6 or 22.2. Windows also offers 8.1.4.4 when the default endpoint has all 17 static speakers. The default layout remains 7.1.4. See the [input and LFE limits](docs/MANUAL.en.md#speaker-renderer).

## Lyrics and covers

Play a track with lyrics to see the current line and its translation below the scene. Open
**Subtitles** in the scene toolbar to switch to a 3D screen, a lyric wall or a lyrics-only page.
Choose **Panel** to adjust appearance and timing, or drop an LRC, LRCX, [TTML](docs/examples/cues.ttml) or plain text file onto the stage.
Video export can include both lyrics and artwork.
See [Lyrics and covers](docs/MANUAL.en.md#lyrics-and-covers).

## Exporting the object view

Open a track or the built-in demo and choose **Export Video…** in the scene toolbar. Drag and zoom the preview, then trim the range. Use **Scene** for framing, **Color & HDR** for brightness and **Output** for format and audio presets. Export runs offline in the background. Keep the export window open until it finishes. Closing the window or clicking **Stop** in the footer cancels the export.

| Video format | Color | Binaural audio options |
|---|---|---|
| MP4 · HEVC Main 10 | Rec.709 SDR or Dolby Vision 8.4 · HLG | AAC 320 kb/s, 24-bit ALAC, 24-bit FLAC |
| MOV · ProRes 422 | Rec.709 SDR or BT.2020 HLG | AAC 320 kb/s, 24-bit ALAC |

Under **Output → Audio track**, choose **Binaural** or **Video only**. For a full track, **Original** copies the source audio without re-encoding and **Dual** includes both tracks. Set their order and choose the default track independently. **Clip** and the built-in demo offer only **Binaural** and **Video only**.

The default is MP4 in SDR. Select HDR to adjust highlight brightness under **Peak**. The Room or SAF HRTF setting supplies the binaural mix. Headphone HpTF is off by default. HEVC uses an available hardware encoder or an external FFmpeg with 10-bit libx265. The installers include the GPAC and FFmpeg libraries. Source builds verify the GPAC source and the prebuilt FFmpeg SDK against pinned SHA-256 hashes. [Export SDK and corresponding source](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/releases/tag/video-export-sdk-ffmpeg-9.1-r3)

Every option is described in the [user manual](docs/MANUAL.en.md#exporting-the-object-view).

Experimental builds with `master-export` also accept [JSON projects](docs/EXPORT_PROJECT.md) via `--export-project`. Schedule shots, room and posture changes, artwork and captions on the source timeline. Animate the listener's head and binaural tracking independently. See the [JSON Schema](docs/export-project.schema.json) and [runnable short example](docs/examples/dual.json).

## Getting the app

Check [GitHub Releases](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/releases) for downloadable
versions and their usage notes. Under **Assets** at the bottom of a version's page, choose an installer
for your computer:

| Your computer | Installer |
| --- | --- |
| Windows 11, 64-bit Intel / AMD PC (keep Windows up to date) | `.msi` |
| macOS 14 or later, Apple silicon Mac (M1 or newer) | `.pkg` |

Double-click the installer and follow its steps. On Windows, the app installs to
`%LOCALAPPDATA%\Programs\MacinDecode Spatial Player`. On Mac, find it in **Applications** inside your
home folder (`~/Applications`). Neither installer requires administrator rights.

On Windows, run the new MSI to update without uninstalling first; a different build of the same
version can also replace the installed build. Reopening the same MSI offers repair and uninstall.
Updates preserve playlists, settings, and imported SOFA files.

### Upgrading from MacinDecode AC-4 Player

- **Your data:** on first launch, if the new app has no data directory yet, it **copies** the old one
  over whole — playlists, resume positions, settings, SOFA files, headphone profiles and skins. The old
  directory is left untouched as a backup, with a `MOVED.txt` saying where the copy went; delete it
  yourself once you are happy with the new app. The old app has to be closed first; if it is still
  running, the new one asks you to quit it.
- **Windows:** just run the new MSI. It replaces the old install — install folder and Start menu
  shortcut take the new name — with no uninstall needed.
- **macOS:** the new app installs as `~/Applications/MacinDecode Spatial Player.app`. The old
  `MacinDecode AC-4 Player.app` is not removed for you; move it to the Bin. Because the app identifier
  changed, macOS asks again for Bluetooth and motion permissions.

Preview installers are not formally signed, so your system may say it cannot verify the developer.
Make sure you downloaded them from this repository's release page. You only need the `.msi` or `.pkg`;
the checksum and build information attachments do not need to be installed. You can also
[build from source](#building-from-source).

## Five steps to your first playback

1. Launch the app. No AC-4 or APAC file to hand? Click the **Built-in demo** tile on the Albums page and
   there is immediately something to look at and listen to.
2. Click **Add folder…** on the Albums page to scan a folder into the library, or **Add files** on the
   Playlists page, or drag files onto the window.
3. The navigation rail on the left switches between albums, songs, artists, playlists and search. In a song
   table, **single-click** selects and **double-click** plays from that song. Right-click and choose **Play next**
   to place the selection after the current song. Drag songs in [the queue](docs/MANUAL.en.md#the-queue) to
   reorder them. **New playlist** and **Manage playlists** on the Playlists page create, rename, order and delete lists.
4. Choose a playback mode on the **Settings** page, and an output device in the playback bar's device cell.
5. Press Space to play or pause. Jump back or forward 5 seconds with `J` or `L`, or click **−5** or **+5** in the playback bar.
   [Change the keys](docs/MANUAL.en.md#keyboard-shortcuts) under **Settings → Shortcuts**.
   Click the thumbnail on its left to open the **stage** and its 3D scene.
   macOS and Windows also support [headset and system media controls](docs/MANUAL.en.md#system-media-controls).

In the **Loudness** row of the playback bar, choose **Wait** to measure before playback
or **Fast** to listen immediately and fade in the gain when ready. Both target −18 LUFS and
reuse whole-track measurements for each output configuration. To scan a playlist in advance,
use **Manage playlists → Measure loudness**. [How the first scan and playback paths work](docs/MANUAL.en.md#loudness-normalization)

Drag in the 3D scene on the **stage** to orbit. The view stays where you release it.
Use `Shift` + drag to pan and scroll to zoom. Select `ISO` / `TOP` / `BACK` / `SIDE` in the scene toolbar
for a preset view or `RESET` to restore the default view; `ORTHO` / `PERSP` switches the projection. Where the
toolbar has no room, they are in the **...** menu. In `POV`, the camera follows your head during tracking.
Drag to adjust just the view. In Manual, dragging turns the view and sound together. Both stay where you let go.
[The listener's view](docs/MANUAL.en.md#the-listeners-view)
The scene draws at most 22 objects at once and says at the bottom left how many it left out.

Under **Settings → Visual & Stage**, **Dynamic footprints and trails (LVL)** and **Level nameplates**
have separate switches. By default, footprint cores and trail dots respond to the measured level
and the numbers above the cubes stay hidden. Element labels and silent-object fading start on,
and the meter bank starts off. The player remembers each choice. Learn how to read the displays in the
[manual](docs/MANUAL.en.md#visual-settings).

On the stage, choose **Queue**, **Bitstream details** or **Diagnostics** to switch tracks or inspect playback
in the sidebar. Press the same button again or press `Esc` to return to the large cover. Bitstream details
can also open in a separate window. On the playlists page, **Bitstream details** opens a window for the selected file.

## Choosing a playback mode

Switch on the **Settings** page. Picking the wrong one costs nothing — mode changes are applied
live and do not interrupt decoding of the current track.

![Three playback paths. Windows object passthrough hands dynamic objects to Windows Spatial Audio; system spatial audio renders a speaker bed first and hands that over; Software binaural does HRTF, headphone compensation and limiting inside the player before producing two channels.](assets/readme/playback-paths.svg)

| Mode | Available on | What it does |
| --- | --- | --- |
| **Automatic** (default) | all | Object passthrough on Windows, system spatial audio on macOS |
| **Windows object passthrough** | Windows | Sends objects or discrete channels to Windows Spatial Audio. When dynamic slots run short, discrete channels use matching static speakers |
| **System spatial audio** | macOS / Windows | Discrete channels follow the input layout. Object audio uses the selected speaker bed. 7.1.4 and SAF VBAP by default. Triple Balance is the alternative |
| **Software binaural** | macOS / Windows | SAF HRTF uses SADIE II D1 by default and accepts a personal SOFA. Room uses the built-in Balanced reference listening room v1 or an imported package. Objects can sound directly in the room or be mixed to 7.1.4, 9.1.6 or 22.2 virtual speakers first. It automatically resamples audio to the room’s rate when needed. |

**Not sure which to pick?** To check that a file plays at all, switch to **Software binaural**: it only
needs ordinary headphones, and depends on neither a system setting nor how many object slots a device
can offer. Windows object passthrough does have hard device requirements — see
[the next section](#what-windows-spatial-audio-needs).

Bed layouts and 22.2's LFE handling, the macOS Control Center Dolby Atmos label, custom HRTFs (SOFA),
headphone compensation (HpTF) with its Bass and Tilt knobs and band-for-band check, per-object head
tracking and listener orientation are all in the
[manual](docs/MANUAL.en.md#playback-modes).

## Platform support

| | Windows 11 (x64, recommended) | macOS 14+ (Apple Silicon) | Linux |
| --- | --- | --- | --- |
| Inspect files | ✅ | ✅ | ✅ |
| Decode | ✅ | ✅ | ✅ |
| Playback | passthrough / system spatial / binaural | system spatial / binaural | ❌ |
| 3D scene | ✅ | ✅ | ✅ (silent preview on the real timeline) |
| Head tracking | OSC, PoseBridge BLE/USB or manual | OSC, PoseBridge BLE/USB, AirPods (in a proper `.app`) or manual | — |

Keep Windows 11 up to date for fuller spatial audio support. Windows 10's spatial audio limits are
described in the next section.

Decoding works on all three platforms; audio output does not exist outside Windows and macOS, so
Linux gives you a silent build you can inspect, decode and watch. Installers cover Windows x64 and
Apple Silicon only; an Intel Mac can build from source, but that is unverified. The app draws the
scene on the GPU (DX12 on Windows), so it needs a working graphics driver.

## What Windows spatial audio needs

How many objects passthrough can carry depends on how many **dynamic audio objects** the active
Windows spatial sound format offers:

- **AC-4 L3** uses up to 16 objects: the Dolby Atmos headphone or built-in speaker paths on
  Windows 10 are enough.
- **AC-4 L4** needs 20 objects: on those paths that requires an updated Windows 11 — earlier
  versions provide only 16. The Dolby Atmos home theater (HDMI) path offers 20 on earlier versions
  too.
- **Discrete audio** normally uses one dynamic object per main channel. If there are too few slots,
  the player assigns matching channels to static speakers. With a 7.1.4 static bed, APAC 7.1.4, 9.1.6
  and 22.2 can use 0, 4 and 11 dynamic objects respectively. The player pauses head tracking for the
  whole layout while any main channel uses a static speaker. LFE stays separate.
- Dolby Atmos requires **Dolby Access** to be installed and the matching spatial sound format enabled
  in Windows. The Windows Spatial Audio API itself does not mandate Dolby Atmos.

Microsoft documents the object limits under
[Spatial Sound runtime resource limits](https://github.com/MicrosoftDocs/win32/blob/docs/desktop-src/CoreAudio/spatial-sound.md#microsoft-spatial-sound-runtime-resource-implications).
A device greyed out in the output dropdown is one without enough slots; hover it to see how many it
is short of.

## FAQ

**Why is there no sound?**
Check the warning on the stage and its **Status** tab first. A decode failure means this file's AC-4
flavor or APAC layout (HOA, for instance) is not supported yet; an unavailable output usually means the playback mode does not match
the device. Windows object passthrough needs a device with enough dynamic-object slots (see above).
To check the file itself first, switch to **Software binaural** — it only needs ordinary headphones.

**Why is the timeline greyed out?**
For APAC, you can drag as soon as the duration appears. The player builds checkpoints in the
background. The first jump beyond those checkpoints may take a moment to produce audio.
For AC-4, playback can start during indexing. The timeline becomes available once the scan
finishes and finds a safe seek point.

**Why did dragging the timeline do nothing?**
Dragging only previews; the seek happens when you release, and your play/pause state is preserved.
If there is no safe seek point before the target, the app refuses that seek and leaves the current
playback alone.

**Sound direction lags when I turn my head.**
Rule out playback-chain latency first. Virtual sound cards, virtual mixers and wireless headphones
all add buffering. Compare against a wired headset plugged straight into the sound card, then add
the other devices back one at a time — that separates chain latency from head-tracking response.

**Where are my playlists and settings stored?**

- macOS: `~/Library/Application Support/com.macinrender.macindecode-spatial-player/`
- Windows: `%APPDATA%\com.macinrender.macindecode-spatial-player\data\`
- Linux: `${XDG_DATA_HOME:-~/.local/share}/com.macinrender.macindecode-spatial-player/`

That folder holds the playlist and library database (`library.sqlite3`, which also keeps your edited song
info and favourites), settings (`settings.json`), window state
(`app.ron`), SOFA files (`sofa/`), headphone compensation profiles (`hptf/`), imported
room packages (one subfolder each in `rooms/`), skins (`skins/`) and cover thumbnails (`covers/`, safe to
delete; they are rebuilt). Deleting it resets the app. Starting with
`--data-dir <path>` uses a separate data directory instead. Upgrading from MacinDecode AC-4 Player
copies its directory (the one named `macindecode-ac4-player`) here; see
[upgrading from the old name](#upgrading-from-macindecode-ac-4-player).

**How do I go back to an earlier version after upgrading?**
Earlier versions cannot open a v2 database. When upgrading from v1 the player saves a complete copy
in the data folder. On the Playlists page, open **Manage playlists** and click **Open containing folder**
next to **v1 backup**. Note the selected filename. It may be `library.sqlite3.v1-backup` or have a
suffix such as `.2` or `.3`. Use the exact name shown in the window. The numbers can be reused.

Quit the player. Move `library.sqlite3` and any adjacent `library.sqlite3-wal` and `library.sqlite3-shm`
files together to a safe place. Copy the identified backup into the original folder as `library.sqlite3`
and start the earlier version. The backup only includes changes made before this upgrade. If you
cannot identify the right backup, keep the current database in place. You can delete the backup
once you no longer need to go back.

**A file was renamed or moved — now what?**
If the player fingerprinted the full track before the move, the next scan of a library folder
(**Settings → Library folders → Add folder…**) can match its audio and relink every playlist.
**Settings → Library folders** asks you to decide when several copies match. Fragmented MP4 files and files
moved before fingerprinting finished need manual location. Right-click the item → **Locate file…**
to update the path in every playlist. Unreadable items stay in the list and can be retried at any time.

**What if a file changes while it is playing?**
If the file's size or modification time changes during playback, playback stops safely; remove the
item and add it again to continue. Renaming or deleting a file mid-playback does not affect the
current track — the app keeps using the file handle it already opened.

## Known limits

- **Loudness normalization is off by default.** The player skips bitstream dynamic range control (DRC),
  dialogue enhancement and extra downmixing. E-AC-3 channels, JOC objects and I0 compatibility
  playback all ignore dialogue normalization (`dialnorm`). Authored object gains are preserved.
- AC-4 playback depends on Core supporting the presentation’s coding tools and layout. IMS plays its compatible stereo mix.
- **APAC HOA does not play yet**, though it can be inspected.
- **APAC BWE2 is not decoded yet**: APAC Core v0.4.0's default build has no BWE2 numerical restoration
  (the LSF tables it needs are not distributed with the source), so a file with active BWE2 frames fails
  to decode with `bwe2-unavailable`.
- **Triple Balance** needs 48 kHz input when an LFE is present or the output is 22.2. Dual-LFE object audio automatically folds onto one LFE bus for every supported layout. Discrete programmes automatically use direct channel routing.
- **Seeking has prerequisites:** MP4/M4A needs a container sync sample *and* Full random access as
  reported by the decoder; raw `.ac4` needs sync-frame ranges plus Full random access.
- A raw `.ac4` stream that changes sample rate mid-file stops safely with an error rather than
  guessing a timeline across rates.
- MP4 `moov` metadata is capped at 64 MiB and a single packet at roughly 16 MiB; going over is a
  clear error rather than an allocation.
- The 3D scene draws at most 22 objects at a time.
- The spatial result ultimately depends on the content, the OS settings and the output device.
  Software binaural works with any ordinary stereo device.

## Building from source

### What you need

- **Rust 1.98** — pinned in `rust-toolchain.toml`, so rustup installs it for you.
- **Python 3.11+** — to prepare build inputs (the Windows MSI inspection needs 3.12).
- **CMake and a C++20 toolchain** — on macOS and Windows, Cargo uses CMake to build
  MacinRender's C/C++ components and GPAC.
- **Network access** — the build script downloads and verifies Noto Sans CJK and Fusion Pixel.
  For offline builds set `MACINDECODE_UI_FONT_PATH` and `MACINDECODE_PIXEL_FONT_ARCHIVE`
  to [local copies](assets/fonts/README.md).

### Three build sizes

| Build | Command | Spec tables | C++ toolchain |
| --- | --- | --- | --- |
| Inspection only | `cargo run --no-default-features` | ❌ | ❌ |
| Decode + scene preview + Windows passthrough | `cargo run --no-default-features --features decode` | ✅ | ❌ |
| Everything (default) | `cargo run` | ✅ | ✅ (macOS/Windows) |

"Spec tables" are three files generated locally from the official ETSI TS 103 190 specification.
**Every platform needs them** — it is a build input, not a platform limitation — and this repository
neither commits nor distributes them.

### Prepare the build inputs (once)

```sh
python scripts/prepare_inputs.py
```

This checks out [MacinDecode-AC4-Core](https://github.com/SakuzyPeng/MacinDecode-AC4-Core) at the
commit pinned in `Cargo.toml` and generates the spec tables, and checks out
[MacinRender-ADM-Core](https://github.com/SakuzyPeng/MacinRender-ADM-Core) at the commit pinned in
`crates/macinrender/Cargo.toml` for the license texts the installers carry, all under the gitignored
`.ci-inputs/`. MacinRender's C ABI is implemented in Rust and, like the APAC decoder
[MacinDecode-APAC-Core](https://github.com/SakuzyPeng/MacinDecode-APAC-Core), is an ordinary Cargo
dependency compiled and linked along with the player, so OpenBLAS and Boost are no longer needed.
Then point your shell at the spec tables:

```bash
export MACINDECODE_AC4_SPEC_DIR="$PWD/.ci-inputs/ac4-core/spec"
```

```bat
set "MACINDECODE_AC4_SPEC_DIR=%CD%\.ci-inputs\ac4-core\spec"
```

`MACINDECODE_AC4_SPEC_DIR` must contain `generated/ts103190_pdf_tables.rs`, `ts_103190_tables.c` and
`ts_103190_tables_part2.c`. A full build uses CMake, a C++20 compiler and Rust 1.98.
The packaging script below prepares the inputs and builds in the same process.

### Everyday commands

```bash
cargo run
cargo test
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
```

A plain `cargo test` needs no audio device and no real media. The hardware and media regressions are
ignored by default; set `MACINDECODE_AC4_TEST_MEDIA` and run them explicitly:

```sh
cargo test decoder::worker::tests::decodes_local_media_into_a_bounded_scene_buffer -- --ignored
cargo test decoder::worker::tests::seeks_real_media_across_epochs_on_the_open_file -- --ignored
cargo test backend::windows::tests::submits_decoded_scene_to_windows_spatial_audio -- --ignored
cargo test -p macindecode-windows-spatial-audio ended_renderer_releases_objects_without_entering_failed_state -- --ignored
```

Real media belongs only in the gitignored `.local-test-media/` at the repository root, never in Git.

### Packaging

```sh
python scripts/package.py --target x86_64-pc-windows-msvc
python3 scripts/package.py --target aarch64-apple-darwin
```

The script prepares the pinned build inputs itself, builds release, and checks the actual payload,
its system dependencies, native rendering and a real graphics window before writing the installer,
its checksum and a build manifest to `dist/`. Pull requests, pushes to `main` and manual runs go
through the same pipeline on both platforms — see [packaging and CI](docs/PACKAGING.md)
(in Chinese).

## Documentation

The complete interface reference for users is the
[user manual](docs/MANUAL.en.md) ([简体中文](docs/MANUAL.md)).

The design docs, which describe how the code is organised, are written in Chinese:
[architecture](docs/ARCHITECTURE.md) ·
[playback integration (MacinRender)](docs/MACINRENDER.md) ·
[Windows decode](docs/WINDOWS_DECODE.md) ·
[Windows Spatial Audio](docs/WINDOWS_SPATIAL_AUDIO.md) ·
[playlists and persistence](docs/PLAYLISTS.md) ·
[data directory and SOFA](docs/STORAGE.md) ·
[packaging and CI](docs/PACKAGING.md)

## Decoding and rendering components

The player holds no decoding or rendering algorithms of its own. They come from four separate
repositories, each pinned in `Cargo.toml` and `crates/macinrender/Cargo.toml`:

| Component | What it does |
| --- | --- |
| [MacinDecode-AC4-Core](https://github.com/SakuzyPeng/MacinDecode-AC4-Core) | AC-4 bitstream inspection and decoding, the MP4 container |
| [OpenJOC](https://github.com/chyinan/OpenJOC) | Experimental third-party E-AC-3 / JOC decoder (Apache-2.0), with [local object-PCM changes](vendor/openjoc-joc/UPSTREAM.md) |
| [MacinDecode-APAC-Core](https://github.com/SakuzyPeng/MacinDecode-APAC-Core) | APAC decoding, CAF / MP4 containers, frame-exact seeking |
| [MacinRender-ADM-Core](https://github.com/SakuzyPeng/MacinRender-ADM-Core) | SAF VBAP, Triple Balance, SAF HRTF binaural rendering and device output |
| [PoseBridge](https://github.com/SakuzyPeng/PoseBridge) | BLE/USB head-tracking sensors |

## License

Released under the [MIT License](LICENSE). The app's About page embeds the license notices of every
third-party dependency.

The built-in demo is Pachelbel's Canon in D (*Canon per 3 Violini e Basso*, 1694), a public-domain
composition synthesised in real time by this application — **no recording is included**. The notes
were transcribed from the LilyPond typesetting published by the Mutopia Project as
`Mutopia-2015/09/02-2047`, maintained by Michael Fischer v. Mollard, which is licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The same attribution appears on the
app's About page.
