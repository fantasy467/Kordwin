//! P9-R12: optional Windows system message-font following (noMeiryoUI compatible).
//!
//! A single startup-only resolver reads the complete LOGFONTW (SPI first, registry
//! MessageFont fallback), resolves it through DirectWrite's official
//! IDWriteGdiInterop::CreateFontFromLOGFONT, and caches family + weight floor.
//! Default switch `follow_system_font` is false; no runtime polling or hot reload.

use gpui_kit::base::RootPlugin;
use gpui_kit::{
    div, App, Context, Div, FontWeight, Global, IntoElement, Render, Stateful, StyleRefinement,
    Styled as _, Window,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub const FOLLOW_SYSTEM_FONT_KEY: &str = "follow_system_font";
pub const SYSTEM_FONT_LOG_FILE: &str = "system_font.log";
pub const APP_DEFAULT_FONT_FAMILY: &str = ".SystemUIFont";
pub const LOGFONTW_BYTES: usize = 92;

static WEIGHT_FLOOR: AtomicU16 = AtomicU16::new(400);
static STARTUP_RESULT: OnceLock<SystemFontResolution> = OnceLock::new();

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogFontInfo {
    pub face: String,
    pub weight: u16,
    pub italic: bool,
    pub charset: u8,
}

/// Pure parser for the complete 92-byte LOGFONTW (registry MessageFont fallback and tests).
pub fn parse_logfont_bytes(bytes: &[u8]) -> Option<LogFontInfo> {
    if bytes.len() < LOGFONTW_BYTES {
        return None;
    }
    let weight_i = i32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let weight = if (100..=900).contains(&weight_i) {
        weight_i as u16
    } else {
        400
    };
    let mut units = [0u16; 32];
    for (i, u) in units.iter_mut().enumerate() {
        let o = 28 + i * 2;
        *u = u16::from_le_bytes([bytes[o], bytes[o + 1]]);
    }
    let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
    let face = String::from_utf16_lossy(&units[..end]).trim().to_string();
    Some(LogFontInfo {
        face,
        weight,
        italic: bytes[20] != 0,
        charset: bytes[23],
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemFontResolution {
    pub enabled: bool,
    pub config_follow_system_font: bool,
    pub raw_logfont_face: String,
    pub raw_lf_weight: u32,
    pub matched_en_us: String,
    pub matched_localized: String,
    pub resolved_family: String,
    /// DirectWrite/font face weight before ladder probing.
    pub resolved_weight_raw: u16,
    /// Final ladder-aligned weight used for `resolved_weight`/floor.
    pub resolved_weight: u16,
    /// e.g. `603->600` / `600->600` / `none`.
    pub ladder_probe: String,
    pub resolve_method: &'static str,
    pub fallback_used: bool,
    pub reason: &'static str,
    pub font_source: &'static str,
    pub render_mode: &'static str,
}

impl SystemFontResolution {
    pub fn disabled(config_follow: bool, reason: &'static str) -> Self {
        Self {
            enabled: false,
            config_follow_system_font: config_follow,
            raw_logfont_face: String::new(),
            raw_lf_weight: 0,
            matched_en_us: String::new(),
            matched_localized: String::new(),
            resolved_family: String::new(),
            resolved_weight_raw: 400,
            resolved_weight: 400,
            ladder_probe: "none".into(),
            resolve_method: if reason == "non_windows" {
                "none"
            } else {
                "disabled"
            },
            fallback_used: false,
            reason,
            font_source: "none",
            render_mode: "platform_default",
        }
    }

    pub fn failed(
        config_follow: bool,
        raw_face: &str,
        raw_weight: u16,
        source: &'static str,
        reason: &'static str,
    ) -> Self {
        Self {
            enabled: false,
            config_follow_system_font: config_follow,
            raw_logfont_face: raw_face.to_string(),
            raw_lf_weight: raw_weight as u32,
            matched_en_us: String::new(),
            matched_localized: String::new(),
            resolved_family: String::new(),
            resolved_weight_raw: 400,
            resolved_weight: 400,
            ladder_probe: "none".into(),
            resolve_method: "none",
            fallback_used: true,
            reason,
            font_source: source,
            render_mode: "platform_default",
        }
    }

    /// Root weight floor: only when enabled and resolved weight > 400.
    pub fn weight_floor(&self) -> u16 {
        if self.enabled && !self.fallback_used && self.resolved_weight > 400 {
            self.resolved_weight
        } else {
            400
        }
    }

    /// Family to inject at the root; empty means keep app default.
    pub fn injected_family(&self) -> Option<&str> {
        if self.enabled && !self.fallback_used && !self.resolved_family.is_empty() {
            Some(&self.resolved_family)
        } else {
            None
        }
    }

    pub fn log_line(&self, time: &str) -> String {
        format!(
            "[SystemFont] time=\"{time}\" enabled={} config_follow_system_font={} config_json_value=\"{}={}\" raw_logfont_face=\"{}\" raw_lf_weight={} matched_en_us=\"{}\" matched_localized=\"{}\" resolved_family=\"{}\" resolved_weight={} resolved_weight_raw={} ladder_probe=\"{}\" resolve_method=\"{}\" fallback_used={} reason=\"{}\" font_source=\"{}\" render_mode=\"{}\"",
            self.enabled,
            self.config_follow_system_font,
            FOLLOW_SYSTEM_FONT_KEY,
            self.config_follow_system_font,
            sanitize_field(&self.raw_logfont_face),
            self.raw_lf_weight,
            sanitize_field(&self.matched_en_us),
            sanitize_field(&self.matched_localized),
            sanitize_field(&self.resolved_family),
            self.resolved_weight,
            self.resolved_weight_raw,
            sanitize_field(&self.ladder_probe),
            self.resolve_method,
            self.fallback_used,
            self.reason,
            self.font_source,
            self.render_mode,
        )
    }
}

fn sanitize_field(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() && *c != '"')
        .take(120)
        .collect()
}

pub fn read_follow_system_font_setting(store: &kordwin_store::Store) -> bool {
    store
        .get(FOLLOW_SYSTEM_FONT_KEY)
        .ok()
        .flatten()
        .map(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "true" | "1" | "on" | "yes"
            )
        })
        .unwrap_or(false)
}

pub fn write_follow_system_font_setting(store: &kordwin_store::Store, enabled: bool) -> bool {
    store
        .set(
            FOLLOW_SYSTEM_FONT_KEY,
            if enabled { "true" } else { "false" },
        )
        .is_ok()
}

/// Startup-only resolution. Never called during render or per component.
pub fn resolve_startup(store: &kordwin_store::Store, data_dir: &Path) -> SystemFontResolution {
    STARTUP_RESULT
        .get_or_init(|| {
            let config_follow = read_follow_system_font_setting(store);
            let res = resolve_for_config(config_follow);
            let _ = write_resolution_log(&res, data_dir);
            res
        })
        .clone()
}

pub fn write_resolution_log(
    res: &SystemFontResolution,
    data_dir: &Path,
) -> std::io::Result<PathBuf> {
    let _ = std::fs::create_dir_all(data_dir);
    let path = data_dir.join(SYSTEM_FONT_LOG_FILE);
    let time = iso8601_now();
    let line = res.log_line(&time);
    let cov = coverage_log_line_pending(&time, res.weight_floor());
    std::fs::write(&path, format!("{line}\n{cov}\n"))?;
    Ok(path)
}

/// P9-R18: rewrite the coverage line with real grayscale glyph-atlas
/// statistics once the first frames have rasterized real UI text. Keeps the
/// original `[SystemFont]` line intact.
pub fn write_coverage_log(
    res: &SystemFontResolution,
    data_dir: &Path,
    gray_levels: &[u8],
    sample_pixels: u64,
    sample_glyphs: u64,
    raster_diag: &str,
) -> std::io::Result<PathBuf> {
    let _ = std::fs::create_dir_all(data_dir);
    let path = data_dir.join(SYSTEM_FONT_LOG_FILE);
    let time = iso8601_now();
    let existing = std::fs::read_to_string(&path).unwrap_or_default();
    let first = existing
        .lines()
        .find(|l| l.starts_with("[SystemFont]"))
        .map(|l| l.to_string())
        .unwrap_or_else(|| res.log_line(&time));
    let cov = coverage_log_line_gray(
        &time,
        res.weight_floor(),
        res.injected_family().is_some(),
        gray_levels,
        sample_pixels,
        sample_glyphs,
    );
    let cov = if raster_diag.is_empty() {
        cov
    } else {
        format!("{cov} {raster_diag}")
    };
    std::fs::write(&path, format!("{first}\n{cov}\n"))?;
    Ok(path)
}

/// Design weight tokens used by ordinary UI text/buttons/rows in the app.
/// Icon and monospace text are excluded from the floor/coverage set.
pub const UI_DESIGN_WEIGHT_TOKENS: [u16; 4] = [400, 500, 600, 700];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiFontCoverage {
    pub weight_floor: u16,
    /// Final UI font-weight tokens after floor (NOT grayscale levels).
    pub weight_levels: Vec<u16>,
    /// Real non-zero 8-bit alpha levels counted from rendered grayscale glyph
    /// atlas bitmap pixels; empty until the first frame has rasterized text.
    pub unique_levels: Vec<u8>,
    pub gray_bit_depth: u8,
    pub rasterizer: &'static str,
    pub sample_pixels: u64,
    pub sample_glyphs: u64,
}

/// Final UI weight levels after `max(design_weight, weight_floor)`, sorted/deduped.
pub fn ui_font_coverage(weight_floor: u16) -> UiFontCoverage {
    let floor = weight_floor.clamp(400, 900);
    // P9-R19: floor applies only to strong / heading tokens (>=600). Body
    // (400) and medium emphasis (500) keep their design weight so 11-13px
    // secondary copy is not flattened to Semibold and smeared.
    let mut levels: Vec<u16> = UI_DESIGN_WEIGHT_TOKENS
        .iter()
        .map(|w| if *w >= 600 { (*w).max(floor) } else { *w })
        .collect();
    levels.sort_unstable();
    levels.dedup();
    UiFontCoverage {
        weight_floor: floor,
        weight_levels: levels,
        unique_levels: Vec::new(),
        gray_bit_depth: 8,
        rasterizer: "pending_first_frame",
        sample_pixels: 0,
        sample_glyphs: 0,
    }
}

fn weight_levels_csv(weight_floor: u16) -> String {
    ui_font_coverage(weight_floor)
        .weight_levels
        .iter()
        .map(|w| w.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

pub fn coverage_log_line_pending(time: &str, weight_floor: u16) -> String {
    coverage_log_line_gray(time, weight_floor, false, &[], 0, 0)
}

pub fn coverage_log_line_gray(
    time: &str,
    weight_floor: u16,
    enabled_grayscale: bool,
    gray_levels: &[u8],
    sample_pixels: u64,
    sample_glyphs: u64,
) -> String {
    let weights = weight_levels_csv(weight_floor);
    let mut distinct_levels: Vec<u8> = if enabled_grayscale {
        gray_levels.to_vec()
    } else {
        Vec::new()
    };
    distinct_levels.sort_unstable();
    distinct_levels.dedup();
    let unique_count = distinct_levels.len();
    let unique_samples = if distinct_levels.is_empty() {
        "none".to_string()
    } else {
        distinct_levels
            .iter()
            .take(32)
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join(",")
    };
    let rasterizer = if enabled_grayscale {
        "cleartype_3x1_srgb_linear_avg"
    } else {
        "default_clear_type"
    };
    let inputs = UI_DESIGN_WEIGHT_TOKENS
        .iter()
        .map(|w| w.to_string())
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "[UiFontCoverage] time=\"{time}\" weight_floor={} weight_levels={} unique_levels={} gray_level_samples=\"{}\" gray_bit_depth=8 rasterizer=\"{}\" sample_pixels={} sample_glyphs={} design_inputs={} icon_excluded=true mono_excluded=true",
        weight_floor.clamp(400, 900),
        weights,
        unique_count,
        unique_samples,
        rasterizer,
        sample_pixels,
        sample_glyphs,
        inputs
    )
}

/// Backwards-compatible wrapper for pure unit tests that only care about
/// weight-level coverage (no rendered glyph atlas available).
pub fn coverage_log_line(time: &str, weight_floor: u16) -> String {
    coverage_log_line_pending(time, weight_floor)
}

/// 100-step weight ladder probe. Non-multiple weights (603, 650, ...) map to
/// the nearest available ladder/face level; 100-step weights and 100/900 are
/// preserved. Invalid weights (0/950/...) fall back to 400.
pub fn weight_ladder_probe(raw: u16, available: &[u16]) -> (u16, String) {
    if !(100..=900).contains(&raw) {
        return (400, format!("{raw}->400(invalid)"));
    }
    if raw.is_multiple_of(100) {
        return (raw, format!("{raw}->{raw}"));
    }
    let nearest_step: u16 = (1..=9)
        .map(|i| i * 100)
        .min_by_key(|w| ((*w as i32 - raw as i32).abs(), *w))
        .unwrap_or(400);
    let mut available: Vec<u16> = available
        .iter()
        .copied()
        .filter(|w| (100..=900).contains(w))
        .collect();
    available.sort_unstable();
    available.dedup();
    let final_w = if available.is_empty() {
        nearest_step
    } else {
        let ladder_faces: Vec<u16> = available
            .iter()
            .map(|w| (((*w as i32 + 50) / 100) * 100).clamp(100, 900) as u16)
            .collect();
        let mut unique_faces = ladder_faces.clone();
        unique_faces.sort_unstable();
        unique_faces.dedup();
        unique_faces
            .iter()
            .copied()
            .find(|w| *w == nearest_step)
            .or_else(|| available.iter().copied().find(|w| *w == nearest_step))
            .unwrap_or_else(|| {
                unique_faces
                    .iter()
                    .copied()
                    .min_by_key(|w| ((*w as i32 - raw as i32).abs(), *w))
                    .unwrap_or(nearest_step)
            })
    };
    (final_w, format!("{raw}->{final_w}"))
}

/// en-US family name wins; localized name is retained in logs and used only
/// as a fallback when no en-US entry exists.
pub fn preferred_family_name(en_us: &str, localized: &str) -> String {
    if !en_us.trim().is_empty() {
        en_us.trim().to_string()
    } else {
        localized.trim().to_string()
    }
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn iso8601_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        y,
        m,
        d,
        sod / 3600,
        (sod % 3600) / 60,
        sod % 60
    )
}

#[cfg(not(windows))]
pub fn resolve_for_config(config_follow: bool) -> SystemFontResolution {
    SystemFontResolution::disabled(
        config_follow,
        if config_follow {
            "non_windows"
        } else {
            "disabled"
        },
    )
}

#[cfg(windows)]
pub fn resolve_for_config(config_follow: bool) -> SystemFontResolution {
    if !config_follow {
        return SystemFontResolution::disabled(false, "disabled");
    }
    windows_impl::resolve_enabled()
}

#[cfg(windows)]
mod windows_impl {
    use super::*;
    use std::ffi::c_void;
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::Graphics::DirectWrite::{
        DWriteCreateFactory, IDWriteFactory, IDWriteFont, IDWriteFontCollection,
        IDWriteLocalizedStrings, DWRITE_FACTORY_TYPE_SHARED, DWRITE_INFORMATIONAL_STRING_FULL_NAME,
        DWRITE_INFORMATIONAL_STRING_ID, DWRITE_INFORMATIONAL_STRING_WIN32_FAMILY_NAMES,
        DWRITE_INFORMATIONAL_STRING_WIN32_SUBFAMILY_NAMES,
    };
    use windows::Win32::Graphics::Gdi::LOGFONTW;
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS,
        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };

    fn wide_trim(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end]).trim().to_string()
    }

    fn lf_face(lf: &LOGFONTW) -> String {
        wide_trim(&lf.lfFaceName)
    }

    fn valid_weight(w: i32) -> Option<u16> {
        if (100..=900).contains(&w) {
            Some(w as u16)
        } else {
            None
        }
    }

    fn read_spi() -> Option<LOGFONTW> {
        unsafe {
            let mut ncm = NONCLIENTMETRICSW {
                cbSize: std::mem::size_of::<NONCLIENTMETRICSW>() as u32,
                ..Default::default()
            };
            SystemParametersInfoW(
                SPI_GETNONCLIENTMETRICS,
                ncm.cbSize,
                Some(&mut ncm as *mut _ as *mut c_void),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
            .ok()?;
            Some(ncm.lfMessageFont)
        }
    }

    fn lf_from_bytes(bytes: &[u8]) -> Option<LOGFONTW> {
        let _info = parse_logfont_bytes(bytes)?;
        let mut units = [0u16; 32];
        for (i, u) in units.iter_mut().enumerate() {
            let o = 28 + i * 2;
            *u = u16::from_le_bytes([bytes[o], bytes[o + 1]]);
        }
        Some(LOGFONTW {
            lfHeight: i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            lfWidth: i32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
            lfEscapement: i32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]),
            lfOrientation: i32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]),
            lfWeight: i32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
            lfItalic: bytes[20],
            lfUnderline: bytes[21],
            lfStrikeOut: bytes[22],
            lfCharSet: windows::Win32::Graphics::Gdi::FONT_CHARSET(bytes[23]),
            lfOutPrecision: windows::Win32::Graphics::Gdi::FONT_OUTPUT_PRECISION(0),
            lfClipPrecision: windows::Win32::Graphics::Gdi::FONT_CLIP_PRECISION(0),
            lfQuality: windows::Win32::Graphics::Gdi::FONT_QUALITY(0),
            lfPitchAndFamily: bytes[27],
            lfFaceName: units,
        })
    }

    fn read_registry() -> Option<LOGFONTW> {
        use windows_sys::Win32::Foundation::ERROR_SUCCESS;
        use windows_sys::Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, KEY_READ, REG_BINARY,
        };
        let path: Vec<u16> = "Control Panel\\Desktop\\WindowMetrics\0"
            .encode_utf16()
            .collect();
        let val: Vec<u16> = "MessageFont\0".encode_utf16().collect();
        let mut key: HKEY = std::ptr::null_mut();
        unsafe {
            if RegOpenKeyExW(
                windows_sys::Win32::System::Registry::HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                KEY_READ,
                &mut key,
            ) != ERROR_SUCCESS
            {
                return None;
            }
            let mut ty = 0u32;
            let mut size = 0u32;
            let mut out = None;
            if RegQueryValueExW(
                key,
                val.as_ptr(),
                std::ptr::null(),
                &mut ty,
                std::ptr::null_mut(),
                &mut size,
            ) == ERROR_SUCCESS
                && ty == REG_BINARY
                && size >= LOGFONTW_BYTES as u32
            {
                let mut buf = vec![0u8; size as usize];
                let mut size2 = size;
                if RegQueryValueExW(
                    key,
                    val.as_ptr(),
                    std::ptr::null(),
                    &mut ty,
                    buf.as_mut_ptr(),
                    &mut size2,
                ) == ERROR_SUCCESS
                {
                    out = lf_from_bytes(&buf[..size2 as usize]);
                }
            }
            RegCloseKey(key);
            out
        }
    }

    fn read_z(
        ctx: &windows::core::Result<windows::Win32::Graphics::DirectWrite::IDWriteLocalizedStrings>,
        idx: u32,
        locale: bool,
    ) -> Option<String> {
        let s = ctx.as_ref().ok()?;
        unsafe {
            if locale {
                let len = s.GetLocaleNameLength(idx).ok()? as usize;
                let mut buf = vec![0u16; len + 1];
                s.GetLocaleName(idx, &mut buf).ok()?;
                Some(wide_trim(&buf))
            } else {
                let len = s.GetStringLength(idx).ok()? as usize;
                let mut buf = vec![0u16; len + 1];
                s.GetString(idx, &mut buf).ok()?;
                Some(wide_trim(&buf))
            }
        }
    }

    fn family_names(
        family: &windows::Win32::Graphics::DirectWrite::IDWriteFontFamily,
    ) -> (String, String) {
        let names = unsafe { family.GetFamilyNames() };
        let mut en = String::new();
        let mut localized = String::new();
        let count = unsafe { names.as_ref().map(|n| n.GetCount()).unwrap_or(0) };
        for i in 0..count {
            let loc = read_z(&names, i, true).unwrap_or_default();
            let val = read_z(&names, i, false).unwrap_or_default();
            if val.is_empty() {
                continue;
            }
            if loc.eq_ignore_ascii_case("en-us") && en.is_empty() {
                en = val.clone();
            }
            if localized.is_empty() && !loc.eq_ignore_ascii_case("en-us") {
                localized = val.clone();
            }
        }
        if localized.is_empty() {
            localized = en.clone();
        }
        if en.is_empty() {
            en = read_z(&names, 0, false).unwrap_or_default();
        }
        (en, localized)
    }

    fn family_weights(
        family: &windows::Win32::Graphics::DirectWrite::IDWriteFontFamily,
    ) -> Vec<u16> {
        let mut out = Vec::new();
        let fc = unsafe { family.GetFontCount() };
        for j in 0..fc {
            if let Ok(font) = unsafe { family.GetFont(j) } {
                let w = unsafe { font.GetWeight().0 };
                if (100..=900).contains(&w) {
                    out.push(w as u16);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    fn info_string(font: &IDWriteFont, id: DWRITE_INFORMATIONAL_STRING_ID) -> Option<String> {
        unsafe {
            let mut strings: Option<IDWriteLocalizedStrings> = None;
            let mut exists = BOOL(0);
            font.GetInformationalStrings(id, &mut strings, &mut exists)
                .ok()?;
            if !exists.as_bool() {
                return None;
            }
            let s = strings?;
            for i in 0..s.GetCount() {
                let v = read_z(&Ok(s.clone()), i, false).unwrap_or_default();
                if !v.is_empty() {
                    return Some(v);
                }
            }
            None
        }
    }

    fn strip_weight_suffix(face: &str) -> String {
        let lower = face.trim().to_ascii_lowercase();
        for suf in [
            " semibold",
            " semi bold",
            " bold",
            " regular",
            " normal",
            " medium",
            " light",
            " demibold",
            " extrabold",
            " extralight",
            " black",
            " heavy",
            " thin",
        ] {
            if lower.ends_with(suf) {
                return face.trim()[..face.trim().len() - suf.len()]
                    .trim()
                    .to_string();
            }
        }
        face.trim().to_string()
    }

    fn eq_ci(a: &str, b: &str) -> bool {
        a.trim().eq_ignore_ascii_case(b.trim())
    }

    fn result(
        raw_face: &str,
        raw_weight: u16,
        en: String,
        loc: String,
        weight: i32,
        available: &[u16],
        method: &'static str,
        source: &'static str,
    ) -> SystemFontResolution {
        let direct_raw = valid_weight(weight)
            .or(valid_weight(raw_weight as i32))
            .unwrap_or(400);
        // Probe the LOGFONT weight when it is non-multiple (603 -> 600), and
        // also probe a non-multiple DirectWrite result (variable face).
        let probe_raw = if (100..=900).contains(&raw_weight) && !raw_weight.is_multiple_of(100) {
            raw_weight
        } else {
            direct_raw
        };
        let (final_w, ladder_probe) = weight_ladder_probe(probe_raw, available);
        let family = preferred_family_name(&en, &loc);
        SystemFontResolution {
            enabled: true,
            config_follow_system_font: true,
            raw_logfont_face: raw_face.to_string(),
            raw_lf_weight: raw_weight as u32,
            matched_en_us: en,
            matched_localized: loc,
            resolved_family: family,
            resolved_weight_raw: direct_raw,
            resolved_weight: final_w,
            ladder_probe,
            resolve_method: method,
            fallback_used: false,
            reason: "ok",
            font_source: source,
            render_mode: "CLEARTYPE_TO_GRAYSCALE",
        }
    }

    fn fallback_info_or_scan(
        factory: &IDWriteFactory,
        raw_face: &str,
        raw_weight: u16,
        source: &'static str,
    ) -> SystemFontResolution {
        let mut collection: Option<IDWriteFontCollection> = None;
        if unsafe { factory.GetSystemFontCollection(&mut collection, false) }.is_err() {
            return SystemFontResolution::failed(true, raw_face, raw_weight, source, "api_failed");
        }
        let Some(col) = collection else {
            return SystemFontResolution::failed(true, raw_face, raw_weight, source, "api_failed");
        };
        let count = unsafe { col.GetFontFamilyCount() };
        let base = strip_weight_suffix(raw_face);
        // 1) informational string comparison (FULL_NAME or WIN32 family + subfamily).
        for i in 0..count {
            let Ok(family) = (unsafe { col.GetFontFamily(i) }) else {
                continue;
            };
            let (en, loc) = family_names(&family);
            let fc = unsafe { family.GetFontCount() };
            for j in 0..fc {
                let Ok(font) = (unsafe { family.GetFont(j) }) else {
                    continue;
                };
                let full = info_string(&font, DWRITE_INFORMATIONAL_STRING_FULL_NAME);
                let win_family = info_string(&font, DWRITE_INFORMATIONAL_STRING_WIN32_FAMILY_NAMES);
                let win_sub = info_string(&font, DWRITE_INFORMATIONAL_STRING_WIN32_SUBFAMILY_NAMES);
                let combined = match (win_family, win_sub) {
                    (Some(a), Some(b)) if !b.is_empty() => format!("{a} {b}"),
                    (Some(a), _) => a,
                    _ => String::new(),
                };
                let hit = full.as_deref().map(|v| eq_ci(v, raw_face)).unwrap_or(false)
                    || (!combined.is_empty() && eq_ci(&combined, raw_face));
                if hit {
                    let w = unsafe { font.GetWeight().0 };
                    let weights = family_weights(&family);
                    return result(
                        raw_face,
                        raw_weight,
                        en,
                        loc,
                        w,
                        &weights,
                        "info_string",
                        source,
                    );
                }
            }
        }
        // 2) stripped-family scan, pick matching/closest weight.
        for i in 0..count {
            let Ok(family) = (unsafe { col.GetFontFamily(i) }) else {
                continue;
            };
            let (en, loc) = family_names(&family);
            if !eq_ci(&en, &base) && !eq_ci(&loc, &base) {
                continue;
            }
            let fc = unsafe { family.GetFontCount() };
            let mut best: Option<(i32, i32)> = None;
            for j in 0..fc {
                let Ok(font) = (unsafe { family.GetFont(j) }) else {
                    continue;
                };
                let w = unsafe { font.GetWeight().0 };
                let dist = (w - raw_weight as i32).abs();
                if best.map(|(_, bd)| dist < bd).unwrap_or(true) {
                    best = Some((w, dist));
                }
            }
            if let Some((w, _)) = best {
                let weights = family_weights(&family);
                return result(
                    raw_face,
                    raw_weight,
                    en,
                    loc,
                    w,
                    &weights,
                    "family_scan",
                    source,
                );
            }
        }
        SystemFontResolution::failed(true, raw_face, raw_weight, source, "not_found")
    }

    pub(super) fn resolve_enabled() -> SystemFontResolution {
        let (lf, source) = match read_spi() {
            Some(lf) => (lf, "spi"),
            None => match read_registry() {
                Some(lf) => (lf, "registry"),
                None => return SystemFontResolution::failed(true, "", 0, "none", "api_failed"),
            },
        };
        let raw_face = lf_face(&lf);
        let raw_weight = valid_weight(lf.lfWeight).unwrap_or(400);
        if raw_face.is_empty() {
            return SystemFontResolution::failed(true, &raw_face, raw_weight, source, "not_found");
        }
        let factory: IDWriteFactory =
            match unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) } {
                Ok(f) => f,
                Err(_) => {
                    return SystemFontResolution::failed(
                        true,
                        &raw_face,
                        raw_weight,
                        source,
                        "api_failed",
                    )
                }
            };
        // First priority: official GDI interop LOGFONTW -> IDWriteFont.
        let interop = unsafe { factory.GetGdiInterop() };
        if let Ok(gdi) = interop {
            if let Ok(font) = unsafe { gdi.CreateFontFromLOGFONT(&lf) } {
                if let Ok(family) = unsafe { font.GetFontFamily() } {
                    let (en, loc) = family_names(&family);
                    let weight = unsafe { font.GetWeight().0 };
                    if !en.is_empty() || !loc.is_empty() {
                        let weights = family_weights(&family);
                        return result(
                            &raw_face,
                            raw_weight,
                            en,
                            loc,
                            weight,
                            &weights,
                            "gdi_interop",
                            source,
                        );
                    }
                }
            }
        }
        // gdi_interop failed: info_string then family_scan.
        fallback_info_or_scan(&factory, &raw_face, raw_weight, source)
    }

    /// Test hook: resolve a synthetic LOGFONTW through the same DirectWrite path.
    #[cfg(test)]
    pub fn resolve_logfont_for_test(face: &str, weight: u16) -> SystemFontResolution {
        let mut units = [0u16; 32];
        for (i, c) in face.encode_utf16().take(31).enumerate() {
            units[i] = c;
        }
        let lf = LOGFONTW {
            lfHeight: -12,
            lfWeight: weight as i32,
            lfCharSet: windows::Win32::Graphics::Gdi::FONT_CHARSET(134u8),
            lfFaceName: units,
            ..Default::default()
        };
        let raw_face = lf_face(&lf);
        let raw_weight = valid_weight(lf.lfWeight).unwrap_or(400);
        let factory: IDWriteFactory =
            match unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) } {
                Ok(f) => f,
                Err(_) => {
                    return SystemFontResolution::failed(
                        true,
                        &raw_face,
                        raw_weight,
                        "test",
                        "api_failed",
                    )
                }
            };
        if let Ok(gdi) = unsafe { factory.GetGdiInterop() } {
            if let Ok(font) = unsafe { gdi.CreateFontFromLOGFONT(&lf) } {
                if let Ok(family) = unsafe { font.GetFontFamily() } {
                    let (en, loc) = family_names(&family);
                    let w = unsafe { font.GetWeight().0 };
                    if !en.is_empty() || !loc.is_empty() {
                        let weights = family_weights(&family);
                        return result(
                            &raw_face,
                            raw_weight,
                            en,
                            loc,
                            w,
                            &weights,
                            "gdi_interop",
                            "test",
                        );
                    }
                }
            }
        }
        fallback_info_or_scan(&factory, &raw_face, raw_weight, "test")
    }
}

