//! Windows system UI font + DPI resolution (noMeiryoUI compatible), with pure
//! unit-testable resolver. Never logs personal paths or font file contents.

/// Resolved UI font family plus a redacted source tag for logs/tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiFontResolution {
    pub family: String,
    pub source: &'static str,
    /// Which registry/SPI candidate supplied the family (e.g. `MessageFont`, `SPI_GETNONCLIENTMETRICS`).
    pub source_key: String,
}

/// Parse the `lfFaceName` (32 UTF-16LE code units at offset 28) from a
/// Windows `LOGFONTW` REG_BINARY blob (expected 92 bytes). Returns `None` for
/// empty/placeholder/non-font values.
pub fn parse_logfont_face(bytes: &[u8]) -> Option<String> {
    const OFFSET: usize = 28;
    const UNITS: usize = 32;
    if bytes.len() < OFFSET + UNITS * 2 {
        return None;
    }
    let mut units = [0u16; UNITS];
    for (i, u) in units.iter_mut().enumerate() {
        let b = OFFSET + i * 2;
        *u = u16::from_le_bytes([bytes[b], bytes[b + 1]]);
    }
    let end = units.iter().position(|&c| c == 0).unwrap_or(UNITS);
    if end == 0 {
        return None;
    }
    // Reject ill-formed UTF-16 (lone surrogates) instead of showing replacement glyphs.
    let name = String::from_utf16(&units[..end]).ok()?.trim().to_string();
    if name.contains('\u{FFFD}') {
        return None;
    }
    if is_valid_font_family_name(&name) {
        Some(name)
    } else {
        None
    }
}

fn is_valid_font_family_name(name: &str) -> bool {
    let t = name.trim();
    if t.is_empty() || t.len() > 64 || t.starts_with('@') {
        return false;
    }
    if t.chars().any(|c| c.is_control()) {
        return false;
    }
    if t.eq_ignore_ascii_case("MS Shell Dlg") || t.eq_ignore_ascii_case("MS Shell Dlg 2") {
        return false;
    }
    // Must contain at least one letter (latin or CJK); rejects punctuation-only
    // registry placeholders such as "?", "---" or "\0garbage".
    t.chars().any(|c| c.is_alphabetic())
}

fn lookup_substitute(name: &str, substitutes: &[(String, String)]) -> Option<String> {
    substitutes
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.trim().to_string())
        .filter(|v| is_valid_font_family_name(v))
}

/// Resolve one candidate through HKCU FontSubstitutes (up to two hops).
/// Returns `(family, used_substitute)`.
fn resolve_candidate(name: &str, substitutes: &[(String, String)]) -> Option<(String, bool)> {
    let raw = name.trim();
    if raw.is_empty() {
        return None;
    }
    let mut current = raw.to_string();
    let mut used = false;
    let is_alias =
        raw.eq_ignore_ascii_case("MS Shell Dlg") || raw.eq_ignore_ascii_case("MS Shell Dlg 2");
    if is_alias {
        let next = lookup_substitute(raw, substitutes)?;
        current = next;
        used = true;
    }
    for _ in 0..2 {
        match lookup_substitute(&current, substitutes) {
            Some(next) if !next.eq_ignore_ascii_case(&current) => {
                current = next;
                used = true;
            }
            _ => break,
        }
    }
    if is_valid_font_family_name(&current) {
        Some((current, used))
    } else {
        None
    }
}

/// WindowMetrics candidate order used for priority and diagnostics.
pub const WINDOW_METRICS_KEYS: &[&str] = &[
    "MessageFont",
    "MenuFont",
    "CaptionFont",
    "SmCaptionFont",
    "StatusFont",
    "IconFont",
];

