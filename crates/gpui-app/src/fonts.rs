//! Windows system UI font + DPI resolution (noMeiryoUI compatible) with pure
//! unit-testable resolver. Never logs personal paths or font file contents.
//!
//! P9-R7 V2: LOGFONTW lfWeight/lfItalic/lfCharSet are parsed, face names with
//! weight suffixes (`Microsoft YaHei UI Semibold`) are normalized to
//! `family=Microsoft YaHei UI, base_weight=600`, and the resolved weight is
//! applied at the official GPUI Root surface so every page, input, menu and
//! overlay really uses it.

use gpui_kit::base::RootPlugin;
use gpui_kit::component::Theme;
use gpui_kit::{
    div, App, Context, Div, FontWeight, Global, IntoElement, Render, Stateful, StyleRefinement,
    Styled as _, Window,
};

pub const FONT_PREF_MODE_KEY: &str = "ui_font.mode";
pub const FONT_PREF_FAMILY_KEY: &str = "ui_font.family";
pub const FONT_PREF_WEIGHT_KEY: &str = "ui_font.weight";
pub const FALLBACK_FAMILY: &str = "Microsoft YaHei UI";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontPref {
    /// `"system"` (follow noMeiryoUI/registry) or `"manual"`.
    pub mode: String,
    pub family: String,
    pub weight: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedFace {
    pub requested_face: String,
    pub family: String,
    pub weight: u16,
    pub italic: bool,
    pub charset: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontCandidate {
    pub key: String,
    pub scope: &'static str,
    pub face: String,
    pub lf_weight: u16,
    pub italic: bool,
    pub charset: u8,
}

impl FontCandidate {
    pub fn from_face(scope: &'static str, key: &str, face: &str) -> Self {
        Self {
            key: key.to_string(),
            scope,
            face: face.trim().to_string(),
            lf_weight: 0,
            italic: false,
            charset: 0,
        }
    }
}

/// Resolved UI font family plus weight/source tags for logs/tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiFontResolution {
    /// Original face name as requested (may include weight suffix).
    pub requested_face: String,
    /// Normalized base family (never a weight-suffixed nonexistent family).
    pub family: String,
    /// LOGFONTW / suffix derived base weight (100..900).
    pub base_weight: u16,
    pub italic: bool,
    pub charset: u8,
    /// redacted source tag for logs/tests.
    pub source: &'static str,
    /// Which registry/SPI candidate supplied the face (e.g. `MessageFont`, `SPI_GETNONCLIENTMETRICS`).
    pub source_key: String,
    pub manual: bool,
    /// Whether the family exists in the installed font list (true when no list is available).
    pub installed: bool,
    /// Family actually handed to GPUI/DirectWrite (may be fallback when missing).
    pub actual_family: String,
}

impl UiFontResolution {
    pub fn weight_label(&self) -> &'static str {
        weight_name(self.base_weight)
    }
    pub fn display_source(&self) -> String {
        if self.manual {
            "manual".to_string()
        } else {
            format!("{}:{}", self.source, safe_token(&self.source_key))
        }
    }
}

pub fn weight_name(weight: u16) -> &'static str {
    match weight {
        0..=149 => "thin",
        150..=249 => "extralight",
        250..=349 => "light",
        350..=449 => "regular",
        450..=549 => "medium",
        550..=649 => "semibold",
        650..=749 => "bold",
        750..=849 => "extrabold",
        _ => "black",
    }
}

pub fn weight_from_name(name: &str) -> Option<u16> {
    match name.trim().to_ascii_lowercase().as_str() {
        "thin" => Some(100),
        "extralight" | "extra light" | "ultralight" => Some(200),
        "light" => Some(300),
        "regular" | "normal" => Some(400),
        "medium" => Some(500),
        "semibold" | "semi bold" | "demibold" | "demi bold" => Some(600),
        "bold" => Some(700),
        "extrabold" | "extra bold" | "ultrabold" | "ultra bold" => Some(800),
        "black" | "heavy" => Some(900),
        _ => None,
    }
}

fn valid_weight(w: u16) -> Option<u16> {
    if (100..=900).contains(&w) && w.is_multiple_of(100) {
        Some(w)
    } else {
        None
    }
}

fn strip_suffix_ci<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    let lower = s.to_ascii_lowercase();
    let suf = suffix.to_ascii_lowercase();
    if lower.len() < suf.len() || !lower.ends_with(&suf) {
        return None;
    }
    let cut = s.len() - suf.len();
    let prefix = &s[..cut];
    if prefix.is_empty() {
        return None;
    }
    if !prefix.ends_with(|c: char| c.is_whitespace() || c == '-' || c == '_') {
        return None;
    }
    Some(prefix.trim_end_matches(|c: char| c.is_whitespace() || c == '-' || c == '_'))
}

