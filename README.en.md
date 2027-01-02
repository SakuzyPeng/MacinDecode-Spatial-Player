# MacinDecode Spatial Player

[简体中文](README.md) · **English**

A desktop app for **opening, inspecting and playing AC-4, APAC and E-AC-3 spatial audio files**. It brings its
own AC-4 and APAC decoders and includes OpenJOC as an experimental third-party E-AC-3 decoder. It sends decoded audio
objects to system spatial audio or to a software binaural renderer, while drawing those objects live
in a 3D scene.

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

## What you can do with it

- **Play AC-4, APAC and E-AC-3 spatial audio.** Windows uses spatial-audio object passthrough, macOS uses
  system spatial audio, and both platforms can switch to software binaural rendering over ordinary headphones.
- **See what is inside a file.** Container, presentation, object count, LFE channel, bit rate and
  more — no playback required.
- **Watch the scene in 3D.** Follow each audio object from any angle, or
  [look out from where the listener is](docs/manual/scene.en.md#the-listeners-view).
- **Keep a library.** Browse and search by album, song and artist, with a row for each encoding of a song.
  [Fix a wrong tag](docs/manual/window.en.md#edit-info) in the player; edits and favourites live in the library and the
  audio files are never written.
- **Use playlists and a queue.** Create, order, drag, copy or move items between lists, and change
  [the queue](docs/manual/window.en.md#the-queue) while you listen. Close the app and it comes back to the same track and
  position, paused.
- **See lyrics and covers.** Timed lyrics, translations and artwork appear below the scene, on a 3D screen or on a
  page of their own. See [Lyrics and covers](docs/manual/lyrics.en.md).
- **Track your head.** AirPods on macOS, [PoseBridge Bluetooth or USB sensors](docs/manual/posebridge.en.md),
  and any tracker that sends [OSC `/ypr`](docs/manual/head-tracking.en.md#osc-head-tracking).
- **Even out loudness between tracks.** Off by default. See
  [Loudness normalization](docs/manual/playback.en.md#loudness-normalization).
- **Export video.** Render the 3D scene with a binaural track to MP4 or MOV, in SDR or HDR. See
  [Exporting the object view](docs/manual/export.en.md).
- **Diagnose problems.** The stage's **Status** tab shows buffering, decode and output state and copies it in one
  click, so you can tell a file problem from a device problem.
- **Play the built-in demo.** Immersive AC-4 material is hard to come by. Play the built-in demo from the
  Albums page and there is something to watch and hear. It is [synthesised live](docs/manual/demo.en.md)
  and never passes through the decoder.
- **Use it in English or Simplified Chinese.** The interface follows your system language until you
  [choose one](docs/manual/window.en.md#interface-language).

Supported formats:

| Codec | Files | What plays |
| --- | --- | --- |
| AC-4 | `.m4a`, `.mp4`, `.ac4` | Full A-JOC objects, stereo, 5.1 and 5.1.4 channel beds, and the compatible stereo mix of IMS |
| [APAC](docs/manual/formats.en.md#apac-multichannel-playback) | `.m4a`, `.mp4`, `.caf` | Mono, stereo, 5.1, 7.1, 7.1.4, 9.1.6 and 22.2 |
| [E-AC-3](docs/manual/formats.en.md#e-ac-3-playback-experimental-third-party) (experimental, third-party) | `.m4a`, `.mp4`, `.ec3`, `.eac3` | JOC objects and ordinary channels |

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

The installers are unsigned, so your system may say it cannot verify the developer.
Make sure you downloaded them from this repository's release page. You only need the `.msi` or `.pkg`;
the checksum and build information attachments do not need to be installed. You can also
[build from source](#building-from-source).

## Five steps to your first playback

1. Launch the app. No file to hand? Click **Play the demo** on the Albums page and there is something to watch
   and hear at once. Once the library has albums, the demo is the first tile on the wall.
2. Click **Add folder…** on the Albums page to scan a folder into the library, or **Add files** on the
   Playlists page, or drag files onto the window.
3. The navigation rail on the left switches between albums, songs, artists, playlists, search and favourites. In a
   song table, **single-click** selects and **double-click** plays from that song. Right-click for **Play next** and
   other actions.
4. Choose a [playback mode](#choosing-a-playback-mode) on the **Settings** page, and an output device in the
   playback bar's device cell.
5. Press Space to play or pause, and `J` or `L` to jump back or forward 5 seconds. Click the thumbnail on the left of
   the playback bar to open the **stage** and its 3D scene. Drag to orbit, `Shift` + drag to pan, scroll to zoom.

From here the manual takes over: [keyboard shortcuts](docs/manual/window.en.md#keyboard-shortcuts) ·
[the stage](docs/manual/window.en.md#the-stage) ·
[the cubes and rings in the scene](docs/manual/scene.en.md) ·
[visual settings](docs/manual/scene.en.md#visual-settings) ·
[lyrics](docs/manual/lyrics.en.md) ·
[headphone compensation](docs/manual/headphones.en.md).

## Choosing a playback mode

Switch on the **Settings** page. Picking the wrong one costs nothing — mode changes are applied
live and do not interrupt decoding of the current track.

![Three playback paths. Windows object passthrough hands dynamic objects to Windows Spatial Audio; system spatial audio renders a speaker bed first and hands that over; Software binaural does HRTF, headphone compensation and limiting inside the player before producing two channels.](assets/readme/playback-paths.svg)

| Mode | Available on | What it does |
| --- | --- | --- |
| **Automatic** (default) | all | Object passthrough on Windows, system spatial audio on macOS |
| **Windows object passthrough** | Windows | Hands objects or channels straight to Windows Spatial Audio. [Needs a capable device](#what-windows-spatial-audio-needs) |
| **System spatial audio** | macOS / Windows | Renders a multichannel speaker bed such as 7.1.4 and hands it to the system's spatial audio |
| **Software binaural** | macOS / Windows | Renders for headphones inside the player, over any ordinary stereo pair. Use your own HRTF (SOFA), or place the sound in a modelled listening room |

**Not sure which to pick?** To check that a file plays at all, switch to **Software binaural**: it only
needs ordinary headphones, and depends on neither a system setting nor how many object slots a device
can offer.

Each mode is described in the [manual](docs/manual/playback.en.md): speaker layouts and renderers, the macOS
Control Center Dolby Atmos label, custom HRTFs and the room renderer.
[Headphone compensation](docs/manual/headphones.en.md) and [head tracking](docs/manual/head-tracking.en.md) have pages of
their own.

## Platform support

| | Windows 11 (x64, recommended) | macOS 14+ (Apple Silicon) | Linux |
| --- | --- | --- | --- |
| Inspect files | ✅ | ✅ | ✅ |
| Decode | ✅ | ✅ | ✅ |
| Playback | passthrough / system spatial / binaural | system spatial / binaural | ❌ |
| 3D scene | ✅ | ✅ | ✅ (silent preview on the real timeline) |
| Head tracking | OSC, PoseBridge BLE/USB or manual | OSC, PoseBridge BLE/USB, AirPods (in a proper `.app`) or manual | — |
| Video export | ✅ | ✅ | ❌ |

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
- **Channel programmes** such as APAC 7.1.4 or 22.2 use one dynamic object per channel. When there are too few, the
  player borrows the device's static speaker positions. See the [manual](docs/manual/formats.en.md#apac-multichannel-playback).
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
For APAC and E-AC-3, you can drag as soon as the duration appears. The player builds checkpoints in the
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

- Some AC-4 coding tools and layouts are not supported yet. Such a file does not play, but it can be inspected.
  IMS plays its compatible stereo mix.
- APAC HOA does not play yet, and APAC files that use BWE2 cannot be decoded yet. See the
  [manual](docs/manual/formats.en.md#apac-multichannel-playback).
- E-AC-3 plays through an experimental third-party decoder. A JOC file that cannot play as objects plays as channels,
  and [Bitstream details says why](docs/manual/formats.en.md#e-ac-3-playback-experimental-third-party).
- The player applies no bitstream dynamic range control (DRC), dialogue enhancement, dialogue normalization
  (`dialnorm`) or extra downmixing.
- A few files have no safe seek point, so their timeline cannot be dragged. Limits on file size and structure are in
  the [manual](docs/manual/formats.en.md#file-limits).
- The 3D scene draws at most 22 objects at a time. The others still play.
- The spatial result ultimately depends on the content, the OS settings and the output device.

## Building from source

### What you need

- **Rust 1.98** — pinned in `rust-toolchain.toml`, so rustup installs it for you.
- **Python 3.11+** — to prepare build inputs (the Windows MSI inspection needs 3.12).
- **CMake and a C++20 toolchain** — on macOS and Windows, Cargo uses CMake to build
  MacinRender's C/C++ components and GPAC.
- **Network access** — the build script downloads and verifies the Noto Sans CJK and Fusion Pixel fonts. Default
  builds on macOS and Windows also download the FFmpeg SDK and the GPAC source for video export, which you can
  [leave out](docs/PACKAGING.md#视频导出运行时). For offline builds set `MACINDECODE_UI_FONT_PATH` and
  `MACINDECODE_PIXEL_FONT_ARCHIVE` to [local copies](assets/fonts/README.md).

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
`.ci-inputs/`. Cargo fetches the other decoding and rendering components by itself.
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
[decoding contract](docs/WINDOWS_DECODE.md) ·
[Windows Spatial Audio](docs/WINDOWS_SPATIAL_AUDIO.md) ·
[playlists and persistence](docs/PLAYLISTS.md) ·
[data directory and managed folders](docs/STORAGE.md) ·
[library and interface rules](docs/LIBRARY_PLAN.md) ·
[interface translations](docs/I18N.md) ·
[sensor-side enhancement](docs/POSEBRIDGE-ENHANCEMENT.md) ·
[magnetic calibration](docs/POSEBRIDGE-MAGNETIC.md) ·
[packaging and CI](docs/PACKAGING.md)

## Decoding and rendering components

The player holds no decoding or rendering algorithms of its own. They come from five separate
repositories, each pinned in `Cargo.toml` and `crates/macinrender/Cargo.toml`:

| Component | What it does |
| --- | --- |
| [MacinDecode-AC4-Core](https://github.com/SakuzyPeng/MacinDecode-AC4-Core) | AC-4 bitstream inspection and decoding, the MP4 container |
| [OpenJOC](https://github.com/chyinan/OpenJOC) | Experimental third-party E-AC-3 / JOC decoder (Apache-2.0). The player uses [a fork](https://github.com/SakuzyPeng/OpenJOC) with [object-PCM changes](vendor/openjoc-joc/UPSTREAM.md) |
| [MacinDecode-APAC-Core](https://github.com/SakuzyPeng/MacinDecode-APAC-Core) | APAC decoding, CAF / MP4 containers, frame-exact seeking |
| [MacinRender-ADM-Core](https://github.com/SakuzyPeng/MacinRender-ADM-Core) | Speaker rendering (SAF VBAP, Triple Balance), binaural rendering (SAF HRTF, Room) and device output |
| [PoseBridge](https://github.com/SakuzyPeng/PoseBridge) | BLE/USB head-tracking sensors |

The installers carry LGPL shared libraries from FFmpeg and GPAC for video export. See the
[export SDK and corresponding source](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/releases/tag/video-export-sdk-ffmpeg-9.1-r3).
GPAC's source and build instructions are published beside the installers of every version.

## License

Released under the [MIT License](LICENSE). **Settings → About** embeds the license notices of every
third-party dependency.

The built-in demo is Pachelbel's Canon in D (*Canon per 3 Violini e Basso*, 1694), a public-domain
composition synthesised in real time by this application — **no recording is included**. The notes
were transcribed from the LilyPond typesetting published by the Mutopia Project as
`Mutopia-2015/09/02-2047`, maintained by Michael Fischer v. Mollard, which is licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The same attribution appears on the
app's About page.
