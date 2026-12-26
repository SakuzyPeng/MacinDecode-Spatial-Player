## Engine pages of the settings window: SAF HRTF and Speakers / System
## (src/app.rs), and the managed-file list shared by the SOFA and headphone
## profile folders. SAF VBAP, Triple Balance and SADIE II D1 are names.

## SAF HRTF.

hrtf-current-builtin = HRTF: built-in SADIE II D1
hrtf-current = HRTF: { $name }
hrtf-builtin = Built-in
hrtf-custom = Custom SOFA
hrtf-choose = Choose SOFA…
hrtf-use-sadie = Use SADIE II D1
hrtf-refresh = Refresh SOFA folder
hrtf-folder = Folder
hrtf-filter = Filter SOFA files…

## The managed-file list.

catalog-sofa-count = { $count ->
    [one] { $count } SOFA entry
   *[other] { $count } SOFA entries
}
catalog-hptf-count = { $count ->
    [one] { $count } AutoEq profile entry
   *[other] { $count } AutoEq profile entries
}
catalog-sofa-scanning = Scanning / importing SOFA…
catalog-hptf-scanning = Scanning / importing AutoEq profiles…
catalog-clear-missing = Clear missing ({ $count })
    .hint = Remove all missing records from this catalog.
catalog-forget = Forget
catalog-forget-hint = Remove { $path } from this list
catalog-in-use = in use
catalog-available = available
catalog-missing = missing
catalog-unreadable = unreadable

## Speakers / System.

speakers-discrete = Discrete channels → { $layout }
speakers-discrete-note = The source determines the speaker layout. Object renderer and LFE copy settings do not apply.
speakers-atmos-label = Control Center Atmos label
    .hint = Available only for 7.1.4 system spatial output. Changes system content identification; decoded audio stays the same.
speakers-renderer = Speaker renderer
speakers-triple-unavailable = Triple Balance playback is unavailable in this Core build: { $error }
speakers-checking = Checking renderer support…
speakers-layout = Speaker layout
speakers-8144-unconfirmed = Saved layout: 8.1.4.4 · the default endpoint has not confirmed all 17 static speakers. Select another layout or reconnect a compatible endpoint.
speakers-geometry = { $geometry } · system default output
speakers-metadata-compatibility = Metadata compatibility
    .hint = Clamp out-of-range object positions to this layout and render head-locked objects as scene-relative. Source metadata stays available in the scene view.
speakers-lfe-routing = LFE routing
speakers-lfe-copy = Equal-power copy
speakers-lfe-direct = Direct
speakers-lfe-note = Equal-power copy duplicates only one audible LFE. When both have signal, each passes through at its original level.
speakers-lfe-short = Copies a lone audible LFE

speakers-geometry-title = System geometry

catalog-current-hrir = Current HRIR
catalog-empty = No matching files
catalog-selected = Selected
catalog-import = Import…
catalog-refresh = Refresh
catalog-none = No files yet. Imported files appear here.
catalog-missing-title = Missing files: { $count }

speakers-objects-note = Renders objects to the layout
speakers-compatibility-note = Limits positions, fixes head-locked objects in the scene
speakers-atmos-note = Identifies 7.1.4 content without changing the audio

speakers-layout-note = Channels keep their own layout