/// Split a trailing weight/italic word from a face name, keeping genuine
/// families such as `Microsoft YaHei UI` or `Microsoft YaHei` untouched.
pub fn split_face_suffix(face: &str) -> (String, Option<u16>, bool) {
    let mut family = face.trim().to_string();
    let mut weight = None;
    let mut italic = false;
    if let Some(p) =
        strip_suffix_ci(&family, "italic").or_else(|| strip_suffix_ci(&family, "oblique"))
    {
        family = p.to_string();
        italic = true;
    }
    const SUFFIXES: &[(&str, u16)] = &[
        ("extra bold", 800),
        ("extrabold", 800),
        ("ultra bold", 800),
        ("ultrabold", 800),
        ("semi bold", 600),
        ("semibold", 600),
        ("demi bold", 600),
        ("demibold", 600),
        ("extra light", 200),
        ("extralight", 200),
        ("ultra light", 200),
        ("ultralight", 200),
        ("regular", 400),
        ("medium", 500),
        ("light", 300),
        ("bold", 700),
        ("black", 900),
        ("heavy", 900),
        ("thin", 100),
    ];
    for (suf, w) in SUFFIXES {
        if let Some(p) = strip_suffix_ci(&family, suf) {
            if !p.trim().is_empty() {
                family = p.to_string();
                weight = Some(*w);
                break;
            }
        }
    }
    (family.trim().to_string(), weight, italic)
}

/// Map common localized font names to the DirectWrite/GPUI family name.
pub fn canonical_family(family: &str) -> String {
    let t = family.trim();
    match t {
        "微软雅黑 UI" | "微软雅黑UI" => "Microsoft YaHei UI".into(),
        "微软雅黑" => "Microsoft YaHei".into(),
        "等线" => "DengXian".into(),
        "宋体" => "SimSun".into(),
        "新宋体" => "NSimSun".into(),
        "黑体" => "SimHei".into(),
        "楷体" => "KaiTi".into(),
        "仿宋" => "FangSong".into(),
        "霞鹜文楷" => "LXGW WenKai".into(),
        "霞鹜文楷屏显" => "LXGW WenKai Screen".into(),
        _ => t.to_string(),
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

/// Parse the full Windows `LOGFONTW` REG_BINARY blob (expected 92 bytes).
/// Offsets: lfWeight 16 (i32), lfItalic 20 (u8), lfCharSet 23 (u8),
/// lfFaceName 28 (32 UTF-16LE units).
pub fn parse_logfont_details(bytes: &[u8]) -> Option<ParsedFace> {
    const OFFSET: usize = 28;
    const UNITS: usize = 32;
    if bytes.len() < OFFSET + UNITS * 2 {
        return None;
    }
    let lf_weight =
        i32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]).clamp(0, 1000) as u16;
    let lf_italic = bytes[20] != 0;
    let charset = bytes[23];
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
    if name.contains('\u{FFFD}') || !is_valid_font_family_name(&name) {
        return None;
    }
    let (base, suffix_w, mut italic) = split_face_suffix(&name);
    italic |= lf_italic;
    let weight = match valid_weight(lf_weight) {
        Some(400) => suffix_w.unwrap_or(400),
        Some(w) => w,
        None => suffix_w.unwrap_or(400),
    };
    let family = canonical_family(&base);
    Some(ParsedFace {
        requested_face: name,
        family,
        weight,
        italic,
        charset,
    })
}

/// Parse the `lfFaceName` (32 UTF-16LE code units at offset 28) from a
/// Windows `LOGFONTW` REG_BINARY blob (expected 92 bytes). Returns `None` for
/// empty/placeholder/non-font values.
pub fn parse_logfont_face(bytes: &[u8]) -> Option<String> {
    parse_logfont_details(bytes).map(|p| p.requested_face)
}

fn substitute_lookup(name: &str, substitutes: &[(String, String)]) -> Option<String> {
    substitutes
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.trim().to_string())
        .filter(|v| is_valid_font_family_name(v))
}

fn resolve_family_with_substitutes(
    family: &str,
    substitutes: &[(String, String)],
) -> (String, bool) {
    let raw = family.trim();
    let mut current = canonical_family(raw);
    let mut used = false;
    let is_alias =
        raw.eq_ignore_ascii_case("MS Shell Dlg") || raw.eq_ignore_ascii_case("MS Shell Dlg 2");
    if is_alias {
        if let Some(next) = substitute_lookup(raw, substitutes) {
            let (f, _, _) = split_face_suffix(&next);
            current = canonical_family(&f);
            used = true;
        }
    }
    for _ in 0..2 {
        match substitute_lookup(&current, substitutes) {
            Some(next) => {
                let (f, _, _) = split_face_suffix(&next);
                let f = canonical_family(&f);
                if !f.eq_ignore_ascii_case(&current) {
                    current = f;
                    used = true;
                } else {
                    break;
                }
            }
            None => break,
        }
    }
    if is_valid_font_family_name(&current) {
        (current, used)
    } else {
        (canonical_family(family), false)
    }
}

fn is_shell_alias(name: &str) -> bool {
    name.eq_ignore_ascii_case("MS Shell Dlg") || name.eq_ignore_ascii_case("MS Shell Dlg 2")
}

