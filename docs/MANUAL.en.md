# User manual

[简体中文](MANUAL.md) · **English** · [back to the README](../README.en.md)

The [README](../README.en.md) gets the app installed, opened and making its first sound. This manual
picks up there and covers **what everything in the window is telling you**. It is not a design
document — the [developer docs](#further-reading) are elsewhere and describe how the code is put
together; this one only covers what you can see on screen.

The manual is ten pages, one per topic, and you do not have to read them in order. For the cubes and rings in the
scene, see [object loudness](manual/scene.en.md#object-loudness-lvl); for which playback mode to choose and why
headphone compensation appears in only one of them, see [playback modes](manual/playback.en.md).

## Contents

### [The window](manual/window.en.md)

The navigation rail, playback bar, shortcuts, queue, library pages, playlists, stage and settings.

- [Keyboard shortcuts](manual/window.en.md#keyboard-shortcuts)
- [System media controls](manual/window.en.md#system-media-controls)
- [The queue](manual/window.en.md#the-queue)
- [Albums, songs, artists, search and favourites](manual/window.en.md#albums-songs-artists-search-and-favourites)
- [Playlists](manual/window.en.md#playlists)
- [The stage](manual/window.en.md#the-stage)
- [Settings](manual/window.en.md#settings)
- [Interface language](manual/window.en.md#interface-language)

### [The 3D scene](manual/scene.en.md)

What the cubes, rings, numbers and meters read, and every visual switch.

- [The listener's view](manual/scene.en.md#the-listeners-view)
- [Visual settings](manual/scene.en.md#visual-settings)
  - [Element labels (IDs)](manual/scene.en.md#element-labels-ids)
  - [Object loudness (LVL)](manual/scene.en.md#object-loudness-lvl)
  - [Fading persistently silent objects](manual/scene.en.md#fading-persistently-silent-objects)
  - [The meter bank](manual/scene.en.md#the-meter-bank)
  - [Listener skins](manual/scene.en.md#listener-skins)
  - [The room view](manual/scene.en.md#the-room-view)

### [Lyrics and covers](manual/lyrics.en.md)

How lyrics and covers are shown, where they come from and how to time them.

- [Source and timing](manual/lyrics.en.md#source-and-timing)
- [Type and motion](manual/lyrics.en.md#type-and-motion)

### [Playback modes](manual/playback.en.md)

Where the sound goes, which mode to choose, HRTFs, the room renderer and loudness normalization.

- [The four modes](manual/playback.en.md#the-four-modes)
- [Sections of the settings page](manual/playback.en.md#sections-of-the-settings-page)
- [System spatial audio](manual/playback.en.md#system-spatial-audio)
- [Speaker renderer](manual/playback.en.md#speaker-renderer)
- [Software binaural and HRTFs](manual/playback.en.md#software-binaural-and-hrtfs)
- [Loudness normalization](manual/playback.en.md#loudness-normalization)

### [Headphone compensation (HpTF)](manual/headphones.en.md)

Loading an AutoEq profile and adjusting it by ear and by bass.

- [Loading a profile](manual/headphones.en.md#loading-a-profile)
- [One profile per ear](manual/headphones.en.md#one-profile-per-ear)
- [Checked band for band](manual/headphones.en.md#checked-band-for-band)
- [Bass and Tilt](manual/headphones.en.md#bass-and-tilt)
- [Saving the result](manual/headphones.en.md#saving-the-result)
- [Pairing it with your SOFA](manual/headphones.en.md#pairing-it-with-your-sofa)

### [Head tracking and listener orientation](manual/head-tracking.en.md)

Where the orientation comes from, recentering and holding it, and OSC input.

- [OSC head tracking](manual/head-tracking.en.md#osc-head-tracking)

### [PoseBridge sensors](manual/posebridge.en.md)

Connecting, mounting checks, device settings, enhanced tracking, diagnostics and magnetic calibration.

- [Sensor-side enhancement](manual/posebridge.en.md#sensor-side-enhancement)
- [Changing device settings](manual/posebridge.en.md#changing-device-settings)
- [Preparing enhanced data](manual/posebridge.en.md#preparing-enhanced-data)
- [Diagnostics](manual/posebridge.en.md#diagnostics)
- [Calibration, zeroing and saving](manual/posebridge.en.md#calibration-zeroing-and-saving)
- [Magnetic calibration](manual/posebridge.en.md#magnetic-calibration)

### [Files and formats](manual/formats.en.md)

What is supported in APAC and E-AC-3, Bitstream details, diagnostics and file limits.

- [APAC multichannel playback](manual/formats.en.md#apac-multichannel-playback)
- [E-AC-3 playback (experimental, third-party)](manual/formats.en.md#e-ac-3-playback-experimental-third-party)
  - [Object binding diagnostics](manual/formats.en.md#object-binding-diagnostics)
- [Looking inside a file](manual/formats.en.md#looking-inside-a-file)
  - [File limits](manual/formats.en.md#file-limits)

### [Exporting the object view](manual/export.en.md)

Exporting the 3D scene and a binaural track as a video.

- [Exporting lyrics and covers](manual/export.en.md#exporting-lyrics-and-covers)
- [Preview and clip](manual/export.en.md#preview-and-clip)
- [Camera & motion](manual/export.en.md#camera--motion)
- [Stage overlays](manual/export.en.md#stage-overlays)
- [Audio track](manual/export.en.md#audio-track)
- [Video format, color & encoder](manual/export.en.md#video-format-color--encoder)
- [Saving](manual/export.en.md#saving)

### [The built-in demo](manual/demo.en.md)

What the built-in piece is and what it shows, in order.

- [The piece](manual/demo.en.md#the-piece)
- [What it demonstrates, in order](manual/demo.en.md#what-it-demonstrates-in-order)

## Further reading

For users: the [README](../README.en.md) — installing, platform support, the FAQ, building from
source.

For developers, the design docs are written in Chinese and describe how the code is organised rather
than how to use it:
[architecture](ARCHITECTURE.md) ·
[playback integration (MacinRender)](MACINRENDER.md) ·
[decoding contract](WINDOWS_DECODE.md) ·
[Windows Spatial Audio](WINDOWS_SPATIAL_AUDIO.md) ·
[playlists and persistence](PLAYLISTS.md) ·
[data directory and managed folders](STORAGE.md) ·
[library and interface rules](LIBRARY_PLAN.md) ·
[interface translations](I18N.md) ·
[sensor-side enhancement](POSEBRIDGE-ENHANCEMENT.md) ·
[magnetic calibration](POSEBRIDGE-MAGNETIC.md) ·
[packaging and CI](PACKAGING.md)
