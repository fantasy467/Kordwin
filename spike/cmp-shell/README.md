# Kordwin · Compose Multiplatform 1.13.0 + Material3 Expressive spike (`spike/cmp-shell`)

This directory is an **isolated spike** on branch `spike/cmp-shell`. It does not modify the Rust product code, the
`main` branch, or the existing CI/release workflows. It exists to collect measured evidence for a possible future
Compose Multiplatform Desktop/Windows UI rewrite while keeping the Rust backend, proxy, login/playback WebView2
bridge as a sidecar.

## Pinned versions

| Component | Version |
|---|---|
| Compose Multiplatform | 1.13.0 |
| Material3 | `org.jetbrains.compose.material3:material3:1.13.0` (Jetpack Material3 1.5.0 based) |
| Kotlin / Compose Compiler plugin | 2.4.21 |
| Gradle | 9.5.0 |
| JDK (build + runtime) | Eclipse Temurin 25 (JBR 25 compatible; AOT `AotPrebuild` requires JDK 25) |

## Fonts bundled (licenses in `licenses/`)

- `Material Symbols Outlined` variable font (FILL / GRAD / opsz / wght), Apache-2.0 — `google/material-design-icons`.
- `Roboto Flex` variable font (wght / GRAD / opsz / wdth / ...), SIL Open Font License 1.1 — `googlefonts/roboto-flex`.
- Chinese text relies on the Windows system font fallback (`Microsoft YaHei UI`); no CJK font is bundled.

## Demo shell

One window, responsive `WideNavigationRail` (>= 900dp) / `ShortNavigationBar` (< 900dp), with pages:
- **首页**: `ButtonGroup` + `ToggleButton` (shape morph), `SplitButtonLayout` (official composition because Desktop has no
  `SplitButton` component), `LinearWavyProgressIndicator` (determinate, moving phase, pause -> amplitude 0, click/drag seek),
  `LoadingIndicator` (`@ExperimentalMaterial3ExpressiveApi`), expressive buttons, 20-cover memory demo.
- **字体**: Material Symbols `FILL` / `wght` / `opsz` axis samples; Roboto Flex `fontFeatureSettings="tnum"`
  `0:58 / 0:59 / 1:00` width measurement; mixed Chinese/English at 12/14/16/20sp.
- **控件 / 设置**: control gallery and dependency/version notes.

`MaterialExpressiveTheme(colorScheme = expressiveLightColorScheme() | darkColorScheme(), motionScheme = MotionScheme.expressive())`
is used throughout. Desktop 1.13.0 has no `expressiveDarkColorScheme()` and no dynamic color API; production would
generate 56 HCT roles with material-color-utilities and feed them into `lightColorScheme()` / `darkColorScheme()`.

## Build / run (Windows, JDK 25)

```powershell
gradle -p spike/cmp-shell createDistributable          # AOT off (default build type)
gradle -p spike/cmp-shell createReleaseDistributable   # AOT on (AotPrebuild, JDK 25)
gradle -p spike/cmp-shell packageReleaseMsi packageReleaseExe
```

## CLI switches used by CI and screenshots

- `--page main|fonts`, `--theme light|dark`, `--load-covers N`, `--hold-seconds N`
- `--metrics-out <file>` — writes Roboto Flex tabular/proportional widths and mixed-line widths/heights.
- `--first-frame-out <file>` — writes `FIRST_FRAME epoch_ms=... jvm_start_ms=...` after the first Compose frame.
- `--window-capture <png>` — real-window AWT Robot capture, then exits.
- `--render-dir <dir>` — renders every page/theme at densities 1.0 / 1.25 / 1.5 / 2.0 via `ImageComposeScene`
  (Compose density override on the Windows host; **not** OS display scaling).
- `--smoke` — exits shortly after first frame.

## Real Windows DPI screenshots (125 / 150 / 200%)

GitHub Actions `windows-latest` runs at a fixed display scale (reported in the spike report). To capture real OS-scaled
screenshots on a Windows desktop:

1. Set **Settings → System → Display → Scale** to 125% / 150% / 200% (sign out/in if Windows asks).
2. Run:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\capture-windows.ps1 -Exe "<path>\KordwinCmpSpike.exe" -OutDir "shots" -ScaleLabel 150
```

The script saves `cmp-window-{main,fonts}-{light,dark}-{scale}pct.png` at the current system scale.