fn candidate_parsed(c: &FontCandidate) -> Option<ParsedFace> {
    let raw = c.face.trim();
    if raw.is_empty() {
        return None;
    }
    let (base, suffix_w, italic_suf) = split_face_suffix(raw);
    if !is_valid_font_family_name(raw)
        && !(raw.eq_ignore_ascii_case("MS Shell Dlg") || raw.eq_ignore_ascii_case("MS Shell Dlg 2"))
    {
        return None;
    }
    if base.is_empty() || base.starts_with('@') {
        return None;
    }
    let weight = match valid_weight(c.lf_weight) {
        Some(400) => suffix_w.unwrap_or(400),
        Some(w) => w,
        None => suffix_w.unwrap_or(400),
    };
    Some(ParsedFace {
        requested_face: raw.to_string(),
        family: canonical_family(&base),
        weight,
        italic: c.italic || italic_suf,
        charset: c.charset,
    })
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

pub const FONT_SUBSTITUTE_KEYS: &[&str] = &[
    "MS Shell Dlg",
    "MS Shell Dlg 2",
    "Segoe UI",
    "Microsoft YaHei UI",
    "Microsoft YaHei",
    "Arial",
];

fn default_candidate_resolution(
    fallback: &str,
    source: &'static str,
    source_key: &str,
) -> UiFontResolution {
    UiFontResolution {
        requested_face: fallback.to_string(),
        family: fallback.to_string(),
        base_weight: 400,
        italic: false,
        charset: 0,
        source,
        source_key: source_key.to_string(),
        manual: false,
        installed: true,
        actual_family: fallback.to_string(),
    }
}

/// Full resolver with transparent priority:
/// manual setting > WindowMetrics (HKCU/HKLM; non-default first) >
/// FontSubstitutes (HKCU over HKLM) > SPI (NCM Message/Menu + IconTitle) >
/// fallback. Input candidates are assumed to already be in discovery order.
pub fn resolve_ui_font_full(
    window_metrics: &[FontCandidate],
    substitutes: &[(String, String)],
    spi_candidates: &[FontCandidate],
    manual: Option<(&str, u16)>,
    fallback: &str,
) -> UiFontResolution {
    if let Some((mf, mw)) = manual {
        let (base, suffix_w, italic) = split_face_suffix(mf);
        let family = canonical_family(if base.is_empty() { mf } else { &base });
        let weight = suffix_w.unwrap_or_else(|| valid_weight(mw).unwrap_or(400));
        return UiFontResolution {
            requested_face: mf.to_string(),
            family: family.clone(),
            base_weight: weight,
            italic,
            charset: 0,
            source: "manual",
            source_key: "settings.ui_font".into(),
            manual: true,
            installed: true,
            actual_family: family,
        };
    }
    let mut deferred_default: Option<(FontCandidate, ParsedFace)> = None;
    for c in window_metrics {
        let Some(p) = candidate_parsed(c) else {
            continue;
        };
        if is_shell_alias(&p.requested_face)
            && substitute_lookup(&p.requested_face, substitutes).is_none()
        {
            continue;
        }
        if p.requested_face.eq_ignore_ascii_case("Segoe UI") {
            if deferred_default.is_none() {
                deferred_default = Some((c.clone(), p));
            }
            continue;
        }
        let (family, used_sub) = resolve_family_with_substitutes(&p.family, substitutes);
        return UiFontResolution {
            requested_face: p.requested_face,
            family: family.clone(),
            base_weight: p.weight,
            italic: p.italic,
            charset: p.charset,
            source: if used_sub {
                "font_substitutes"
            } else {
                "window_metrics"
            },
            source_key: if c.scope.is_empty() {
                c.key.clone()
            } else {
                format!("{}:{}", c.scope, c.key)
            },
            manual: false,
            installed: true,
            actual_family: family,
        };
    }
    if let Some((c, p)) = deferred_default {
        let (family, used_sub) = resolve_family_with_substitutes(&p.family, substitutes);
        return UiFontResolution {
            requested_face: p.requested_face,
            family: family.clone(),
            base_weight: p.weight,
            italic: p.italic,
            charset: p.charset,
            source: if used_sub {
                "font_substitutes"
            } else {
                "window_metrics"
            },
            source_key: if c.scope.is_empty() {
                c.key.clone()
            } else {
                format!("{}:{}", c.scope, c.key)
            },
            manual: false,
            installed: true,
            actual_family: family,
        };
    }
    for key in FONT_SUBSTITUTE_KEYS {
        if let Some(val) = substitute_lookup(key, substitutes) {
            let (base, suffix_w, italic) = split_face_suffix(&val);
            let family = canonical_family(if base.is_empty() { &val } else { &base });
            if family.eq_ignore_ascii_case("Segoe UI") && key.eq_ignore_ascii_case("Segoe UI") {
                continue;
            }
            return UiFontResolution {
                requested_face: val,
                family: family.clone(),
                base_weight: suffix_w.unwrap_or(400),
                italic,
                charset: 0,
                source: "font_substitutes",
                source_key: (*key).to_string(),
                manual: false,
                installed: true,
                actual_family: family,
            };
        }
    }
    for c in spi_candidates {
        let Some(p) = candidate_parsed(c) else {
            continue;
        };
        if is_shell_alias(&p.requested_face)
            && substitute_lookup(&p.requested_face, substitutes).is_none()
        {
            continue;
        }
        let (family, used_sub) = resolve_family_with_substitutes(&p.family, substitutes);
        return UiFontResolution {
            requested_face: p.requested_face,
            family: family.clone(),
            base_weight: p.weight,
            italic: p.italic,
            charset: p.charset,
            source: if used_sub { "font_substitutes" } else { "spi" },
            source_key: c.key.clone(),
            manual: false,
            installed: true,
            actual_family: family,
        };
    }
    default_candidate_resolution(fallback, "fallback", "default")
}

/// Compatibility wrapper using raw WindowMetrics faces.
pub fn resolve_ui_font_with_keys(
    window_metrics: &[(String, String)],
    substitutes: &[(String, String)],
    spi_candidates: &[String],
    fallback: &str,
) -> UiFontResolution {
    let wm: Vec<FontCandidate> = window_metrics
        .iter()
        .map(|(k, f)| FontCandidate::from_face("", k, f))
        .collect();
    let spi: Vec<FontCandidate> = spi_candidates
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let key = if i == 0 {
                "SPI_GETNONCLIENTMETRICS.MessageFont"
            } else if i == 1 {
                "SPI_GETNONCLIENTMETRICS.MenuFont"
            } else {
                "SPI_GETICONTITLELOGFONT"
            };
            FontCandidate::from_face("", key, f)
        })
        .collect();
    resolve_ui_font_full(&wm, substitutes, &spi, None, fallback)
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

