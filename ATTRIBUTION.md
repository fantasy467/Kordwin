# Kordwin third-party attribution

Kordwin itself is licensed under the MIT License (see `LICENSE`).

## UI / motion / shape references (clean Rust + GPUI ports)

- **CirrusMusic** — https://github.com/Guang233/CirrusMusic — Copyright (c) 2026 guang233 — **MIT License** (snapshot commit `207ddd179c736279f8e2101e4f4278b6de22701b`)
  - `ui/theme/spring_math.h`: closed-form analytic spring (z<1/z==1/z>1, retarget preserving velocity, settle threshold 0.001) → `crates/gpui-app/src/atoms/cirrus.rs` + `atoms/spring_math.rs` (`spring_advance`, `spring_settle_seconds`, `RetargetSpring`, `ui_spring`).
  - `ui/controls/StateLayer.qml` + `ui/controls/shaders/ripple.frag`: four-independent-radius rounded-box SDF, hover 0→0.08, pointer-centered ripple max(w,h)*0.15→farthest-corner+10 over 225ms OutCubic, fadeIn 75ms→0.10, fadeOut 150ms→0 → `atoms/state_layer.rs`, `atoms/cirrus.rs`, `components/mod.rs`, `main.rs`, `gallery.rs`.
  - `ui/controls/Switch.qml`: three-spring switch (selection 1600/1.0, position/handle 800/0.6, handle 16/24/28, track 52×32, border 2*(1-selection)) → `atoms/switch.rs`, `atoms/cirrus.rs` (`SwitchSprings`, `ui_switch_frame`), `main.rs` (`fx_switch`), `gallery.rs`. **R20 product-gate override:** compact 40×22 track + 14/20/24 handles + 2px OFF outline / 0 ON outline; springs and colour-mixing logic stay 1:1 (documented in `logs/r20-source-audit.log` and `P9-R20-report.md`).
  - `ui/controls/ButtonGroupLayout.qml` + `Button.qml` + `ButtonContainer.qml` + `ConnectedButtonGroup.qml`: connected group 2px gap, +15% pressed growth, `shrink_limit=max(0,2*(side_padding-4))`, outer corner h/2, inner corner toggled?h/2:down?4:8 → `atoms/button_group.rs`, `atoms/cirrus.rs`, `main.rs` (`fx_segmented`, `fx_state_button`), `gallery.rs`.
  - `ui/controls/LoadingIndicator.qml`: 7-shape sequence, 650ms/step, +90° damped rotation (200/0.6), 4.666s uniform rotation (reduced 9.332s) → `components/loading_indicator.rs`, canonical re-export `atoms/loading.rs`.
  - `ui/controls/Slider.qml` + `ui/controls/WaveLine.qml` + `ui/controls/shaders/wave.frag`: 6px physical gap around handle, 2px inner radius, 2/4px handle bar, 4×4 end dot, sine 4px stroke amplitude 3px wavelength 32px speed 32px/s, left played wave / right unplayed straight, paused SLOW_EFFECTS 800/1.0 folds amplitude 0 → `atoms/slider_wave.rs`, `atoms/cirrus.rs`, `main.rs` (`render_wave_progress`, `render_volume_slider`), `gallery.rs`.
  - Full license text: `LICENSES/CirrusMusic-MIT.txt`.

- **m3shapes** — https://github.com/soramanew/m3shapes — **Apache License 2.0** (snapshot commit `8a6fe8961749887d677700b6508e0c9249968b7e`)
  - `src/core/cubic.cpp`, `src/core/roundedpolygon.cpp`: cubic curves, circular-arc approximation, per-corner rounding/flanking construction → clean Rust port in `components/loading_indicator.rs` (`RoundedPolyShape`, `Cubic::split`, `official_shape`).
  - `src/shapes/materialshapes.cpp` + `src/shapes/shapes.cpp`: official shape definitions (SoftBurst, Cookie9Sided, Pentagon, Pill, Sunny, Cookie4Sided, Oval) → `official_shape` in `components/loading_indicator.rs`.
  - `src/morph/featuremapping.cpp` + `src/morph/morph.cpp` + `src/morph/floatmapping.cpp` + `src/morph/polygonmeasure.cpp` + `src/core/feature.cpp`: literal Morph pipeline (`LengthMeasurer::closest_progress_to` 16-segment sampling → `MeasuredPolygon::measure_polygon` → `DoubleMapper` → greedy `feature_mapper` → `cut_and_shift` → `cut_at_progress` → 8-coordinate cubic interpolation → close last anchor1 to first anchor0) in `components/loading_indicator.rs`, re-exported by `atoms/loading.rs`; used by both app render and `--gallery`.
  - Full license text: `LICENSES/m3shapes-Apache-2.0.txt`.

## Other dependencies

Existing third-party components (GPUI / GPUI Kit / GPUI Component Apache-2.0, rquickjs MIT, yt-dlp-ejs, Symphonia, AccessKit, etc.) retain their original licenses; the in-app license line in Settings → About lists them. Production dependency audit contains zero GPL/AGPL dependencies. Ocri (GPL-3.0-only) was consulted as a read-only high-level reference only; no Ocri source code, snippets, or dependencies were copied.

## R21 CirrusMusic parity expansion (same upstream snapshots)

- CirrusMusic `207ddd179c736279f8e2101e4f4278b6de22701b` (MIT): `ui/controls/NavigationRail.qml`, `NavigationRailItem.qml`, `Chip.qml`, `ChipGroup.qml`, `SearchBar.qml`, `Menu.qml`, `Dialog.qml`, `Snackbar.qml`, `ToolTip.qml`, `CheckBox.qml`, `RadioButton.qml`, `TextField.qml`, `Button.qml`/`ButtonContainer.qml`/`ConnectedButtonGroup.qml`/`ButtonGroupLayout.qml`, `ui/components/MiniPlayer.qml`, `CoverArt.qml`, `PageStack.qml`, `Reveal.qml`, `CoverHandoff.qml`, `PlaybackClock.qml`, `ui/player/ExpressivePlayer.qml`, `ExpressiveNowPlaying.qml`, `LyricsView.qml`, `LyricLine.qml`, `ui/app/TopBar.qml`, `SidebarRow.qml`, `AppShell.qml`.
- R21-FIX clean Rust + GPUI wrappers: `atoms/m3e.rs` canonical `connected_group_tab_surface`, `volume_slider`, `wave_slider`, `search_bar_frame`, `checkbox`, `radio_button`, `tooltip_frame`, `text_field_frame`, `page_stack_preview`, `reveal_frame`, `cover_handoff_progress`, `format_playback_clock`; old `atoms::widgets` compatibility shims removed and app/gallery route through the canonical layer.
- m3shapes `8a6fe8961749887d677700b6508e0c9249968b7e` (Apache-2.0): existing 7-shape morph loader reused unchanged.
- Mapping and status: `docs/CIRRUS-PARITY-MAP.md`; clean Rust + GPUI ports only, no third-party Qt/FFmpeg/QtKeychain/OpenSSL code copied.
