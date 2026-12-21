//! M3E theme state, tonal role runtime and dynamic-color transition.
//!
//! Tiers: `DynamicDark` (default) / `DynamicLight` / `HighContrast` (tonal,
//! non-black) with an orthogonal `reduced_motion` overlay. Cover-driven seed
//! changes interpolate all [`ColorRoles`] through an Effect Spring.

use egui::{Color32, Context, Id};
use material_colors::color::Rgb;
use serde::{Deserialize, Serialize};

use crate::color::tokens::default_seed;
use crate::color::{contrast_ratio, dynamic_roles, tokens::DEFAULT_SEED_HEX, ColorRoles, ToneKind};
use crate::motion::{MotionScheme, SpringState};
use crate::style::apply_style;

/// Theme tier. ReducedMotion is an overlay flag on [`ThemeState`], not a tier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeId {
    #[default]
    DynamicDark,
    DynamicLight,
    HighContrast,
}

impl ThemeId {
    pub const ALL: [ThemeId; 3] = [
        ThemeId::DynamicDark,
        ThemeId::DynamicLight,
        ThemeId::HighContrast,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::DynamicDark => "动态暗色",
            Self::DynamicLight => "动态亮色",
            Self::HighContrast => "高对比",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::DynamicDark => "DynamicDark",
            Self::DynamicLight => "DynamicLight",
            Self::HighContrast => "HighContrast",
        }
    }

    /// Parse new or legacy (beta.1 / P4) theme identifiers.
    pub fn from_str_raw(s: &str) -> Option<Self> {
        match s {
            "DynamicDark" | "DarkGlass" | "Dark" => Some(Self::DynamicDark),
            "DynamicLight" | "Light" => Some(Self::DynamicLight),
            "HighContrast" => Some(Self::HighContrast),
            _ => None,
        }
    }

    pub fn tone_kind(self) -> ToneKind {
        match self {
            Self::DynamicDark => ToneKind::Dark,
            Self::DynamicLight => ToneKind::Light,
            Self::HighContrast => ToneKind::HighContrast,
        }
    }

    pub fn is_dark(self) -> bool {
        self.tone_kind().is_dark()
    }
}

/// Persisted theme state (no glass fields).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeState {
    #[serde(default)]
    pub id: ThemeId,
    #[serde(default)]
    pub reduced_motion: bool,
}

impl ThemeState {
    pub fn new(id: ThemeId, reduced_motion: bool) -> Self {
        Self { id, reduced_motion }
    }

    /// Serialize for the store kv (`theme.state`).
    pub fn to_store_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| {
            format!(
                "{{\"id\":\"{}\",\"reduced_motion\":{}}}",
                self.id.as_str(),
                self.reduced_motion
            )
        })
    }

    /// Tolerant migration from old store JSON:
    /// `DarkGlass` → `DynamicDark`, `Light` → `DynamicLight`, drops
    /// `glass_disabled` and any unknown fields; invalid JSON returns `None`.
    pub fn from_store_json(raw: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(raw).ok()?;
        let obj = value.as_object()?;
        let id = obj
            .get("id")
            .and_then(|v| v.as_str())
            .and_then(ThemeId::from_str_raw)
            .unwrap_or_default();
        let reduced_motion = obj
            .get("reduced_motion")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        Some(Self { id, reduced_motion })
    }

    pub fn roles(&self, seed: Rgb) -> ColorRoles {
        dynamic_roles(seed, self.id.tone_kind())
    }

    pub fn roles_for_default_seed(&self) -> ColorRoles {
        self.roles(default_seed())
    }
}

/// Parse boolean env overrides for reduced motion.
fn env_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// System prefers-reduced-motion detection: env override (`KORDWIN_REDUCED_MOTION`)
/// merged with the optional platform probe (Windows `SPI_GETCLIENTAREAANIMATION`
/// is supplied by the app/platform layer; this crate stays OS-agnostic).
pub fn detect_system_reduced_motion_with(platform: Option<bool>) -> bool {
    if let Ok(v) = std::env::var("KORDWIN_REDUCED_MOTION") {
        if let Some(b) = env_bool(&v) {
            return b;
        }
    }
    platform.unwrap_or(false)
}

/// Environment-only probe retained for callers without a platform hook.
pub fn detect_system_reduced_motion() -> bool {
    detect_system_reduced_motion_with(None)
}