/// Pick the installed family matching (case-insensitive) or fallback.
pub fn finalize_installed(mut res: UiFontResolution, installed: &[String]) -> UiFontResolution {
    if installed.is_empty() {
        res.installed = true;
        res.actual_family = res.family.clone();
        return res;
    }
    if let Some(hit) = installed
        .iter()
        .find(|f| f.eq_ignore_ascii_case(&res.family))
    {
        res.installed = true;
        res.actual_family = hit.clone();
        return res;
    }
    // Try localized/alias normalized lookup.
    let canon = canonical_family(&res.family);
    if let Some(hit) = installed.iter().find(|f| f.eq_ignore_ascii_case(&canon)) {
        res.installed = true;
        res.actual_family = hit.clone();
        return res;
    }
    res.installed = false;
    for fb in [FALLBACK_FAMILY, "Microsoft YaHei", "Segoe UI", "Arial"] {
        if let Some(hit) = installed.iter().find(|f| f.eq_ignore_ascii_case(fb)) {
            res.actual_family = hit.clone();
            return res;
        }
    }
    res.actual_family = installed[0].clone();
    res
}

/// Runtime GPUI Root plugin: enforces the resolved family + base weight at the
/// official Root surface so app pages, overlays, inputs, menus and tooltips all
/// inherit it (including components that default to `.SystemUIFont`).
#[derive(Clone)]
pub struct RuntimeFontConfig {
    pub family: String,
    pub weight: u16,
}
impl Global for RuntimeFontConfig {}

pub fn set_runtime_font(cx: &mut App, family: &str, weight: u16) {
    cx.set_global(RuntimeFontConfig {
        family: family.to_string(),
        weight,
    });
}

pub fn runtime_font_weight(cx: &App) -> u16 {
    cx.try_global::<RuntimeFontConfig>()
        .map(|c| c.weight)
        .unwrap_or(400)
}

pub struct UiFontRootPlugin;

impl Render for UiFontRootPlugin {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl RootPlugin for UiFontRootPlugin {
    fn style(&self, surface: &mut Stateful<Div>, _window: &mut Window, cx: &mut App) {
        use gpui_kit::Refineable as _;
        let family = cx
            .try_global::<RuntimeFontConfig>()
            .map(|c| c.family.clone())
            .unwrap_or_else(|| Theme::global(cx).font_family.to_string());
        let weight = runtime_font_weight(cx);
        surface.style().refine(
            &StyleRefinement::default()
                .font_family(family)
                .font_weight(FontWeight(weight as f32)),
        );
    }
}

pub fn install_root_plugin(cx: &mut App) {
    gpui_kit::base::Root::register_plugin::<UiFontRootPlugin>(cx, |_, _| UiFontRootPlugin);
}

#[cfg(windows)]
fn wide_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

#[cfg(windows)]
fn read_window_metrics_candidates(
    root: windows_sys::Win32::System::Registry::HKEY,
    scope: &'static str,
) -> (Vec<FontCandidate>, Vec<(String, Option<String>)>) {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, KEY_READ, REG_BINARY,
    };
    let path: Vec<u16> = "Control Panel\\Desktop\\WindowMetrics\0"
        .encode_utf16()
        .collect();
    let mut key: HKEY = std::ptr::null_mut();
    let mut candidates = Vec::new();
    let mut dump = Vec::new();
    unsafe {
        if RegOpenKeyExW(root, path.as_ptr(), 0, KEY_READ, &mut key) != ERROR_SUCCESS {
            for k in WINDOW_METRICS_KEYS {
                dump.push(((*k).to_string(), None));
            }
            return (candidates, dump);
        }
        for value_name in WINDOW_METRICS_KEYS {
            let wname: Vec<u16> = value_name
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let mut ty = 0u32;
            let mut size = 0u32;
            let mut parsed_face = None;
            let mut parsed_full = None;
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
                    if let Some(p) = parse_logfont_details(&buf[..size2 as usize]) {
                        parsed_face = Some(p.requested_face.clone());
                        parsed_full = Some(p);
                    }
                }
            }
            if let Some(p) = parsed_full {
                candidates.push(FontCandidate {
                    key: (*value_name).to_string(),
                    scope,
                    face: p.requested_face,
                    lf_weight: p.weight,
                    italic: p.italic,
                    charset: p.charset,
                });
            }
            dump.push(((*value_name).to_string(), parsed_face));
        }
        RegCloseKey(key);
    }
    (candidates, dump)
}

