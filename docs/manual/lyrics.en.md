# Lyrics and covers

[简体中文](lyrics.md) · **English** · [all of the manual](../MANUAL.en.md)

The first track with lyrics opens in **Subtitles**. Browsing the library leaves the playing track's lyrics and artwork in place.

Click **Lyrics** in the scene toolbar to open the side panel. Click it again to close it.
Narrow windows temporarily hide
the meter bank first, then the left sidebar. Closing the inspector restores them.
Use **Look** for layout and cover options, **Type** for typography and motion, and **Source** for linked files and the lyrics folder. The fixed dock shows current and next timed cues and the offset. Plain text gets line controls. When lyrics are absent, use the dock to link a file or reload.
**Quick presets** offers minimal subtitles, a slate niche and an immersive page.
**Reset** restores display and motion defaults and clears this track’s manual offset.
It keeps your file links and lyrics folder.

**For tracks with artwork and no lyrics**, the cover appears in the stage sidebar by default.
Open **Lyrics → Look** and choose **Subtitles → Cover on wall** or
**Screen → Cover on screen** to center the cover, title and artist on the display. You can
also enable **Album cover** in **Wall** or **Page**.
The subtitle band disappears, freeing up space for the scene.
Lyrics return in the selected layout on the next track that has them. Tracks with neither
lyrics nor artwork keep the object view.

| Layout | Display | Additional artwork on stage |
|---|---|---|
| Off | Lyrics hidden | None |
| Subtitles | A band under the scene | Optional front wall |
| Screen | Two-line display in 3D | Optional artwork on the left |
| Wall | Full page in 3D | Inside the display |
| Page | Light lyrics-only page | Left in wide views, above in narrow views |

![One lyric line in the four layouts: Subtitles under the scene, Screen as a two-line display on the front wall, Wall filling the front wall with the cover beside the lyrics, and Page in place of the scene.](../../assets/manual/lyric-layouts.png)

The subtitle band spans the scene column and vertically centers the original and translation
together, or a single line on its own. Each row keeps its place from the moment it appears until it leaves, even while
the translation comes and goes a little later. The lyric highlights and pixel arrow use the same orange as the scene counters.
In every layout, a translation uses at most 75% of the fitted size of its original line. Longer translations shrink further to fit.
When shown alone, the translation uses the main line’s size.
The title and artist normally sit centered beneath the cover in the selected lyric typeface,
with up to two lines each. In **Screen** mode with lyrics, wide displays center them to the
right of the cover, in letters as large as that column allows. A long title takes more lines before
its letters get smaller. The artist's size follows the
title. Long text wraps first, then ends with an ellipsis if it still doesn't fit.
When artwork is missing or hidden, each line and its translation are centered across the page.
**Page** centers the cover, title and artist together vertically. They fill the middle of the page when there are no lyrics.
With lyrics, the group is centered in the left column or, on a narrow page, in the space above the lyrics.

Choose where to show artwork on stage under **Lyrics → Look**. The sidebar keeps its copy.
Click either cover to enlarge it. **Page** remembers its own **Album cover** setting.
It controls only the copy on the lyrics page. The sidebar cover stays visible.
In other layouts, turning off **Album cover** hides both copies.

- **Subtitles → Cover on wall** places the cover, title and artist on the front wall. Captions
  remain visible below the scene even when you turn the camera behind the wall.
- **Screen → Cover on screen** places the same details on the left of the display and lyrics
  on the right. Missing artwork leaves the whole width for lyrics.

**Surface** sets both displays and the album wall to **Warm Slate** or **Warm White**. The subtitle
band and standalone page stay light. On embedded displays, **Hide objects** hides cubes, IDs,
trails, floor marks, level labels and LFE cabinets. The room, listener, screen, audio and meters
stay active. Switching to the floating display brings the objects back.