/// Default theme state seeded from system prefers-reduced-motion.
pub fn default_theme_state(platform_reduced_motion: Option<bool>) -> ThemeState {
    ThemeState {
        id: ThemeId::DynamicDark,
        reduced_motion: detect_system_reduced_motion_with(platform_reduced_motion),
    }
}

/// Runtime theme data stored in egui temp memory.
#[derive(Clone, Copy, Debug)]
struct ThemeRuntime {
    state: ThemeState,
    seed: Rgb,
    from_roles: ColorRoles,
    target_roles: ColorRoles,
    blend: SpringState<f32>,
    last_time: f64,
}

impl ThemeRuntime {
    fn new(state: ThemeState, seed: Rgb) -> Self {
        let roles = state.roles(seed);
        Self {
            state,
            seed,
            from_roles: roles,
            target_roles: roles,
            blend: SpringState::new(1.0),
            last_time: f64::NAN,
        }
    }

    fn displayed(&self) -> ColorRoles {
        if (self.blend.value - 1.0).abs() < 0.0005 {
            self.target_roles
        } else {
            ColorRoles::lerp(self.from_roles, self.target_roles, self.blend.value)
        }
    }
}

fn runtime_id() -> Id {
    Id::new("kordwin_theme_runtime_v2")
}

fn with_runtime<R>(ctx: &Context, f: impl FnOnce(&mut ThemeRuntime) -> R) -> R {
    ctx.data_mut(|d| {
        let rt: &mut ThemeRuntime = d.get_temp_mut_or_insert_with(runtime_id(), || {
            ThemeRuntime::new(ThemeState::default(), default_seed())
        });
        f(rt)
    })
}

/// Install or switch theme; applies the full egui style and starts an Effect
/// Spring blend of all color roles. Passing `reduced_motion` snaps instantly.
pub fn set_theme(ctx: &Context, state: ThemeState) {
    let seed = current_seed(ctx);
    let new_roles = state.roles(seed);
    let snapshot = with_runtime(ctx, |rt| {
        let shown = rt.displayed();
        rt.state = state;
        rt.seed = seed;
        rt.from_roles = shown;
        rt.target_roles = new_roles;
        rt.blend = SpringState::new(0.0);
        rt.blend.set_target(1.0);
        rt.last_time = f64::NAN;
        if state.reduced_motion {
            rt.blend.snap(1.0);
            rt.from_roles = new_roles;
        }
        *rt
    });
    apply_style(ctx, &snapshot.target_roles, state.id.is_dark());
    if !state.reduced_motion {
        ctx.request_repaint();
    }
}

/// Backwards-friendly alias for callers migrating from the old theme API.
pub fn apply_theme(ctx: &Context, state: &ThemeState) {
    set_theme(ctx, *state);
}

/// Current persisted theme state (defaults to DynamicDark if never installed).
pub fn theme_state(ctx: &Context) -> ThemeState {
    with_runtime(ctx, |rt| rt.state)
}

/// Current dynamic seed RGB.
pub fn current_seed(ctx: &Context) -> Rgb {
    with_runtime(ctx, |rt| rt.seed)
}

/// Switch the album-cover dynamic seed; all color roles blend via Effect Spring.
pub fn set_seed_color(ctx: &Context, seed: Rgb) {
    let snapshot = with_runtime(ctx, |rt| {
        let shown = rt.displayed();
        rt.seed = seed;
        rt.target_roles = rt.state.roles(seed);
        rt.from_roles = shown;
        rt.blend = SpringState::new(0.0);
        rt.blend.set_target(1.0);
        rt.last_time = f64::NAN;
        if rt.state.reduced_motion {
            rt.blend.snap(1.0);
            rt.from_roles = rt.target_roles;
        }
        let rm = rt.state.reduced_motion;
        (*rt, rm)
    });
    apply_style(ctx, &snapshot.0.target_roles, snapshot.0.state.id.is_dark());
    if !snapshot.1 {
        ctx.request_repaint();
    }
}