#[cfg(windows)]
fn read_font_substitutes_scope(
    root: windows_sys::Win32::System::Registry::HKEY,
) -> Vec<(String, String)> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, KEY_READ, REG_SZ,
    };
    let path: Vec<u16> = "Software\\Microsoft\\Windows NT\\CurrentVersion\\FontSubstitutes\0"
        .encode_utf16()
        .collect();
    let mut key: HKEY = std::ptr::null_mut();
    let mut out = Vec::new();
    unsafe {
        if RegOpenKeyExW(root, path.as_ptr(), 0, KEY_READ, &mut key) != ERROR_SUCCESS {
            return out;
        }
        for name in FONT_SUBSTITUTE_KEYS {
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

#[cfg(windows)]
fn read_font_substitutes() -> Vec<(String, String)> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let mut out = read_font_substitutes_scope(HKEY_CURRENT_USER);
    for (k, v) in read_font_substitutes_scope(HKEY_LOCAL_MACHINE) {
        if !out.iter().any(|(ek, _)| ek.eq_ignore_ascii_case(&k)) {
            out.push((k, v));
        }
    }
    out
}

#[cfg(windows)]
fn read_spi_candidates() -> Vec<FontCandidate> {
    use windows_sys::Win32::Graphics::Gdi::LOGFONTW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, NONCLIENTMETRICSW, SPI_GETICONTITLELOGFONT, SPI_GETNONCLIENTMETRICS,
    };
    let mut out = Vec::new();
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
            for (key, lf) in [
                ("SPI_GETNONCLIENTMETRICS.MessageFont", &ncm.lfMessageFont),
                ("SPI_GETNONCLIENTMETRICS.MenuFont", &ncm.lfMenuFont),
            ] {
                let face = wide_to_string(&lf.lfFaceName);
                if !face.is_empty() {
                    out.push(FontCandidate {
                        key: key.to_string(),
                        scope: "",
                        face,
                        lf_weight: lf.lfWeight.clamp(0, 1000) as u16,
                        italic: lf.lfItalic != 0,
                        charset: lf.lfCharSet,
                    });
                }
            }
        }
        let mut lf: LOGFONTW = std::mem::zeroed();
        if SystemParametersInfoW(
            SPI_GETICONTITLELOGFONT,
            std::mem::size_of::<LOGFONTW>() as u32,
            &mut lf as *mut _ as *mut core::ffi::c_void,
            0,
        ) != 0
        {
            let face = wide_to_string(&lf.lfFaceName);
            if !face.is_empty() {
                out.push(FontCandidate {
                    key: "SPI_GETICONTITLELOGFONT".to_string(),
                    scope: "",
                    face,
                    lf_weight: lf.lfWeight.clamp(0, 1000) as u16,
                    italic: lf.lfItalic != 0,
                    charset: lf.lfCharSet,
                });
            }
        }
    }
    let _ = SPI_GETNONCLIENTMETRICS;
    out
}

#[cfg(windows)]
fn read_registry_installed_families() -> Vec<String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE,
        KEY_READ, REG_SZ,
    };
    let path: Vec<u16> = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts\0"
        .encode_utf16()
        .collect();
    let mut key: HKEY = std::ptr::null_mut();
    let mut names: Vec<String> = Vec::new();
    unsafe {
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, path.as_ptr(), 0, KEY_READ, &mut key) != ERROR_SUCCESS
        {
            return names;
        }
        // Enumerate value names only (data is file names, never logged).
        let mut idx = 0u32;
        loop {
            let mut name = [0u16; 256];
            let mut nlen = name.len() as u32;
            let mut ty = 0u32;
            let mut data = [0u16; 512];
            let mut dlen = (data.len() * 2) as u32;
            let rc = RegEnumValueW(
                key,
                idx,
                name.as_mut_ptr(),
                &mut nlen,
                std::ptr::null(),
                &mut ty,
                data.as_mut_ptr() as *mut u8,
                &mut dlen,
            );
            idx += 1;
            if rc != ERROR_SUCCESS {
                break;
            }
            if ty != REG_SZ {
                continue;
            }
            let raw = String::from_utf16_lossy(&name[..nlen as usize]);
            let stem = raw
                .split(" (")
                .next()
                .unwrap_or(&raw)
                .split(" & ")
                .map(str::trim)
                .filter(|s| is_valid_font_family_name(s))
                .map(|s| s.to_string());
            for s in stem {
                if !names.iter().any(|n| n.eq_ignore_ascii_case(&s)) {
                    names.push(s);
                }
            }
        }
        RegCloseKey(key);
    }
    let _ = RegQueryValueExW;
    names
}

