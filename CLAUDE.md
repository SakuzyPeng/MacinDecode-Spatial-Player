# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

**MacinDecode Spatial Player** (package/binary `macindecode-spatial-player`, app ID
`com.macinrender.macindecode-spatial-player`; formerly MacinDecode AC-4 Player — the GitHub repository
and this checkout may still carry the old name). A native desktop player and inspector for AC-4,
APAC and E-AC-3 spatial audio (`.m4a`, `.mp4`, `.ac4`, `.ec3`, `.eac3`, `.caf`), built on egui/eframe.
Decoding comes from `MacinDecode-AC4-Core` and `MacinDecode-APAC-Core`, plus E-AC-3 / JOC through
**OpenJOC**, an experimental third-party decoder (feature `openjoc`, labelled `OpenJOC · Experimental
third-party` wherever it surfaces) — the app never calls a system media decoder. Decode runs on every
platform: the player gates none of these decoders by `target_os`.

The old name survives on purpose in exactly three places, each because it identifies something that
already exists on users' machines: `preferences::migration::LEGACY_APP_ID` (the data directory to copy
from), `scripts/package.py`'s `UPGRADE_ID` (the MSI UpgradeCode, pinned in `test_packaging.py`, so a
new MSI replaces the old install instead of installing beside it), and the user-facing upgrade notes.
Don't "finish the rename" in those.

One thing in the pipeline is not decoded: `decoder::demo`, the built-in demo track, synthesises a
Scene downstream of Core and feeds the same FIFO. It exercises everything from the FIFO outwards and
nothing before it, and must never be presented as a decode result — `DecodeContainer::Generated`
labels itself `built-in demo` for exactly that reason.

What a platform adds is *playback*, and there are two independent output paths:

- **Windows object passthrough** — `crates/windows-spatial-audio` (COM/WASAPI). Dynamic objects plus
  one static LFE, submitted per Windows render quantum. APAC channels go as fixed-position dynamic
  objects; a dual-LFE source is folded onto the one LFE slot by `backend::lfe`.
- **MacinRender** — `crates/macinrender` over the MacinRender C ABI. Either a speaker bed handed to the
  system spatializer ("system spatial audio"), or binaural to any stereo device. Objects reach the bed
  through SAF VBAP (default) or Triple Balance (`SpeakerRenderer`); a channel programme picks its bed
  from the decoder's speaker identities instead (`backend::system_bed`). Binaural is SAF HRTF (default)
  or the Room renderer (`BinauralRenderer`). Objects enter the room directly or on virtual speakers (`ObjectInput`,
  mixed in the binding crate by `speaker_array.rs`, `docs/MACINRENDER.md`). Available on **macOS *and* Windows**; the crate is an
  optional dependency target-gated to those two, so a Linux build with the feature on simply doesn't
  compile it.

MacinRender also renders without a device: `backend::offline` drives its own `DecoderController`
into a MacinRender offline session for **loudness normalization** (per-track loudness measurement, applied
at playback by `backend::track_gain`) and **video export** (`src/export/`, encoded through
`crates/video-export`). Neither consumes the live FIFO, so neither can disturb or be disturbed by
playback.

Linux gets inspection, decode and the silent scene preview — everything except audio out, and so
also no leveling or video export, which both render through MacinRender.

Five default features: `decode` (the Core decoder), `macinrender` (the native renderer, which
implies `decode`), `posebridge` (the public pinned Rust BLE/USB library on macOS/Windows), `openjoc`
(E-AC-3 / JOC decode, implies `decode`) and `video-export` (object-view video export, implies
`macinrender` and pulls in `ebur128`). `--no-default-features` is the inspection-only shell, and the
only configuration that builds without the ETSI spec tables.

Design docs (Chinese) carry the authoritative contracts; keep them in sync when changing the boundary
they describe: `docs/ARCHITECTURE.md`, `docs/MACINRENDER.md` (output, Atmos label assist, head
control, native build), `docs/WINDOWS_DECODE.md` (decoding, on every platform), `docs/WINDOWS_SPATIAL_AUDIO.md`,
`docs/PLAYLISTS.md` (persistence, grouping, the queue), `docs/STORAGE.md` (data directory, managed folders),
`docs/LIBRARY_PLAN.md` (how every page is laid out, the visual rules, the code ported from Shannon Player),
`docs/PACKAGING.md` (installers, CI), `docs/POSEBRIDGE-ENHANCEMENT.md` (a dated validation record of sensor-side
enhancement), `docs/POSEBRIDGE-MAGNETIC.md` (magnetic calibration guidance, the coverage grid, the Magnetic tab),
`docs/I18N.md` (interface translations: the catalogs, `tr`, the UI-thread language).

Two user-facing pairs, each of which a user-visible change lands in both halves of: `README.md` /
`README.en.md` (install, quickstart, platform support, FAQ, building) and the manual (the interface reference — the
3D scene, every Visual settings switch and what it reads, the playback modes in depth). `docs/MANUAL.md` /
`docs/MANUAL.en.md` are only its contents page. The text is in `docs/manual/`, one topic to a file, each as `<topic>.md`
(Chinese) and `<topic>.en.md` with the same headings in the same order: `window`, `scene`, `lyrics`, `playback`,
`headphones`, `head-tracking`, `posebridge`, `formats`, `export`, `demo`. A new or renamed section goes into both
contents pages too. Link to the topic file, not to the contents page.

Keep the README short. Reference material about the UI belongs in the manual and the README links into it. **A new
feature gets one or two sentences there, saying what it does for the listener, and a link.** Renderer and decoder
internals, codec edge cases, sub-options, numeric limits and pinned commits never go into it: what a user can see goes
in the manual, the rest in a design doc. Measurements, dated notes and hardware acceptance status are design-doc
material too, not the manual's. The Chinese manual names controls as the Chinese interface does (`i18n/zh-CN`), the
English manual as the English one does.

The manual's thirteen diagrams come from `scripts/generate-readme-diagrams.py`, which transcribes the constants it annotates
(the silence floor, the footprint scales, the nameplate dim, the silence hold) into one block — change one of
those in `src/scene3d/params.rs` or `src/app.rs` and that block has to follow — and the Magnetic
page's grid (its shape, `FULL_AT`, the marker, the line colours) from `src/posebridge/coverage.rs`
and `src/posebridge/ui/calibration.rs` into another. `scripts/check-readme-text.py` then measures every label in
Chromium and reports text that runs out of its box. Every picture, the README's scene included, is generated twice:
`<name>.svg` in English and `<name>.zh.svg` from the words in `scripts/readme_diagrams_zh.py`, where a label without a
translation stops the build. The Chinese documents embed the `.zh.svg`. The screenshots in `assets/manual/` come from
`scripts/capture-manual-screens.py`, which runs the real player on a virtual display (Linux) and numbers the parts for
the lists in `window.md`: run it again after a layout moves. Reference frames are
drawn as a **bearing** as well as a place, because that is the half a reader gets backwards: scene
relative keeps its place and gives up its bearing, head locked the reverse, and the bearing is what
is heard — so the object that moves on screen is the one that does not move in the ears.

## Commands

```bash
cargo run
cargo test
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
```

`rust-toolchain.toml` pins 1.98.0 with `profile = "minimal"` and explicitly installs rustfmt and clippy.

Single test / workspace member:

```bash
cargo test decoder::tests::scene_queue_is_bounded_to_two_seconds_and_pop_releases_space
cargo test -p macindecode-windows-spatial-audio
```

`default-members` is `[".", "crates/media-controls", "crates/windows-spatial-audio"]`, so a bare `cargo test`
does not run `macindecode-macinrender`'s own tests; ask for `-p macindecode-macinrender` (which needs the native
library built, see below).

