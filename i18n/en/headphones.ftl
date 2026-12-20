## The Headphones (HpTF) page of the settings window (src/app.rs). AutoEq,
## ParametricEQ and filter type names (Peaking, LowShelf…) are names. Numbers
## arrive already formatted, signed where the page signs them. The saved
## profile's file name and comment stay English: they are written to disk.

hptf-shared = Shared profile
hptf-separate = Separate ears
hptf-ear-left = Left
hptf-ear-right = Right
hptf-none = none
hptf-ear-profile = { $ear }: { $profile }
hptf-profile = Profile: { $profile }
hptf-choose-left = Choose the left ear's profile from the list below.
hptf-choose-right = Choose the right ear's profile from the list below.
hptf-provenance = An AutoEq ParametricEQ profile, applied to the headphone feed exactly as written. Which target it equalises towards is decided by whoever generated it and is not recorded in the file; pair it with the reference field your SOFA was equalised to.
hptf-choose = Choose AutoEq profile…
hptf-refresh = Refresh profile folder
hptf-folder = Folder
hptf-search = Search AutoEq profiles…

## The adjustment knobs.

hptf-auto-trim = Trim further if the curve still peaks above 0 dB
    .hint = Off uses the profile's own Preamp line verbatim. This bounds the frequency response, not transient peaks.
hptf-bass = Bass
    .hint = A low shelf at 105 Hz, Q 0.70 — the shape behind AutoEq's own --bass-boost, so +6 dB on a bass-free profile gives the published preset rather than something like it.
hptf-tilt = Tilt
hptf-tilt-hint = A straight slope turning about { $pivot } Hz, held within a quarter of a decibel of straight across 20 Hz–20 kHz. A diffuse-field target sits roughly -1 dB/oct from a Harman one.
hptf-reset = Reset
hptf-save = Save as profile…
    .hint = Saves the adjusted profile in hptf/, selects it and resets Bass and Tilt to zero. If both ears use the same file, the player saves one profile for both. If they use different files, it saves one per ear.

## The response.

hptf-response = Profile response
hptf-no-response = No profile response
hptf-dashed = Dashed: profile alone
    .hint = The dashed curve excludes the Bass and Tilt adjustments.
hptf-ear-line = { $ear } · { $profile }
hptf-full-comparison = Full comparison: { $low } to { $high } dB
hptf-versus = vs
hptf-as-written = { $profile } · as written
# One ear's note, or a profile's error, named.
hptf-named = { $name }: { $text }
hptf-cannot-read = Cannot read this profile: { $error }
hptf-status-both = Choose a profile for each ear.
hptf-status-bypassed = Compensation bypassed.
hptf-status-preview = Preview · estimated automatic trim.
hptf-status-selected-trim = Selected · response before automatic trim.
hptf-status-selected = Selected; not yet running.
hptf-status-choose = Choose an AutoEq profile from the list.

## What the renderer reports.

hptf-bands = { $count } bands
hptf-bands-adjusted = { $file } bands + { $added } adjustment
hptf-in-use = In use · { $bands } · preamp { $preamp } dB
hptf-trimmed = trimmed { $trim } dB
hptf-peaks = Peaks { $peak } dB above full scale; the output ceiling will pull it back. { $text }
hptf-showing-bands = Showing { $shown } bands, but the renderer is running { $running }.
hptf-showing-preamp = Showing a preamp of { $shown } dB, but the renderer read { $read } dB.
hptf-showing-peak = Showing a peak of { $shown } dB, but the renderer measured { $measured } dB.

## The two readings of one file.

hptf-reading-preamp = Reading a preamp of { $ours } dB, but the renderer reads { $renderer } dB.
hptf-reading-filters = Reading { $ours } enabled filters, but the renderer reads { $renderer }.
hptf-reading-kind = Reading filter { $band } as { $ours }, but the renderer reads { $renderer }.
hptf-reading-value = Reading filter { $band }'s { $field } as { $ours }, but the renderer reads { $renderer }.
hptf-field-fc = Fc
hptf-field-gain = gain
hptf-field-q = Q
hptf-renderer-rejects = The renderer will not read this profile: { $error }
hptf-ours-wrong = The renderer reads this profile without complaint, so it is this side's reading of it that is wrong.

hptf-comparison = Compensation (A/B)
hptf-apply = Apply HpTF
hptf-strategy = Ear profiles
hptf-filter-short = Filter…
hptf-auto-label = Automatic trim
hptf-folder-label = Profiles

hptf-preamp = Preamp { $db } dB
hptf-peak-alert = Peak { $db } dBFS

hptf-edit-left = Left ear
hptf-edit-right = Right ear
hptf-import-short = Import…
hptf-refresh-short = Refresh