/// Minimum inner height needed by a text control at a given font size and
/// relative line-height multiplier plus top/bottom padding. Used by tests and
/// the R17 safety audit to keep fixed-height controls from clipping tall CJK
/// faces (KaiTi / HarmonyOS Sans / Microsoft YaHei).
pub fn min_safe_control_height(font_size: f32, line_height_ratio: f32, v_pad: f32) -> f32 {
    (font_size.max(0.0) * line_height_ratio.max(1.0) + 2.0 * v_pad.max(0.0)).ceil()
}

pub fn set_weight_floor(floor: u16) {
    WEIGHT_FLOOR.store(floor.clamp(400, 900), Ordering::Relaxed);
}

pub fn current_weight_floor() -> u16 {
    WEIGHT_FLOOR.load(Ordering::Relaxed)
}

/// max(original, floor) — call for every ordinary UI text/button/input weight token.
pub fn floor_weight(w: FontWeight) -> FontWeight {
    let floor = current_weight_floor() as f32;
    // Role-aware protection: only Semibold/Bold/heading tokens (>=600) are
    // floored; regular 400 / medium 500 body and secondary copy remain light.
    if w.0 >= 600.0 && w.0 < floor {
        FontWeight(floor)
    } else {
        w
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontRole {
    Ui,
    Icon,
    Mono,
}

/// Family selection rule: only ordinary UI text follows the resolved family;
/// explicit icon and monospace families are never overridden.
pub fn family_for_role(default_family: &str, resolved: Option<&str>, role: FontRole) -> String {
    match (role, resolved) {
        (FontRole::Ui, Some(f)) if !f.is_empty() => f.to_string(),
        _ => default_family.to_string(),
    }
}

#[derive(Clone, Debug)]
pub struct RuntimeFontConfig {
    pub family: Option<String>,
    pub weight_floor: u16,
}
impl Global for RuntimeFontConfig {}

pub fn set_runtime_font(cx: &mut App, family: Option<&str>, weight_floor: u16) {
    set_weight_floor(weight_floor);
    cx.set_global(RuntimeFontConfig {
        family: family.map(str::to_string),
        weight_floor: weight_floor.max(400),
    });
}

pub fn runtime_font_weight(cx: &App) -> u16 {
    cx.try_global::<RuntimeFontConfig>()
        .map(|c| c.weight_floor)
        .unwrap_or(400)
}

/// Official GPUI Root plugin: only refines when following is enabled+resolved.
/// When disabled/failed, returns no refinement so original default font is untouched.
pub struct UiFontRootPlugin;

impl Render for UiFontRootPlugin {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl RootPlugin for UiFontRootPlugin {
    fn style(&self, surface: &mut Stateful<Div>, _window: &mut Window, cx: &mut App) {
        use gpui_kit::Refineable as _;
        let Some(cfg) = cx.try_global::<RuntimeFontConfig>().cloned() else {
            return;
        };
        let Some(family) = cfg.family.clone() else {
            return;
        };
        // P9-R19: only inject the system family at the root. Never force the
        // Semibold floor globally: body/secondary text keeps its explicit
        // 400/500 role weights; headings opt in through `floor_weight`.
        let _ = cfg.weight_floor;
        surface
            .style()
            .refine(&StyleRefinement::default().font_family(family));
    }
}

pub fn install_root_plugin(cx: &mut App) {
    gpui_kit::base::Root::register_plugin::<UiFontRootPlugin>(cx, |_, _| UiFontRootPlugin);
}

/// Read-only summary shown in Settings. Does not trigger parsing.
pub fn status_summary(res: &SystemFontResolution) -> String {
    if !cfg!(windows) {
        return "当前平台不适用".into();
    }
    match res.injected_family() {
        Some(f) => format!(
            "当前系统字体：{}（字重 {}，raw {}，阶梯 {}，{}，来源 {}，渲染 {}）{}",
            f,
            res.resolved_weight,
            res.resolved_weight_raw,
            res.ladder_probe,
            res.resolve_method,
            res.font_source,
            res.render_mode,
            if res.raw_logfont_face.is_empty() {
                String::new()
            } else {
                format!(
                    "；原始 LOGFONT：{} {}",
                    res.raw_logfont_face, res.raw_lf_weight
                )
            }
        ),
        None => {
            if res.config_follow_system_font {
                "未解析到可用系统字体，已保持应用默认字体".into()
            } else {
                "未开启：保持应用默认字体与字重".into()
            }
        }
    }
}

#[cfg(test)]
mod tests_p9r12 {
    use super::*;

    fn logfont_bytes(face: &str, weight: i32) -> Vec<u8> {
        let mut b = vec![0u8; LOGFONTW_BYTES];
        b[0..4].copy_from_slice(&(-12i32).to_le_bytes());
        b[16..20].copy_from_slice(&weight.to_le_bytes());
        b[23] = 134;
        for (i, u) in face.encode_utf16().take(31).enumerate() {
            let o = 28 + i * 2;
            b[o..o + 2].copy_from_slice(&u.to_le_bytes());
        }
        b
    }

    #[test]
    fn parses_full_logfont_bytes_and_invalid_weight() {
        let p = parse_logfont_bytes(&logfont_bytes("Microsoft YaHei UI Semibold", 600)).unwrap();
        assert_eq!(p.face, "Microsoft YaHei UI Semibold");
        assert_eq!(p.weight, 600);
        let p0 = parse_logfont_bytes(&logfont_bytes("X", 0)).unwrap();
        assert_eq!(p0.weight, 400);
        let p603 = parse_logfont_bytes(&logfont_bytes("Microsoft YaHei UI", 603)).unwrap();
        assert_eq!(p603.weight, 603);
        assert!(parse_logfont_bytes(&[0u8; 10]).is_none());
    }

    #[test]
    fn weight_floor_math_and_disabled_identity() {
        let mut r = SystemFontResolution::disabled(false, "disabled");
        assert_eq!(r.weight_floor(), 400);
        assert!(r.injected_family().is_none());
        r.enabled = true;
        r.config_follow_system_font = true;
        r.resolved_family = "Microsoft YaHei UI".into();
        r.resolved_weight = 600;
        r.resolved_weight_raw = 603;
        r.ladder_probe = "603->600".into();
        r.fallback_used = false;
        assert_eq!(r.weight_floor(), 600);
        assert_eq!(floor_math(400, r.weight_floor()), 600);
        assert_eq!(floor_math(700, r.weight_floor()), 700);
        r.resolved_weight = 400;
        assert_eq!(r.weight_floor(), 400);
        r.fallback_used = true;
        r.resolved_weight = 700;
        assert_eq!(r.weight_floor(), 400);
    }

    fn floor_math(orig: u16, floor: u16) -> u16 {
        orig.max(floor)
    }

    #[test]
    fn ui_family_override_never_touches_icon_or_mono() {
        let resolved = Some("Microsoft YaHei UI");
        assert_eq!(
            family_for_role(".SystemUIFont", resolved, FontRole::Ui),
            "Microsoft YaHei UI"
        );
        let icon = "Material Symbols Rounded";
        let mono = "Consolas";
        assert_eq!(family_for_role(icon, resolved, FontRole::Icon), icon);
        assert_eq!(family_for_role(mono, resolved, FontRole::Mono), mono);
        assert_eq!(
            family_for_role(".SystemUIFont", None, FontRole::Ui),
            ".SystemUIFont"
        );
    }

    #[test]
    fn log_line_has_all_required_fields_and_no_path() {
        let mut r = SystemFontResolution::disabled(false, "disabled");
        r.raw_logfont_face = "Microsoft YaHei UI Semibold".into();
        r.raw_lf_weight = 600;
        r.matched_en_us = "Microsoft YaHei UI".into();
        r.matched_localized = "Microsoft YaHei UI".into();
        r.resolved_family = "Microsoft YaHei UI".into();
        r.resolved_weight_raw = 603;
        r.resolved_weight = 600;
        r.ladder_probe = "603->600".into();
        r.render_mode = "CLEARTYPE_TO_GRAYSCALE";
        r.enabled = true;
        r.config_follow_system_font = true;
        r.resolve_method = "gdi_interop";
        r.reason = "ok";
        r.font_source = "spi";
        let line = r.log_line("2026-12-26T00:00:00Z");
        for key in [
            "[SystemFont] time=\"",
            "enabled=true",
            "config_follow_system_font=true",
            "config_json_value=\"follow_system_font=true\"",
            "raw_logfont_face=\"Microsoft YaHei UI Semibold\"",
            "raw_lf_weight=600",
            "matched_en_us=\"Microsoft YaHei UI\"",
            "matched_localized=\"Microsoft YaHei UI\"",
            "resolved_family=\"Microsoft YaHei UI\"",
            "resolved_weight=600",
            "resolved_weight_raw=603",
            "raw_lf_weight=600",
            "ladder_probe=\"603->600\"",
            "render_mode=\"CLEARTYPE_TO_GRAYSCALE\"",
            "resolve_method=\"gdi_interop\"",
            "fallback_used=false",
            "reason=\"ok\"",
            "font_source=\"spi\"",
        ] {
            assert!(line.contains(key), "missing {key} in {line}");
        }
        assert!(!line.contains("C:\\Users"));
        assert!(iso8601_now().ends_with('Z') && iso8601_now().len() == 20);
    }

    #[test]
    fn non_windows_resolution_is_disabled_and_never_reads() {
        let r = resolve_for_config(true);
        #[cfg(not(windows))]
        {
            assert!(!r.enabled);
            assert_eq!(r.reason, "non_windows");
            assert_eq!(r.weight_floor(), 400);
            assert!(r.injected_family().is_none());
        }
        #[cfg(windows)]
        {
            let _ = r;
        }
    }

    #[cfg(windows)]
    #[test]
    fn directwrite_gdi_interop_handles_weighted_faces_and_missing_font() {
        // Real DirectWrite GDI interop cases requested by the font spec.
        let mut gdi_hit = None;
        for face in ["Microsoft YaHei UI Semibold", "Segoe UI Semibold"] {
            let r = windows_impl::resolve_logfont_for_test(face, 600);
            if r.resolve_method == "gdi_interop" {
                assert!(!r.resolved_family.is_empty());
                assert!(
                    r.resolved_weight >= 600,
                    "face={face} weight={}",
                    r.resolved_weight
                );
                gdi_hit = Some(r);
                break;
            }
        }
        assert!(
            gdi_hit.is_some(),
            "no real GDI interop Semibold match on runner"
        );
        // Non-multiple LOGFONT weight 603 is ladder-probed to 600 (or nearest face)
        // and that stepped result lifts the floor.
        let b = windows_impl::resolve_logfont_for_test("Segoe UI", 603);
        assert_eq!(b.resolve_method, "gdi_interop", "log={}", b.log_line("t"));
        assert_eq!(b.resolved_weight, 600, "log={}", b.log_line("t"));
        assert_eq!(b.ladder_probe, "603->600", "log={}", b.log_line("t"));
        assert_eq!(b.weight_floor(), 600);
        assert_eq!(b.render_mode, "CLEARTYPE_TO_GRAYSCALE");
        // 100-step requests stay on a 100-step weight; GDI interop may select
        // the nearest available face (runner Segoe UI maps 600 to Bold 700).
        let m600 = windows_impl::resolve_logfont_for_test("Segoe UI", 600);
        assert!(
            m600.resolved_weight == 600 || m600.resolved_weight == 700,
            "log={}",
            m600.log_line("t")
        );
        assert!(m600.resolved_weight_raw >= 600);
        assert!(m600.resolved_weight.is_multiple_of(100));
        let m700 = windows_impl::resolve_logfont_for_test("Segoe UI", 700);
        assert_eq!(m700.resolved_weight, 700, "log={}", m700.log_line("t"));
        // Nonexistent Chinese family must never panic; falls back gracefully.
        let d = windows_impl::resolve_logfont_for_test("鸿蒙黑体 SemiBold", 600);
        assert!(d.fallback_used || !d.resolved_family.is_empty());
        let e = windows_impl::resolve_logfont_for_test("", 0);
        assert!(e.fallback_used || e.resolved_weight == 400);
    }

    #[test]
    fn r17_weight_ladder_probe_covers_non_multiples_extremes_and_invalid() {
        assert_eq!(weight_ladder_probe(603, &[]).0, 600);
        assert_eq!(weight_ladder_probe(603, &[]).1, "603->600");
        assert_eq!(weight_ladder_probe(650, &[]).0, 600);
        assert_eq!(weight_ladder_probe(649, &[]).0, 600);
        assert_eq!(weight_ladder_probe(651, &[]).0, 700);
        assert_eq!(weight_ladder_probe(600, &[]).0, 600);
        assert_eq!(weight_ladder_probe(700, &[400, 700]).0, 700);
        assert_eq!(weight_ladder_probe(100, &[]).0, 100);
        assert_eq!(weight_ladder_probe(900, &[]).0, 900);
        assert_eq!(weight_ladder_probe(0, &[]).0, 400);
        assert_eq!(weight_ladder_probe(950, &[]).0, 400);
        assert!(weight_ladder_probe(0, &[]).1.contains("invalid"));
        // Available face weights win when the exact 100-step level is absent.
        assert_eq!(weight_ladder_probe(603, &[400, 600]).0, 600);
        assert_eq!(weight_ladder_probe(603, &[400, 650]).0, 700);
        assert!(weight_ladder_probe(603, &[400, 650]).0.is_multiple_of(100));
        assert_eq!(weight_ladder_probe(603, &[400, 700]).0, 700);
    }

    #[test]
    fn r17_ui_font_coverage_unique_levels_after_floor() {
        assert_eq!(
            ui_font_coverage(400).weight_levels,
            vec![400, 500, 600, 700]
        );
        assert_eq!(
            ui_font_coverage(600).weight_levels,
            vec![400, 500, 600, 700]
        );
        assert_eq!(
            ui_font_coverage(500).weight_levels,
            vec![400, 500, 600, 700]
        );
        assert_eq!(ui_font_coverage(700).weight_levels, vec![400, 500, 700]);
        assert_eq!(ui_font_coverage(900).weight_levels, vec![400, 500, 900]);
        let line = coverage_log_line("2026-12-28T00:00:00Z", 600);
        assert!(line.contains("[UiFontCoverage]"));
        assert!(line.contains("weight_levels=400,500,600,700"));
        assert!(line.contains("unique_levels=0"));
        assert!(line.contains("icon_excluded=true"));
        assert!(line.contains("mono_excluded=true"));
        assert!(!line.contains("C:\\Users"));
        let gray = coverage_log_line_gray(
            "2026-12-28T00:00:00Z",
            600,
            true,
            &[12, 20, 200, 20, 255],
            4096,
            12,
        );
        assert!(
            gray.contains("unique_levels=4 "),
            "unique_levels must be the distinct count: {gray}"
        );
        assert!(gray.contains("gray_level_samples=\"12,20,200,255\""));
        assert!(gray.contains("rasterizer=\"cleartype_3x1_srgb_linear_avg\""));
        assert!(gray.contains("sample_pixels=4096 sample_glyphs=12"));
        let off = coverage_log_line_pending("2026-12-28T00:00:00Z", 400);
        assert!(off.contains("unique_levels=0 "));
        assert!(off.contains("rasterizer=\"default_clear_type\""));
    }

    #[test]
    fn r17_en_us_priority_and_localized_fallback() {
        assert_eq!(
            preferred_family_name("Microsoft YaHei UI", "微软雅黑 UI"),
            "Microsoft YaHei UI"
        );
        assert_eq!(preferred_family_name("", "微软雅黑 UI"), "微软雅黑 UI");
        assert_eq!(preferred_family_name("  ", "鸿蒙黑体"), "鸿蒙黑体");
    }

    #[test]
    fn r17_disabled_and_failed_defaults_include_new_fields() {
        let d = SystemFontResolution::disabled(false, "disabled");
        assert_eq!(d.resolved_weight_raw, 400);
        assert_eq!(d.resolved_weight, 400);
        assert_eq!(d.ladder_probe, "none");
        assert_eq!(d.render_mode, "platform_default");
        let f = SystemFontResolution::failed(true, "X", 603, "spi", "not_found");
        assert!(!f.enabled);
        assert_eq!(f.raw_lf_weight, 603);
        assert_eq!(f.render_mode, "platform_default");
        let line = d.log_line("t");
        assert!(line.contains("render_mode=\"platform_default\""));
    }

    #[test]
    fn r17_font_safe_height_contract() {
        let controls = [
            ("search-input", 13.0, 1.5, 4.0, 40.0),
            ("account-pill", 13.0, 1.45, 4.0, 32.0),
            ("pill-button", 12.5, 1.45, 4.0, 36.0),
            ("segmented", 12.5, 1.45, 4.0, 34.0),
            ("menu-row", 13.0, 1.45, 6.0, 46.0),
            ("proxy-input", 13.0, 1.45, 4.0, 38.0),
        ];
        for (name, fs, lh, pad, design_h) in controls {
            let need = min_safe_control_height(fs, lh, pad);
            assert!(
                need <= design_h,
                "{name} needs {need}px but control is {design_h}px"
            );
        }
        // Two-line card/list rows: 13px@1.45 + 11.5px@1.4 + gap 2 + pad 8.
        let two_line = min_safe_control_height(13.0, 1.45, 0.0)
            + min_safe_control_height(11.5, 1.4, 0.0)
            + 2.0
            + 8.0;
        assert!(two_line <= 52.0, "two-line row needs {two_line}px");
        // Tall fallback faces still fit inside the key fixed controls.
        assert!(min_safe_control_height(13.0, 1.8, 4.0) <= 34.0);
        assert!(min_safe_control_height(12.5, 1.8, 4.0) <= 36.0);
        println!("R17_SAFETY_ASSERT controls_ok=true");
    }

    #[test]
    fn r17_font_v2_contract() {
        let ladder = weight_ladder_probe(603, &[]);
        assert_eq!(ladder, (600, "603->600".to_string()));
        assert_eq!(weight_ladder_probe(700, &[]).0, 700);
        assert_eq!(weight_ladder_probe(0, &[]).0, 400);
        assert_eq!(
            ui_font_coverage(600).weight_levels,
            vec![400, 500, 600, 700]
        );
        assert_eq!(
            ui_font_coverage(400).weight_levels,
            vec![400, 500, 600, 700]
        );
        assert_eq!(
            preferred_family_name("Segoe UI", "Segoe UI 本地"),
            "Segoe UI"
        );
        assert_eq!(preferred_family_name("", "微软雅黑 UI"), "微软雅黑 UI");
        let dis = SystemFontResolution::disabled(false, "disabled");
        assert_eq!(dis.render_mode, "platform_default");
        assert_eq!(dis.ladder_probe, "none");
        let mut en = SystemFontResolution::disabled(false, "disabled");
        en.enabled = true;
        en.config_follow_system_font = true;
        en.resolved_family = "Segoe UI".into();
        en.resolved_weight_raw = 603;
        en.resolved_weight = 600;
        en.ladder_probe = "603->600".into();
        en.render_mode = "CLEARTYPE_TO_GRAYSCALE";
        en.fallback_used = false;
        en.reason = "ok";
        en.resolve_method = "gdi_interop";
        en.font_source = "spi";
        let line = en.log_line("2026-12-28T00:00:00Z");
        assert!(line.contains("resolved_weight=600"));
        assert!(line.contains("resolved_weight_raw=603"));
        assert!(line.contains("ladder_probe=\"603->600\""));
        assert!(line.contains("render_mode=\"CLEARTYPE_TO_GRAYSCALE\""));
        let cov = coverage_log_line("2026-12-28T00:00:00Z", en.weight_floor());
        assert!(cov.contains("weight_levels=400,500,600,700"));
        println!("R17_FONT_UNIT_ASSERT ladder_ok=true coverage_ok=true en_us_ok=true render_mode_ok=true");
    }

    #[test]
    fn r19_role_aware_weight_floor_preserves_gradient() {
        set_weight_floor(600);
        assert_eq!(floor_weight(FontWeight::NORMAL), FontWeight::NORMAL);
        assert_eq!(floor_weight(FontWeight::MEDIUM), FontWeight::MEDIUM);
        assert_eq!(floor_weight(FontWeight::SEMIBOLD), FontWeight::SEMIBOLD);
        assert_eq!(floor_weight(FontWeight::BOLD), FontWeight::BOLD);
        set_weight_floor(700);
        assert_eq!(floor_weight(FontWeight::NORMAL), FontWeight::NORMAL);
        assert_eq!(floor_weight(FontWeight::SEMIBOLD), FontWeight::BOLD);
        set_weight_floor(400);
        eprintln!("R19_WEIGHT_GRADIENT_ASSERT floor=600 body400=true medium500=true semibold600=true bold700=true floor700_semibold_to_bold=true ok=true");
    }
}