### Build inputs the repository does not carry

These are fetched or generated rather than committed, and which of them you need depends on
the features (and, for the export runtime, the target), not on the platform:

| Feature | Input | Env |
| --- | --- | --- |
| `decode` | three ETSI TS 103 190 tables generated from the official spec | `MACINDECODE_AC4_SPEC_DIR` |
| `macinrender` | MacinRender's `mradm-capi` Cargo dependency, whose `mradm-islands-sys` builds the C/C++ islands and codecs through CMake with a C++20 toolchain (macOS/Windows only); packaging also needs a checkout of the same commit for its license texts | `MACINRENDER_SOURCE_DIR` (packaging), `MRADM_NATIVE_CMAKE_ARGS` |
| `video-export` | a checksum-pinned FFmpeg export SDK (GitHub release `video-export-sdk-ffmpeg-9.1-r3`, LGPL shared libraries, headers, Dolby Vision RPU support) that `crates/video-export/build.rs` fetches through `scripts/prepare_video_export.py` into `.ci-inputs/video-export/`, then compiles `native.c` against; only on `aarch64-apple-darwin` and `x86_64-pc-windows-msvc`, a no-op elsewhere | — (the cache directory is the override) |
| `video-export` | GPAC 26.02.0, checksum-pinned source that the same build script has `scripts/prepare_gpac.py` compile with CMake (recipe and the `remux` shim in `scripts/native/video-export/gpac/`) into `.ci-inputs/video-export/gpac-26.02.0/<target>/<recipe hash>/`; same two targets | — (the cache directory is the override) |

`openjoc` needs nothing beyond Cargo: OpenJOC is a git dependency pinned to one `rev`, and
`vendor/openjoc-joc` replaces upstream's `openjoc-joc` through `[patch."https://github.com/SakuzyPeng/OpenJOC.git"]`.

The demo score is neither: `scripts/generate-demo-score.py` fetches checksum-pinned `LilyPond`
sources, transcribes them, and the result is committed, so no build or test reaches the network for
it.

`python scripts/prepare_inputs.py` produces all of it under the gitignored `.ci-inputs/`: it checks
out Core at the `rev` pinned in `Cargo.toml` and MacinRender at the `mradm-capi` `rev` pinned in
`crates/macinrender/Cargo.toml`, and runs Core's `fetch_specs.py` / `generate_spec_tables.py`.
Cargo fetches and builds MacinRender itself; `.cargo/config.toml`'s `[env]` keeps the islands on
their vendored FLAC/Opus and off installed packages. It only exports into the calling process and
`GITHUB_ENV`, so for an interactive build either point the variables at `.ci-inputs/` yourself or run
`scripts/package.py`, which prepares and builds in one process.

`MACINDECODE_AC4_SPEC_DIR` must contain `generated/ts103190_pdf_tables.rs`, `ts_103190_tables.c` and
`ts_103190_tables_part2.c`.

### Offline or sandboxed builds

`build.rs` downloads a **checksum-pinned Noto Sans CJK SC** with `curl` and `include_bytes!`s it into
`theme.rs`; the app no longer relies on a system CJK font. With no network the build *fails* rather
than falling back — set `MACINDECODE_UI_FONT_PATH` to a local copy of that exact file (the SHA-256 in
`build.rs` is checked either way). The lyrics' Fusion Pixel faces work the same way through
`MACINDECODE_PIXEL_FONT_ARCHIVE` (the original release zip), and `MACINDECODE_UI_FONT_CACHE_DIR` (absolute) keeps both
downloads between builds. `build.rs` also embeds the Windows icon/manifest and the
cargo-about license JSON named by `MACINDECODE_LICENSES_JSON` (absent ⇒ an empty About list).

On macOS/Windows the default features also need the export SDK and GPAC: without network and without verified
copies already under `.ci-inputs/video-export/` the build fails the same way.
Drop `video-export` from the feature list to build without it.

### Hardware/media regressions

Ignored tests need `MACINDECODE_AC4_TEST_MEDIA`, and the output ones a real endpoint (a Spatial
Audio-capable one on Windows). `MACINDECODE_AC4_TEST_SOFA` gates the concurrent HRTF test in the
MacinRender crate. The MacinRender media tests render to a silent timed device unless
`MACINDECODE_AC4_TEST_SYSTEM_OUTPUT` opts into a real one, and `MACINDECODE_AC4_TEST_SECONDS`
bounds how long they run. Real media goes only in the gitignored `.local-test-media/`, never in
Git.

```bash
cargo test decoder::worker::tests::decodes_local_media_into_a_bounded_scene_buffer -- --ignored
cargo test decoder::worker::tests::seeks_real_media_across_epochs_on_the_open_file -- --ignored
cargo test backend::macinrender::tests::decodes_real_media_through_all_render_modes -- --ignored
cargo test backend::macinrender::tests::real_media_ends_at_the_container_boundary_and_can_seek_there -- --ignored
cargo test backend::windows::tests::submits_decoded_scene_to_windows_spatial_audio -- --ignored
cargo test -p macindecode-windows-spatial-audio ended_renderer_releases_objects_without_entering_failed_state -- --ignored
bash scripts/test-atmos-assist.sh 610   # macOS Atmos label assist against the real native library
```

Leveling, E-AC-3 and export have their own ignored suites: `app::leveling::tests` (the same media
variable, plus `MACINDECODE_LEVEL_TEST_SETTINGS`, `MACINDECODE_LEVEL_BATCH_MEDIA`),
`decoder::eac3::tests::qualify_local_media` (`MACINDECODE_OPENJOC_CASES` /
`MACINDECODE_OPENJOC_RESULTS`), and `export::tests`, which need a GPU, an HEVC Main 10 encoder and
`ffmpeg`/`ffprobe` (`MACINDECODE_EXPORT_TEST_DIR` keeps the output).

The demo needs none of that either, which is why `decoder::worker::tests::plays_the_built_in_demo_without_media_or_an_index`
and `backend::preview::tests::the_demo_walks_into_the_scene_view` are the first tests to cover the
worker's command path and the preview consumer in a plain `cargo test`. To hear the demo,
`MACINDECODE_DEMO_WAV=/tmp/demo.wav cargo test decoder::demo::tests::folds_the_demo_down_for_listening -- --ignored`
writes a stereo excerpt.

Plain `cargo test` needs no media, no audio device and no GPU. Capacity benchmarks
(`capacity_one_hundred_thousand_entries`, `large_library_ui_render_capacity`) and the offscreen
`scene3d::gpu` readback are ignored for the same reason.

### Installers and install checks

```bash
python scripts/package.py --target x86_64-pc-windows-msvc
python3 scripts/package.py --target aarch64-apple-darwin
```

The script prepares the pinned inputs, builds release, then inspects the real payload, its system
dependencies, native rendering and a graphics window before writing `dist/`. The binary's own check
modes are `--check-install` and `--smoke-test`; both require an explicit `--data-dir` so they never
touch real user data. `--data-dir` (or `MACINDECODE_PLAYER_DATA_DIR`) also isolates the eframe
storage file, not just the database.

## Architecture

### Frame model: `logic` runs when nothing is drawn

