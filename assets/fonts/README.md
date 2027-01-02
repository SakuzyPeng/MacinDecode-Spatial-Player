# Build-time UI font

The font binary is intentionally not stored in this Git repository. During a clean build,
`build.rs` downloads `NotoSansCJKsc-Regular.otf` from a pinned commit of the official
[`notofonts/noto-cjk`](https://github.com/notofonts/noto-cjk) repository (raw.githubusercontent.com)
into Cargo's `OUT_DIR`, verifies its SHA-256 digest, and embeds it in the application binary.

- Source commit: `165c01b46ea533872e002e0785ff17e44f6d97d8c`
- Source path: `Sans/OTF/SimplifiedChinese/NotoSansCJKsc-Regular.otf`
- SHA-256: `2c76254f6fc379fddfce0a7e84fb5385bb135d3e399294f6eeb6680d0365b74b`
- License: SIL Open Font License 1.1; see `OFL.txt`

For an offline build, set `MACINDECODE_UI_FONT_PATH` to a local copy with the same digest.

## Lyrics

The complete Simplified Chinese and Japanese 12px proportional TTF faces come from
[Fusion Pixel 2026.11.10](https://github.com/TakWolf/fusion-pixel-font/releases/tag/2026.11.10).
For offline builds set `MACINDECODE_PIXEL_FONT_ARCHIVE` to the original
`fusion-pixel-font-12px-proportional-ttf-v2026.11.10.zip`.
The build verifies the archive and both extracted files against SHA-256 digests in
`build.rs`. Both font downloads honor `MACINDECODE_UI_FONT_CACHE_DIR`.
OFL notices for Fusion Pixel and its source fonts are in `fusion-pixel/` and
are included in the packaged third-party notices.
