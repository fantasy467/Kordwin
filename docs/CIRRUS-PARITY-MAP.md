# CirrusMusic / m3shapes → Kordwin parity map (P9-R21)

Upstream references (read-only snapshots):
- CirrusMusic `207ddd179c736279f8e2101e4f4278b6de22701b` — MIT License (`LICENSES/CirrusMusic-MIT.txt`).
- m3shapes `8a6fe8961749887d677700b6508e0c9249968b7e` — Apache-2.0 (`LICENSES/m3shapes-Apache-2.0.txt`).

Only clean Rust + GPUI ports/adaptations are included. Qt, FFmpeg, QtKeychain, OpenSSL and other third-party libraries from CirrusMusic are **not copied**; Ocri is consulted only as a high-level reference (GPL-3.0-only).

| Area | Upstream file / range | Kordwin implementation | Status |
|---|---|---|---|
| NavigationRail | `ui/controls/NavigationRail.qml`, `NavigationRailItem.qml`, `ui/app/AppShell.qml` (`minExpandedWidth`) | `atoms/m3e.rs` (`nav_item_indicator`, `nav_rail_item_surface`), `components/mod.rs` (`rail_width` 96↔272), `main.rs` (`render_sidebar`) | Ported |
| Sidebar row | `ui/app/SidebarRow.qml` | `atoms/m3e.rs` (`sidebar_row_surface`), `main.rs` (`render_sidebar` 44px rows / 20px inset / h2 radius) | Ported |
| Top bar / SearchBar | `ui/app/TopBar.qml`, `ui/controls/SearchBar.qml`, `SearchField.qml` | `atoms/m3e.rs` (`search_bar_frame`, `shortcut_key_frame`, `chevron_down`), `main.rs` (`render_topbar`) | Adapted |
| Button / IconButton | `ui/controls/Button.qml`, `ButtonContainer.qml` | `atoms/m3e.rs` (`m3e_button`, `button_colors`, `button_outline`, `button_size_metrics`), `atoms/widgets.rs` (`button_m3e_surface`) | Ported |
| ConnectedButtonGroup | `ui/controls/ConnectedButtonGroup.qml`, `ButtonGroupLayout.qml` | `atoms/button_group.rs`, `atoms/m3e.rs` (`ConnectedGroupTabSpec`, `connected_group_tab_surface`), `atoms/widgets.rs` (`button_m3e_surface`), `main.rs` (`fx_segmented`), `gallery.rs` | Ported |
| Chip / ChipGroup | `ui/controls/Chip.qml`, `ChipGroup.qml` | `atoms/m3e.rs` (`m3e_chip`), `atoms/widgets.rs` (`chip_surface`) | Ported |
| Switch | `ui/controls/Switch.qml` | `atoms/switch.rs`, `atoms/widgets.rs` (`switch_surface`), `main.rs` (`fx_switch`) | Adapted (40×22 product gate, 2px OFF outline) |
| StateLayer / Ripple | `ui/controls/StateLayer.qml`, `ui/controls/shaders/ripple.frag` | `atoms/state_layer.rs`, `atoms/cirrus.rs`, `atoms/widgets.rs` (`rounded_stroke`) | Ported |
| Slider / WaveLine | `ui/controls/Slider.qml`, `ui/controls/WaveLine.qml`, `ui/controls/shaders/wave.frag` | `atoms/slider_wave.rs`, `atoms/m3e.rs` (`volume_slider`, `wave_slider` canonical wrappers), `atoms/widgets.rs` (`wave_slider_surface`, `volume_slider_surface`), `main.rs` (`render_wave_progress`, `render_volume_slider`); no whole-track ripple | Ported |
| LoadingIndicator | `ui/controls/LoadingIndicator.qml` + m3shapes `src/morph/*`, `src/shapes/*` | `components/loading_indicator.rs`, `atoms/loading.rs` (7 shapes, 650ms, rotation) | Ported |
| Menu | `ui/controls/Menu.qml`, `MenuItem.qml` | `atoms/m3e.rs` (`menu_surface_frame`), `main.rs` (`fx_menu_row`), `gallery.rs` (`r21-menu-panel`) | Adapted |
| Dialog | `ui/controls/Dialog.qml` | `atoms/m3e.rs` (`dialog_frame`), `gallery.rs` (`r21-dialog`) | Adapted |
| Snackbar | `ui/controls/Snackbar.qml` | `atoms/m3e.rs` (`snackbar_frame`), `gallery.rs` (`r21-snackbar`) | Adapted |
| Cover art frame | `ui/components/CoverArt.qml` | `atoms/m3e.rs` (`cover_art_frame`), `main.rs` (`cover_box_r`) | Adapted |
| MiniPlayer | `ui/components/MiniPlayer.qml` | `main.rs` (`render_player`: 64px capsule, radius 32, primaryContainer, 48px/24 radius cover probe) | Adapted |
| Expressive player / Now Playing | `ui/player/ExpressivePlayer.qml`, `ExpressiveNowPlaying.qml` | `main.rs` (`render_now_playing`: ambient cover tones, rounded tray container, canonical ConnectedButtonGroup 歌词/队列 tab, right lyrics/queue, single 0..1 flight progress, real-pointer interruptible transition) | Adapted |
| Lyrics view | `ui/player/LyricsView.qml`, `LyricLine.qml`, `ui/presentation/lyrics.cpp/.h` | `main.rs` (`render_now_playing` lyrics branch), `lyrics.rs` (LRC/YRC/multi-language merge), `services.rs` (YTM → NetEase → LRCLIB) | Adapted |
| ToolTip | `ui/controls/ToolTip.qml` | `atoms/m3e.rs` (`tooltip_frame`), `gallery.rs` (`r21-tooltip-target`, hover proof) | Ported |
| CheckBox | `ui/controls/CheckBox.qml` | `atoms/m3e.rs` (`checkbox`), `gallery.rs` (`r21-check`) | Ported |
| RadioButton | `ui/controls/RadioButton.qml` | `atoms/m3e.rs` (`radio_button`), `gallery.rs` (`r21-radio-0/1`) | Ported |
| TextField | `ui/controls/TextField.qml` | `atoms/m3e.rs` (`text_field_frame`), `gallery.rs` (`r21-textfield`) | Ported |
| PageStack | `ui/components/PageStack.qml` | `atoms/m3e.rs` (`page_stack_preview`), `gallery.rs` (`r21-pagestack`) | Adapted demo control (not a 1:1 business page implementation) |
| Reveal | `ui/components/Reveal.qml` | `atoms/m3e.rs` (`reveal_frame_progress` 0..1 opacity+height, `reveal_frame`), `gallery.rs` (`r21-reveal-hit`, real `ui_spring` progress) | Adapted demo control (not a 1:1 business page implementation) |
| CoverHandoff | `ui/components/CoverHandoff.qml` | `atoms/m3e.rs` (`cover_handoff_progress`), `main.rs` (`render_now_playing` single progress), `gallery.rs` (`r21-handoff-btn`) | Adapted |
| PlaybackClock | `ui/components/PlaybackClock.qml` | `atoms/m3e.rs` (`format_playback_clock`), `gallery.rs` (`PlaybackClock 02:31 / 04:12`) | Ported |
| Progress / Skeleton / State messages | `ui/controls/ProgressBar.qml`, `Skeleton.qml`, `StateMessage.qml` | `atoms/m3e.rs` (`progress_bar_frame`, `circular_progress_frame`, `skeleton_bar`, `state_message_frame`, `notice_bar_frame`) | Ported |
| Theme tokens / Player tones | `ui/theme/tokens.h/.cpp`, `theme.h` | `atoms/m3e.rs` (`PlayerTones`, `default_player_tones`, `player_tones_from_rgb`, `average_cover_rgb`) | Adapted |
| Playback engine / FFmpeg / QtKeychain | `src/application/playback/*`, third-party code | Not copied; Kordwin keeps its own engine / Keychain / proxy implementation | Not applied |
| Window chrome | `ui/app/Main.qml` window frame | Kordwin keeps GPUI window controls (product requirement) | Not applied |