eframe runs **no egui pass at all** while the window is minimized or hidden, so `PlayerApp` splits
`eframe::App`: `logic()` → `app/library_integration.rs::tick()` does all synchronisation and issues the
repaint requests, and `ui()` only draws. `tick()` order is `poll_library` → the four managed-folder
pickers (`poll_sofa_picker`, `poll_hptf_picker`, `poll_room_picker`, `poll_skin_picker`) →
`sync_inspection` → `sync_decoder` → (`restore_session_seek` or `sync_output`) →
`LibraryController::report_playback` → `tick_leveling` → `sync_lyrics` → `time_notice` →
`persist_state`. A demo that the current output settings cannot play skips `sync_decoder` and `sync_output` and only polls the
output. The order matters: `sync_output` reads the decoder's phase and current key, and calls
`sync_leveling` before configuring an output so that Wait can hold playback until the track's gain is
known. `tick_leveling` keeps batch measurements running with no output device and while the window is
hidden. Moving synchronisation into `ui()` is the regression this split exists to prevent — a
backgrounded player reached end-of-item and stopped, because nothing polled the output and nothing asked
for the pass that would have noticed. `stage_drawn` carries "was anything drawn since the last call"
into `logic`; a hidden window keeps a slower cadence.

### Coordinator and controllers

`app::PlayerApp` is the coordinator; everything else is a controller it drives. Controllers share one
shape: `ensure_*()` declares desired state, `poll()` drains worker events, `snapshot()` hands the UI
an immutable view, and `revision()` bumps only on real change so the status line isn't recomputed
each frame.

- `library::LibraryController` — the single SQLite owner; UI messages carry identities and immutable
  snapshots, never a connection or a file handle. Also boots preferences and the session checkpoint.
- `inspection::InspectionController` — one long-lived worker (16 MiB stack) that dispatches by
  `media::MediaCodec` to `macindecode-ac4-inspect`, `apac::inspect` or `decoder::eac3::inspect`;
  cross-platform, read-only, stale requests cancelled. `bitstream_ui.rs` renders its report.
- `decoder::DecoderController` — command/event channels to one long-lived worker
  (`decoder/worker.rs`) plus the shared Scene FIFO. `DecoderController::for_loudness()` is the one
  instance that opts Full A-JOC into Core's non-bit-exact `AjocFullDsp::Fast`; playback, the preview
  and export stay `BitExact`.
- `app::leveling::Leveling` — loudness normalization. Analysis runs on its own decoders through
  `backend::offline::measure_many` (one decode fanned out to every requested output profile), under
  `leveling/scheduler.rs`'s thread and Room budgets; results live in the library's loudness cache
  (`docs/STORAGE.md`). Playback gets only an `Arc<AtomicU32>` gain on the `SceneQueueReader`, applied by
  `backend::track_gain` after LFE routing and ramped over one second; meters read the original samples.
  `leveling/batch.rs` runs **Manage playlists → Measure loudness**, whose controls are
  `playlist_ui/measurements.rs`.
- `app::export_window::Window` (`video_export`) — the Export Video window: its own sample-accurate
  `export::preview`, then `export::run` on a `video-export` thread, which walks the source through
  `backend::offline::walk` and encodes through `crates/video-export`.
- `backend::SpatialOutputController` (`backend/controller.rs`) — mode/device policy, settings hot
  swap, head control, and whichever output exists: the Windows `NativeOutputController`
  (`backend.rs`, `backend/windows.rs`) and/or the MacinRender producer (`backend/macinrender.rs`).
- `file_catalog` — background scan and atomic import of a managed folder, one instance per
  `Kind`: `sofa/` for HRIRs and `hptf/` for AutoEq headphone profiles. The `slug` derives the
  worker thread, the staged import prefix and the `<slug>-index-v1` key in SQLite `metadata`,
  so those three cannot drift apart. Room packages (`room_package::storage`, which copies only the
  resources a manifest references) and listener skins (`skin_library`, SHA-256-deduplicated PNGs)
  have importers of their own.
- `head_tracking::HeadTracker` — its own clock, independent of egui repainting. Whether its pose means
  anything is `SpatialBackendKind::carries_head_orientation()`; the tracker's own enable, the Head page,
  its PoseBridge tools and the scene header puck all ask that one function, because under every other
  mode it publishes an identity pose that a control surface must not draw as an orientation. OSC `/ypr`
  (`head_tracking/osc.rs`) is a source of its own, apart from PoseBridge: the tracker's thread owns the UDP
  socket and binds it only while OSC is selected and the output carries an orientation. It listens on
  loopback; accepting the network is never saved (`docs/MACINRENDER.md`).

The keys the main window answers to on every page are one table, `shortcuts::Shortcuts`, edited under Settings →
Shortcuts (`app::shortcuts_page`) and stored in `preferences.shortcuts`. `PlayerApp::read_keys` reads them in `ui()`
before the panels, for playback, the volume, the stage's view and the pages (`transport_shortcuts` in
`app/transport.rs`) and for the listener (`app/head_puck.rs`). All give way to menus, modals and other windows. The
former also give way to timeline drags and, for every chord a text field has a use for (`Chord::belongs_to_text`), to
text entry, and still work with a focused table row. Listener keys require `egui_wants_keyboard_input()` to be false. A
new global key is a new `Action` with its usual key, never an `egui::Key` compared on the spot, and text that names a
key asks `Shortcuts::label` or `hint` instead of spelling it in the catalog. The pages' actions have no usual key; each
stands beside its page in `shell::RAIL`, the one table of the navigation rail, so a new page gets both there. Other keys
belong to one place — selection keys in the song and playlist tables, Escape on the stage column, in the search field
and in Manage playlists, Space and Escape in the export window (`export_window/timeline.rs`) — and check for an open
popup or modal where they could act underneath one, inside a page with `ui_kit::menu::has_keys`, since a menu drawn
earlier in the pass has closed on the same press by then. `Chord::reserved` keeps those of the main window, and egui's
own for zooming and quitting, out of the table; add to it when a list or a dialog gets another key.

Every transport control goes through `app::transport` (`run_transport`): the playback bar, the keys and the
system's media controls. `app::system_media` holds one system session for the main window. Its native callbacks
only queue commands and wake the window; `logic()` runs them before `tick()` and publishes track, cover and
position after it, so they work while minimized. It takes the session only once a real output has played: never
for a restored paused track, the scene preview or the export preview.

### Window shell and pages

`ui()` draws one page at a time (`app::shell::Page`). The stage page (`app::stage_page` for its left
column, plus `draw_meter_bank` and `draw_scene`) takes the whole window. The column's `Pane` switches
between artwork, the playback queue, bitstream fields and live diagnostics. The column can be folded, and gives
way to the lyrics panel in a narrow window: `stage_column_hidden` covers both. The bitstream pane and its
window share inspection results, with independent visibility. The
diagnostics are a pane only; `app::diagnostics::Report` is one list, drawn and copied from. Placing
artwork on the wall keeps the sidebar cover available for zoom. Every
other page sits between the 84 px navigation rail and the 93 px playback bar (`app::shell`).
`app::pages` draws the albums wall, an album, songs, artists, an artist, search, favourites and
playlists from the immutable `library::catalog::Catalog`, which `player-library` rebuilds when it goes
quiet (and at least every 2 s during a scan). Playing from the library goes through `Mutation::PlayNow`,
which commits the queue, pending songs and selected cursor together. Playback starts on `Notice::Play` after it
commits. Edit info (`app::edit_dialog`) and the favourite bookmarks send `Mutation::EditMetadata` /
`RevertMetadata` / `Favourite*`. The library worker stores edits and track or album favourites by
content ID and artist favourites by lowercased name. The worker marks the catalog for rebuild and leaves
the playlist snapshots and audio files untouched. The catalog indexes every media ID, including folded
copies, for playback and detail navigation. The playback bar shows a live thumbnail only while the
output is playing. `PlayerApp::stage_thumbnail` uses the frame `ui()` already read from the mirror,
including LFE-only frames, without touching the FIFO. `scene3d::thumbnail` sets the fixed camera and
uses colour to show measured levels. The thumbnail shares the stage's `SceneRenderer` and has a separate
offscreen target so it can alternate with the SDR export preview without reallocating either target, and
buffers of its own because a passage draws both scenes in one frame.

