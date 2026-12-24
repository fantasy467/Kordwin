# Kordwin root vendor patches (P9-R1)

- `vendor/gpui` / `vendor/gpui-macros` — GPUI 0.3.0 / gpui-macros 0.3.0 minimal API fixes carried from P8-N1; see upstream LICENSE files.
- `vendor/gpui_platform_windows` (0.3.0) — **unmodified upstream copy** (P9-R1 restores DirectWrite ClearType subpixel rendering; the P8-N1c forced-grayscale experiment is removed).
- `vendor/gpui_renderer_d3d11` (0.3.0) — `directx_renderer.rs`: `BUFFER_COUNT` 3 → 2 (DXGI flip-sequential minimum); `directx_atlas.rs`: `DEFAULT_ATLAS_SIZE` 1024 → 512 (overflow allocates additional atlas textures; glyph resolution unchanged). Both are non-visual-degradation memory changes; if any glyph/high-DPI issue is observed on real hardware, revert these two constant changes.
- All vendored crates retain upstream Apache-2.0/MIT licensing; see `LICENSE-APACHE` in each crate (copied from upstream where present).

## Kordwin P9-R3 additions (`vendor/gpui` / `vendor/gpui_platform_windows`)

- Added native window hide/show/visibility hooks (`hide_window`, `show_window`, `is_window_visible`) used by close-to-tray and the `--smoke-close-to-tray` test.
- Added a test-only DPI scale override (`set_test_scale_override`) that keeps the logical viewport while resizing the physical surface (`logical × scale`). Release builds only invoke it when the explicit `--test-scale` CLI flag is passed; normal startup remains 100% platform DPI.
- No ClearType/DirectWrite rendering behaviour was changed; `vendor/gpui_platform_windows/src/direct_write.rs` still uses `DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC` + `DWRITE_TEXT_ANTIALIAS_MODE_CLEARTYPE` (`DWRITE_TEXTURE_CLEARTYPE_3x1`).