## R21 source audit notes
- `R21_SOURCE_AUDIT` verifies this map exists and records upstream commits/licences; `R21_COMPONENT_AUDIT` statically checks app/gallery controls route through canonical `atoms::m3e` / `atoms::widgets` and contain no local hand-drawn replica of Switch/Button/Ripple headers.
- P9-R21-FIX removed the old R20/R21 compatibility shims `atoms::widgets::{ButtonSpec, button_surface, GroupTabSpec, group_tab_surface}`. Main app and Gallery call the canonical `atoms::m3e` layer directly, including `connected_group_tab_surface`, `volume_slider`, `wave_slider`, `m3e_button`, `search_bar_frame`, `checkbox`, `radio_button`, `tooltip_frame`, `text_field_frame`, and `page_stack_preview`.
- Static audit requires zero hits for old shims, raw slider surface calls outside `atoms::m3e`, hand-written `explore-chip` / `explore-pill-` rows, and hand-written parallel filter buttons.
- Full-screen player control layout follows the reference two-column arrangement; the volume/queue controls remain grouped in a rounded tray below the transport row (same tone family as the bottom bar) as a documented adaptation, while lyrics/queue occupy the right column without overlapping the tray.
- All porting is clean Rust + GPUI; no Qt, FFmpeg, QtKeychain, OpenSSL or other third-party libraries from CirrusMusic are copied. Upstream commit snapshots and licence files remain unchanged (`LICENSES/CirrusMusic-MIT.txt`, `LICENSES/m3shapes-Apache-2.0.txt`).
- P9-R21-FIX2: `PageStack` (`page_stack_preview`) and `Reveal` (`reveal_frame_progress`) are documented **Adapted demo controls** in Gallery, not claimed as 1:1 business-page implementations; the Gallery Reveal demo now animates a real single 0..1 spring progress (opacity + height) rather than a boolean height jump.
- P9-R21-FIX2: ConnectedButtonGroup checkable Filled unselected fill uses `checkable_filled_unselected_bg = mix(primary_container, primary, 0.12)` so every unselected capsule is visible against the `p.card` white content panel in light mode and against the dark card; other non-checkable button variants keep their original M3E color roles. `--r21-probe all` emits `R21_CONNECTED_GROUP_VISUAL_ASSERT` for both light/dark with RGB Euclidean distance threshold 0.08, and CI also samples real screenshot pixels for search-filter and Gallery connected groups.