/// Resolution priority (P9-R5 hardened):
/// 1. WindowMetrics entries in key order (`MessageFont` → ... → `IconFont`),
///    preferring a non-default face; the default `Segoe UI` placeholder is
///    deferred so a later key or FontSubstitutes/SPI can win and it never drops
///    straight to fallback.
/// 2. HKCU FontSubstitutes direct keys (`MS Shell Dlg`, `MS Shell Dlg 2`, `Segoe UI`).
/// 3. `SPI_GETNONCLIENTMETRICS` candidates (`spi`, or `font_substitutes` if mapped).
/// 4. `fallback`.
pub fn resolve_ui_font_with_keys(
    window_metrics: &[(String, String)],
    substitutes: &[(String, String)],
    spi_candidates: &[String],
    fallback: &str,
) -> UiFontResolution {
    let mut default_candidate: Option<(String, String)> = None;
    let mut aliases: Vec<(String, String)> = Vec::new();
    for (key, raw) in window_metrics {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.eq_ignore_ascii_case("Segoe UI") {
            if default_candidate.is_none() {
                default_candidate = Some((key.clone(), trimmed.to_string()));
            }
            continue;
        }
        if let Some((family, used_sub)) = resolve_candidate(trimmed, substitutes) {
            return UiFontResolution {
                family,
                source: if used_sub {
                    "font_substitutes"
                } else {
                    "window_metrics"
                },
                source_key: key.clone(),
            };
        }
        aliases.push((key.clone(), trimmed.to_string()));
    }
    if let Some((key, raw)) = default_candidate {
        if let Some((family, used_sub)) = resolve_candidate(&raw, substitutes) {
            return UiFontResolution {
                family,
                source: if used_sub {
                    "font_substitutes"
                } else {
                    "window_metrics"
                },
                source_key: key,
            };
        }
    }
    for key in ["MS Shell Dlg", "MS Shell Dlg 2", "Segoe UI"] {
        if let Some(val) = lookup_substitute(key, substitutes) {
            if let Some((family, _)) = resolve_candidate(&val, substitutes) {
                return UiFontResolution {
                    family,
                    source: "font_substitutes",
                    source_key: key.to_string(),
                };
            }
        }
    }
    for (i, raw) in spi_candidates.iter().enumerate() {
        if let Some((family, used_sub)) = resolve_candidate(raw, substitutes) {
            return UiFontResolution {
                family,
                source: if used_sub { "font_substitutes" } else { "spi" },
                source_key: if i == 0 {
                    "SPI_GETNONCLIENTMETRICS.MessageFont".to_string()
                } else {
                    format!("SPI_GETNONCLIENTMETRICS[{i}]")
                },
            };
        }
    }
    let _ = aliases;
    UiFontResolution {
        family: fallback.to_string(),
        source: "fallback",
        source_key: "default".to_string(),
    }
}

/// Compatibility wrapper that pairs legacy face lists with WindowMetrics key order.
pub fn resolve_ui_font(
    window_metrics_faces: &[String],
    substitutes: &[(String, String)],
    spi_candidates: &[String],
    fallback: &str,
) -> UiFontResolution {
    let filtered: Vec<(String, String)> = window_metrics_faces
        .iter()
        .enumerate()
        .filter(|(_, f)| !f.trim().is_empty())
        .map(|(i, f)| {
            let key = WINDOW_METRICS_KEYS
                .get(i.min(WINDOW_METRICS_KEYS.len() - 1))
                .copied()
                .unwrap_or("MessageFont")
                .to_string();
            (key, f.trim().to_string())
        })
        .collect();
    resolve_ui_font_with_keys(&filtered, substitutes, spi_candidates, fallback)
}

/// Back-compat family-only resolver used by older unit tests.
pub fn resolve_ui_font_family(
    candidates: &[String],
    substitutes: &[(String, String)],
    fallback: &str,
) -> String {
    resolve_ui_font(&[], substitutes, candidates, fallback).family
}

/// Parse `REG_SZ` UTF-16 registry data into a string.
#[cfg(windows)]
fn wide_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

#[cfg(windows)]
pub fn read_system_ui_font_resolution() -> UiFontResolution {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS,
    };
    if let Ok(env_font) = std::env::var("KORDWIN_UI_FONT_FAMILY") {
        let f = env_font.trim();
        if !f.is_empty() {
            return UiFontResolution {
                family: f.to_string(),
                source: "env",
                source_key: "KORDWIN_UI_FONT_FAMILY".to_string(),
            };
        }
    }
    let wm = read_window_metrics_entries();
    let subs = read_font_substitutes();
    let mut candidates = Vec::new();
    unsafe {
        let mut ncm: NONCLIENTMETRICSW = std::mem::zeroed();
        ncm.cbSize = std::mem::size_of::<NONCLIENTMETRICSW>() as u32;
        if SystemParametersInfoW(
            SPI_GETNONCLIENTMETRICS,
            ncm.cbSize,
            &mut ncm as *mut _ as *mut core::ffi::c_void,
            0,
        ) != 0
        {
            let msg = wide_to_string(&ncm.lfMessageFont.lfFaceName);
            if !msg.is_empty() {
                candidates.push(msg);
            }
            let menu = wide_to_string(&ncm.lfMenuFont.lfFaceName);
            if !menu.is_empty() {
                candidates.push(menu);
            }
        }
    }
    resolve_ui_font_with_keys(&wm, &subs, &candidates, "Microsoft YaHei UI")
}

