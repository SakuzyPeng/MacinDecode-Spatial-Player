This crate is [egui-wgpu 0.36.1](https://crates.io/crates/egui-wgpu/0.36.1) from
crates.io (MIT OR Apache-2.0), applied to eframe through the root
`[patch.crates-io]`. Its `Cargo.toml` is the normalized one from the published
package.

The player adds one capability, extended-range surfaces for individual
viewports, so the Export Video window can show an HDR preview on Apple EDR and
Windows scRGB displays through one wgpu code path. Every change is marked
`player patch`:

- `src/hdr.rs` (new): `HdrSurfaces`, the per-viewport request and state shared
  through `RenderState::hdr`, and the display's SDR white and headroom.
- `src/lib.rs`: the `hdr` module and the `RenderState::hdr` field.
- `src/renderer.rs`, `src/egui.wgsl`: pipelines for more than one target
  format (`prepare_format`, `render_to`) and `fs_main_extended_framebuffer`,
  which converts premultiplied sRGB to premultiplied linear light, preserves
  additive colors and scales the result to the system's SDR white
  (`set_output_scale`).
- `src/winit.rs`: each surface keeps its own format and colour space, and
  `sync_hdr` switches a viewport's surface between frames.

To move to a newer egui-wgpu, copy the new published package over this one
and reapply the marked changes.
