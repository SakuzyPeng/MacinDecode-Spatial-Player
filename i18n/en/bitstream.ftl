## The bitstream card in the sidebar and the Bitstream Details window (src/bitstream_ui.rs).
## Field names inside the details table are ETSI / container terms and stay English.

bitstream-window-title = MacinDecode Bitstream Details
bitstream-select-item = Select a playlist item
bitstream-inspecting = Inspecting bitstream…
bitstream-failed = Inspection failed
bitstream-retry = Retry
bitstream-details = Details…
bitstream-not-present = Not present
bitstream-not-measured = Not measured
bitstream-loudness-checking = Checking…
bitstream-loudness-measuring = Measuring…
bitstream-loudness-failed = Measurement failed
bitstream-loudness-unavailable = Unavailable
bitstream-below-gate = Below gate
bitstream-silent = Silent

## Summary rows. AC-4 shows the first three; APAC and E-AC-3 their own.

bitstream-codec = Codec
bitstream-content = Content
bitstream-metadata = Metadata
bitstream-bit-rate-core = Bit rate / core
bitstream-loudness-peak = Loudness / peak
    .hint = Whole-track loudness and true peak before loudness normalization, measured for the current output settings.
bitstream-apac-codec = Codec / sample rate
bitstream-apac-layout = Channel layout
bitstream-apac-metadata = Metadata processing
bitstream-eac3-decoder = Decoder
bitstream-eac3-layout = Encoded layout
bitstream-eac3-playback = Playback
# P = presentations, SS = audio substreams, as in the details window.
bitstream-counts = { $presentations } P · { $substreams } SS · { $issues } issues

## The details window header.

bitstream-issues-none = ✓ 0 issues
bitstream-issues = ! { $count } issues
bitstream-reveal-file = Reveal file
bitstream-copy-report = Copy report
bitstream-copied = Copied to clipboard
bitstream-tile-bit-rate = Bit rate / Core
bitstream-tile-content = Content / Profile
bitstream-tile-loudness = Loudness / Peak
bitstream-tile-health = Stream Health
bitstream-no-peak = No peak metadata
bitstream-true-peak = { $peak } true peak
bitstream-frames = { $count } frames
bitstream-channel-array = Channel array

## The details table toolbar.

bitstream-filter-hint = Filter fields (e.g. peak, DRC, CRC)…
bitstream-collapse-all = Collapse all
bitstream-expand-all = Expand all
bitstream-field-count = { $count } fields
bitstream-hide-absent = Hide absent
bitstream-clear = Clear
bitstream-no-match = No matching bitstream fields.
bitstream-column-field = Field
bitstream-column-value = Value
bitstream-copy-value = Copy