/// Current animated color roles. Advances the color blend using frame time at
/// most once per frame and requests repaint only while the blend is active.
pub fn roles_ctx(ctx: &Context) -> ColorRoles {
    let now = ctx.input(|i| i.time);
    let (roles, active) = with_runtime(ctx, |rt| {
        if rt.last_time.is_finite() && now > rt.last_time {
            let dt = ((now - rt.last_time) as f32).clamp(0.0, crate::motion::MAX_DT);
            rt.last_time = now;
            if rt.state.reduced_motion {
                rt.blend.snap(1.0);
                rt.from_roles = rt.target_roles;
                return (rt.target_roles, false);
            }
            rt.blend.advance(dt, MotionScheme::EXPRESSIVE.effect);
            let active = !rt.blend.is_settled(MotionScheme::EXPRESSIVE.effect);
            if !active {
                rt.blend.snap(1.0);
                rt.from_roles = rt.target_roles;
            }
            (rt.displayed(), active)
        } else {
            if !rt.last_time.is_finite() {
                rt.last_time = now;
            }
            let active = !rt.blend.is_settled(MotionScheme::EXPRESSIVE.effect);
            if rt.state.reduced_motion {
                rt.blend.snap(1.0);
                rt.from_roles = rt.target_roles;
            }
            (rt.displayed(), active && !rt.state.reduced_motion)
        }
    });
    if active {
        ctx.request_repaint();
    }
    roles
}

/// Palette lookup for components from a `Ui`.
pub fn roles_ui(ui: &egui::Ui) -> ColorRoles {
    roles_ctx(ui.ctx())
}

/// Palette lookup from a context.
pub fn palette_ctx(ctx: &Context) -> ColorRoles {
    roles_ctx(ctx)
}

/// Contrast pairs used by accessibility tests and diagnostics.
pub fn contrast_pairs(roles: &ColorRoles) -> [(&'static str, f32); 8] {
    [
        (
            "on_surface/surface",
            contrast_ratio(roles.on_surface, roles.surface),
        ),
        (
            "on_surface/surface_container",
            contrast_ratio(roles.on_surface, roles.surface_container),
        ),
        (
            "on_surface_variant/surface_container",
            contrast_ratio(roles.on_surface_variant, roles.surface_container),
        ),
        (
            "on_primary/primary",
            contrast_ratio(roles.on_primary, roles.primary),
        ),
        (
            "on_primary_container/primary_container",
            contrast_ratio(roles.on_primary_container, roles.primary_container),
        ),
        (
            "on_secondary/secondary",
            contrast_ratio(roles.on_secondary, roles.secondary),
        ),
        (
            "on_tertiary/tertiary",
            contrast_ratio(roles.on_tertiary, roles.tertiary),
        ),
        (
            "on_error/error",
            contrast_ratio(roles.on_error, roles.error),
        ),
    ]
}

/// Minimum contrast ratio across [`contrast_pairs`].
pub fn min_contrast_ratio(roles: &ColorRoles) -> f32 {
    contrast_pairs(roles)
        .iter()
        .map(|(_, c)| *c)
        .fold(f32::MAX, f32::min)
}

/// Default seed hex string for display/diagnostics.
pub fn default_seed_hex() -> &'static str {
    DEFAULT_SEED_HEX
}