/// Read the runtime system font resolution. `pref` manual selection wins;
/// otherwise registry/SPI sources are used. When `installed_override` is
/// provided (GPUI TextSystem::all_font_names), the actual family is finalized
/// there; otherwise the Windows Fonts registry list is used for dump/self-check.
pub fn read_system_ui_font_resolution_for(
    pref: Option<&FontPref>,
    installed_override: Option<&[String]>,
) -> UiFontResolution {
    if let Some(p) = pref {
        if p.mode == "manual" && !p.family.trim().is_empty() {
            let res =
                resolve_ui_font_full(&[], &[], &[], Some((&p.family, p.weight)), FALLBACK_FAMILY);
            let installed_vec = installed_override
                .map(|s| s.to_vec())
                .unwrap_or_else(installed_font_families_for_dump);
            return finalize_installed(res, &installed_vec);
        }
    }
    #[cfg(windows)]
    {
        if let Ok(env_font) = std::env::var("KORDWIN_UI_FONT_FAMILY") {
            let f = env_font.trim();
            if !f.is_empty() {
                let mut res = resolve_ui_font_full(&[], &[], &[], Some((f, 400)), FALLBACK_FAMILY);
                res.source = if res.manual { "env" } else { "env" };
                res.source_key = "KORDWIN_UI_FONT_FAMILY".to_string();
                res.manual = false;
                let installed_vec = installed_override
                    .map(|s| s.to_vec())
                    .unwrap_or_else(installed_font_families_for_dump);
                return finalize_installed(res, &installed_vec);
            }
        }
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        let (mut wm_all, _dump_hkcu) = read_window_metrics_candidates(HKEY_CURRENT_USER, "");
        let (mut hklm_candidates, _dump_hklm) =
            read_window_metrics_candidates(HKEY_LOCAL_MACHINE, "HKLM");
        wm_all.append(&mut hklm_candidates);
        let subs = read_font_substitutes();
        let spi = read_spi_candidates();
        let res = resolve_ui_font_full(&wm_all, &subs, &spi, None, FALLBACK_FAMILY);
        let installed_vec = installed_override
            .map(|s| s.to_vec())
            .unwrap_or_else(installed_font_families_for_dump);
        return finalize_installed(res, &installed_vec);
    }
    #[cfg(not(windows))]
    {
        if let Ok(f) = std::env::var("KORDWIN_UI_FONT_FAMILY") {
            let f = f.trim();
            if !f.is_empty() {
                let mut res =
                    resolve_ui_font_full(&[], &[], &[], Some((f, 400)), "Noto Sans CJK SC");
                res.source = "env";
                res.source_key = "KORDWIN_UI_FONT_FAMILY".into();
                res.manual = false;
                let installed_vec = installed_override.map(|s| s.to_vec()).unwrap_or_default();
                return finalize_installed(res, &installed_vec);
            }
        }
        finalize_installed(
            default_candidate_resolution("Noto Sans CJK SC", "fallback", "default"),
            &[],
        )
    }
}

pub fn read_system_ui_font_resolution() -> UiFontResolution {
    read_system_ui_font_resolution_for(None, None)
}

pub fn read_system_ui_font() -> String {
    read_system_ui_font_resolution().actual_family
}

fn installed_font_families_for_dump() -> Vec<String> {
    #[cfg(windows)]
    {
        read_registry_installed_families()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

pub fn pref_from_store(store: &kordwin_store::Store) -> Option<FontPref> {
    let mode = store.get(FONT_PREF_MODE_KEY).ok().flatten()?;
    if mode != "manual" {
        return None;
    }
    let family = store.get(FONT_PREF_FAMILY_KEY).ok().flatten()?;
    if family.trim().is_empty() {
        return None;
    }
    let weight = store
        .get(FONT_PREF_WEIGHT_KEY)
        .ok()
        .flatten()
        .and_then(|s| s.trim().parse::<u16>().ok())
        .and_then(valid_weight)
        .unwrap_or(400);
    Some(FontPref {
        mode,
        family,
        weight,
    })
}

pub fn save_manual_pref(store: &kordwin_store::Store, family: &str, weight: u16) {
    let _ = store.set(FONT_PREF_MODE_KEY, "manual");
    let _ = store.set(FONT_PREF_FAMILY_KEY, family);
    let _ = store.set(FONT_PREF_WEIGHT_KEY, &weight.to_string());
}

pub fn clear_manual_pref(store: &kordwin_store::Store) {
    let _ = store.set(FONT_PREF_MODE_KEY, "system");
    let _ = store.delete(FONT_PREF_FAMILY_KEY);
    let _ = store.delete(FONT_PREF_WEIGHT_KEY);
}

pub fn log_ui_font_and_dpi(res: &UiFontResolution, dpi_scale: f32) {
    let safe = res
        .actual_family
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect::<String>();
    let req = res
        .requested_face
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect::<String>();
    log::info!(
        "ui_font_mode={} ui_font_source={} ui_font_source_key={} ui_font_requested_face={} ui_font_family={} ui_font_base_weight={} ui_font_weight_name={} ui_font_italic={} ui_font_installed={} dpi_scale={:.2}",
        if res.manual { "manual" } else { "system" },
        res.source,
        safe_token(&res.source_key),
        req,
        safe,
        res.base_weight,
        res.weight_label(),
        res.italic,
        res.installed,
        dpi_scale
    );
    if !res.installed {
        log::warn!(
            "ui_font_requested_face={} not installed; fallback is already applied family={}",
            req,
            safe
        );
    }
}

fn safe_token(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '[' | ']' | ':'))
        .take(64)
        .collect()
}