#[cfg(not(windows))]
pub fn read_system_ui_font_resolution() -> UiFontResolution {
    if let Ok(f) = std::env::var("KORDWIN_UI_FONT_FAMILY") {
        let f = f.trim();
        if !f.is_empty() {
            return UiFontResolution {
                family: f.to_string(),
                source: "env",
                source_key: "KORDWIN_UI_FONT_FAMILY".to_string(),
            };
        }
    }
    UiFontResolution {
        family: "Noto Sans CJK SC".into(),
        source: "fallback",
        source_key: "default".into(),
    }
}

pub fn read_system_ui_font() -> String {
    read_system_ui_font_resolution().family
}

#[cfg(windows)]
fn read_window_metrics_parsed() -> Vec<(String, Option<String>)> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_BINARY,
    };
    let path: Vec<u16> = "Control Panel\\Desktop\\WindowMetrics\0"
        .encode_utf16()
        .collect();
    let mut key: HKEY = std::ptr::null_mut();
    let mut out = Vec::new();
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_READ, &mut key) != ERROR_SUCCESS {
            return out;
        }
        for value_name in WINDOW_METRICS_KEYS {
            let wname: Vec<u16> = value_name
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let mut ty = 0u32;
            let mut size = 0u32;
            let mut parsed = None;
            if RegQueryValueExW(
                key,
                wname.as_ptr(),
                std::ptr::null(),
                &mut ty,
                std::ptr::null_mut(),
                &mut size,
            ) == ERROR_SUCCESS
                && ty == REG_BINARY
                && (92..=4096).contains(&size)
            {
                let mut buf = vec![0u8; size as usize];
                let mut size2 = size;
                if RegQueryValueExW(
                    key,
                    wname.as_ptr(),
                    std::ptr::null(),
                    &mut ty,
                    buf.as_mut_ptr(),
                    &mut size2,
                ) == ERROR_SUCCESS
                {
                    parsed = parse_logfont_face(&buf[..size2 as usize]);
                }
            }
            out.push(((*value_name).to_string(), parsed));
        }
        RegCloseKey(key);
    }
    out
}

#[cfg(windows)]
fn read_window_metrics_entries() -> Vec<(String, String)> {
    read_window_metrics_parsed()
        .into_iter()
        .filter_map(|(k, v)| v.map(|face| (k, face)))
        .collect()
}

#[cfg(windows)]
fn read_font_substitutes() -> Vec<(String, String)> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ,
    };
    let path: Vec<u16> = "Software\\Microsoft\\Windows NT\\CurrentVersion\\FontSubstitutes\0"
        .encode_utf16()
        .collect();
    let mut key: HKEY = std::ptr::null_mut();
    let mut out = Vec::new();
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_READ, &mut key) != ERROR_SUCCESS {
            return out;
        }
        for name in ["MS Shell Dlg", "MS Shell Dlg 2", "Segoe UI"] {
            let wname: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            let mut ty = 0u32;
            let mut size = 0u32;
            if RegQueryValueExW(
                key,
                wname.as_ptr(),
                std::ptr::null(),
                &mut ty,
                std::ptr::null_mut(),
                &mut size,
            ) == ERROR_SUCCESS
                && ty == REG_SZ
                && size > 0
            {
                let mut buf = vec![0u16; (size as usize).div_ceil(2)];
                let mut size2 = size;
                if RegQueryValueExW(
                    key,
                    wname.as_ptr(),
                    std::ptr::null(),
                    &mut ty,
                    buf.as_mut_ptr() as *mut u8,
                    &mut size2,
                ) == ERROR_SUCCESS
                {
                    let val = wide_to_string(&buf);
                    if !val.is_empty() {
                        out.push((name.to_string(), val));
                    }
                }
            }
        }
        RegCloseKey(key);
    }
    out
}

pub fn log_ui_font_and_dpi(res: &UiFontResolution, dpi_scale: f32) {
    let safe: String = res
        .family
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    log::info!(
        "ui_font_source={} ui_font_source_key={} ui_font_family={} dpi_scale={:.2}",
        res.source,
        safe_token(&res.source_key),
        safe,
        dpi_scale
    );
}

