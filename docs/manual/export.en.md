# Exporting the object view

[简体中文](export.md) · **English** · [all of the manual](../MANUAL.en.md)

On Apple silicon Macs and Windows x64, open a track or the built-in demo and click **Export** in the
scene toolbar to open the export window. Export runs offline with its own decoder, so it does not disturb
playback and needs no audio device.

**Keep the export window open until the export finishes.** Closing the window or clicking **Export**
again in the scene toolbar cancels the running export.

The preview header shows the title, output format and available HDR headroom. Below the picture are transport controls, the trim rail and the range readouts. Narrow windows place the camera graph and some trim controls on a separate row.
The footer keeps the output path in view. Use **Choose…** to change it. The second row shows frame count, duration, estimated size and **Export Video**. During export it shows progress, speed and **Stop**.

The three tabs on the right each remember their scroll position. **Scene** groups the camera,
overlays, lyrics and artwork. **Color & HDR** hides HDR levels in SDR mode and preserves their
values. **Output** contains format and audio controls. Expand **Advanced encoder** for MSAA
and HEVC encoder options.

**Quick export presets** offers Web 1080p60 SDR, 4K60 Dolby Vision (600 nits), vertical
1080 × 1920 SDR and 4K60 ProRes 422 HLG (1000 nits). All four use 60 fps. Web and vertical
use AAC for the binaural track and the other two use ALAC. Presets keep the audio mode,
track order, default track, camera motion and trim range.

## Exporting lyrics and covers

Opening the window copies the active lyric settings. Edits under **Lyrics & cover** apply
to this export window. Choose one layout per video. Use **Subtitles** or **Floating**
for lyrics that stay visible throughout an orbit. **Page** hides the 3D scene,
camera controls, object labels and meters. On a full page, the binaural listener faces forward throughout
the export. Your POV and motion settings are preserved for the scene.
For plain text select a **Static line**. For timed lyrics, adjust **Export timing offset** in 100 or 500 ms steps or enter an exact value.

For tracks with artwork and no lyrics, choose **Front**, **Screen**, **Wall**
or **Page** under **Lyrics & cover → Album display**. Select **Off** to use the corner
badge alone. In HDR, **Credits white** controls the title and artist brightness, and
**Cover white** controls artwork brightness.

**Cover in upper left** is off by default for Off, Subtitles and Screen. The badge stays hidden
when **Cover on wall** or **Cover on screen** is active. The export window has its own
**Surface** and **Hide objects** settings. Full pages use the
**Album cover** switch. A clip starts at the matching lyric time in the original track.
After export starts, switching tracks or reloading lyrics leaves the video unchanged.

## Preview and clip

The preview keeps the output aspect ratio and shows resolution, frame rate, codec and color mode.
Drag to orbit and scroll to zoom. **Play / Pause** or Space toggles playback. Text and number
fields keep keyboard input while focused. **−1f** and **+1f** pause and step one output frame.
**Reset** returns to the first frame of the range. Timecode follows the source. The motion
graph and camera angles follow the clip.

**Full** exports the entire track. In **Clip**, drag the orange handles or move the playhead
and click **Set In** or **Set Out**. Enter seconds or `mm:ss.sss` directly in **In** and **Out**.
**Dur** shows the clip length. Dragging and the shortcut buttons keep at least half a second
for ordinary clips. Type the endpoints for a shorter range. **Reset clip** restores the entire
track. Changes to the frame rate or trim preserve the source position where possible.

When a clip starts mid-track, the player processes earlier frames first so that meter levels,
trails and objects match normal playback. Progress reads **Preparing clip history** during this pass.

## Camera & motion

- **Ortho / Persp** switches projection; **Sync from player** copies the main window's current view; **Iso**,
  **Back**, **Side** and **Top** are presets.
