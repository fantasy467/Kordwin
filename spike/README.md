# P8-N1 lightweight Rust spikes

This directory is isolated from production code (root `Cargo.toml` excludes `spike`). It contains three throwaway evaluation crates:

- `audio-cli/` — Spike A: native Rust audio engine CLI (`kordwin-audio-spike`, no WebView2/JVM).
- `ui-slint/` — Spike B option: Slint 1.19.1 software-rendered Kordwin library shell.
- `ui-gpui-kit/` — Spike B option: GPUI Kit 1.1.0 (GPUI 0.3.0 + gpui-component 1.1.0) Kordwin library shell.

## Build & run

```bash
# Spike A (Linux/Windows)
cargo test --manifest-path spike/audio-cli/Cargo.toml
cargo build --release --manifest-path spike/audio-cli/Cargo.toml
./spike/audio-cli/target/release/kordwin-audio-spike --video-id dQw4w9WgXcQ --duration 5 --memory --decode-only

# Slint (software renderer; needs Xvfb/display on Linux)
cargo build --release --manifest-path spike/ui-slint/Cargo.toml
xvfb-run -a -s "-screen 0 1280x800x24" ./spike/ui-slint/target/release/kordwin-ui-slint-spike --smoke

# GPUI Kit (Linux needs Vulkan + X11; spike pins Rust 1.100.1 locally)
cargo build --release --manifest-path spike/ui-gpui-kit/Cargo.toml
./spike/ui-gpui-kit/target/release/kordwin-ui-gpui-spike --smoke
```

Windows builds and smoke runs are produced by `.github/workflows/p8-n1-spike.yml` (workflow_dispatch or push on `spike/lightweight-rust`).

## Notes

- Fixtures (10/11 local generated gradient covers and the player JSON fixture) live only inside the spike trees; no production asset or source file is modified.
- No telemetry, no cookies/SAPISID/password/proxy address/full URL query in logs or UI output.
- GPUI 0.3.0 uses unstable `std::mem::DropGuard` and `trim_prefix_suffix` on the pinned Rust 1.99.1 toolchain, so `vendor/gpui` and `vendor/gpui-macros` are minimal local patches and this crate pins Rust 1.100.1. This is evaluation scaffolding only; a production adoption needs a toolchain/dependency decision from PM.
- License notes: GPUI Kit stack is Apache-2.0. Slint is GPL-3.0-only OR Slint Royalty-free 2.0 OR Slint Commercial; it is not a drop-in MIT dependency without a licensing decision.
- Do not merge this branch to `main`; spikes are evidence for the P8-N1 report only.