## Lyrics: the scene header menu, the Lyrics Inspector, the stage's context
## menu, notices and the drop overlay (src/lyrics/style.rs, src/app/lyric_ui*).
## Typeface names (Fusion Pixel, Noto Sans) are names and stay as they are.

lyrics-title = Lyrics
lyrics-off = Off

## Display modes.

lyrics-mode-off = Off
    .hint = Keep the object scene only
lyrics-mode-subtitles = Subtitles
    .hint = Subtitles below the scene or album on the front wall
# The Subtitles mode when there are no lyrics, only an album cover.
lyrics-mode-front = Front
lyrics-mode-screen = Screen
    .hint = Compact two-line display
lyrics-mode-wall = Wall
    .hint = Full display in the 3D scene
lyrics-mode-page = Page
    .hint = Full page without the 3D scene
# The scene header button names the mode in use.
lyrics-menu-wall = Lyrics Wall
lyrics-menu-album = Album
lyrics-quick-controls = Lyrics quick controls
lyrics-full-panel = Full panel →

## Display and surface.

lyrics-album-display = Album display
lyrics-mount = Mount
lyrics-mount-in-wall = In front wall
lyrics-mount-floating = Floating
lyrics-album-cover = Album cover
lyrics-cover-on-wall = Cover on wall
lyrics-cover-on-screen = Cover on screen
lyrics-surface = Surface
lyrics-surface-slate = Warm Slate
lyrics-surface-white = Warm White
lyrics-niche-depth = Niche depth
lyrics-slab-thickness = Slab thickness
lyrics-depth-hint = Percentage of room depth
lyrics-hide-objects = Hide objects
    .hint = Hide cubes, trails, labels and LFE cabinets. Audio and meters keep running.
lyrics-fade-over-album = Fade objects over album
lyrics-fade-over-lyrics = Fade objects over lyrics

## Typography and motion.

lyrics-typography = Typography & motion
lyrics-typeface = Typeface
lyrics-font-pixel = Pixel
lyrics-font-sans = Sans
lyrics-translation = Translation
lyrics-translation-all = All
lyrics-translation-current = Current
lyrics-translation-only = Only
lyrics-highlight-words = Highlight timed words
lyrics-word-lift = Word lift
lyrics-lift-single = Single
lyrics-lift-wave = Wave
lyrics-lift-height = Height (dots)
lyrics-pixel-arrow = Pixel arrow
lyrics-dim-distant = Dim distant lines
lyrics-pixel-scroll = Pixel-step scrolling
lyrics-line-transition = Line transition
lyrics-effect-cut = Cut
lyrics-effect-typewriter = Typewriter
lyrics-effect-scan-line = Scan line
lyrics-effect-glitch = Glitch
lyrics-effect-dissolve = Dissolve
lyrics-effect-slide = Slide
lyrics-translation-delay = Translation delay
lyrics-view-transition = View transition

## The Lyrics Inspector.

lyrics-inspector = Lyrics Inspector
lyrics-close-panel = Close lyrics panel
lyrics-reset = Reset
    .hint = Reset display, motion and this track's offset. Keep linked files.
lyrics-reset-done = Lyrics settings reset
lyrics-quick-presets = Quick presets
lyrics-preset-minimal = Minimal subtitles
lyrics-preset-slate = Slate niche
lyrics-preset-immersive = Immersive page
lyrics-preset-applied = { $preset } applied
lyrics-display-surface = Display & surface
lyrics-source-sync = Source & sync

## Source.

lyrics-loading = Loading…
lyrics-open-track = Open a track to link lyrics
lyrics-plain-text = Plain text · { $lines }
lyrics-word-timing = Word timing · { $lines }
lyrics-line-timing = Line timing · { $lines }
lyrics-album-only = Album only
lyrics-none-found = No lyrics found
lyrics-none-hint = No lyrics for this track: link a file or drop one here
lyrics-origin-failed = Link failed · Fallback · { $name }
lyrics-origin-linked = Linked · { $name }
lyrics-origin-file = File · { $name }
lyrics-origin-embedded = Embedded · { $name }
lyrics-origin-track = Track · { $name }
lyrics-link-unavailable = Linked lyrics unavailable. Using automatic lookup. Drop a replacement or unlink.
lyrics-link = Link lyrics…
lyrics-unlink = Unlink
lyrics-reload = Reload
lyrics-reveal = Reveal
    .hint = Show the active source in its folder
lyrics-drop-here = Drop .lrc, .lrcx or .txt here or on the stage
lyrics-folder = Lyrics folder…
lyrics-clear = Clear

## Sync. Offsets arrive already signed (+200, −100).

lyrics-offset = Offset
    .hint = Positive shows lyrics earlier. Reset keeps the file offset.
lyrics-offset-detail = File { $file } · Effective { $effective } ms
lyrics-offset-drag-hint = Drag or enter an exact offset in milliseconds
lyrics-offset-reset-hint = Reset this track's offset
lyrics-next-aligned = Next line aligned · { $offset } ms
lyrics-line = Line
lyrics-previous-line = ↑ Prev
lyrics-next-line = Next ↓
lyrics-now = Now
lyrics-next = Next
lyrics-align = Align next line to now
    .hint = Click when you hear the next line begin

## On the stage.

lyrics-go-to-line = Go to line { $line }
lyrics-seek-to = Seek to { $time }
lyrics-seek-unavailable = { $time } · Seek unavailable
lyrics-back = Back to current line
    .hint = Browsing lyrics · follows playback again after 4 seconds
lyrics-use-white = Use Warm White
lyrics-use-slate = Use Warm Slate
lyrics-mount-in-front = Mount in front wall
lyrics-float = Float display
lyrics-show-objects = Show objects
lyrics-delay = Delay lyrics   −100 ms
lyrics-advance = Advance lyrics   +100 ms
lyrics-offset-now = Lyrics offset { $offset } ms
lyrics-copy-line = Copy current line
lyrics-line-copied = Current line copied
lyrics-enlarge-cover = Enlarge cover
lyrics-open-inspector = Lyrics inspector

## Linking by drag and drop.

lyrics-link-fallback = Link unavailable · Using automatic lookup
lyrics-linked = Lyrics linked to current track
lyrics-drop-one = Drop one lyrics file at a time
lyrics-loading-linked = Loading linked lyrics…
lyrics-drop-needs-track = Open a track and drop lyrics on the stage or source card
lyrics-drop-media = Drop AC-4 / APAC / E-AC-3 media files
lyrics-drop-single = Drop a single lyrics file to link it
lyrics-drop-link = Link lyrics to the current track
lyrics-drop-on-stage = Drop lyrics on the stage or source card

lyrics-tab-display = Look
lyrics-tab-type = Type
lyrics-tab-source = Source
lyrics-source-kind = Timing
lyrics-source-title = Track
lyrics-source-file = Source file
lyrics-source-actions = Files
lyrics-source-folder = Search folder
lyrics-align-short = Align next
lyrics-effective-short = Total { $offset } ms
