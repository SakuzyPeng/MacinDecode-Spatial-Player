# Social preview

First layout for the repository's social preview: a warm paper background,
the application name, and six illustrative audio objects around a voxel listener.
The two trails illustrate motion; they are not captured from decoded media.

- `social-preview.png`: 1280 × 640, opaque PNG for upload to GitHub.
- `social-preview.svg`: editable vector source with the app icon embedded.

Regenerate both from the repository root:

```sh
python3 scripts/generate-social-preview.py --png
```

Use `python3 scripts/generate-social-preview.py --dot-matrix --png` for the
alternate `social-preview-dot-matrix.svg` and `.png`. Its two title lines use
the player's 5×7 channel-label glyphs from `src/scene3d/scene/channel_font.rs`.
The SVG stores each lamp as vector geometry, so the title needs no installed font.

Python and an existing Chrome, Chromium or Edge installation are sufficient.
Pass `--browser /path/to/browser` to choose one. Omit `--png` to generate only
the SVG. Rendering uses a temporary profile that is removed afterward; no
package installation or persistent browser cache is needed.

The SVG uses Avenir Next with Avenir, Segoe UI and sans-serif fallbacks. Text
remains editable, so SVG typography can vary by installed fonts. The committed
PNG fixes the rendered appearance. Export checks text bounds, image dimensions
and the one-megabyte upload limit.
