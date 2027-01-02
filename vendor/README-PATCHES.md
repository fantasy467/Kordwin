# Kordwin root vendor patches (P9-R1)

- `vendor/gpui` / `vendor/gpui-macros` — GPUI 0.3.0 / gpui-macros 0.3.0 minimal API fixes carried from P8-N1; see upstream LICENSE files.
- `vendor/gpui_platform_windows` (0.3.0) — **unmodified upstream copy** (P9-R1 restores DirectWrite ClearType subpixel rendering; the P8-N1c forced-grayscale experiment is removed).
- `vendor/gpui_renderer_d3d11` (0.3.0) — `directx_renderer.rs`: `BUFFER_COUNT` 3 → 2 (DXGI flip-sequential minimum); `directx_atlas.rs`: `DEFAULT_ATLAS_SIZE` 1024 → 512 (overflow allocates additional atlas textures; glyph resolution unchanged). Both are non-visual-degradation memory changes; if any glyph/high-DPI issue is observed on real hardware, revert these two constant changes.
- All vendored crates retain upstream Apache-2.0/MIT licensing; see `LICENSE-APACHE` in each crate (copied from upstream where present).

## Kordwin P9-R3 additions (`vendor/gpui` / `vendor/gpui_platform_windows`)

- Added native window hide/show/visibility hooks (`hide_window`, `show_window`, `is_window_visible`) used by close-to-tray and the `--smoke-close-to-tray` test.
- Added a test-only DPI scale override (`set_test_scale_override`) that keeps the logical viewport while resizing the physical surface (`logical × scale`). Release builds only invoke it when the explicit `--test-scale` CLI flag is passed; normal startup remains 100% platform DPI.
- P9-R18-FIX extended the same test-only override to read an optional temporary `KORDWIN_TEST_LOGICAL_VIEWPORT=WxH` environment variable set only for the explicit `--test-viewport WxH` CLI probe/screenshot flag, creating a borderless popup at the requested virtual logical viewport (e.g. 1440x900 on a 1024x768 CI runner). Normal startup and release use remain unaffected.
- No ClearType/DirectWrite rendering behaviour was changed; `vendor/gpui_platform_windows/src/direct_write.rs` still uses `DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC` + `DWRITE_TEXT_ANTIALIAS_MODE_CLEARTYPE` (`DWRITE_TEXTURE_CLEARTYPE_3x1`).

## Kordwin P9-R17 additions (`vendor/gpui_platform_windows`)

- `src/direct_write.rs`: P9-R18 real `CLEARTYPE_TO_GRAYSCALE` grayscale path (`params.subpixel_rendering == false`, non-emoji): request ClearType via `DWRITE_RENDERING_MODE1_NATURAL` + `DWRITE_TEXT_ANTIALIAS_MODE_CLEARTYPE`, read `DWRITE_TEXTURE_CLEARTYPE_3x1` RGB coverage, average R/G/B per pixel on the CPU into a single 8-bit alpha channel, and expose real atlas statistics (`gpui_platform_windows::{gray_glyph_stats,reset_gray_glyph_stats}`). Emoji/color glyphs keep color rendering; default ClearType/subpixel path unchanged.
- `vendor/gpui/src/elements/div.rs` (via gpui patch set): `capture_pointer_on_mouse_down()` captures the pointer for drag controls so move/up events continue outside bounds until release.
- `vendor/gpui/src/window.rs`: reset `next_hitbox_id` to 0 after each frame clear so sequential hitbox ids stay deterministic for an unchanged tree; this keeps the captured pointer hitbox valid across redraws triggered during a drag/motion ripple (outside-bounds move/up delivered to the same control).
- `vendor/gpui/src/elements/div.rs` (R18): click synthesis now requires the mouse-up position to be inside the element bounds in addition to `is_hovered`, so releasing a captured drag outside a control does not fire its click handler or stop propagation before `on_mouse_up` gets to commit the drag.