A pass draws one page from its first panel to its last. Whatever a page, a key or the rail asks for goes through
`Shell::ask` (`ask_into` for a detail page) and takes its place after the pass, in `PlayerApp::draw_pages`. Never set
`shell.page` in the middle of a page. Going to and from the stage, and to and from an album's page, are *passages*
(`app::passage`, `docs/LIBRARY_PLAN.md`, 页面过渡): the last picture of the page being left and the live page being
entered are faded, clipped and moved as shapes, by how far the passage has come. Pages do not know about it. They only
note where their parts are among the shapes of the pass (`passage::here`), and a cover that stands for its album goes
through `album_cover` so that it can fly. Every other turn is a cut. The test harness's `draw_window` cuts too;
passages are tested through `draw_pages` (`tests/passages.rs`).

The queue is a system list (`playlists.kind = 'now-playing'`), drawn by `app::queue` as a panel beside the library pages
and as the stage's pane, with the same rows. Only the playlists page edits it like an ordinary list. The panel, the pane
and the menus change it through `Mutation::Queue(QueueEdit)` (`PlayerApp::enqueue` to add): if playback follows a saved
list, `store::edit_queue` copies that one, mode included, into the queue first and leaves it alone.
Entry IDs differ in the copy, so `PlaybackCursor::follow` and `PlayerApp::follow_queue` carry the cursor, its anchors and
the shuffle history over by media ID, without reopening the decoder or the output. The receipt (`Notice::Queue`) counts
only while playback still follows the list the edit was made from. The first edit while idle sets the paused cursor in
the transaction. Only an explicit selection replaces the session. A periodic or final checkpoint updates the browsed
list and the playhead of the same file, leaving the committed queue and cursor intact even before the receipt arrives.
`SessionState.queued` holds what was queued by hand and has yet to play. Shuffle takes those songs first, and they stay
when other music is played (`docs/PLAYLISTS.md`, 播放队列).

`Preset::Listener` puts the eye in the listener's head (`scene3d::listener`); every other view stands far outside,
where one direction and one scale hold for the whole scene. Code under `scene3d` must therefore ask `ViewContext`
for a point's `toward_eye` and `units_per_point_at` instead of reading `direction` and `world_units_per_point`, and
ask `Camera::faces` before projecting a point. With no `ViewContext::eye` the output is bit for bit what it was before
there was such a view. `scene::object_position` gives up the box's low ceiling by `Camera::entered`, and
`app::listener_view` decides which way the camera looks. Its motion filter averages the tracker's poses over one
delivery interval for both the camera and head-locked objects. Audio uses the published pose directly. A drag adds
a view-only offset after filtering until the view is reset, the source changes or POV closes.
In Manual a drag turns the view and sound together. System spatial audio allows a camera-only
turn. All three keep the adjustment on release. Looking down shows the listener's own body (`scene3d::own_body`). It goes
back by half a head, because the eye is at the ears and must not move, and a level view stays clear of it. An exported
binaural track turns with this camera too (`offline::Binaural::facing`), block by block, except under a full lyrics or
album page: that replaces the scene, and the listener faces front (`composition::Stage::listener_visible`).

The stage column's large cover is mounted by `app::mount`: a sheet of board under the top band and the picture
at its own ratio in a window cut out of it. `lyrics::paint` cuts the same window into every display, so
`Frame::cover` is the picture alone and `Frame::mount` what surrounds it; place text beside the mount, not the
picture. Black bars inside a picture belong to it and are never trimmed.

A track that simply plays has no status text: `StatusLine` (`app.rs`) is `Quiet`, and its readings are in the
diagnostics. A `Notice` — work in progress, or something this track or build cannot do — appears once it has stood
for `NOTICE_DELAY`, a `Warning` at once and on the playback bar too. On the stage a message takes one more row of
the table under the cover (`draw_stage_message`), and the cover never moves for it. With the column hidden it takes
the place of the artist in the band along the bottom (`draw_band_track`). The silent preview
label comes directly from the output snapshot so a decoder update cannot clear it or restart the notice timer.