- **POV** looks out of the listener's head, like [the listener's view](scene.en.md#the-listeners-view) on the stage. The
  listener in the binaural track turns their head with the camera, so through a sway, an orbit or a two-point pan you
  keep hearing a thing where you see it. Seen from outside they always face front. The original track is turned by
  whatever plays it, not by the camera.
- Pick one motion: **Static** holds the view you dragged to; **Sway** swings left–right (**Yaw ±°**)
  and up–down (**Pitch ±°**) with a period and a **Sine / Ease² / Linear** curve; **360° orbit** circles the
  scene with a period, a pitch wave and **Clockwise**; **2-point pan** moves between two views.
  Use **View** to preview the first or last frame. **Swap start & end** reverses the move.
  Click **Edit start** or **Edit end** and drag in the preview. The banner shows the endpoint
  and current angles. Click **Use this angle** to confirm or **Cancel** or Esc to restore the
  original view. Finish the edit before exporting. Changing motion or switching to **Page**
  discards an unconfirmed edit.

## Stage overlays

**Object IDs** puts channel names or object numbers on the cubes, and **+ dB** adds the level.
**Trails** draws trails and floor marks. **Meters** places the meter bank at the **Bottom**
or **Right**, in **LUFS-M** or **Fast**, as in the main window's [meter bank](scene.en.md#the-meter-bank); **Title and
timecode** adds both; with a room loaded, **Physical room** draws it. The listener's view adds **Plan of the
surroundings**, which decides whether the objects around it are drawn in the bottom right corner.

## Audio track

Under **Output → Audio track**, choose the audio to include in the MP4 or MOV.

- **Binaural** exports a stereo mix for headphones.
- **Original** copies the source's AC-4, E-AC-3 or APAC audio packets with their spatial data, without re-encoding.
- **Dual** includes both as separate, selectable tracks.
- **Video only** exports the picture alone.

In **Dual**, choose **Track 1** or **Track 2** on either the **Binaural** or **Original** row.
The other track switches places automatically. Only audio tracks count toward these numbers.
**Alternate audio group** is on by default (Alternate Group 1): only the **Default** track is
marked enabled and the other is marked disabled so local players do not play both tracks at once.
Turning **Alternate audio group** off leaves both audio tracks enabled and ungrouped for ingest
pipelines that skip disabled tracks. Binaural starts as the first and default track.
For the original first and binaural playback by default, set **Original** to **Track 1** and keep
**Default → Binaural**. Playback depends on the player's codec support and handling of track selection and defaults.

**Original** and **Dual** require **Full**. Spatial audio can rely on object information from earlier frames.
To avoid losing that context at a cut, **Clip** offers **Binaural** and **Video only**. If you were using the
original track, switching to **Clip** temporarily selects **Binaural**. Switch directly back to **Full** to
restore your choice. The built-in demo has no original audio stream.

The settings below apply only to the binaural track. **Renderer** shows the selected renderer.
Room uses the room's sample rate and SAF HRTF uses the current SOFA. Headphone compensation is off by default.
With an HpTF profile loaded, tick **Include headphone HpTF**. Both formats offer **AAC 320k** and **ALAC 24**.
MP4 also supports **FLAC 24**.

**Normalize clip to −14 LUFS** measures the selected range's integrated loudness and applies one gain to the
whole binaural track. It targets −14 LUFS and limits the gain to keep the true peak at or below 0 dBTP
before encoding. This can leave the clip below the loudness target. Export normalization is independent
of [loudness normalization](playback.en.md#loudness-normalization) during playback.

Clips shorter than 400 ms or entirely below the loudness gate have no usable integrated loudness reading.
In that case the player keeps the original level and skips the true peak limit.

## Video format, color & encoder

- **MP4 · HEVC Main 10** defaults to **SDR · Rec.709**. Select **Dolby Vision 8.4 · HLG** for Dolby Vision.
- **MOV · ProRes 422** offers **SDR · Rec.709** or **HDR · HLG**. HLG in MOV carries no Dolby Vision metadata.
- Both HDR modes let you set **Peak** to 400, 600 or 1000 nits. The preview fits highlights to the display's
  current headroom. You can export HDR even on an SDR screen.
- **Paper** (80, 100, 120 or 203 nits) sets how bright the stage and the meter panel sit. 203 nits is BT.2408's
  graphics white; a lower paper keeps the cream background from glaring beside the highlights, at the cost of
  a darker picture on players that show HLG as SDR.
- **HDR element levels** adjusts each part on its own, in nits on the HLG reference display. Each slider shows
  the effective value.
  - **Stage paper** and **Meter panel** (50–203 nits) are where unlit surfaces, text and panels sit. With
    **Link** on, the panel follows the stage.
  - **Lyric white** and **Cover white** each span 50–203 nits and default to 160 and 100 nits.
    **Lyric highlight** defaults to 320 nits, ranges from 80 nits to **Peak** and follows
    highlight roll-off. HDR applies to the video and export preview. The main player stays SDR.
  - **Objects peak**, **Trails peak** and **Meter tips** (80 nits up to Peak) are what a full-scale signal
    reaches. Below it, a highlight rises from the paper in steps of light proportional to level in decibels,
    from −60 dB (no lift) to 0 dBFS (the ceiling). Each cube's faces, numbers, channel names and entire
    dot grid brighten together. Drop lines and footprints follow **Stage paper**.
    A level above Peak shows *capped* and is kept for a higher Peak. If the paper would make an
    element brighter than its ceiling, the ceiling applies even at silence. On the right meter bank, a
    highlight stays to the left of the red clip marker.
  - **Highlight roll-off**: **Pure hue** lets the strongest primary reach the level, so colours stay exact
    and a saturated orange is dimmer than the number says. **True nit (warm glow)** makes the luminance
    reach the level; where a primary would pass Peak, the colour gives up saturation instead, warming
    toward white. A ceiling at Peak therefore turns a full-scale object white.
  - **Reset levels** restores the default brightness levels, linked papers and True nit.
- The preview heading shows current headroom and **1:1** when the display can show the brightest level
  as exported. Otherwise it shows **compressed** and the headroom needed. **SDR preview** means HDR
  level adjustments appear only in the exported file.
- **Resolution**: 1920 × 1080, 2560 × 1440, 3840 × 2160, 1080 × 1080, 1440 × 1440 (square) or 1080 × 1920 (vertical); 30,
  60 or 120 fps; **MSAA** 4× or 8× (options your GPU cannot do are greyed out).
- HEVC **Standard / High / Archival** quality is about 10 / 18 / 30 Mb/s at 1080p60, scaled with resolution and
  frame rate, up to 240 Mb/s.
- **Auto · hardware first** tries hardware encoders in turn (VideoToolbox on macOS; NVIDIA, Intel, AMD or
  Media Foundation on Windows) and falls back to the external `ffmpeg` named below; **External x265** uses it
  directly. That `ffmpeg` must have 10-bit `libx265`; enter a command name or pick it with **Browse…**.

## Saving

**Choose…** in the footer picks the destination, by default your Movies folder (Videos on Windows) and then
the last folder used. The footer shows the frame count, duration and estimated file size. Click **Export Video** to start.
If the file already exists, choose **Replace** to overwrite it or **Cancel** to return to the export window.
The player prevents overwriting the source. Click **Stop** beside the progress bar to cancel an export in progress.
A cancelled or failed export leaves no partial video at the destination.
When the export finishes, **Reveal in Finder** (**Show in Explorer** on Windows)
shows the result. Except for the clip range, export settings are kept across restarts.
