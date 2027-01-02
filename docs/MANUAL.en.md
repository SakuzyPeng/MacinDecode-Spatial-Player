# User manual

[简体中文](MANUAL.md) · **English** · [back to the README](../README.en.md)

The [README](../README.en.md) gets the app installed, opened and making its first sound. This manual
picks up there and covers **what everything in the window is telling you**. It is not a design
document — the [developer docs](#further-reading) are elsewhere and describe how the code is put
together; this one only covers what you can see on screen.

You do not have to read it in order. Jump to what you are looking at: for the cubes and rings in the
scene, see [object loudness](#object-loudness-lvl); for which playback mode to choose and why
headphone compensation appears in only one of them, see [playback modes](#playback-modes).

## Contents

- [The window](#the-window)
  - [Keyboard shortcuts](#keyboard-shortcuts)
  - [System media controls](#system-media-controls)
  - [The queue](#the-queue)
- [Interface language](#interface-language)
- [Loudness normalization](#loudness-normalization)
- [The built-in demo](#the-built-in-demo)
- [The 3D scene](#the-3d-scene)
  - [The listener's view](#the-listeners-view)
- [Lyrics and covers](#lyrics-and-covers)
- [Visual settings](#visual-settings)
  - [Element labels (IDs)](#element-labels-ids)
  - [Object loudness (LVL)](#object-loudness-lvl)
  - [Fading persistently silent objects](#fading-persistently-silent-objects)
  - [The meter bank](#the-meter-bank)
  - [Listener skins](#listener-skins)
  - [The room view](#the-room-view)
- [Playback modes](#playback-modes)
  - [The four modes](#the-four-modes)
  - [Sections of the settings page](#sections-of-the-settings-page)
  - [System spatial audio](#system-spatial-audio)
  - [Speaker renderer](#speaker-renderer)
  - [Software binaural and HRTFs](#software-binaural-and-hrtfs)
  - [Headphone compensation (HpTF)](#headphone-compensation-hptf)
  - [Head tracking and listener orientation](#head-tracking-and-listener-orientation)
  - [OSC head tracking](#osc-head-tracking)
- [APAC multichannel playback](#apac-multichannel-playback)
- [E-AC-3 playback (experimental, third-party)](#e-ac-3-playback-experimental-third-party)
- [Exporting the object view](#exporting-the-object-view)
- [Looking inside a file](#looking-inside-a-file)
  - [File limits](#file-limits)
- [Further reading](#further-reading)

## The window

Apart from the stage page, the window has three parts:

- **The navigation rail**, left — **Albums**, **Songs**, **Artists**, **Playlists**, **Search**,
  **Favourites**, then **Stage**, and **Settings** at the bottom. While something plays, the Stage cell carries a small accent square.
- **The page** in the middle; each is described below.
- **The playback bar** along the bottom. On the left are the stage thumbnail, title, artist and codec badge.
  During playback the thumbnail shows a fixed angled view of the live scene. The listener follows your head
  orientation, and each cube and LFE cabinet deepens in colour as its level rises. When playback pauses or ends,
  or when no scene is available, the thumbnail shows the cover or, if missing, the stage icon.
  Click the thumbnail to open the stage. When there is room, use the bookmark at the right to add or remove the current song. Below the timeline are queue, shuffle,
  previous, back 5 seconds, play/pause, forward 5 seconds, next, repeat and volume. Repeat steps through repeat all, repeat one and off. On the
  right, select an output device and a normalization mode. When there is room the bar also shows the gain calculated for the track. When the library or playback fails, the line under the
  title turns into the error, in red. The queue button opens [the queue](#the-queue), which holds whatever plays next.

When you open the stage, its scene grows out of the thumbnail in the playback bar while a line draws the left column open.
If nothing is playing, the cover in the thumbnail moves to the column instead. Leaving the stage, for whichever page, runs the
same way back. When you open an album, its cover moves from where it was to the album's page, and returns to its place when you
go back. Both take less than a third of a second. You can use the new page or go back while they run. All other pages switch at once.
There are no transitions while your system is set to reduce motion.

### Keyboard shortcuts

These are the default keys. Change any of them under **Settings → Shortcuts**.

| Action | macOS | Windows and Linux |
| --- | --- | --- |
| Play or pause | Space or `K` | Space or `K` |
| Back / forward 5 seconds | `J` / `L` | `J` / `L` |
| Previous / next track | `⌘ ←` / `⌘ →` | `Ctrl ←` / `Ctrl →` |
| Volume down / up | `⌘ ↓` / `⌘ ↑` | `Ctrl ↓` / `Ctrl ↑` |
| Mute | `M` | `M` |
| Next view | `V` | `V` |
| Turn left / right | `←` / `→` | `←` / `→` |
| Look up / down | `↑` / `↓` | `↑` / `↓` |
| Recenter / hold orientation | `R` / `H` | `R` / `H` |
| Go to Albums, Songs, Artists, Playlists, Search, Favourites, Stage or Settings | Not set | Not set |

They work on every page of the main window. Open menus and modal dialogs keep their keyboard input, and so do text and
number fields. While you type, the shortcuts for playback, the volume and the pages still work if they include `⌘`
(`Ctrl` on Windows and Linux) or are function keys such as `F1`. Combinations that move the cursor or undo belong to
the text.
Turning, recentering and holding need the player to be in charge of the orientation: see
[Head tracking and listener orientation](#head-tracking-and-listener-orientation).
The volume moves by 5%, and keeps going while the key is held down. Its button shows the percentage for a moment.
Turning the volume up ends a mute, turning it down does not.
**Next view** works on the stage. It goes through the toolbar's presets in order: `ISO`, `TOP`, `BACK`, `SIDE` and
`POV`. From an angle you dragged to, it starts at `ISO`.
Going to a page does what a click in the navigation rail does. Set a key for the pages you want. Hovering over the
page in the rail then shows it. On the stage, press the stage's key again to go back to where you came from.
After going to **Search** you can type right away. The cursor stays in the search field until you press Esc, and then
single letters and digits are shortcuts again. Press the key for Search or click the field to type on.
When the timeline is seekable, **−5** and **+5** beside Play make the same jumps. Repeated presses add up to the earliest seekable position or the end of the track. Seeking while paused leaves playback paused.

**To change a key,** click its box and press the new key or combination. It works at once, and tooltips name the new one.
Esc or a click elsewhere gives up. Backspace takes the key away and leaves the action without one. Play or pause can have
two keys, every other action has one.

- The line under the name lists any bindings that would be removed. A turn also takes the combination with Shift.
  Click **Use it here** to remove all listed bindings and move the key, or press Esc to keep the current settings.
- Esc, Enter, Tab, Delete and Backspace are kept for lists, dialogs and the window, and so are the combinations for
  selecting all, the clipboard, the interface's size and quitting. The bottom of the page lists the usual ones.
- With `Shift`, a turn takes a step of 1°, so its key cannot include `Shift`.
- **Reset** appears beside an action whose key you changed. **Reset all** brings back every default and clears the keys
  for the pages.

### System media controls

On macOS and Windows, start playback to use the keyboard media keys, headset controls and system media panel. They also work when the window is minimized.
On AirPods with press controls, press once to play or pause, twice for the next track and three times for the previous track. Track availability follows the queue and playback order.

The player shares the title, artist, album, cover and position with the system panel. Drag the system timeline when it is available and the track supports seeking.
On macOS, previous and next take priority. When neither is available, the player offers five-second jumps. The system decides which controls to show.
Headset controls go to the system’s current media app. If another app takes over, click Play in this player. Restoring a paused session leaves other apps in control.

### The queue

The queue holds the songs that play next. You change it while you listen, without making a playlist first. Open it
with the queue button on the playback bar: it appears to the right of the page in wide windows, and above the
playback bar, two rows at a time, in narrow ones. The **Queue** tab on the stage shows the same queue.

Right-click a song or a selection in Songs, an album, an artist, Search, Favourites or a playlist and choose **Play next**.
Your selection plays in table order after the current song. If you choose **Play next** again, the latest selection plays first.

On an album page, choose **Play next** at the top of the **Add to playlist** menu to play the whole album or the songs
that match your codec filter. The queue button briefly shows a check mark and the current song plays on.
If nothing has played yet, the first song is loaded and waits for you to press play.

To compare two mixes or encodings of a song, play one of them, choose **Play next** for the other, and go back and forth
with the previous and next buttons. Every row of the queue names the file, the codec and the duration, so versions
with the same title can be told apart.

In the queue you can:

- Double-click a row to jump to it.
- Drag a row to another place. The queue scrolls by itself when you reach its upper or lower edge.
- Point at a row and click the **×** that replaces its number to take it out. If it is playing, it plays to the end.
- Right-click a row to play it next, remove it, add it to a playlist, open its folder or copy its path.
- Choose **Clear** to keep only the current song.
- Choose **Save as list…** to save the whole queue as a new playlist.

Songs you queued that have yet to play have their numbers in the accent colour, and the header says how many there are,
such as “2 queued”. Shuffle plays them first, in order, before it draws anything at random. They also stay when you
play another album or playlist, right after the song you chose. Songs you skip by jumping ahead in the queue no longer
count as queued.

While a saved playlist plays, the queue shows that playlist and says “Following” with its name. As soon as you add,
move, remove or clear anything, the player copies it into the queue and changes the copy. The playlist stays as it
was. A file is in the queue only once, so adding it again moves it.

The queue is saved automatically and is still there when you open the player again. It stays at the top of
the **Playlists** page and cannot be renamed or deleted. While another playlist plays, you find the previous queue
there. Double-click a song in it to go on with it.

### Albums, songs, artists, search and favourites

- **Albums** is a poster wall: square covers, each over a band with the album, its codec badge ("+1" when it
  has more than one codec), the artist and the year. Each row spans four navigation cells. The number of
  columns adjusts when you resize the window or open the queue. The built-in demo has a tile of its own, badged
  **Live synthesis** so it is never read as a decode. Along the top: a codec filter (All / AC-4 / E-AC-3 /
  APAC / Demo), posters or a list, and **Add folder…**. Click an album to open it; double-click to play it.
  An empty library lists the first steps instead: add a folder, add files, or play the demo.
- **An album** lists files by disc and track number. A missing number appears as “—”. Choose a codec to filter the files. The file count, duration, **Play**, **Shuffle play** and **Add to playlist** follow this filter. Other pages keep their own filters. **Edit info…** and the bookmark still apply to the whole album.
- **Songs** lets you filter by codec, play the results in order or shuffle them. Click Title, Artist or Album to sort. Click again to reverse the order. When a column is hidden, use the number header to choose the sort key. The codec filter keeps only matching files.
- **Artists** lists artists by name or track count on the left. Pick one, then click a release to filter the songs. Click it again or choose **All releases** to clear the filter. Double-click a cover for album details. A guest singer on a compilation has a list of their own performances.
- **Search** matches song, artist, album, version title, file path, codec, channel layout and declared E-AC-3 bit rate. Try a suggested term or type your own, then filter by format. Click a related artist or album and return to the same search. **Play results** queues the matched versions in the displayed order. **Shuffle play** shuffles that set.
- **Favourites** shows counts for songs, albums and artists. Sort or shuffle songs, switch saved albums between posters and a list, or browse an artist’s releases. Clicking an album opens it in the artist browser when the album has an artist. Compilations open in album details.

Library tables show **one file per row**, including identical copies. The file name appears under the title. If space is tight, the player shortens shared prefixes first. Matching names include directory information. Hover over a file name to see its full path. JOC shows both channel layout and object count. E-AC-3 shows the declared bit rate when available.

**Click** a file to see its path, codec, bit rate and size in the information bar. Cmd/Ctrl-click toggles a file, Shift-click selects a range and Cmd/Ctrl+A selects all. With multiple files selected, the bar shows the count, total size, duration and any unavailable files. Press Esc or click the empty part of the table to clear the selection and hide the bar.

**Double-click** to fill [the queue](#the-queue) with the visible files in order, starting with the clicked file and skipping unavailable files. Right-click to play only the selection, play it next, or add it to an existing or new playlist.

Right-click a file to reveal it, copy its path or edit its information. You can also favourite or remove several files together. Check the paths in the confirmation dialog before removing files. Any file that could not be removed is listed afterwards with its path and the reason.

- **Remove from library** hides only that path and keeps the file and playlists. This works even if the drive is offline. Scans skip the path until you use **Add files** in a playlist to restore it.
- **Move to Trash** moves the selected source file to the system Trash and removes its entries from the library and all playlists. Check the path before confirming. If the system cannot trash the file, the player will never try permanent deletion.

In the library, Delete or Backspace opens the Trash confirmation. Unavailable or unverified files are skipped. See [album grouping](PLAYLISTS.md#曲库与归组).

#### Edit info

For a song you can change the title, artist, album, album artist, genre, year, disc and track. The song dialog
shows that song’s own genre and year. The playback bar also shows the corrected title and artist. From an album
page you can change the album title, album artist, genre and year for all its songs.

Only changed fields are saved. Changes appear in the accent colour. Clear a field to restore the file’s own
value. **Revert all edits** removes every edit on the selected songs, including earlier song edits when used
from the album page. Edits stay in the library and **never change the audio files**. They survive renaming,
moving, or taking a file away and bringing it back.

To join two folders of the same album, enter the same album artist on both. If the name appears as a dim
suggestion, type it in to confirm it. The detail page follows a renamed album. If reverting edits splits the
album and the original group disappears, the page returns to the album list.

After a file finishes scanning you can edit or favourite it. Copies with the same audio share edits and favourites. Different streams keep their own settings. The album editor tells you
how many unfinished songs it will skip. The album bookmark becomes available when all versions have been
scanned. Removing an album from favourites clears its entire saved group and leaves individual song favourites
intact. See [PLAYLISTS.md](PLAYLISTS.md#编辑信息与收藏).

### Playlists

The left column shows each list’s song count and playback mode. Choose **New playlist** or **Manage playlists** at the bottom to edit lists in the right pane. Enter a name and click **Create**. **Reset name** restores the default name. When editing an existing list, **Rename** saves the change and **New** starts a new draft. Choose **Done** or select a list on the left to return to its tracks.
The selected list has playback mode, bitstream details and playback controls at the top. At the bottom, add files, move selected items up or down, remove them, or use **⋯** to transfer them to another playlist.

After a v1 upgrade, **v1 backup** at the bottom of **Manage playlists** names
the copy made for this upgrade. Click **Open containing folder** to locate it before returning to an earlier
version. The [FAQ](../README.en.md#faq) covers the restore steps.
Rows show track number, cover, title and file name, artist, album, codec and bit rate, layout or status, and duration. Artist and album columns collapse as space runs out. Right-click and choose **Play another version** to audition it in the queue with the playlist’s track order. The saved list retains its original files. **Remove from this playlist** and Delete affect only the playlist. **Move to Trash** also moves the source file and removes its entries in every playlist. After a rescan, a missing file stays in
place with **File not found** in its status cell. Click **Locate file…** to point it at a new location or
rescan after restoring it to its original location. Decode errors appear separately and do not contribute to
the missing file count. An item without a title tag shows
its file name, and one without an album tag its folder's name, both in a lighter colour.
Hover over a truncated title, artist or album in a playlist or library table to read the full text.
Hover over the playlist thumbnail or track number to see the file path and where inferred names came from. A file just added shows its file name until its tags have been read in the background. The
badge says what the container declares; how the stream actually plays is in the inspection report and the
playback status. **Single-click** an item to inspect it. **Double-click** (or press Enter, or right-click →
Play) to start playback. Choose **Open containing folder** from the item's context menu to locate it in your
file manager. The line under the list is the library's status, with **Retry** when the library failed.

### The stage

The stage sidebar starts with Back, **Track**, **Queue**, **Stream**, **Status** and the bookmark for the current track.
Click the arrow on the sidebar’s right edge to collapse it. Back, the title and the playback controls move to the bottom.
Click the arrow at the left edge of the stage to restore the same tab. Opening the queue or diagnostics also brings the sidebar back.
Queue, Stream and Status scroll by whole rows. Visible rows share the spare height so the last row meets the table or message below.
A queue of a few songs, or a stream report with a few rows left, keeps the same row height and leaves the rest empty.
You can still scroll through a warning taller than the pane.
The four rows above playback show codec, output, head tracking and loudness.
The output row pairs the device with the renderer. Hover over the renderer for its current state.
The cover keeps its own proportions, set into a window cut out of a sheet of board. A square cover is as wide
as the buttons above it, a portrait one grows with the window, and without a cover the window stays empty.
Black bars that belong to the picture itself are shown as they are.
The title, artist, album and year wrap into centred lines. The whole block sits midway between
the board and the table. If the text exceeds the available height, scroll over it to read the rest.
There is no status text while a track simply plays. A message takes one more row above the table when something
takes longer than a second, when seeking is not possible yet, or when something went wrong. It leaves when that is
over. A red one is a warning: click it to read all of it under **Status**. While the sidebar is collapsed, the message
stands below the title at the bottom, in place of the artist and album.
On builds with silent scene preview, the stage indicates that there is no audio output even while paused or indexing.
Click the current value in the table to change the device, head tracking source or normalization mode.
System spatial audio controls the default device and head orientation. The head source is also read-only
while Windows uses static speakers for discrete channels.

The **Queue**, **Stream** and **Status** tabs replace the large cover with a panel.
A small cover and the current title stay at the top. The panel follows track changes. Press the same button
again, click **×** or press `Esc` to return to the large cover.

- **Queue** is the same one as in the library, and works the same way: see [The queue](#the-queue). Double-click
  another row to play it while staying on the stage.
- **Bitstream details** groups the current file's fields. Click a heading to expand or collapse it. Filter by
  field name or value, including fields in closed groups. Click a row to copy its value or **Copy report** for the full report.
  The diagonal arrow opens the details in a separate window.
- **Diagnostics** shows live readings of the decoder, the buffers and the output, such as the playhead, the output
  queue and the underruns. A warning stands above them in full. **Copy report** copies every reading together with the
  version, the system and the compiled features, ready to paste into a bug report.

The middle column starts with a 57 px scene toolbar showing the listener's heading (a square indicator
and the yaw), sit down / stand up, the reference-frame counts, **Lyrics**, **Meters**, **Export**, and the
`...` menu (diagnostics, the meter bank switch, **Visual settings…**). The 3D scene fills the rest, where every
object's position is drawn live. The camera group stays centred. When space runs out, Reset and projection move into the View menu first; the counts shorten to **Scene** and **Head** and then move into the menu; the views themselves go last. Use **Meters** when visible or toggle the meter bank in `...`. **Lyrics** and **Recenter** can also move into the menu.
Opening the **meter bank** adds a 196 px column on the right: the title and both
units on top, one row per object sharing the height (scrolling when there are many), and a fixed 93 px block
for two LFE channels at the bottom, "—" where a channel is absent. See [the meter bank](#the-meter-bank).
In a narrow window with the
lyrics panel open, the column gives way to the scene. Back, the title and the controls move to a band along
the bottom. Without room for text only the mark of a message remains; hover over it to read the message. Pressing the queue button then closes the lyrics panel and restores the sidebar.

### Settings

Each section in the sidebar shows its current configuration under its name. The orange bar marks the open section.
A green square marks the active renderer. **About** at the bottom shows the version and opens the build overview in the same pane.
The top line on the right shows the section name and the current output or error. Type a setting or section name in
**Search settings**. Click a result or a section in the sidebar to end the search and open that section.
Opening **Visual settings** from the stage also clears the search.

Every setting has its name and a short note on the left and its control on the right, two to a row where the window
is wide enough. Some explain more when you hover over the name or the note. A switch can be turned anywhere in its cell.
**Reset** appears beside the name of a level or a tone control that has left its usual value.

In **Output & Mode**, choose a **Playback mode**, then a **Renderer**. For example, choose **Binaural**
and then **SAF HRTF** or **Room Renderer**. Click **Configure →**, or the renderer or headphone compensation in
**Signal flow**, to open its settings. Browsing other sections preserves the current playback mode; **Switch to**
in the top line activates the renderer you are looking at. The **Output device** and **Head Tracking** menus are
read-only when managed by the system. **Signal flow** shows headphone compensation only while it is applied.
**Loudness normalization** shares its mode with the stage and playback bar. Hover over the mode description
for details. When enabled, loudness, true peak and gain appear side by side under **Current track**.

**About → Overview** lists what this build was compiled with. Click **Copy environment info** for an English build
summary. **View notice** opens the corresponding license. Under **Licenses**, filter by license or dependency, select
an entry on the left and read or copy its original text on the right.

**Library folders** adds, removes and rescans folders. Each folder counts available songs once, including songs with several encodings or identical copies. The player reads their files in the background and
fingerprints each one by its audio, pausing for ten seconds whenever playback stutters. When a file moves into
a library folder, the scan compares its full audio track against the saved fingerprint and relinks every
playlist on a unique match. Fragmented MP4 files cannot be relinked automatically. When several copies match
or the found file is already in a list, check **Moved files**. Choose **Use the found file** to update the
item's playlist entries, choose **Dismiss**, or leave the decision for the next launch.

## Interface language

Choose the interface language under **Settings → Language**:

- **System** (the default) — goes down the system's list of preferred languages and takes
  the first one it knows, or English if it knows none. Every Chinese locale, Traditional Chinese ones
  included, shows Simplified Chinese. Hover over the note to see which language it has picked.
- **English** or **简体中文** — always that language, whatever the system says.

Each language is listed in its own script, so you can find yours without reading the current one. The
change applies at once, without a restart, and is saved with your settings.

All windows follow the selected language, including **Export Video** if it is already open.
Error messages and specification terms (field names and values) in **Bitstream Details** stay in English.
Switching languages leaves the exported video's default title, default file name and on-screen text unchanged.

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

## The built-in demo

The **Built-in demo** tile on the Albums page plays a piece the application carries with it, on the stage. It needs no
file, so the 3D scene, the meter bank, HRTF switching and head tracking are all demonstrable the
moment you install — AC-4 and APAC spatial material is hard to come by otherwise. Playing any track stops it. The demo defaults to **Repeat one**; press the repeat button in the
playing controls for **Play once** to stop after one run. Pause, resume, seeking and replay after the end use
the ordinary transport controls. The demo's mode does not change any playlist's mode.

**It is not decoded.** The sound is synthesised by the application in real time and never passes
through the decoder, which is why the container under **Status** reads `built-in demo`
rather than `raw AC-4` or `ISO BMFF`. It can show you that the output path, the renderer, the scene
view and the meters are working; it can say nothing about the decoder. That cuts the other way too,
and usefully: when something misbehaves, playing the demo separates a decoding problem from an output
problem in one step.

The demo keeps your place in the playlist. On the stage, **Stop demo** replaces **Stream**.
Press it to restore the previous file at its saved position, paused. Returning to the library keeps
the demo playing. Double-click a playlist file to end the demo and play that file.

### The piece

Pachelbel's Canon in D (1694, public domain), about three minutes. Choosing a piece everyone knows
is deliberate: if the renderer drops a voice or puts an object in the wrong place, an unfamiliar
piece just sounds like itself, whereas in the canon the second voice is playing what the first
played eight beats ago — the thing to compare against is already in your short-term memory.

The three violins play one melodic line, two bars apart. On stage they share a circular path with
their angular offset proportional to their delay, so **what you hear echoing is what you see going
round**.

### What it demonstrates, in order

The piece is divided into phases, each showing one thing. Boundaries fall where the bass returns to
its first note:

| Roughly | What to watch |
| --- | --- |
| 0–20 s | The bass alone, then the three violins entering in turn. Plain bearing, and the trails. |
| 20–60 s | Three voices circling, 120° apart. The canon's form becomes the scene's structure. |
| 60–87 s | The densest passage in the piece. Deliberately *not* split into objects: the three lines keep flying. |
| 87–127 s | Twin objects on the same material in the same timbre, one head-locked and one scene-relative. Turn your head and only one follows you — the single comparison in this manual most worth trying yourself. |
| 127–153 s | The keyboard: every ringing note gets an object of its own, placed by its pitch. Higher notes sit further right and higher up, and sharps sit further back, because that is where the black keys are. |
| 153–173 s | What the metadata can say and the audio cannot: an object at full gain sounding nothing (the footprint keeps its gain ring while the cube recedes), an object switching `metadata_active` on and off, and two whose gain ramps rather than steps. |
| 173 s– | Back to the circling, and the close. |

**The demo produces a lot of hollow wire boxes**, the keyboard phase most of all. Its sixteen object
slots are time-division multiplexed: when a note takes a slot over, the player sends a position
update with a zero-frame ramp, so that object **teleports** to the new note's place. Those hollow
marks therefore say "this slot changed hands", not "an object flew across the room" — they are the
jump annotation described under [the 3D scene](#the-3d-scene). The circling phases are the opposite:
their position updates carry ramps, and come out as even trails.

**About height**: pitch is mapped to elevation, and that mapping is clearly visible but only coarsely
audible. Elevation cues come almost entirely from the folds of your own ears, and the difference
people can resolve there is 10°–20°, far worse than from side to side. That limit is itself the
point: it makes this the place to compare
[software binaural and HRTFs](#software-binaural-and-hrtfs) — load a different SOFA profile and
watch how much more, or less, of that height contour you can actually hear.

## The 3D scene

Drag to **orbit the scene**. Both azimuth and elevation stay where you release the pointer.
Use `Shift` + drag to pan and scroll to zoom. Select `ISO` / `TOP` / `BACK` / `SIDE` in the scene
toolbar for a preset view, or `POV` for [the listener's view](#the-listeners-view). `RESET` restores the default angles, zoom and pan. The `ORTHO` / `PERSP`
group next to them switches between orthographic and perspective projection. When the toolbar has no
room for them (a narrow window, or the lyrics panel open), both groups move into **View** in the **...** menu.
While **Page** displays lyrics or cover art in place of the 3D scene, both groups are hidden.

**That switch is not a matter of taste; it answers a specific problem.** The footprint carries gain
by growing, so an object quieter than **−18.8 dB** has a footprint narrower than its own cube — and
an orthographic straight-down view puts a cube and the footprint beneath it on exactly the same
pixels:

![Orthographic and perspective compared from straight down. The footprints of the -26 dB and -33 dB objects are completely covered by their own cubes in ORTHO, and reappear in PERSP once parallax slides the two apart.](../assets/readme/projection-modes.svg)

Below that crossover a footprint is **invisible** in `ORTHO` + `TOP`. Perspective separates the two
by parallax — by more the further the object sits from the view axis — and the footprints come back.
So when something is missing from a straight-down view, try the projection toggle first.

Click **Sit down** beside **Object scene** to bring up the chair and seat the listener. Click **Stand up** to reverse the animation. Both work while playback is paused.

**At most 22 objects are drawn at once.** Past that, the bottom left says how many were left out —
left out of the picture, not out of the audio.

**Reference frames:** with element numbers enabled, **black numbers identify scene-relative objects**
and **white numbers identify head-locked objects**. Live counts for both appear above the scene in
fixed square badges with centred numbers, so nothing shifts when a count goes from one digit to two.

The difference **only exists while the head turns**, and it runs the opposite way to the intuition:

![Reference frames compared, head forward and then turned 45 degrees. The scene-relative object stays in its cell while its bearing changes from 100 to 55 degrees; the head-locked object keeps a bearing of 75 degrees while its place swings 45 degrees with the head.](../assets/readme/reference-frames.svg)

Each keeps a different thing constant: **scene relative keeps its place and gives up its bearing;
head locked keeps its bearing and gives up its place**. And **the bearing is what you hear**. So the
head tracking everyone knows — sound pinned to the room, something apparently moving past you as you
turn — is **scene relative**. **Head locked** sounds like nothing changed at all; only the picture
follows your head.

The one that moves on screen is the one that does not move in your ears.

**Trails** mark where each object has been. The player takes a position every **40 ms** and keeps
the most recent **40** marks, or **1.6 seconds** of history. Each mark starts at 0.30 of the cube's
edge length. With **Dynamic footprints and trails (LVL)** on, it scales with the level measured at
that point in time. Older marks are paler, so the bright end is the newest.
Each mark also drops a fainter copy of itself onto the floor. That
projection is not decoration: at a grazing or axis-aligned view the airborne marks carry no depth at
all, and the projection is what still places the path on the grid.

The **gap between marks is speed**. An OAMD ramp is a piecewise-linear path, so it comes out as
evenly spaced marks, and the shorter the ramp the wider they spread.

**But "crossed quickly" and "was never in between" are different things, and spacing alone cannot
tell them apart.**

![A travelled trail and a jumped one compared. On the left ten solid marks are evenly spaced, so the object crossed the room. On the right the marks bunch at each side, the two facing the gap are hollow outlines, a short arrow sits at the end it left, and nothing joins them.](../assets/readme/trail-jumps.svg)

When the metadata moves an object **instantly** — a position update whose ramp is zero frames — the
player draws **both ends of that jump as hollow wire boxes**, 1.6 times the size of an ordinary mark
and **never faded by age**, because these are the two marks the eye is meant to find. At the end the
object **left**, a short arrow points the way it went. The arrow is measured in screen points, so it
stays the same size at any zoom.

Nothing joins the two, deliberately: none of that distance was travelled. Joined by a line — or left
solid like every other mark — the jump would read as "it crossed the room very fast", which is
exactly the reading worth preventing.

Two thresholds, and they are not the same one. **Whether it was a jump** is a fact, decided by
`ramp_frames == 0` on the position update in the bitstream. **Whether it is worth marking** is a
perceptual judgement: the two ends must be at least **0.30** apart, in a room whose coordinates run
−1 to 1. Without that second one, a stream that sends a small instant correction on every update
would turn the whole trail into a chain of hollow marks, which is worse than the problem.

Trails clear in two places: when the playback key changes (a seek, a new source), and when a slot
**changes element or reference frame** — the history belongs to an object, not to a slot number.

The scene answers where a sounding object is. How much it is sounding is what the switches below
decide.

### The listener's view

Click **POV** in the toolbar and the camera flies into the listener's head, to look out from where they are.
Any other view flies back out, with the projection and zoom as you left them.

**With the camera aligned to your head, you see each object where you hear it.** What sounds on the left is on the left of the picture, and what sounds
high up is high up: the ordinary box draws heights at half their size, but in here objects stand at the
directions the renderer really uses. [The room view](#the-room-view) places them where they sound to begin
with. Inside it all six surfaces are there, with the lyrics and the cover on the front wall straight ahead.

**Drag to adjust the view.** The adjustment stays when you let go. Double-click an empty part of the scene
or click **POV** again to reset the camera.

- **PoseBridge, OSC, AirPods or Automatic with tracking active.** The view follows you as you turn, look down
  or tilt your head. Dragging adjusts the camera's yaw and pitch. The next head movement starts from that
  angle, while the sound keeps following the sensor. Reset the camera to align it with your head without
  changing the sound. Holding and resuming with `H` preserves the offset. Press `R` or **Recenter** to set the
  sensor's forward direction and clear the offset. Leaving POV or changing sources also clears the offset.
- **Manual, fixed or Automatic without tracking.** When the player controls your orientation, dragging selects
  Manual and turns the view and sound together. Both stay where you release them and reset together.
- **System spatial audio or preview only.** Dragging moves just the camera. Reset it to face forward.

**Smoother head turns.** When tracking updates arrive less often than the screen refreshes, the player
spreads each turn over several frames. At 20 updates per second this adds about 25 ms of visual delay
during a steady turn. Audio and mouse movement bypass this step.

**Look down to see yourself.** Your body, arms and legs wear the [skin](#listener-skins) you chose. When you sit,
you can see the chair too. Your body stays hidden when you look straight ahead and fades in between 10° and 25°
down. When it enters the picture depends on your posture, field of view and aspect ratio. In a 16:9 picture at
the default field of view, look straight forward and down about 60° to see your feet at the bottom of the frame
when standing. When seated, your knees come into view sooner.
Your body always faces forward, so turning your head and looking down reveals your shoulder. Between 100° and
120° of turn, your body fades out to reveal objects behind you. Your head, the headrest and the chair back stay hidden.

Scroll to widen or narrow the view. There is no panning in here, and the projection switch and **Sit down**
have nothing to do. An object close to your head fades, so that one cube cannot fill the picture, and trails
are drawn finer.

The **plan** at the bottom right shows your surroundings from above. The black square is you, the wedge is what the
picture covers, orange objects are in the picture, and grey ones are beside you, behind you, or above or below it.
The bottom left gives the direction and the field of view: `az` is positive to the left and `el` upwards, as for an
object's azimuth and elevation. With the system set to reduce motion, the view changes at once instead of flying.

## Lyrics and covers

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
| Subtitles | A 92 px band under the scene, split from it by one rule | Optional front wall |
| Screen | Two-line display in 3D | Optional artwork on the left |
| Wall | Full page in 3D | Inside the display |
| Page | Light lyrics-only page | Left in wide views, above in narrow views |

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

### Source and timing

Open **Lyrics → Source**. The player uses the first available source in this order.

1. A local file chosen with **Link lyrics…** for this track. **Unlink** restores automatic lookup.
2. Embedded MP4 lyrics.
3. A matching `.lrc`, `.lrcx`, `.ttml` or `.txt` file beside the audio, in that order.
4. A matching file in the directory chosen with **Lyrics folder…**.

Drop one of these files on the stage or the source card to link it to the playing
track. If the link fails, the player warns you and resumes automatic lookup. **Reveal** locates
the active file, or the media file for embedded lyrics. Click **Reload** after editing a file.

Change **Offset** in steps of 100 or 500 ms or enter an exact value. Positive values show the
words earlier. Negative values delay them. **0** clears the manual adjustment. **File** shows
the offset in the lyrics file and **Effective** shows the sum. Click **Align next**
as you hear the line shown under **Next** begin.
The reader accepts UTF-8, Unicode with a BOM and GBK. It supports line timing, inline square
or angle brackets for words, same-time translations and LyricsX translation rows.
Lines without word timing light up together. Browse plain text with **Line** at the bottom of the lyrics panel,
scroll over **Wall** or **Page**, or hold Alt or Option while scrolling over the object scene.
Plain text stays on the selected line.

The player reads [TTML files](examples/cues.ttml) and TTML in embedded MP4 lyric text.
Use one `p` per line and timed `span` elements for words or syllables. In the example, the second line starts
at 0.5 seconds and its second span starts highlighting 450 ms later. Use `s` or `ms` for relative times.
Apple-style lyric clocks use absolute track time. Translations and romanization share the secondary line.
Playback and video export use the player's layout, highlight one lead line at a time and ignore TTML styling and regions.

### Type and motion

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

## Visual settings

**Settings → Visual & Stage → Stage projection** shares the perspective and orthographic options with the stage toolbar. Switching retains the current view direction.

Element labels, dynamic footprints and trails, and silent-object fading start on. Level nameplates and
the meter bank start off. Each switch is independent, and the player remembers your choices across restarts.

### Element labels (IDs)

Channel-based audio shows the source channel name on all six cube faces, for example `L`, `Rs` or `Ltf`. LFE cabinets also carry their source channel names. Dynamic objects keep their one-based scene numbers. Each cube face has a 17×17 grid of square dots. One-, two- and three-character labels use the same centred 5×7 lettering. Longer names can wrap, and digits retain their seven-segment shapes. Exported videos use the same labels.

Labels follow the cube through occlusion and fading. Scene-relative objects use black lettering and head-locked objects use white. Hiding level nameplates leaves these labels in place.

### Object loudness (LVL)

**Dynamic footprints and trails (LVL)** shows a gain ring and a measured core on the floor. Each
trail dot scales with its recorded level. Turn this off to see a solid gain mark and trail dots
whose size is independent of level.

**Level nameplates** shows numeric readings above objects and LFE cabinets. Leave it off to keep
the view clear while the footprints respond to the music. On upgrade, the previous **Object loudness
(LVL)** setting carries over to dynamic footprints and trails. Nameplates start off. The export
window keeps its own settings.

![The object footprint's two readings: a hairline ring at the gain the metadata asks for and a filled core at the level actually measured, with three cases — sounding, gained but empty, and silent.](../assets/readme/object-footprint.svg)

- **The hairline ring is gain** — the value the metadata *asks* for.
- **The filled core is level** — the value the object actually *delivers*.
- Both use a consistent level range and decibel-based geometry. The core can never
  exceed the ring, and **the gap between them is the whole reading**.

**A wide ring around a small core** is an object that was positioned and gained but has almost no
signal in it. That is exactly the fault gain alone can never show: the gain is full, the picture
looks right, and there is no sound.

**The meter bank's unit button controls every readout.** dBFS selects the fast 30 ms meter;
LUFS-M selects the full 400 ms momentary reading. Object and **LFE channel 0** nameplates, meter
rows, footprint cores and trail levels all follow that selection. The scene keeps the selected unit
when the bank is hidden.

Nameplates keep a fixed width with separate sign and digit cells. A silent reading dims before it
fades; each measurement window retains its own silence timer. Trails retain both historical levels,
so changing units still shows what was measured at each breadcrumb.

All channels use the same K-weighting before rendering, including metadata gain and excluding
master volume, with reference-implementation checks. These are individual channel diagnostics,
not a programme loudness sum. The LFE nameplate is anchored above its fixed front-wall cabinet.

### Fading persistently silent objects

Silent-object fading works independently of dynamic footprints and level nameplates. The player
keeps detecting silence even with both displays off.

![Three stages of a persistently silent object: sounding, then the readout turns to minus infinity and the plate dims, then after about two seconds the cube fades to a ghost while the gain ring stays on the floor.](../assets/readme/silent-objects.svg)

The silence timer runs while the post-gain sample peak in the selected meter window is zero. The graphical scale ends at −60 dB. Quieter signals still show a numeric level. After about two seconds of silence an object fades out of the scene: its nameplate goes from that
dim to nothing, and its cube recedes to a ghost. **Its gain ring stays on the floor.**

That is deliberate, and it is the most important thing about this switch: **"full gain, empty track"
is itself persistently silent**. Hiding the ring along with everything else would hide the fault at
exactly the moment it became most visible. Sound returning restores everything at once.

A grey **Silent** count above the scene says how many objects have faded out. Switching fading off
keeps every object on screen and hides that count, leaving a silent plate resting at its dim. **The
silence clock keeps running while the switch is off**, so turning it back on finds each object where
it is rather than restarting its hold.

### The meter bank

**Meter bank (side panel)** opens a strip to the right of the 3D view with one row per object.
You can read levels there even with nameplates hidden.

Channel audio uses source names such as **L**, **Rs** and **Ltf**. The bottom two rows are reserved for LFE, with “—” for an absent channel. APAC 22.2 labels them **LFE2** and **LFE3**. Dynamic objects keep their numbers. An unnamed LFE appears as **0**, or **L1** and **L2** for two inputs. While the stage shows a room's virtual speakers, each row is a speaker. Each row shows level, metadata gain, peak hold and clipping.
It follows the selected unit just like every other row. All bars and readout columns stay aligned,
and LFE does not consume any of the 22 object slots.

![One meter bank row's four marks: the bar is the measured level, a tick is the gain the metadata asked for on the same scale, a line is the peak marker, and a red segment at full scale means a sample clipped.](../assets/readme/meter-row.svg)

Each row has four marks. Hover over the **Meter bank** heading to see the legend.

- **The bar** — the measured level, filling from the left.
- **The tick** — the gain the metadata asked for, on **the same scale**.
- **The line** — the peak marker, which holds for about 1.6 seconds and then slides.
- **The red segment at full scale** — a sample clipped.

A bar far short of the tick is the footprint's "positioned, gained, and nothing in the track" case
again, read exactly here rather than by eye.

**The button in the header switches the unit, and its label is the unit you are looking at:**

- **`dBFS`** — fast levels for every channel: a 30 ms window with meter ballistics.
- **`LUFS-M`** — K-weighted momentary channel loudness over the full 400 ms window,
  **without meter ballistics**.

Switching changes **what the bar and the number both measure**, rather than relabelling one value.

Clipping is the one reading that is not weighted at all, because a converter does not clip according
to a model of hearing.

The bank and the scene are **not smaller copies of each other**: the bank answers which objects are
sounding and by how much, the scene answers where they are. Both share one decibel scale and one
criterion for silence.

In shorter windows, scroll vertically through the rows; the bank header and the transport stay in
place.

### Listener skins

**Settings → Visual & Stage → Listener Avatar** sets the figure used in the scene and head orientation previews. It is also what you see
of yourself when you look down in [the listener's view](#the-listeners-view).

Use **Import PNG…** to import a standard 64×64 Minecraft skin. Transparent arm margins identify
Steve (4 px arms) or Alex (3 px arms) automatically. Use **Body model** to override the detection for
images whose editor filled those margins.

Skins include separate left and right limbs, transparent clothing layers and the existing head pose.
Legacy 64×32 Steve skins work too. Imports are copied to `skins/` in the data directory, so moving or
deleting the original is safe. The list, the selected skin and the body override all survive
restarts. Choose **Default figure** to restore the original listener. **Remove** removes the selected import and its managed copy.

### The room view

When the [Room binaural renderer](#room-binaural) is selected, **Settings → Visual & Stage → Draw the modelled room** shows the listening room to scale.

- **Walls fade as the camera turns.** Each wall and its panels fade out over the last 15° before
  the view turns edge-on. Turning back brings them into view gradually. The ceiling, floor fill
  and embedded display follow their surfaces. Room edges and the floor ruler stay visible.
- **The treatment reads the absorption and nothing else.** Walls carry vertical panels at a 0.6 m
  pitch, each as wide as the surface's mean absorption times the pitch, so the reference room (0.94)
  is almost fully covered; the ceiling carries square tiles; the floor's tone deepens with its
  absorption. No doors, windows, diffusers or bass traps, because the model has none.
- **The floor is a metric ruler** counted from the listener: 0.5 m squares, a heavier line every
  metre, and two axes through the listener.
- **The dashed box is the Scene's unit cube** — the ordinary view's whole box — centred on the
  ears and sized by the scene unit; whatever part of it leaves the reachable room is drawn red. With
  an Automatic scene unit the cube is exactly the reachable room.
- **The listener sits**, in Minecraft's sitting pose, with the head's centre on the listening
  position, at real size (about 1.6 m tall on a 0.3 m seat in the reference room), on a low-backed
  chair. The chair is not in the room model and has no effect on the sound. Skins work as usual.
- **Objects are drawn where they actually sound.** Mapped to metres by the scene unit (each
  direction to its own wall when it is Automatic), a source beyond a wall is pulled back inside
  along its own direction, and the scene draws it there; its nameplate, drop
  line, footprint and trail follow. A head-locked source keeps its head-relative distance when
  the listener turns.
- **With virtual speakers** the room shows the speakers unless **Stage shows** is set to **Objects** (see [Room binaural](#room-binaural)).
  Head-locked objects then stay put when the head turns, because they play from the speakers.
- With automatic mapping, a calibrated room shows fixed APAC speakers at the positions used by the
  renderer. The room view omits LFE cabinets and nameplates, including the two independently
  rendered subwoofers in a calibrated 22.2 room.

**The two views switch over about 1.6 seconds**, whenever the room renderer is chosen or left or
this switch is turned, so you can follow which object went where:

1. The box shrinks or grows onto what it is in the room (the dashed unit cube), the floor moves to
   the room's, the listener takes their real size, every object travels from its place in the box to
   where it sounds in the room, and the LFE cabinet shrinks away;
2. the walls, their treatment and the edges rise from the floor while the metric ruler fades in, and
   the box hands over to the dashed cube;
3. the chair grows under the listener;
4. the listener sits, with their ears coming to rest on the listening position.

Leaving the room plays the same switch backwards, and changing your mind halfway turns it round from
where it is. Choosing another room package is a cut, not a switch, and a player that starts in the
room opens there.

With the switch off, the panner's box is drawn even while the room renderer plays.

## Playback modes

Switch on the **Settings** page. **Picking the wrong one costs nothing** — mode changes are applied
live and do not interrupt decoding of the current track.

First, where the sound actually goes:

![Three playback paths. Windows object passthrough hands dynamic objects to the system; system spatial audio renders a speaker bed first and hands that over; Software binaural does HRTF, headphone compensation and limiting inside the player before producing two channels.](../assets/readme/playback-paths.svg)

The picture settles something that otherwise takes several sentences: **the first two paths hand off
to the operating system before two channels exist**, so anything that acts on the final two channels
— [headphone compensation](#headphone-compensation-hptf) does — can only exist in the third.

### The four modes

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
[what Windows spatial audio needs](../README.en.md#what-windows-spatial-audio-needs) in the README.

On Windows, **Settings → Output & Mode → Windows endpoint capabilities** lists each render endpoint’s active spatial format, native static mask, support for the complete 7.1.4 and 8.1.4.4 static beds, and maximum dynamic object count. The default endpoint is expanded. You can inspect these values without opening a file or starting playback. The default endpoint must confirm all 17 static channels before 8.1.4.4 appears under Speakers / System.

### Sections of the settings page

A green square in the sidebar marks the active renderer. You can inspect another renderer's settings before
switching to it. The sidebar and the selected section scroll independently.

| Playback mode | Renderer section |
| --- | --- |
| System spatial audio | Speakers / System |
| Software binaural | SAF HRTF or Room Renderer |
| Windows object passthrough | Object Passthrough (on supported platforms) |

### System spatial audio

Discrete 7.1.4, 9.1.6 and 22.2 programmes use their own layout automatically. Mono and stereo use the centre or front pair of a 5.1 bed, with the other channels silent. The Windows endpoint carries 7.1 in a 7.1.4 bed. Rare extended channels without a corresponding system speaker retain their nominal direction.

**The bed layout for objects** is chosen on the `Speakers` page: 7.1.4 (default), 9.1.6 or 22.2. **Speaker renderer**
on the same page selects SAF VBAP (default) or Triple Balance. Windows follows the active endpoint format. See [speaker renderer](#speaker-renderer).

**LFE routing** appears for object audio using SAF VBAP with **22.2** output on macOS. By default the player copies a lone audible LFE to both outputs at `1/sqrt(2)` each. When both LFEs have signal, each passes through at its original level. Direct always preserves the original channel assignment.

**The macOS Control Center Dolby Atmos label only works with 7.1.4 system spatial audio output**; it
does not work with 9.1.6 or 22.2. The Control Center Atmos label assist is enabled by default and can
be turned off while retaining system spatial audio and head tracking. The helper uses a continuous
timeline of about 24 hours to avoid the frequent player-item transitions that could interrupt AirPods
playback with the former 30-second loop. **The audio itself is rendered exactly as before.** See
[playback integration](MACINRENDER.md) (in Chinese).

### Speaker renderer

For object audio in system spatial mode, **Speakers → Speaker renderer** selects SAF VBAP or Triple Balance. SAF VBAP is the default. On macOS it uses Apple geometry and Triple Balance uses standard geometry. On Windows both use a preset for the active endpoint format. Spatial sound off, Windows Sonic, Dolby Atmos for Headphones and DTS Headphone:X have presets. Home theater and unknown formats use standard geometry. The player leaves the system format unchanged. The default is 7.1.4. Other choices are 9.1.6 and 22.2. On Windows, a compatible endpoint also offers 8.1.4.4 with back center, four height and four bottom speakers, and one LFE. It uses no dynamic objects. If a selected 8.1.4.4 bed becomes unavailable, the player holds the current position and layout. Reconnect a compatible default endpoint or select another layout to resume with the previous transport state. Discrete programs continue to use their source bed. This preference does not change software binaural rendering or Windows object passthrough.

Triple Balance becomes available after the background playback probe succeeds. Its LFE is carried by a complete 7.1.2 bed with nine silent lanes; ordinary objects remain separate. LFE-bearing input and 22.2 output require 48 kHz. Triple Balance uses one LFE bus in all these layouts. After applying gain and mute, a lone audible input passes at its original level. Blocks with two audible inputs use `(LFE1 + LFE2) / √2`. In 22.2 the combined signal goes to the first LFE output. The routing selector is hidden. Source Z must be nonnegative for 7.1.4/9.1.6; 8.1.4.4 and 22.2 support lower channels. With **Metadata compatibility** off (the default), an unsupported position or head lock stops playback and the warning on the stage identifies the object and frame. Changing algorithms prepares a new output and resumes at the current position on success; a preparation failure keeps the previous settings.

**Settings → Speakers / System → Metadata compatibility** keeps Triple Balance selected. It clamps finite object coordinates to the layout bounds and treats head-locked objects as scene-relative, so they no longer follow the listener’s head. The source file and scene inspector retain the authored metadata. Sample rate and LFE requirements still apply. The built-in demo checks its below-plane bass and head-locked violin before starting; enable compatibility to play it with Triple Balance. Other tracks are checked as their objects and updates arrive.

### Software binaural and HRTFs

The built-in SADIE II D1 works out of the box. To use your own HRTF, pick a SOFA file in **Settings → SAF HRTF** —
it is copied into the `sofa/` folder in the app's data directory, so later you can select it straight
from the list.

The list shows two states: **available** means the file can be selected, **in use** means the current
binaural renderer has successfully loaded it. Loading failures show a specific error.

The SOFA list uses the space available in the window. It scrolls independently and opens at the selected file.

Large SOFA datasets use accelerated triangulation and sparse interpolation tables, with a separate
geometry cache. Seeking, repeating and changing tracks reuse the prepared HRTF when the output format
is compatible, preserving all measurement directions and the interpolation resolution.

#### Room binaural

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

### Headphone compensation (HpTF)

Takes the headphone's own response out of binaural monitoring. **Available in Software binaural only** —
and [the diagram above](#playback-modes) is the reason: system spatial audio and Windows object
passthrough hand a multichannel bed to the operating system, so the final two channels are never
formed on the player's side at all.

The compensation sits upstream of the output limiter, so a boosted band is still caught by the peak
ceiling, and switching profiles crossfades without interrupting playback.

#### Loading a profile

Find your headphone model on the [AutoEq website](https://autoeq.app/) and download a parametric EQ
text profile, then choose **Import…** in **Settings → Headphones**. The player accepts AutoEq's `ParametricEQ.txt`
format. The file you pick is copied into the `hptf/` folder in the data directory and listed with the
same **available** / **in use** states as a SOFA.
In either list, click **Forget** beside a missing file to remove its entry, or **Clear missing** to clear all missing entries in that list.

The profile list shows three rows at a time, with two profiles to a row in a wide window, and supports scrolling and filtering. The graph below plots the profile's response with the preamp and any applied automatic trim
folded in, so full scale is the top rule and you can see what it lifts and how much headroom is left.
During live edits with automatic trim enabled, the plot previews the common trim from the selected response peaks until the renderer confirms its value. When a curve still peaks above 0 dBFS, you can have the player trim further.

The top of the graph names the profiles, with the compensation status at its right end. Each ear's name matches its curve colour. During playback, hover over a preamp or peak reading for the band count, preamp and automatic trim.

Hover over another profile to **overlay its original response on the current curve**. The main plot keeps its scale. A tooltip names the files and shows the full comparison if the preview exceeds that scale. When no profile is selected, the tooltip shows the preview curve. Playback continues with the current settings.

#### One profile per ear

In **Software binaural** mode, choose **Bypass HpTF** in **Settings → Headphones** to bypass compensation for both ears. Choose **Apply HpTF** to hear the selected setup, including its Bass, Tilt and automatic trim, while playback continues.

**Shared** uses one file for both ears. **Separate ears** adds a cell for **Left ear** and one for **Right ear**, each with its current file. Select one, then choose its file from the list below. Compensation starts for both ears once the pair is complete. Each setup remembers its own files, Bass, Tilt and automatic trim. Within the separate setup, both ears share its adjustments and trim amount.

When upgrading from a saved separate-ear setup, the player restores its left and right files. Choose a shared file independently. If loading fails, the player restores the last accepted setup. You can edit the files while bypassed and switch compensation back on to listen.

#### Checked band for band

The moment a file is read, the player checks it against the renderer's own reading of the same text —
type, frequency, gain, Q and preamp — and the panel says so if the two differ. Nothing has to be
playing, and the profile under the pointer is checked too.

#### Bass and Tilt

Two knobs sit on top of a profile:

- **Bass** — a low shelf at 105 Hz, Q 0.70: the one behind AutoEq's own `--bass-boost`.
- **Tilt** — a straight slope through 1 kHz, up to ±2 dB/oct, measured to stay within 0.25 dB of
  straight.

**What they add is appended to the profile rather than merged into it:** the panel counts it
separately, draws the profile alone as a dashed line beside it, and turning both back to zero returns
the file exactly as written.

#### Saving the result

**Save as…** writes the two together into `hptf/` as an ordinary profile, selects it and
returns the knobs to rest. A setting worth keeping becomes a file you can copy and share rather than
two numbers in the settings. With separate ears it writes one profile per ear and selects each on its
own ear (one file for both if both ears use the same profile).

#### Pairing it with your SOFA

Which target a profile equalises towards is decided by the file and **is not recorded in it**, so the
player shows only the file name and the bands and preamp actually running.

Pair it with the reference field your SOFA was equalised to — a diffuse-field-equalised HRTF wants a
diffuse-field profile. The presets published in the [AutoEq repository](https://github.com/jaakkopasanen/AutoEq)
target Harman with an extra 6 dB of bass boost.

### Head tracking and listener orientation

**Per-object head tracking:** software binaural and Windows object passthrough follow
content-declared scene-relative and head-relative behaviour, including live changes. System spatial
output keeps your selected mode and shows its limitation for head-relative objects. Uninterpretable
policies use a scene-relative fallback with diagnostics.

![Head tracking in motion: the listener turns from side to side. The scene-relative object stays put while the arc to it opens and closes; the head-locked object swings around with the head while its arc stays exactly the same angle.](../assets/readme/head-tracking.svg)

One arc breathes and one is rigid — **the one that breathes is the change your ears hear**.

**Listener orientation** is adjusted on the `Head` page, and where it comes from depends on the mode:

| Mode | Orientation from |
| --- | --- |
| Software binaural | AirPods head tracking (macOS, in a proper `.app` carrying the motion usage description), OSC, PoseBridge BLE/USB or manual |
| Windows object passthrough | OSC, PoseBridge BLE/USB or manual |
| System spatial audio | The operating system |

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
this program's. These are the defaults, which you can [change](#keyboard-shortcuts) under **Settings → Shortcuts**:

| Key | Does |
| --- | --- |
| `R` | Recentre, the same as the button |
| `H` | Hold the current orientation; press again to resume. The source and sensor connection stay unchanged |
| `←` `→` | Turn 5°, or 1° with `Shift` |
| `↑` `↓` | Look up or down 5°, or 1° with `Shift`, bounded at ±85° |

Arrow keys and dragging the indicator both select Manual, which is how you take the orientation back from AirPods.
With OSC or PoseBridge selected, these controls have no effect. Press `R` or double-click the indicator
in the stage toolbar to reset the sensor's reference orientation. There is no key for roll.
During tracking, dragging the scene in [the listener's view](#the-listeners-view) adjusts only the camera and keeps the selected source.

Hold lasts only for the current session and does not change the saved orientation source. The status
reads `Orientation held · H to resume`; the sensor keeps sampling, and resuming uses the same recenter
reference. Manual adjustment, recentering, changing the source, or switching to system spatial audio
releases the hold.

**Sound direction lags when you turn your head?** Rule out playback-chain latency first. Virtual
sound cards, virtual mixers and wireless headphones all add buffering. Compare against a wired
headset plugged straight into the sound card, then add the other devices back one at a time — that
separates chain latency from head-tracking response.

### OSC head tracking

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

### PoseBridge sensors

Choose **Head → Head orientation → PoseBridge sensor**. The player embeds the device library;
no separate bridge application is needed. BWT901BLECL5.0 BLE and USB inputs are supported on macOS and Windows.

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

The **WT901BLE68 (BWT901BLECL5.0)** used here has the following recorded mounting, dated 2026-09-20:

| Device field | Sensor axis |
| --- | --- |
| Right | **−Y** |
| Forward | **+X** |
| Up | **+Z** |

Both saved BLE and USB profiles have been checked against this mapping. The player's `mounting` value is `[-2, 1, 3]`;
the equivalent standalone PoseBridge CLI argument is `--mount=-y,+x,+z`.
The initial `+X / +Y / +Z` identity mapping made nodding appear as sideways tilt in this setup; use the recorded mapping for this mounting.
That is exactly the case **Mounting check** above now names directly.
Disconnect before changing the axes, then Connect and Recenter. This record applies to the device's current physical mounting;
after remounting, check that nodding changes Pitch, sideways tilt changes Roll, and all three signs are correct. BLE and USB profiles are saved separately.

**User feedback (2026-09-20):** this WT901BLE68 was subjectively responsive enough at **20 Hz**, including in comparison
with **AirPods Max in wired mode**. This feedback applies to the current mounting and playback chain; it does not include a measured end-to-end latency in milliseconds.

Smoothing defaults to 10 ms (0–50 ms). Freeze after defaults to 100 ms (50–500 ms).
For a slow device (for example 10 Hz), explicitly raise its rate or choose a freeze threshold longer than its sample interval; the player never changes the rate automatically.
Expired input freezes the presented orientation. Diagnostics distinguishes samples, host deliveries and reception age.
Device clocks are unsynchronized; age excludes sensor, USB/BLE and audio delay. Faster polling does not remove BLE batching.

#### Sensor-side enhancement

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

#### Changing device settings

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
settings only: it does not calibrate, zero or save to Flash, which is what the `Maintenance` page is for.

#### Preparing enhanced data

The timestamps and angular velocity that enhancement needs come with a different output format.
**Prepare enhanced data** puts the verified **0xA4** format (timestamp, angular velocity, quaternion) into the draft
without touching the rate, and once the write succeeds switches acquisition to **Read current stream format**. It
changes the draft only: apply it with **Apply changes** as above, then **Connect**.

The 30-byte **0xE4** full inertial frame (0xA4 plus acceleration) works at 20 Hz only, and stays out of the presets
until it has passed hardware acceptance over USB and BLE. A device already sending acceleration in the Motion format
still shows it in Diagnostics, but without timestamps nothing is predicted.

#### Diagnostics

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

#### Calibration, zeroing and saving

These live on the `Maintenance` page. Each opens a confirmation dialog saying what it will do, and none
of them joins **Apply changes**.

- **Calibration and reference** — nothing here saves to Flash. **Zero yaw** needs six-axis mode, which the player
  will not switch to for you; **Accelerometer** calibrates with the sensor level and still.
- **Saved device settings** and **Angle reference** — these write what the device keeps, and their buttons are in the
  warning colour: **Save settings**, **Restore defaults** and **Set and save**.
- **Magnetic calibration…** leads to the Magnetic page below, since magnetic calibration does not start here.

**Connect** again by hand afterwards. Results are reported as sent, read back, completion observed and persistence.
Those say the command arrived and the register changed — not that a calibration is accurate, nor that it survives a
power cycle.

Magnetic calibration has to be ended explicitly. Quitting before that is held back, even with the window minimized or
covered, and the window comes back to show why. There **End and quit** ends the calibration, and Escape returns to
the player.

#### Magnetic calibration

Open **Head Tracking → PoseBridge tools → Magnetic** to preview the empty grid. **Open magnetic session** starts reading,
and the session holds the sensor exclusively, so head tracking stops for as long as it lasts and the listening
direction holds where it was (playback carries on). The button in the **Sensor** cell reads **Close session** meanwhile. The session
reads the field the sensor reports five times a second, writes nothing by itself, and draws where the readings have
come from on a grid of 48 cells: 12 columns of heading, forward in the middle and behind at both edges, by 4 rows of
elevation, with the horizon across the middle. Every cell holds the same share of the sphere, so a full grid means
every direction was read. A cell deepens with readings up to six and then stops: coverage is not progress, and no
number on the page is a verdict on the sensor's calibration.

![The magnetic coverage grid enlarged: twelve columns of heading from behind through left, forward and right to behind again, by four rows of elevation split at +30°, 0° and −30°. Read cells deepen with their readings up to six. The outlined empty cell is the target, the small square just left of it is the latest reading, and the page says Turn it to its left underneath.](../assets/readme/magnetic-grid.svg)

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
ring, and the rows that axis cannot reach stay empty. Spread is marked against 3 % and 8 %, provisional until measured
on real headsets.

![Following an instruction: the field is an arrow fixed in the room, 50° right of where the headset first faces. After turning the headset 30° to its left, as Turn it to its left asks, the field has not moved and its bearing from the headset is 80°; in the grid row below, the square has moved one column right, into the outlined cell.](../assets/readme/magnetic-turn.svg)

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


## APAC multichannel playback

Add or drop an APAC CAF, M4A or MP4 file. The player identifies the codec from the file's contents and decodes it with
[MacinDecode-APAC-Core](https://github.com/SakuzyPeng/MacinDecode-APAC-Core).

- **Layouts**: mono, stereo, 5.1, 7.1, 7.1.4, 9.1.6 and 22.2. HOA can be inspected but does not play yet. An
  unrecognized layout reports an error.
- **Files**: CAF, and nonfragmented MP4/M4A with a single audio track.
- **BWE2 is not decoded yet**: the decoder's default build leaves out BWE2 numerical restoration, whose tables are not
  distributed with the source. A file with active BWE2 frames fails to decode with `bwe2-unavailable`.
- **Metadata that is not applied**: DRC, loudness, scene and renderer metadata.

**LFE in 22.2**: system spatial audio outputs all 22 main channels and both LFE channels, whatever the speaker layout,
Triple Balance or LFE routing settings say. Windows folds the two LFE channels into one at the very end. Windows object
passthrough has a single LFE slot: a lone audible input passes at its original level, and two audible inputs are
combined as `(LFE1 + LFE2) / √2`. Software binaural renders for headphones as usual.

**Slots in Windows object passthrough**: the player first tries one dynamic object for each main channel. When the
device has too few, it sends some channels to matching static speakers and keeps the others as dynamic objects at
their own directions. On a device with a 7.1.4 static bed, APAC 7.1.4, 9.1.6 and 22.2 need only 0, 4 and 11 dynamic
objects. The output dropdown shows the split. Static positions cannot rotate with the listener, so the whole layout
stays fixed until every channel can be dynamic again. Your head tracking settings are kept for then.

**Seeking**: you can drag the timeline as soon as the duration appears. Checkpoints are built in the background. On a
first jump beyond them the player reads forward to the target, which may take a moment.

## E-AC-3 playback (experimental, third-party)

Add or drop an MP4/M4A with E-AC-3, or a raw `.ec3` or `.eac3` file. E-AC-3 is decoded by a third-party
decoder, [a fork of OpenJOC](https://github.com/SakuzyPeng/OpenJOC/tree/ae8edb718308513eb520af114bfccf0ee23f2597), not by this project's own Core, so the whole path is marked
**experimental**: wherever the decoder is named it reads `OpenJOC · Experimental third-party`. When an MP4
also carries AC-4, the AC-4 track plays; an APAC track keeps the APAC route. Encrypted tracks are not supported.

The **playback mode** is decided from the first access unit when the file opens and holds for the whole
track. The playback status and the **Playback** row in **Bitstream details** show it:

| Shown as | Meaning |
|---|---|
| `JOC objects · N objects + LFE` | A 48 kHz JOC programme. Reconstructed objects are bound one-to-one to OAMD dynamic objects and play as objects, plus a separate LFE. The scene shows moving objects |
| `E-AC-3 channels · layout` | Plain E-AC-3 without JOC, played as channels; each channel is a fixed cube in the scene |
| `JOC compatibility layout` | JOC is present, but the first access unit's objects could not be bound, so the whole track plays the independent substream I0 (usually 5.1). **I0 compatibility playback** in Bitstream details gives the reason |

All three modes **ignore bitstream dialogue normalization (`dialnorm`) and dynamic range control (DRC)**.
JOC object playback preserves the object gains in the mix.

An **Object binding** row appears only for two known kinds of stream: OAMD carrying an opaque `warp=3` trim
element whose carrier deviations are a strict subset of OpenJOC's compatibility profile, and legacy Flat 7.1
with a 1,312-sample OAMD offset. For these the player relaxes the object binding check, and the
correspondence between reconstructed PCM rows and OAMD dynamic objects is not yet validated by OpenJOC. If
object positions and sound disagree, check this row first.

When **I0 compatibility playback** reads `OpenJOC does not admit object binding for this carrier profile`,
the binding classifier rejected the first access unit's carrier profile. Only this fallback adds six diagnostic
rows. If the carrier passes that check but the reconstructed PCM rows cannot be bound to OAMD objects,
**I0 compatibility playback** gives the reason on its own.

**Binding refused because** names the rule that failed. **OAMD elements** lists the elements and any
`alternate_data_id` they carry. An opaque `warp=3` trim element must omit that field. Even an explicit zero
fails the check. **OAMD objects** gives the bed or ISF and dynamic object counts. **OAMD strict parse** shows
the result under strict ETSI syntax. **OAMD sample offset** gives the offset in samples and **JOC carrier
deviations** lists the carrier fields that differ from ETSI requirements. These six rows describe the metadata
and contain no audio. Copy them into a problem report. The file itself is usually unnecessary.

**Seeking**: an MP4 can be dragged as soon as it opens; a raw stream needs its access units counted first,
and the timeline unlocks when the duration appears. Channel and I0 modes restore filter history from the
access unit before the target and land almost at once. JOC object mode can also start near the target when
it meets consecutive complete object updates; content that carries mixing coefficients forward or ramps
across frames resumes from in-memory checkpoints built in the background, so a first jump past them can take
longer. A decode failure mid-track reports the access unit and time.

## Exporting the object view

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

### Exporting lyrics and covers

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

### Preview and clip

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

### Camera & motion

- **Ortho / Persp** switches projection; **Sync from player** copies the main window's current view; **Iso**,
  **Back**, **Side** and **Top** are presets.
- **POV** looks out of the listener's head, like [the listener's view](#the-listeners-view) on the stage. The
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

### Stage overlays

**Object IDs** puts channel names or object numbers on the cubes, and **+ dB** adds the level.
**Trails** draws trails and floor marks. **Meters** places the meter bank at the **Bottom**
or **Right**, in **LUFS-M** or **Fast**, as in the main window's [meter bank](#the-meter-bank); **Title and
timecode** adds both; with a room loaded, **Physical room** draws it. The listener's view adds **Plan of the
surroundings**, which decides whether the objects around it are drawn in the bottom right corner.

### Audio track

Under **Output → Audio track**, choose the audio to include in the MP4 or MOV.

- **Binaural** exports a stereo mix for headphones.
- **Original** uses the bundled GPAC library to copy AC-4, E-AC-3 or APAC audio packets with their spatial data, without re-encoding.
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
of [loudness normalization](#loudness-normalization) during playback.

Clips shorter than 400 ms or entirely below the loudness gate have no usable integrated loudness reading.
In that case the player keeps the original level and skips the true peak limit.

### Video format, color & encoder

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

### Saving

**Choose…** in the footer picks the destination, by default your Movies folder (Videos on Windows) and then
the last folder used. The footer shows the frame count, duration and estimated file size. Click **Export Video** to start.
If the file already exists, choose **Replace** to overwrite it or **Cancel** to return to the export window.
The player prevents overwriting the source. Click **Stop** beside the progress bar to cancel an export in progress.
A cancelled or failed export leaves no partial video at the destination.
When the export finishes, **Reveal in Finder** (**Show in Explorer** on Windows)
shows the result. Except for the clip range, export settings are kept across restarts.

## Looking inside a file

**No playback required.** Two ways in:

- **Bitstream details** opens a window for the selected playlist item or a sidebar panel for the current track on the stage. It shows the container, presentation, object
  count, LFE channel, bit rate and more. APAC files show their own metadata — layout, channels,
  sample rate — rather than AC-4's fields. E-AC-3 files show the decoder, container, encoded layout,
  actual playback mode and sample rate, plus **I0 compatibility playback** and **Object binding** when
  they apply (see [E-AC-3](#e-ac-3-playback-experimental-third-party)).
- The stage's **Status** tab — buffering, decode and output state. The **`...`** menu next to the scene
  heading opens it too, beside output compatibility notices and the software-binaural shortcut. The menu button
  changes color when a notice is available, without taking a separate row above the scene.
  Diagnostics help distinguish a file problem from a device problem.

The order to check things in when there is no sound is in the README's [FAQ](../README.en.md#faq).

### File limits

Ordinary files stay well within these limits. Past one of them, the player reports an error that says which.

- **Size of an MP4/M4A**: at most 64 MiB of metadata (`moov`) and about 16 MiB for a single packet.
- **Sample rate of a raw `.ac4`**: playback stops with an error if the rate changes partway. The player does not guess
  a timeline across two rates.
- **Seek points in AC-4**: an MP4/M4A needs a container sync sample and a raw `.ac4` a sync-frame range. Both also need
  the decoder to confirm that it can start decoding there in full (Full random access). Without a single such point
  the timeline stays greyed out and the file still plays from the beginning.

## Further reading

For users: the [README](../README.en.md) — installing, platform support, the FAQ, building from
source.

For developers, the design docs are written in Chinese and describe how the code is organised rather
than how to use it:
[architecture](ARCHITECTURE.md) ·
[playback integration (MacinRender)](MACINRENDER.md) ·
[Windows decode](WINDOWS_DECODE.md) ·
[Windows Spatial Audio](WINDOWS_SPATIAL_AUDIO.md) ·
[playlists and persistence](PLAYLISTS.md) ·
[data directory and SOFA](STORAGE.md) ·
[packaging and CI](PACKAGING.md)