Only two things open a separate viewport: Bitstream details (`draw_bitstream_details_window` in `app.rs`, which is
also how the playlists page looks into a file that isn't playing) and Export Video. Everything
else is drawn in the main window, whatever its module is called: settings (`app::settings_window`) is a
page, the PoseBridge tools (`posebridge/ui.rs`) sit in its Head section, Manage playlists
(`playlist_ui/manager.rs`) replaces the right-hand playlist pane, and the queue and lyrics are side
panels. Dialogs (`edit_dialog`, `pages/files.rs`, the sensor's operation confirmation and quit guard) go
through `app::dialog`, an `egui::Modal` laid out on the column and row lines of the page it covers
(`Over::Library`, `Over::Stage`, `Over::Settings`); only the cover zoom is a modal of its own. Menus go through
`ui_kit::menu`, whose border lies on the lines around the trigger (`menu::ruled`, `menu::columns`,
`settings_rows::dropdown`) — don't open an `egui::Popup::menu` or `context_menu` directly. An on/off
setting is a sliding switch at the end of its row or cell, turned by a press anywhere in it: `Setting::switch`
on the settings page, `panel::toggle` in the lyrics panel and the export inspector (`panel::toggles` for two to
a row).

The settings page is arranged by `app::settings_window::form` (`settings_form` elsewhere), not by the rows and cells
of `settings_rows`, which dialogs, the report windows, the side panels and the export inspector keep. A pane from
`PAIRED` (850 pt) up has two settings to a 58 pt row, a narrower one has one; the line between the halves is the only
vertical one. A `Setting` puts its name over a one-sentence note without a full stop and its control in a box that has
the same width and edges in every row, so a new setting goes through `Setting` and `Cell` rather than coordinates of
its own. A long explanation is the hint, a name or a note is never cut at any supported width, a choice that does not
fit becomes a menu, and a button with nothing to do is only its name. Dialogs over the page take the place of the
left half and its button slots.

The export inspector runs inside `ui_kit::ruled`, a UI-thread scope in which `card_flush` / `hairline`
draw ruled regions rather than boxes. The stage's bitstream and diagnostics panes begin with the same band
(`stage_page::pane_band`, with `pane_copy` at its end); the bitstream window is laid out on `settings_rows::Readings`.
Settings search matches a hand-written index (`app::settings_window::search`), since a closed
section draws nothing. Design A's rules (no rounded corners or circles, ruled regions, the 57/93 px
bands, boxed controls, `theme` tokens only) are in `docs/LIBRARY_PLAN.md`. The test harness draws pages
exactly as `ui()` does (`draw_window`), and `open()` starts tests on the playlists page;
`tests/screens.rs` (ignored) rasterises the pages to PNGs on the CPU when a layout needs looking at.

### Interface translations

`i18n/<tag>/*.ftl` are compiled in. `build/i18n.rs` (run from `build.rs`, with `fluent-syntax` as a
build dependency) checks that every language has the reference's files, messages, attributes and
variables, then generates `i18n::tr` — one function per message or attribute, `engine-switch-to` →
`tr::engine_switch_to(engine)` — so a wrong id or argument is a compile error, but parameters come in
the variables' *alphabetical* order, so two same-typed arguments can still be swapped silently. Text
set once on an event and shown later (the status line, the library message) is an `i18n::Text`, a
closure formatted at draw time, so it follows a language switch. The current language is
**thread-local to the UI thread**: workers and controllers hand the UI data, never formatted text, and
error strings stay English until they become typed errors (several are matched by English prefix, see
"Stream reuse vs rebuild"). Isolation marks are off because egui draws them as boxes.
`Language::system()` is English under `cfg(test)`, so a developer's locale can't change an assertion;
`i18n::with_language` runs a test body in another language. `PlayerApp::new` reads the saved language
ahead of the library thread's `Boot` so the first frames don't flash. `docs/I18N.md` carries the
contract.

### Worker threads

Every one of these is named; keep new ones named too.

| Thread | Owner |
| --- | --- |
| `ac4-core-decode`, `ac4-seek-index` | `decoder/worker.rs` (the demo, APAC and E-AC-3 share `ac4-core-decode`) |
| `apac-seek-index` | `decoder/apac.rs` |
| `ec3-seek-index` | `decoder/eac3/seek.rs` |
| `ec3-duration` | `decoder/eac3/stream.rs` (raw E-AC-3 only, which has no container duration) |
| `media-inspection` | `inspection.rs` |
| `player-library` | `library.rs` |
| `library-scan` | `library/probe.rs` (tags, format and cover thumbnails first; then content IDs, which read whole tracks and pause after playback underruns; library-folder walks in `library/walk.rs`) |
| `cover-textures` | `cover_textures.rs` (reads thumbnails for the rows on screen) |
| `track-artwork-and-lyrics` | `lyrics/source.rs` |
| `motion-preference` | `app.rs` (one query of the OS reduced-motion setting at native player startup, local to that player) |
| `sofa-catalog`, `hptf-catalog` | `file_catalog.rs` |
| `room-import` | `app/room_settings.rs` |
| `skin-import` | `skin_library.rs` |
| `listener-orientation` | `head_tracking.rs` |
| `posebridge-device` | `posebridge/service.rs` |
| `macinrender-scene-producer`, `hrtf-preparation`, `hptf-preparation`, `room-loading`, `pcm-device-catalog`, `discard-prepared-output` | `backend/macinrender.rs` |
| `prepare-audio-output` | `backend/controller.rs` |
| `windows-audio-device-catalog` | `backend/windows.rs` |
| `windows-spatial-audio` | `crates/windows-spatial-audio` |
| `loudness-lookup` | `app/leveling.rs` |
| `track-loudness`, `leveling-cache` | `app/leveling/scheduler.rs` |
| `video-export`, `export-duration` | `app/export_window.rs` (the second reads how long a source is when the decoder does not know yet) |
| `video-export-encode` | `export.rs` |
| `export-preview` | `export/preview.rs` |

Output changes prepare a *paused* new output on `prepare-audio-output` while the old one keeps
playing, and only hand over from the current presentation position once preparation succeeded.
Destruction never joins native callbacks on the UI thread.

### PlaybackKey — the concurrency invariant

`PlaybackKey { request_id, playback_epoch }` (`decoder.rs`) gates every async path. `request_id`
increments when a source is opened or closed; `playback_epoch` increments on seek, end-of-stream
replay, device recovery, and Scene-topology rebuild. The FIFO, decode events, the Scene reader and
the scene-view mirror all reject a non-current key, so PCM or positions from a superseded worker run
can never reach the live stream. Any new asynchronous path must carry and check a key.

### Bounded Scene FIFO

`SharedSceneQueue` holds at most `MAX_BUFFER_SECONDS` (2 s) of decoded per-channel frames;
`PREBUFFER_MILLISECONDS` (300 ms) is enough to reach Ready. Compressed packets are read on demand
through a retained file handle. Sequential readers use 256 KiB buffers. APAC reads each table
entry and packet directly at its requested offset. MP4 metadata is shared and capped at 64 MiB.
The sparse AC-4 seek index holds at most `MAX_SEEK_POINTS` (8192) safe points. Seek and replay
reuse the handle without reopening the path. Detectable in-place file changes stop playback; the file
must then be removed and added again.

### Core type isolation

`Ac4DecoderSession::decode_access_unit` returns borrowed views valid only until the Session's next
mutable call. `decoder/worker.rs::own_scene_frame` copies the minimal semantics — stable element
IDs, per-object mono planar normalized `f32`, one optional native LFE (the owned Scene type holds up
to two, for APAC 22.2; AC-4 never fills the second), integer sample times, OAMD
active/position/gain/ramp and content head-tracking policy — into player-owned types *before* the worker lets the Session advance.
Core types must never cross into `backend`; a native crate must never see a bitstream or a Core
Session.

### unsafe boundary

The main crate is `unsafe_code = "forbid"` (both `Cargo.toml` lints and `main.rs`). Four crates hold
all of it, each `unsafe_op_in_unsafe_fn = "deny"` and each exposing a safe surface:

- `crates/windows-spatial-audio` — COM, WASAPI, raw buffers (`Renderer`, `SpatialSource`,
  `RenderQuantum`, `enumerate_output_devices`). `backend/windows.rs` adapts player semantics onto it;
  don't leak `windows` crate types past that file.
- `crates/macinrender` — the MacinRender C ABI (`Session`, cloned controls, `Config`), plus the
  Objective-C++ Atmos label assist and CoreMotion bridges. `backend/macinrender.rs` adapts onto it;
  don't leak `raw`/ABI types past that file.
- `crates/video-export` — the export runtime, loaded at run time with `libloading`: FFmpeg's LGPL shared
  libraries plus the `writer` shim compiled from `native.c`, and, for Original/Dual exports and the install check
  only, `libgpac` plus the `remux` shim (`remux.rs`), which copies the source's own audio packets into the finished
  movie. All of them are found in `video-export/` beside the
  executable (`Contents/Frameworks/video-export` in the macOS bundle, the Cargo `OUT_DIR` copy in a dev
  build). `external.rs` drives a user-chosen `ffmpeg` with 10-bit `libx265` as a child process instead.
  Only `src/export.rs`, `src/export/` and the install check call it.
- `crates/media-controls` — the system's media session: `MPRemoteCommandCenter` / `MPNowPlayingInfoCenter` on
  macOS (`now_playing.m`), SMTC on Windows (`Session`, `Command`, `Playback`, `Track`). `Session` exists only on
  those two. `app/system_media.rs` is its only user; `Command` is also the app's `TransportAction`.

### Four Scene producers

`decoder/worker.rs`'s `LoadedSource` holds all four: `LoadedMedia` (AC-4 Core decoding a file),
`decoder::apac::Stream` (APAC Core, chosen by `media::MediaCodec` from the file's contents),
`decoder::eac3::stream::Stream` (OpenJOC, `openjoc` only) and `DemoStream` (the synthesised demo).
They share the thread, the FIFO, the `PlaybackKey`, the phases and end-of-stream, so no consumer
knows which one is upstream. `PlaybackSource` is what the controller distinguishes;
`media::MediaSource` stays about files, because the demo has no path and a sentinel one would reach
the library, the file catalog and the relocate dialog as a file that had gone missing.

The demo's 16 object slots hold fixed element IDs for the whole programme, so `SceneSignature` never
changes and no phase boundary can force a rebuild. Its score is generated by
`scripts/generate-demo-score.py` and committed; re-run it after changing the tempo, the phase map or
the sources, and `--check` fails if `src/decoder/demo/score.rs` is stale. `docs/ARCHITECTURE.md`
carries the contract.

Demo transport has its own mode (Repeat one by default, or Play once). It reuses ordinary epoch-based
seek/replay, including an exact seek to EOS. The file session stays parked in the checkpoint while
demo timing advances; stopping the demo restores that session paused. The app's demo integration
tests exercise this with the silent native output or scene preview, without media fixtures.

Synthesis windows each note before mixing. Each generated block resolves its starting metadata from
absolute time and carries unfinished gain ramps explicitly; position updates never reset gain ramps.

### E-AC-3 through OpenJOC

`media::ec3` picks an unencrypted `ec-3` sample entry only after AC-4 selection has run, and an APAC
track keeps its route; raw `.ec3`/`.eac3` is recognised by content. `decoder::eac3` is the same kind
of isolation boundary as `own_scene_frame`: OpenJOC types stay inside it, and what leaves is the
player's own Scene block. The mode is decided once, on the first access unit — **JOC objects**
(reconstructed rows bound to OAMD identities), **E-AC-3 channels**, or **JOC compatibility** (the I0
independent substream, with the reason recorded) — and is what `DecodeMetrics::openjoc_mode` and the
inspection report show. All three modes disable bitstream DRC and leave `dialnorm` unapplied.
Object playback preserves the authored gains. `objects.rs` holds each frame's metadata until the
corresponding QMF output arrives. `vendor/openjoc-api` carries upstream's binding classifier, which the
player relaxes for two known stream families; a relaxed binding is labelled **Object binding** in the
report. `vendor/openjoc-joc` keeps the full float range of object PCM (`object-pcm`; see its
`UPSTREAM.md`). Seeks restore the nearest in-memory decoder checkpoint (at most 32, built
progressively by `ec3-seek-index`) or rebuild locally when the packets fully specify the state; trial
PCM never enters the FIFO.

### The three Scene consumers

Exactly one consumer ever pops a given FIFO; all three resolve OAMD state through the same
`backend/state.rs` validation/coordinate helpers and `decoder/metadata.rs` timeline resolution, so
validation, timeline trimming and ramp resolution can't drift between them. All three also measure
per-object loudness through the same `backend/state.rs::KWeighting`, under one set of rules: a
timeline gap counts as silence (its zeros go *through* the filter), an underrun counts as nothing,
and master volume never enters — the meter reads content level, not the volume control.

- `backend/source.rs` (`windows_spatial_output`) implements `SpatialSource` on the WASAPI callback.
  One quantum can span several Scene blocks, so it concatenates blocks, trims pre-zero MP4 timeline
  and overlaps, zero-fills forward gaps, and interpolates ramps at the quantum start (Windows takes
  one position/gain per object per quantum, so in-quantum updates quantize to the next boundary).
- `backend/macinrender.rs` (`macinrender_output`) submits from the `macinrender-scene-producer`
  thread and keeps a bounded **metadata-only** history (16 MiB) so the picture can be resolved at the
  device's presentation position rather than at what has been pushed. Gaps submit an explicitly
  silent Scene. The ABI wants a nonempty changed-field mask, and Core's bitmask is translated field
  by field — the bit numbers differ.
- `backend/preview.rs` (`decode`, constructed only where no renderer owns the FIFO) walks the queue
  on `Instant` — not egui input time, which freezes while hidden — and publishes positions without
  touching PCM.

`backend::offline` is not a fourth consumer of the live FIFO but a private pipeline: it opens its own
`DecoderController` on the same source, reuses `backend::preview::ScenePreview` on a sample clock
(not `Instant`) for the pictures and their `ObjectMeters`, and a MacinRender offline session for the
stereo. `walk` serves export (always SAF binaural, at the room's rate when a Room renderer is
selected); `measure_many` serves leveling, decoding once to EOS and fanning each block out to every
output profile with its own clock, filter state and meter.

Coordinates are converted per consumer: `listener_render_state` maps Core/ADM `[x, y, z]` to
`[x, z, -y]` clamped to `[-1, 1]` for the Windows API *and* for the scene view, while the MacinRender
producer submits ADM coordinates unchanged because the renderer is ADM-native.

### Scene view mirror

`scene_view::SceneViewMirror` is the one-way channel from whichever consumer is live to the frame
that draws it: `try_lock` writes that drop rather than block, a fixed `MAX_VIEW_OBJECTS` (22, the APAC 22.2 main channels) array
so neither side allocates, and reader-copies-and-leaves. A scene past the budget is truncated and
reported on screen, never grown.

LFE has its own `LfeView` (up to two) and meter slots from `LFE_METER_SLOT` (`METER_SLOTS` =
`MAX_VIEW_OBJECTS + 2`); it never consumes a dynamic-object slot or enters reference-frame counts. All three consumers use a persistent K-weighting filter for each channel,
including LFE, after metadata gain and before master volume. LFE-only publications are valid.
`MeterReadout` controls every bank row, scene nameplate, footprint core and trail level, with no
LFE exception: fast 30 ms dBFS with ballistics or unballistic 400 ms LUFS-M. These are individual
channel diagnostics, not a programme loudness sum. Both modes retain their silence timers, peaks
and trail readings. Keep the header free of range text and separate LFE unit labels.
The stage reads `dynamic_footprints` (saved as `object_loudness`) for footprint cores and trail sizes.
`level_nameplates` independently enables numeric plates and defaults to off. Export has its own controls.

Each slot also carries a ring of `LOUDNESS_BINS` (40) × `LOUDNESS_BIN_MILLISECONDS` (10 ms) K-weighted
energy bins — 400 ms, exactly the BS.1770 momentary window, so summing the ring *is* the standard's
quantity rather than an approximation. **The mirror stores energy, never a meter reading**, for two
reasons that are both load bearing: the three consumers publish at cadences differing by orders of
magnitude, and `write` holds the previous frame on an empty update, so a decaying value stored here
would freeze instead of falling. A bin therefore closes when it *holds* a bin's worth of frames, not
on a clock, and ballistics live in `app::ObjectMeters` on the drawing side. The bins clear at the same
two sites the trails do — key change, and a slot changing element or reference frame.

How long an object has been silent is *not* in the mirror: that clock depends on the ballistics and
on wall time, both of which live in `app::ObjectMeters`, and putting a display timer into a summary
the audio side builds would push UI state back onto the audio thread. `ObjectMeters::presence` turns
it into one number — the cube uses it to recede and stops at `SILENT_PRESENCE_FLOOR`, and the
nameplate multiplies it into `app::plate_alpha`, whose other half is the dim a plate steps back to
the instant its readout turns to `-∞`. Whether it recedes at all is a separate switch,
`fade_silent_objects`, independent of the loudness readout: `ObjectMeters::drawn_presence` takes
that one and no other, and the silence clock keeps running while it is off so switching it back on
finds each object where it is rather than restarting its hold. **The gain ring never fades**: an
object with full gain and an empty track is itself persistently silent, so fading the ring would hide
the exact fault the split footprint exists to expose.
`scene3d::scene::a_faded_out_object_keeps_its_gain_ring_on_the_floor` pins that; keep it passing.

Per-object loudness is not a standardised quantity (BS.1770 is defined over a channel-based
programme; object audio is measured by rendering to a reference layout first). The arithmetic is
pinned instead: the meters never call `ebur128` (it is a regular dependency only under
`video-export`, where `export::analysis` measures the rendered stereo's integrated loudness and
true peak), and `backend::state`'s cross-check asserts agreement with
`EbuR128::loudness_momentary` within 0.01 LU. Keep that test passing rather than
loosening it, and keep scene and bank readouts on the same selected unit. `scene3d` draws it through wgpu (real depth buffer, MSAA) with
everything except `scene3d::gpu` unit-tested without an adapter.

The same bins feed a second consumer, `app::draw_meter_bank` — an optional strip right of the scene,
one row per object: level, the gain the metadata asked for as a tick on the same scale, a peak marker
and a clip lit from `SceneViewFrame::sample_peak`, which is the one reading deliberately *not*
K-weighted, because a converter does not clip according to a model of hearing. Its unit switches
between the scene's fast 30 ms dBFS and BS.1770 momentary LUFS-M over the whole 400 ms ring, and the
switch changes what the bar and the number both measure rather than relabelling one value — the
momentary reading carries no ballistics, since an attack and a release would make it a different
quantity that merely resembled the standard's. Silence detection uses the post-gain sample peak. Both units keep one visual floor,
`METER_FLOOR_GAIN`, shared with the nameplate and the footprint: the bank gets no longer scale of
its own, because `app::the_nameplate_strip_and_the_footprint_share_one_decibel_floor` exists to stop
two readings of one object from contradicting each other.

`ui()` reads the mirror **once per pass** (`PlayerApp::read_stage`) and advances `ObjectMeters` there, before any
panel draws. While a room plays the objects on virtual speakers there are two mirrors, one of the objects and one of
the speakers as channels (`SpatialOutputController::speaker_view`), and `read_stage` picks by `speakers_on_stage`.
The bank and the stage then share that frame: a second read could catch a different publication, and
a second `advance` would charge the same wall time to the ballistics twice.

### Stream reuse vs rebuild

`SceneSignature` (`decoder.rs`) locks configuration generation, presentation, dynamic object element
IDs, LFE element IDs and labels, bed speaker roles and the APAC layout from the first block.
`OutputStreamConfig::stream_compatible` (`backend.rs`) compares it along with the request, sample rate
and device, and decides whether a seek can replace the source on the live stream or needs a full
rebuild. When the signature changes mid-stream the consumer reports a recoverable error that
`app::is_reconfigurable_scene_error` matches **by message prefix** — those strings are a contract
between `backend/state.rs` and `app.rs`; changing one requires changing both.
`automatic_reconfigure_guard` keeps a failing rebuild from spinning.

MacinRender reuses its native Session across seeks, repeat and track changes when the input rate,
output kind/device and renderer mode/layout match. Object/LFE identities and counts may change:
`configure` installs the new Scene after the producer resets a monotonically increasing native
epoch. The native epoch is distinct from the decoder's `PlaybackKey`. Source requests retain their
keyed reader; a latest-only mailbox and snapshot serial prevent stale EOS/positions from winning.
Opening a new track holds the old source without destroying the renderer, while HRTF/HpTF control
work continues. Native reset failure permits one fresh-session fallback; an incompatible format or
explicit close releases the session.


### Seek

AC-4 in MP4/M4A requires *both* a container sync sample and Core `RandomAccess::Full`. Raw `.ac4`
requires sync-frame ranges plus `RandomAccess::Full`. A background `ac4-seek-index` worker builds the index in
parallel with initial decode, so first playback never waits — the timeline stays disabled and the
status shows indexing until it lands. A candidate rejected by Core's audio layer falls back to the
previous Full candidate within the same epoch, but only before target PCM has been produced. Replay
and seeks to time zero decode from the first access unit to keep MP4 priming, rather than jumping to
a later sync sample.

APAC in CAF or MP4/M4A accepts seeks as soon as the valid frame count is known. The background
scanner publishes each checkpoint as it is built. Core advances from the current decoder state
or a checkpoint to produce PCM at the requested frame.

E-AC-3 in MP4 knows its duration from the container; raw E-AC-3 waits for `ec3-duration` to count
access units. Channel and I0 modes restore filter history from the one access unit before the
target. Object mode starts near the target when three consecutive full matrix/metadata updates
re-establish the state, and otherwise falls back to the checkpoints above (see "E-AC-3 through
OpenJOC").

### Persistence

`library/store.rs` owns bundled SQLite (foreign keys, WAL, `synchronous=FULL`) on the
`player-library` thread; `preferences.rs` owns versioned JSON written through a same-directory temp
file, fsync and atomic replace with a `.bak`, plus the data-directory lock that keeps one writer per
directory. Browse focus, playback source and list membership are modelled separately — browsing list
B must not disturb playback from list A. Preference and browse changes coalesce over 500 ms; the
playback checkpoint saves every 5 s plus on pause, track change and exit. Startup restore waits
until the decoder knows the seek range and preserves the stored checkpoint in the meantime.
Never migrate a database version without going through the SQLite backup API first.
`library/schema.rs` runs each version's creation script in order. A test compares `sqlite_master`
against an upgrade from a frozen v1 fixture. Before changing journal mode, the worker checks v1
columns, references, serialized state and paths. It verifies a standalone `library.sqlite3.v1-backup`
or a numbered sibling before one `IMMEDIATE` transaction adds the v2 tables and records
`v1-backup-number` in `metadata`. Manage playlists shows that specific copy, including after Retry.
An unsuccessful migration keeps the v1 data and reports the error. See `docs/PLAYLISTS.md`.

The data directory follows the app ID. `preferences::migration` copies the pre-rename directory once,
in `DataDirectory::acquire`, only for the default location and only when the new directory does not
exist: lock the old one, copy into `<new>.migrating`, rename into place, leave the old one untouched
with a `MOVED.txt`. Failure is an error, never a fresh start — an empty new directory would stop every
later launch from migrating. `AppPreferences::relocated` rewrites SOFA, HpTF and managed room/HRIR paths under the
old directory on every load. `docs/STORAGE.md` carries the contract.

### Platform gating

Seven inputs: two Cargo features read as they are, and five cfgs derived in `build.rs` (each with a
matching `rustc-check-cfg`, so `unexpected_cfgs` stays quiet). Nothing in `src/` writes the
conjunctions by hand.

- **`feature = "decode"`** — there is a decoder. `decoder/worker.rs`, the parts of `decoder.rs` that
  drive it, `backend/preview.rs`, and `decoder::demo`'s synthesiser (`voice.rs`, `stage.rs`,
  `DemoProgram`), which builds Scene blocks whose constructors this gate owns. `demo/score.rs` is
  plain data and stays ungated, so the inspection-only shell still compiles it. Nothing here is
  platform-specific: `decoder/worker.rs` imports only `std` and the decoder crates and calls no OS API
  at all.
- **`feature = "openjoc"`** — `decoder::eac3`, the `Eac3` arm of `LoadedSource` and E-AC-3
  inspection. Without this feature, selected MP4 `ec-3` tracks and raw streams starting with
  `bsid` 11–16 report `media::EC3_DISABLED`. The `media::ec3::legacy_carrier` probe also requires
  `openjoc`, so raw streams starting with an AC-3 core (`bsid` 6 or 8) fail at open with
  `Standalone AC-3 or unsupported syncframe`.
- **`windows_spatial_output`** = Windows + `decode`. `backend/windows.rs`, `backend/source.rs`, the
  `NativeOutputController` branches of `backend.rs`.
- **`macinrender_output`** = (macOS or Windows) + `decode` + `macinrender`. The largest gate by far:
  `backend/macinrender.rs`, most of `backend/controller.rs`, the SOFA and layout settings, and
  everything that renders offline: `backend::offline`, `backend::track_gain`, `app::leveling` and
  `DecoderController::for_loudness`.
  Pair it with `target_os = "macos"` for the Atmos label assist and AirPods motion.
- **`video_export`** = `video-export` + target `aarch64-apple-darwin` or `x86_64-pc-windows-msvc`
  (the two targets the export SDK is published for, matching `crates/video-export/build.rs`), which
  makes it a subset of `macinrender_output`. `src/export/`, `app::export_window`, the `Picture`/`walk`
  half of `backend::offline`, and the typed `video_export` preferences; without it the preference is
  kept as opaque JSON so a build without export does not discard the settings.
- **`posebridge_input`** = macOS/Windows + `posebridge`. Device worker and UI; saved preferences remain
  portable without this gate. `posebridge::consumption`, `posebridge::mounting` and
  `posebridge::coverage` add `test` to the gate so the consumption policy, the mounting arithmetic and
  the calibration coverage are checked on every platform — the mounting solver decides what gets written
  into a device setting and `coverage` which way every calibration instruction points, so neither is
  allowed to be the half nobody can run. `posebridge::magnetic` (sweeps of a PoseBridge magnetic
  session) is `posebridge_input` alone, because it reads PoseBridge's own types; the Magnetic tab of the
  PoseBridge tools (`posebridge/ui/calibration.rs`) is what draws both. Linux never compiles
  `posebridge_input`; to check it there, build a *copy* of the repository with `posebridge-core`'s
  target list extended to Linux and `RUSTFLAGS="--cfg posebridge_input"` (needs `libdbus-1-dev` and
  `libudev-dev`), never the repository itself. To type-check the Windows side from Linux, including
  `macinrender_output`, `windows_spatial_output` and `posebridge_input`, check `x86_64-pc-windows-gnu`
  with MinGW-w64 (`g++-mingw-w64-x86-64-posix`) and override the two native build scripts, which assume
  MSVC. Nothing is linked, so it is a check, not a build; `video_export` stays off because its SDK is
  MSVC-only:

  ```bash
  CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc-posix CXX_x86_64_pc_windows_gnu=x86_64-w64-mingw32-g++-posix \
  cargo clippy -p macindecode-spatial-player --target x86_64-pc-windows-gnu --all-targets \
    --no-default-features --features decode,macinrender,posebridge,openjoc \
    --config 'target.x86_64-pc-windows-gnu.mradm_islands.rustc-link-lib=[]' \
    --config 'target.x86_64-pc-windows-gnu.macinrender.rustc-cfg=["native_macinrender"]' \
    --config "target.x86_64-pc-windows-gnu.macinrender.source_dir=\"$MACINRENDER_SOURCE_DIR\"" \
    --config 'target.x86_64-pc-windows-gnu.rustflags=["--check-cfg=cfg(native_macinrender)"]' -- -D warnings
  ```

  `MACINRENDER_SOURCE_DIR` is a MacinRender checkout at the pinned commit (the tests read its
  fixtures by path). macOS-only code (`target_os = "macos"`) is still not covered. The same check
  reaches `video_export` too with the `video-export` feature on (drop `--no-default-features`),
  `"--cfg=video_export"` added to that `rustflags` list, and `VIDEO_EXPORT_DEV_RUNTIME` set to any
  path, since `crates/video-export` reads it with `env!` even where its SDK does not exist.
- **`spatial_output`** = the union, i.e. *some* real output exists. Deliberately rare now (a repaint
  cadence, `app::system_media` and a few test gates) — prefer the specific gate that matches the code you are writing.

Bare Windows checks (`target_os = "windows"` or `windows`) survive only where the OS itself is the
subject, for example native paths, share-mode file opening in `media.rs`, the 8.1.4.4 entry in
`SpeakerLayout::ALL`, the reduced-motion query, and PoseBridge's timer resolution and BLE throughput
setting.

Cross-platform types that only one side consumes carry `#[cfg_attr(not(<gate>), allow(dead_code,
reason = "..."))]` — keep that idiom on new fields or the other build warns, and `-D warnings` turns
that into a failure. Pick the gate by counting consumers: the Scene FIFO's read side and
`SceneViewMirror::write` have three (both render paths and the preview), so they key on `decode`;
`backend::state::lfe_render_state` has one, so it keys on `windows_spatial_output`. A site that got
only half a conjunction is what broke `cargo build --no-default-features` on Windows once already, so
after touching gating, build both `--no-default-features` and the default set on the platform you are
on.

The decode worker asks for a 16 MiB stack explicitly rather than inheriting the Windows linker's
`/STACK`. Measured on one 20-object L4 A-JOC stream: release overflows at 512 KiB, debug at 1 MiB,
and both carry the stream at 2 MiB — so std's default is enough for *that* file, with under 2×
headroom in a debug build. Core reserves 16 MiB for the same reconstruction in its own tests, and a
thread stack is reserved address space rather than committed memory, so the reservation is the cheap
side of the trade.

## Conventions

- Rust 2024 edition, resolver 3. `clippy::pedantic` is `warn` in `Cargo.toml` but the project lint
  command uses `-D warnings`, so pedantic findings are hard errors. Silence them narrowly with
  `#[allow(..., reason = "...")]` — the existing code always supplies a `reason`.
- The six `MacinDecode-AC4-Core` crates (`inspect`, `bitstream`, `decode`, `metadata`, `mp4`, `scene`)
  are pinned to one git `rev`; bump all of them together and regenerate the spec tables from a matching
  Core checkout. `apac-core` / `apac-container` share their own `rev`. The six OpenJOC git crates share
  one `rev` too, and `vendor/openjoc-api` (the copied binding classifier) and `vendor/openjoc-joc` (the
  patched reconstruction, with `UPSTREAM.md`) are copies from that same commit — re-copy both, and
  re-check the player's object PCM changes, whenever the `rev` moves.
- MacinRender-ADM-Core is pinned in **two** places that must name the same commit:
  `crates/macinrender/Cargo.toml` (`mradm-capi`, the Rust crate implementing the C ABI, linked as an
  rlib so ThinLTO sees one std, `mradm-dsp` and `mradm-scene` for room packages and the room's nominal
  speakers, `mradm-render` for the Triple Balance mix to a room's virtual speakers, and `mradm-islands-sys`,
  named only for its link manifest) and the root `[patch.crates-io]`,
  which repeats all six of Core's own patches (`sofar` / `rubato` / `rustfft` / `realfft` / `ebur128` /
  `rayon-core`) because Cargo applies patches only from the root workspace. `docs/MACINRENDER.md`
  records the pinned commit and C ABI version.
- Core gates its rendering as bit-identical across macOS arm64 / Linux x64 / Windows x64; the
  user-facing docs deliberately don't claim it for the player yet. It holds in the player only
  while the linked graph keeps Core's conditions:
  `rustfft` with exactly Core's `avx,mradm-scalar-default,neon,sse` (the SIMD kernels compile, but
  `mradm-scalar-default` keeps every default planner scalar), `realfft` / `rubato` with no features,
  all six of Core's patched copies, `nalgebra` with `libm-force`, and no `target-cpu` / `+fma`
  rustflags. `scripts/test_render_determinism.py` checks all of it and the pins; a new dependency
  that trips it needs a different dependency, not a looser test.