For **Screen** and **Wall**, choose **In front wall** or **Floating**. Each mount
remembers its own **Niche depth** or **Slab thickness** from 0.5% to 6% of room depth. The defaults are 3% and 1.5%
respectively. Moving the camera keeps the layout fixed. The embedded screen cuts away with
the front wall. Choose **BACK** to look over the listener's shoulder. **Fade objects over lyrics**
gradually fades cubes, numbers, channel lettering and level nameplates as they cover the place of the
current line or the album details. They stay faded from line to line and through a pause of less than three
seconds. On **Screen** the pause begins once both the original and any delayed translation have ended.
In a longer pause they come back, and they make way again just before the next line. They also return as
they move clear or the display turns edge-on. The switch is unavailable while **Hide objects** is on.
The floating display faces the viewer above the objects
through pans, zooms and orbits. It holds the previous line at lower brightness during rests
and shows the first line before singing starts. Screen geometry only affects the picture.

Hover over a timed line to highlight it and see its adjusted seek time. Click to jump there.
Scroll over **Wall** or **Page** to browse while playback and highlighting continue. The display
follows the current line again after four seconds or when you click **Back to current line**.
Scroll outside the display to zoom the scene. Drag to orbit. Right-click the stage to copy the
current line, fine-tune timing or change the screen settings available in this layout.

Click artwork to enlarge it and click again
or press Esc to return. **Album cover** toggles artwork. The player keeps its aspect ratio
and square corners. On the front wall and every display the cover sits in the same kind of window with a fine
line around it, and so it does in exported video. The player uses embedded JPEG or PNG artwork first, then
looks for cover, folder, front or album images beside the track.

## Source and timing

Open **Lyrics → Source**. The player uses the first available source in this order.

1. A local file chosen with **Link lyrics…** for this track. **Unlink** restores automatic lookup.
2. Embedded MP4 lyrics.
3. A matching `.lrc`, `.lrcx`, `.ttml` or `.txt` file beside the audio, in that order.
4. A matching file in the directory chosen with **Lyrics folder…**.

Drop one of these files on the stage or the source card to link it to the playing
track. If the link fails, the player warns you and resumes automatic lookup. **Reveal** locates
the active file, or the media file for embedded lyrics. Click **Reload** after editing a file.

Change **Offset** in steps of 100 or 500 ms or enter an exact value. Positive values show the
words earlier. Negative values delay them. **0** clears the manual adjustment and keeps the one in the
lyrics file. **Total**, below the offset, is the sum of the two. Hover over it to see the file's own.
Click **Align next** as you hear the line shown under **Next** begin.
The reader accepts UTF-8, Unicode with a BOM and GBK. It supports line timing, inline square
or angle brackets for words, same-time translations and LyricsX translation rows.
Lines without word timing light up together. Browse plain text with **Line** at the bottom of the lyrics panel,
scroll over **Wall** or **Page**, or hold Alt or Option while scrolling over the object scene.
Plain text stays on the selected line.

The player reads [TTML files](../examples/cues.ttml) and TTML in embedded MP4 lyric text.
Use one `p` per line and timed `span` elements for words or syllables. In the example, the second line starts
at 0.5 seconds and its second span starts highlighting 450 ms later. Use `s` or `ms` for relative times.
Apple-style lyric clocks use absolute track time. Translations and romanization share the secondary line.
Playback and video export use the player's layout, highlight one lead line at a time and ignore TTML styling and regions.

## Type and motion

Select **Type** and choose Fusion Pixel or Noto Sans under **Typeface**. **Translation** shows all translations,
the current one, none or translations only. **Highlight timed words** fills the original
in time with the singing. **Word lift** offers Off, Single or Wave and defaults to two dots
of lift on the active character.

The **Line transition** choices are Cut, Typewriter, Scan line, Glitch, Dissolve
and Slide. The default is Slide with a 180 ms translation delay. If the next line has no translation, the last
one leaves together with its line. Full pages offer
a pixel arrow, distance dimming and pixel-step scrolling. **View transition** defaults to
620 ms. Set it to zero to disable layout animation. You can reverse a move without interrupting
playback. The player reads the system reduced-motion preference at startup.

On **Wall** and **Page** a new line lights up at once. The line before it gives up its highlight and arrow
while the list scrolls. A line and its translation fade together before reaching either edge. When **Translation** shows the
current line only, the translation dims but stays through a rest. It fades out as the next line starts, and the
new translation then fades in. An empty timestamp marks a rest without taking up a row.
If you seek into a rest or start an export there, the previous line has no highlight or current-line translation.