fn safe_token(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '[' | ']'))
        .take(64)
        .collect()
}

/// `--dump-ui-font` / self-check text. Contains only font families, source
/// keys and DPI/platform info — never user paths, accounts or proxy values.
pub fn dump_ui_font_report() -> String {
    let res = read_system_ui_font_resolution();
    let safe_family: String = res
        .family
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    let mut out = String::new();
    out.push_str(&format!(
        "ui_font_source={} ui_font_source_key={} ui_font_family={}\n",
        res.source,
        safe_token(&res.source_key),
        safe_family
    ));
    #[cfg(windows)]
    {
        for (key, face) in read_window_metrics_parsed() {
            let shown = face
                .unwrap_or_else(|| "(unparsed/empty)".to_string())
                .chars()
                .filter(|c| !c.is_control())
                .take(80)
                .collect::<String>();
            out.push_str(&format!("window_metrics.{key}={shown}\n"));
        }
    }
    #[cfg(not(windows))]
    {
        for key in WINDOW_METRICS_KEYS {
            out.push_str(&format!("window_metrics.{key}=(not-windows)\n"));
        }
    }
    out.push_str("dpi_scale=1.00\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn logfont_bytes(face: &str) -> Vec<u8> {
        let mut b = vec![0u8; 92];
        b[16..20].copy_from_slice(&400i32.to_le_bytes());
        let units: Vec<u16> = face.encode_utf16().take(31).collect();
        for (i, u) in units.iter().enumerate() {
            b[28 + i * 2..30 + i * 2].copy_from_slice(&u.to_le_bytes());
        }
        b
    }

    #[test]
    fn parses_english_and_chinese_logfont_face_names() {
        assert_eq!(
            parse_logfont_face(&logfont_bytes("Microsoft YaHei UI")),
            Some("Microsoft YaHei UI".into())
        );
        assert_eq!(
            parse_logfont_face(&logfont_bytes("Microsoft YaHei")),
            Some("Microsoft YaHei".into())
        );
        assert_eq!(
            parse_logfont_face(&logfont_bytes("SimSun")),
            Some("SimSun".into())
        );
        assert_eq!(
            parse_logfont_face(&logfont_bytes("微软雅黑 UI")),
            Some("微软雅黑 UI".into())
        );
    }

    #[test]
    fn rejects_empty_placeholder_and_short_blobs() {
        assert_eq!(parse_logfont_face(&[0u8; 92]), None);
        assert_eq!(parse_logfont_face(&logfont_bytes("   ")), None);
        assert_eq!(parse_logfont_face(&logfont_bytes("???")), None);
        assert_eq!(parse_logfont_face(&logfont_bytes("@SimSun")), None);
        assert_eq!(parse_logfont_face(&logfont_bytes("MS Shell Dlg 2")), None);
        assert_eq!(parse_logfont_face(&[0u8; 28]), None);
    }

    #[test]
    fn window_metrics_takes_priority_over_substitutes_and_spi() {
        let r = resolve_ui_font(
            &["Microsoft YaHei UI".into()],
            &[("Segoe UI".into(), "SimSun".into())],
            &["Segoe UI".into()],
            "Microsoft YaHei UI",
        );
        assert_eq!(r.family, "Microsoft YaHei UI");
        assert_eq!(r.source, "window_metrics");
    }

    #[test]
    fn substitute_chain_resolves_stale_window_metrics_without_substitute_value() {
        let subs = vec![("Segoe UI".into(), "Microsoft YaHei".into())];
        let r = resolve_ui_font(&["Segoe UI".into()], &subs, &[], "Fallback");
        assert_eq!(r.family, "Microsoft YaHei");
        assert_eq!(r.source, "font_substitutes");
    }

    #[test]
    fn font_substitutes_used_when_window_metrics_absent() {
        let subs = vec![
            ("MS Shell Dlg".into(), "Microsoft YaHei".into()),
            ("MS Shell Dlg 2".into(), "Microsoft YaHei".into()),
        ];
        let r = resolve_ui_font(&[], &subs, &["Segoe UI".into()], "Microsoft YaHei UI");
        assert_eq!(r.family, "Microsoft YaHei");
        assert_eq!(r.source, "font_substitutes");
    }

    #[test]
    fn shell_dlg_alias_substituted_in_spi_or_legacy_path() {
        let subs = vec![("MS Shell Dlg 2".into(), "Microsoft YaHei".into())];
        let f = resolve_ui_font_family(&["MS Shell Dlg 2".into()], &subs, "Segoe UI");
        assert_eq!(f, "Microsoft YaHei");
    }

    #[test]
    fn spi_and_fallback_sources_are_reported() {
        let r = resolve_ui_font(&[], &[], &["Segoe UI".into()], "Microsoft YaHei UI");
        assert_eq!(r.family, "Segoe UI");
        assert_eq!(r.source, "spi");
        let r = resolve_ui_font(
            &["".into(), "???".into()],
            &[],
            &["".into(), "MS Shell Dlg 2".into()],
            "Microsoft YaHei UI",
        );
        assert_eq!(r.family, "Microsoft YaHei UI");
        assert_eq!(r.source, "fallback");
    }

    #[test]
    fn custom_system_font_wins() {
        let f = resolve_ui_font_family(
            &["Microsoft YaHei UI".into(), "Segoe UI".into()],
            &[],
            "Segoe UI",
        );
        assert_eq!(f, "Microsoft YaHei UI");
    }

    #[test]
    fn rejects_invalid_utf16_and_ignores_trailing_after_nul() {
        let mut b = logfont_bytes("YaHei");
        // Unit 5 is the NUL terminator; the lone high surrogate after it is ignored.
        b[28 + 6 * 2] = 0x00;
        b[28 + 6 * 2 + 1] = 0xD8;
        assert_eq!(parse_logfont_face(&b), Some("YaHei".into()));
        let mut bad = vec![0u8; 92];
        bad[28..30].copy_from_slice(&0xD800u16.to_le_bytes());
        bad[30..32].copy_from_slice(&0x0041u16.to_le_bytes());
        assert_eq!(parse_logfont_face(&bad), None);
    }

    #[test]
    fn source_key_and_key_order_are_reported() {
        let entries = vec![
            ("MessageFont".into(), "MS Shell Dlg 2".into()),
            ("MenuFont".into(), "Microsoft YaHei UI".into()),
        ];
        let r = resolve_ui_font_with_keys(
            &entries,
            &[("MS Shell Dlg 2".into(), "SimSun".into())],
            &[],
            "Fallback",
        );
        assert_eq!(r.family, "SimSun");
        assert_eq!(r.source, "font_substitutes");
        assert_eq!(r.source_key, "MessageFont");
        let r = resolve_ui_font_with_keys(&entries, &[], &[], "Fallback");
        assert_eq!(r.family, "Microsoft YaHei UI");
        assert_eq!(r.source, "window_metrics");
        assert_eq!(r.source_key, "MenuFont");
    }

    #[test]
    fn default_sego_ui_in_window_metrics_defers_to_later_key_or_substitutes() {
        let entries = vec![
            ("MessageFont".into(), "Segoe UI".into()),
            ("MenuFont".into(), "Microsoft YaHei".into()),
        ];
        let r = resolve_ui_font_with_keys(&entries, &[], &[], "Fallback");
        assert_eq!(r.family, "Microsoft YaHei");
        assert_eq!(r.source, "window_metrics");
        assert_eq!(r.source_key, "MenuFont");
        let r = resolve_ui_font_with_keys(
            &[("MessageFont".into(), "Segoe UI".into())],
            &[("Segoe UI".into(), "SimSun".into())],
            &[],
            "Fallback",
        );
        assert_eq!(r.family, "SimSun");
        assert_eq!(r.source, "font_substitutes");
        assert_eq!(r.source_key, "MessageFont");
    }

    #[test]
    fn dump_report_lists_all_window_metrics_keys() {
        let d = dump_ui_font_report();
        for key in WINDOW_METRICS_KEYS {
            assert!(d.contains(&format!("window_metrics.{key}=")));
        }
        assert!(d.contains("ui_font_source="));
        assert!(d.contains("ui_font_family="));
    }

    #[test]
    fn nomeiryo_style_direct_substitute_wins() {
        let subs = vec![("Segoe UI".into(), "Microsoft YaHei UI".into())];
        let f = resolve_ui_font_family(&["Segoe UI".into()], &subs, "Segoe UI");
        assert_eq!(f, "Microsoft YaHei UI");
    }
}
