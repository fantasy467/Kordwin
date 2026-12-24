# Kordwin root vendor patches (P9-R1)

- `vendor/gpui` / `vendor/gpui-macros` — GPUI 0.3.0 / gpui-macros 0.3.0 minimal API fixes carried from P8-N1; see upstream LICENSE files.
- `vendor/gpui_platform_windows` (0.3.0) — **unmodified upstream copy** (P9-R1 restores DirectWrite ClearType subpixel rendering; the P8-N1c forced-grayscale experiment is removed).
- `vendor/gpui_renderer_d3d11` (0.3.0) — `directx_renderer.rs`: `BUFFER_COUNT` 3 → 2 (DXGI flip-sequential minimum); `directx_atlas.rs`: `DEFAULT_ATLAS_SIZE` 1024 → 512 (overflow allocates additional atlas textures; glyph resolution unchanged). Both are non-visual-degradation memory changes; if any glyph/high-DPI issue is observed on real hardware, revert these two constant changes.
- All vendored crates retain upstream Apache-2.0/MIT licensing; see `LICENSE-APACHE` in each crate (copied from upstream where present).