/// `--dump-ui-font` / self-check text. Contains only font families, source
/// keys and DPI/platform info — never user paths, accounts or proxy values.
pub fn dump_ui_font_report_for(pref: Option<&FontPref>) -> String {
    let res = read_system_ui_font_resolution_for(pref, None);
    let mut out = String::new();
    let clean = |s: &str| {
        s.chars()
            .filter(|c| !c.is_control())
            .take(80)
            .collect::<String>()
    };
    out.push_str(&format!(
        "ui_font_mode={} ui_font_source={} ui_font_source_key={} ui_font_requested_face={} ui_font_family={} ui_font_actual_family={} ui_font_base_weight={} ui_font_weight_name={} ui_font_italic={} ui_font_installed={}\n",
        if res.manual { "manual" } else { "system" },
        res.source,
        safe_token(&res.source_key),
        clean(&res.requested_face),
        clean(&res.family),
        clean(&res.actual_family),
        res.base_weight,
        res.weight_label(),
        res.italic,
        res.installed
    ));
    out.push_str(
        "font_priority=manual>window_metrics(HKCU>HKLM)>font_substitutes(HKCU>HKLM)>spi>fallback\n",
    );
    out.push_str(&format!(
        "ui_font_manual_pref={}\n",
        pref.map(|p| format!("{}:{}:{}", p.family, p.weight, p.mode))
            .unwrap_or_else(|| "(none)".into())
    ));
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        let (_c1, hkcu) = read_window_metrics_candidates(HKEY_CURRENT_USER, "");
        let (_c2, hklm) = read_window_metrics_candidates(HKEY_LOCAL_MACHINE, "HKLM");
        for (key, face) in hkcu {
            let shown = clean(&face.unwrap_or_else(|| "(unparsed/empty)".to_string()));
            out.push_str(&format!("window_metrics.{key}={shown}\n"));
        }
        for (key, face) in hklm {
            let shown = clean(&face.unwrap_or_else(|| "(unparsed/empty)".to_string()));
            out.push_str(&format!("hklm_window_metrics.{key}={shown}\n"));
        }
        let subs = read_font_substitutes();
        for key in FONT_SUBSTITUTE_KEYS {
            let val = subs
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| clean(v))
                .unwrap_or_else(|| "(none)".into());
            out.push_str(&format!("font_substitutes.{key}={val}\n"));
        }
        let spi = read_spi_candidates();
        for c in &spi {
            out.push_str(&format!(
                "spi.{key}={face} weight={w} italic={it} charset={cs}\n",
                key = safe_token(&c.key),
                face = clean(&c.face),
                w = c.lf_weight,
                it = c.italic,
                cs = c.charset
            ));
        }
        if spi.is_empty() {
            out.push_str("spi.SPI_GETNONCLIENTMETRICS.MessageFont=(none)\nspi.SPI_GETICONTITLELOGFONT=(none)\n");
        }
        let installed = read_registry_installed_families();
        out.push_str(&format!(
            "installed_font_families_count={}\n",
            installed.len()
        ));
        out.push_str(&format!(
            "ui_font_installed_check={}\n",
            if installed
                .iter()
                .any(|f| f.eq_ignore_ascii_case(&res.family))
            {
                "installed"
            } else {
                "missing_or_fallback_applied"
            }
        ));
    }
    #[cfg(not(windows))]
    {
        for key in WINDOW_METRICS_KEYS {
            out.push_str(&format!("window_metrics.{key}=(not-windows)\n"));
            out.push_str(&format!("hklm_window_metrics.{key}=(not-windows)\n"));
        }
        for key in FONT_SUBSTITUTE_KEYS {
            out.push_str(&format!("font_substitutes.{key}=(not-windows)\n"));
        }
        out.push_str("spi.SPI_GETNONCLIENTMETRICS.MessageFont=(not-windows)\n");
        out.push_str("spi.SPI_GETICONTITLELOGFONT=(not-windows)\n");
        out.push_str("installed_font_families_count=0\n");
        out.push_str("ui_font_installed_check=unknown\n");
    }
    out.push_str("dpi_scale=1.00\n");
    out
}

