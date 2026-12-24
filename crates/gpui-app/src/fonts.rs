//! Windows system UI font + DPI resolution (noMeiryoUI compatible), with pure
//! unit-testable resolver. Never logs personal paths or font file contents.

/// Choose the system UI font family from SPI_GETNONCLIENTMETRICS candidates and
/// HKCU FontSubstitutes, applying MS Shell Dlg aliases before falling back.
pub fn resolve_ui_font_family(
    candidates: &[String],
    substitutes: &[(String, String)],
    fallback: &str,
) -> String {
    let lookup = |name: &str| -> Option<String> {
        substitutes
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    for raw in candidates {
        let raw = raw.trim();
        if raw.is_empty() {
            continue;
        }
        let mut name = raw.to_string();
        // MS Shell Dlg / MS Shell Dlg 2 are aliases; resolve via FontSubstitutes.
        if raw.eq_ignore_ascii_case("MS Shell Dlg") || raw.eq_ignore_ascii_case("MS Shell Dlg 2") {
            match lookup(raw) {
                Some(v) => name = v,
                None => continue,
            }
        }
        // Resolve HKCU FontSubstitutes for any face name (noMeiryoUI writes
        // entries such as "Segoe UI" -> chosen system UI font as well as the
        // MS Shell Dlg aliases), then allow one chained hop.
        if let Some(v) = lookup(&name) {
            name = v;
            if let Some(v2) = lookup(&name) {
                name = v2;
            }
        }
        if !name.is_empty() && !name.eq_ignore_ascii_case("MS Shell Dlg 2") {
            return name;
        }
    }
    fallback.to_string()
}

/// Parse `REG_SZ` UTF-16 registry data into a string.
#[cfg(windows)]
fn wide_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

#[cfg(windows)]
pub fn read_system_ui_font() -> String {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS,
    };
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
    let subs = read_font_substitutes();
    if let Ok(env_font) = std::env::var("KORDWIN_UI_FONT_FAMILY") {
        if !env_font.trim().is_empty() {
            return env_font;
        }
    }
    resolve_ui_font_family(&candidates, &subs, "Microsoft YaHei UI")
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
                    out.push((name.to_string(), wide_to_string(&buf)));
                }
            }
        }
        RegCloseKey(key);
    }
    out
}

#[cfg(not(windows))]
pub fn read_system_ui_font() -> String {
    if let Ok(f) = std::env::var("KORDWIN_UI_FONT_FAMILY") {
        if !f.trim().is_empty() {
            return f;
        }
    }
    "Noto Sans CJK SC".into()
}

pub fn log_ui_font_and_dpi(family: &str, dpi_scale: f32) {
    let safe: String = family
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    log::info!("ui_font_family={} dpi_scale={:.2}", safe, dpi_scale);
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn shell_dlg_alias_is_substituted() {
        let subs = vec![
            ("MS Shell Dlg".into(), "Microsoft YaHei".into()),
            ("MS Shell Dlg 2".into(), "Microsoft YaHei".into()),
        ];
        let f = resolve_ui_font_family(&["MS Shell Dlg 2".into()], &subs, "Segoe UI");
        assert_eq!(f, "Microsoft YaHei");
    }

    #[test]
    fn empty_or_unresolved_falls_back() {
        assert_eq!(
            resolve_ui_font_family(
                &["".into(), "MS Shell Dlg 2".into()],
                &[],
                "Microsoft YaHei UI"
            ),
            "Microsoft YaHei UI"
        );
    }

    #[test]
    fn nomeiryo_style_direct_substitute_wins() {
        let subs = vec![("Segoe UI".into(), "Microsoft YaHei UI".into())];
        let f = resolve_ui_font_family(&["Segoe UI".into()], &subs, "Segoe UI");
        assert_eq!(f, "Microsoft YaHei UI");
    }
}