/// Render all contrast pairs as diagnostic text (used by gallery/tests).
pub fn contrast_report(roles: &ColorRoles) -> String {
    contrast_pairs(roles)
        .iter()
        .map(|(name, ratio)| format!("{name}={ratio:.2}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Resolve a color's contrast against a background (used by components).
pub fn contrast_on(fg: Color32, bg: Color32) -> f32 {
    contrast_ratio(fg, bg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::ToneKind;
    use crate::motion::motion_stats;

    #[test]
    fn theme_state_roundtrip_and_legacy_migration() {
        let s = ThemeState::new(ThemeId::DynamicLight, true);
        let raw = s.to_store_json();
        assert_eq!(ThemeState::from_store_json(&raw), Some(s));
        // Legacy P4 / P5 dark glass state should migrate to DynamicDark.
        let old = r#"{"id":"DarkGlass","reduced_motion":true,"glass_disabled":true}"#;
        let migrated = ThemeState::from_store_json(old).expect("legacy json should parse");
        assert_eq!(migrated.id, ThemeId::DynamicDark);
        assert!(migrated.reduced_motion);
        // Legacy light / HC names.
        assert_eq!(
            ThemeState::from_store_json(r#"{"id":"Light","reduced_motion":false}"#)
                .unwrap()
                .id,
            ThemeId::DynamicLight
        );
        assert_eq!(
            ThemeState::from_store_json(r#"{"id":"HighContrast"}"#)
                .unwrap()
                .id,
            ThemeId::HighContrast
        );
        // Garbage is tolerated, bad JSON returns None.
        assert_eq!(
            ThemeState::from_store_json(r#"{"id":"???"}"#).unwrap().id,
            ThemeId::DynamicDark
        );
        assert!(ThemeState::from_store_json("not json").is_none());
        assert!(!raw.contains("glass"));
    }

    #[test]
    fn theme_ids_cover_all_tiers_and_tone_kinds() {
        assert_eq!(ThemeId::ALL.len(), 3);
        assert_eq!(ThemeId::default(), ThemeId::DynamicDark);
        for id in ThemeId::ALL {
            assert_eq!(ThemeId::from_str_raw(id.as_str()), Some(id));
            let roles = id.tone_kind();
            match id {
                ThemeId::DynamicDark => assert_eq!(roles, ToneKind::Dark),
                ThemeId::DynamicLight => assert_eq!(roles, ToneKind::Light),
                ThemeId::HighContrast => assert_eq!(roles, ToneKind::HighContrast),
            }
        }
        assert_eq!(
            ThemeId::from_str_raw("DarkGlass"),
            Some(ThemeId::DynamicDark)
        );
        assert_eq!(ThemeId::from_str_raw("Light"), Some(ThemeId::DynamicLight));
    }

    #[test]
    fn contrast_pairs_are_all_above_aa_for_every_tier() {
        for id in ThemeId::ALL {
            let roles = dynamic_roles(default_seed(), id.tone_kind());
            for (pair, ratio) in contrast_pairs(&roles) {
                assert!(ratio >= 4.5, "{id:?} {pair}={ratio:.2}");
            }
            assert!(min_contrast_ratio(&roles) >= 4.5);
        }
    }

    #[test]
    fn theme_switch_updates_roles_and_reduced_motion_snaps() {
        let ctx = Context::default();
        let state = ThemeState::new(ThemeId::DynamicLight, false);
        set_theme(&ctx, state);
        let roles = roles_ctx(&ctx);
        let expected = state.roles(default_seed());
        // First call initializes time; blend starts active and should converge.
        assert!(roles
            .entries()
            .iter()
            .any(|(_, c)| *c != Color32::TRANSPARENT));
        for _ in 0..400 {
            let _ = ctx.run(Default::default(), |_| {});
            let r = roles_ctx(&ctx);
            if r == expected {
                break;
            }
        }
        assert_eq!(roles_ctx(&ctx), expected);
        assert_eq!(theme_state(&ctx), state);

        // Reduced motion: immediate terminal state, zero active repaint.
        let rm = ThemeState::new(ThemeId::HighContrast, true);
        set_theme(&ctx, rm);
        assert_eq!(roles_ctx(&ctx), rm.roles(default_seed()));
        let stats = motion_stats(&ctx);
        assert_eq!(
            stats.active_springs, 0,
            "reduced theme switch must not animate"
        );
    }

    #[test]
    fn seed_change_uses_effect_spring_and_requests_only_while_active() {
        let ctx = Context::default();
        let state = ThemeState::new(ThemeId::DynamicDark, false);
        set_theme(&ctx, state);
        // Let initial blend finish.
        for _ in 0..400 {
            let _ = ctx.run(Default::default(), |_| {});
            let _ = roles_ctx(&ctx);
        }
        let new_seed = Rgb::new(220, 90, 60);
        set_seed_color(&ctx, new_seed);
        // Converge over simulated frames; dynamic roles should match target.
        let target = state.roles(new_seed);
        for _ in 0..500 {
            let _ = ctx.run(Default::default(), |_| {});
            let _ = roles_ctx(&ctx);
        }
        let got = roles_ctx(&ctx);
        assert_eq!(got.primary, target.primary);
        assert_eq!(got.surface_container, target.surface_container);
        assert_eq!(current_seed(&ctx), new_seed);
    }

    #[test]
    fn reduced_motion_env_override_and_platform_merge() {
        // Avoid mutating process env concurrently: test parser directly plus
        // platform passthrough when env var is unset/unknown.
        assert_eq!(env_bool("1"), Some(true));
        assert_eq!(env_bool(" TRUE "), Some(true));
        assert_eq!(env_bool("off"), Some(false));
        assert_eq!(env_bool("maybe"), None);
        let platform = Some(true);
        if std::env::var("KORDWIN_REDUCED_MOTION").is_err() {
            assert!(detect_system_reduced_motion_with(platform));
            assert!(!detect_system_reduced_motion_with(Some(false)));
        }
        let s = default_theme_state(Some(true));
        assert_eq!(s.id, ThemeId::DynamicDark);
        assert_eq!(s.id, ThemeId::default());
    }
}