pub fn dump_ui_font_report() -> String {
    dump_ui_font_report_for(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn logfont_bytes(face: &str) -> Vec<u8> {
        logfont_bytes_weight(face, 400, false, 0)
    }

    fn logfont_bytes_weight(face: &str, weight: i32, italic: bool, charset: u8) -> Vec<u8> {
        let mut b = vec![0u8; 92];
        b[16..20].copy_from_slice(&weight.to_le_bytes());
        b[20] = if italic { 1 } else { 0 };
        b[23] = charset;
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
    fn v2_semibold_face_suffix_and_lfweight_normalize_to_base_family() {
        let b = logfont_bytes_weight("Microsoft YaHei UI Semibold", 600, false, 134);
        let p = parse_logfont_details(&b).unwrap();
        assert_eq!(p.requested_face, "Microsoft YaHei UI Semibold");
        assert_eq!(p.family, "Microsoft YaHei UI");
        assert_eq!(p.weight, 600);
        assert_eq!(p.charset, 134);
        // Normal family with lfWeight=400 remains intact.
        let p2 =
            parse_logfont_details(&logfont_bytes_weight("Microsoft YaHei UI", 400, false, 134))
                .unwrap();
        assert_eq!(p2.family, "Microsoft YaHei UI");
        assert_eq!(p2.weight, 400);
        // Suffix alone supplies 600 even if lfWeight is placeholder 400.
        let p3 = parse_logfont_details(&logfont_bytes_weight(
            "Microsoft YaHei UI Semibold",
            400,
            false,
            134,
        ))
        .unwrap();
        assert_eq!(p3.family, "Microsoft YaHei UI");
        assert_eq!(p3.weight, 600);
        let (f, w, it) = split_face_suffix("Microsoft YaHei UI Bold Italic");
        assert_eq!(f, "Microsoft YaHei UI");
        assert_eq!(w, Some(700));
        assert!(it);
        assert_eq!(
            split_face_suffix("Microsoft YaHei UI"),
            ("Microsoft YaHei UI".into(), None, false)
        );
        assert_eq!(canonical_family("微软雅黑"), "Microsoft YaHei");
    }

    #[test]
    fn candidate_resolver_applies_semibold_weight_and_keeps_source_key() {
        let c = FontCandidate {
            key: "MessageFont".into(),
            scope: "",
            face: "Microsoft YaHei UI Semibold".into(),
            lf_weight: 600,
            italic: false,
            charset: 134,
        };
        let r = resolve_ui_font_full(&[c], &[], &[], None, "Fallback");
        assert_eq!(r.requested_face, "Microsoft YaHei UI Semibold");
        assert_eq!(r.family, "Microsoft YaHei UI");
        assert_eq!(r.base_weight, 600);
        assert_eq!(r.source, "window_metrics");
        assert_eq!(r.source_key, "MessageFont");
        assert_eq!(r.weight_label(), "semibold");
        // Manual wins with explicit weight.
        let r2 = resolve_ui_font_full(&[], &[], &[], Some(("SimSun", 700)), "Fallback");
        assert_eq!(r2.family, "SimSun");
        assert_eq!(r2.base_weight, 700);
        assert_eq!(r2.source, "manual");
        assert!(r2.manual);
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
    fn missing_font_falls_back_and_marks_not_installed() {
        let r = resolve_ui_font_full(&[], &[], &[], Some(("Not Installed Font", 600)), "Fallback");
        let f = finalize_installed(r, &["Segoe UI".into(), "Microsoft YaHei UI".into()]);
        assert!(!f.installed);
        assert_eq!(f.family, "Not Installed Font");
        assert_eq!(f.actual_family, "Microsoft YaHei UI");
        let ok = finalize_installed(
            resolve_ui_font_full(&[], &[], &[], Some(("Segoe UI", 400)), "Fallback"),
            &["Segoe UI".into()],
        );
        assert!(ok.installed);
        assert_eq!(ok.actual_family, "Segoe UI");
    }

    #[test]
    fn dump_report_lists_all_window_metrics_keys() {
        let d = dump_ui_font_report();
        for key in WINDOW_METRICS_KEYS {
            assert!(d.contains(&format!("window_metrics.{key}=")));
        }
        assert!(d.contains("ui_font_source="));
        assert!(d.contains("ui_font_family="));
        assert!(d.contains("ui_font_requested_face="));
        assert!(d.contains("ui_font_base_weight="));
        assert!(d.contains("hklm_window_metrics."));
        assert!(d.contains("font_substitutes."));
        assert!(d.contains("SPI_GETICONTITLELOGFONT"));
    }

    #[test]
    fn nomeiryo_style_direct_substitute_wins() {
        let subs = vec![("Segoe UI".into(), "Microsoft YaHei UI".into())];
        let f = resolve_ui_font_family(&["Segoe UI".into()], &subs, "Segoe UI");
        assert_eq!(f, "Microsoft YaHei UI");
    }
}
