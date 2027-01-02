# The window

[简体中文](window.md) · **English** · [all of the manual](../MANUAL.en.md)

![The Albums page with the queue open and the playback bar below, seven parts numbered.](../../assets/manual/library.png)

1. The navigation rail
2. Filter by codec, and posters or a list
3. The album posters, the built-in demo first
4. The queue
5. The stage thumbnail and the current track
6. The timeline and the playing controls
7. The output device and loudness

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

## Keyboard shortcuts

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
[Head tracking and listener orientation](head-tracking.en.md).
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

## System media controls

On macOS and Windows, start playback to use the keyboard media keys, headset controls and system media panel. They also work when the window is minimized.
On AirPods with press controls, press once to play or pause, twice for the next track and three times for the previous track. Track availability follows the queue and playback order.

The player shares the title, artist, album, cover and position with the system panel. Drag the system timeline when it is available and the track supports seeking.
On macOS, previous and next take priority. When neither is available, the player offers five-second jumps. The system decides which controls to show.
Headset controls go to the system’s current media app. If another app takes over, click Play in this player. Restoring a paused session leaves other apps in control.

## The queue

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

## Albums, songs, artists, search and favourites

- **Albums** is a poster wall: square covers, each over a band with the album, its codec badge ("+1" when it
  has more than one codec), the artist and the year. The number of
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

In the library, Delete or Backspace opens the Trash confirmation. Unavailable or unverified files are skipped. See [album grouping](../PLAYLISTS.md#曲库与归组).

### Edit info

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
intact. See [PLAYLISTS.md](../PLAYLISTS.md#编辑信息与收藏).

## Playlists

The left column shows each list’s song count and playback mode. Choose **New playlist** or **Manage playlists** at the bottom to edit lists in the right pane. Enter a name and click **Create**. **Reset name** restores the default name. When editing an existing list, **Rename** saves the change and **New** starts a new draft. Choose **Done** or select a list on the left to return to its tracks.
The selected list has playback mode, bitstream details and playback controls at the top. At the bottom, add files, move selected items up or down, remove them, or use **⋯** to transfer them to another playlist.

After a v1 upgrade, **v1 backup** at the bottom of **Manage playlists** names
the copy made for this upgrade. Click **Open containing folder** to locate it before returning to an earlier
version. The [FAQ](../../README.en.md#faq) covers the restore steps.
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

## The stage

![The stage playing the built-in demo, nine parts numbered.](../../assets/manual/stage.png)

1. Back, the four tabs and the bookmark
2. The cover
3. A message, and the four rows of details
4. The timeline and the playing controls
5. Sit down, the reference frame counts and the silent count
6. The views
7. Lyrics, and the meter bank's switch
8. The 3D scene
9. The meter bank

The picture was taken on Linux, which has no audio output, so the sidebar has the extra row *Scene preview only*. On
macOS and Windows the real output device stands there, and the toolbar has **Export** as well.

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

The middle column starts with the scene toolbar, showing the listener's heading (a square indicator
and the yaw), sit down / stand up, the reference-frame counts, **Lyrics**, **Meters**, **Export**, and the
`...` menu (diagnostics, the meter bank switch, **Visual settings…**). The 3D scene fills the rest, where every
object's position is drawn live. The camera group stays centred. When space runs out, Reset and projection move into the View menu first; the counts shorten to **Scene** and **Head** and then move into the menu; the views themselves go last. Use **Meters** when visible or toggle the meter bank in `...`. **Lyrics** and **Recenter** can also move into the menu.
Opening the **meter bank** adds a column on the right: the title and both
units on top, one row per object sharing the height (scrolling when there are many), and two fixed rows
for LFE at the bottom, with "—" for an absent channel. See [the meter bank](scene.en.md#the-meter-bank).
In a narrow window with the
lyrics panel open, the column gives way to the scene. Back, the title and the controls move to a band along
the bottom. Without room for text only the mark of a message remains; hover over it to read the message. Pressing the queue button then closes the lyrics panel and restores the sidebar.

## Settings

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