- `vendor/egui-wgpu` is egui-wgpu 0.36.1 with one addition, per-viewport extended-range surfaces
  (`RenderState::hdr`), which the Export Video window's HDR preview (`export::monitor`) draws into.
  It is the root `[patch.crates-io]` entry that is not Core's, the only one
  `scripts/test_render_determinism.py` allows; every change carries a `player patch` marker and
  `UPSTREAM.md` lists them. Bumping eframe means reapplying it to the new egui-wgpu.
- `.cargo/config.toml` sets `+crt-static` and `/STACK:8000000` on both MSVC targets and pins
  `MACOSX_DEPLOYMENT_TARGET=14.0`; the decoder depends on the stack size and packaging on the rest.
- UI strings live in the Fluent catalogs under `i18n/` (`en` is the reference, `zh-CN` the second
  language) and reach code through the generated `i18n::tr` functions; a new string goes into every
  language in the same change, or `build.rs` fails. Every window goes through `tr`; don't add English
  UI literals. What stays English does so on purpose: errors, stored codes, names, and whatever goes
  into an exported file (`docs/I18N.md` lists each case). `docs/` is Chinese;
  `README.md` is Chinese with `README.en.md` alongside it.
- Commits follow Conventional Commits (`feat(gui):`, `fix:`, `docs:`).
