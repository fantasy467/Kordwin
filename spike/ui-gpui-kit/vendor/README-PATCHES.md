# Kordwin UI spike vendor patches (P8-N1c)

- `vendor/gpui` / `vendor/gpui-macros` — GPUI 0.3.0 fixes carried from P8-N1.
- `vendor/gpui_platform_windows` (0.3.0) — `direct_write.rs`: `get_system_subpixel_rendering()` forced to `false` (DirectWrite grayscale antialiasing instead of ClearType subpixel) so text uses the monochrome R8 atlas instead of a 1024×1024 RGBA subpixel atlas (~4 MiB WARP/shared memory). ClearType sharpness tradeoff is recorded in the report.
- `vendor/gpui_renderer_d3d11` (0.3.0) — `directx_renderer.rs`: `BUFFER_COUNT` 3 → 2 (DXGI flip-sequential minimum), avoiding the third 1280×800 BGRA WARP swap-chain buffer (~4 MiB).
- `vendor/gpui_renderer_d3d11` — `directx_atlas.rs`: packed atlas default 1024×1024 → 512×512 (overflow still allocates additional atlas textures).
- `Cargo.toml`: release `opt-level="z"`, `codegen-units=1`, `lto="thin"` for smaller code/working set. (mimalloc 3.7.3 was tried in CI and reverted: it raised Private WS by ~15 MiB on the WARP runner.)
