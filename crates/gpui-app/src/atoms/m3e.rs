//! P9-R21 canonical M3E component layer, ported from CirrusMusic (MIT, commit
//! 207ddd179c736279f8e2101e4f4278b6de22701b) and m3shapes (Apache-2.0):
//! Button / IconButton / Chip / SearchBar / NavigationRailItem / Menu / MenuItem /
//! Dialog / Snackbar / ProgressBar / CircularProgress / ShortcutKey / StateMessage /
//! NoticeBar / Skeleton / CoverArt geometry + colour roles + interaction states.
//!
//! App and gallery call these functions directly; no caller paints its own copy.

use crate::atoms::widgets::{self, M3eButtonSpec, M3eChipSpec};
use crate::atoms::{GroupPosition, RoundedRadii};
use crate::Palette;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// Visible unselected fill for checkable Filled buttons / ConnectedButtonGroup.
/// Uses the M3E primary-container tone (mixed slightly toward primary) instead
/// of `p.card`, which equals the white content-panel background in light mode.
pub fn checkable_filled_unselected_bg(p: &Palette) -> Hsla {
    mix(p.primary_container, p.accent, 0.12)
}

pub fn hsla_to_rgb8(c: Hsla) -> (u8, u8, u8) {
    let h_deg = if c.h.abs() <= 1.0 && c.h != 0.0 {
        c.h * 360.0
    } else {
        c.h
    };
    let h = ((h_deg % 360.0) + 360.0) % 360.0 / 360.0;
    let s = c.s.clamp(0.0, 1.0);
    let l = c.l.clamp(0.0, 1.0);
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    fn hue(p: f32, q: f32, mut t: f32) -> f32 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            return p + (q - p) * 6.0 * t;
        }
        if t < 0.5 {
            return q;
        }
        if t < 2.0 / 3.0 {
            return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
        }
        p
    }
    let r = hue(p, q, h + 1.0 / 3.0);
    let g = hue(p, q, h);
    let b = hue(p, q, h - 1.0 / 3.0);
    (
        (r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (b.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

pub fn rgb_distance(a: (u8, u8, u8), b: (u8, u8, u8)) -> f32 {
    let dr = a.0 as f32 - b.0 as f32;
    let dg = a.1 as f32 - b.1 as f32;
    let db = a.2 as f32 - b.2 as f32;
    (dr * dr + dg * dg + db * db).sqrt() / 255.0
}

pub fn transparent() -> Hsla {
    Hsla {
        h: 0.,
        s: 0.,
        l: 0.,
        a: 0.,
    }
}

pub fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    crate::mix_hsla(a, b, t.clamp(0.0, 1.0))
}

pub fn segment(p: f32, from: f32, to: f32) -> f32 {
    if to <= from {
        return if p >= to { 1.0 } else { 0.0 };
    }
    ((p - from) / (to - from)).clamp(0.0, 1.0)
}

pub fn lerp(a: f32, b: f32, p: f32) -> f32 {
    a + (b - a) * p
}

/// Portrait of the CirrusMusic ShapeScale / StateLayers tokens.
pub const SHAPE_XS: f32 = 4.0;
pub const SHAPE_S: f32 = 8.0;
pub const SHAPE_M: f32 = 12.0;
pub const SHAPE_L: f32 = 16.0;
pub const SHAPE_XL_INC: f32 = 20.0;
pub const SHAPE_XL: f32 = 28.0;
pub const SHAPE_XXL_INC: f32 = 32.0;
pub const SHAPE_XXL: f32 = 48.0;
pub const STATE_HOVER: f32 = 0.08;
pub const STATE_FOCUS: f32 = 0.10;
pub const STATE_PRESSED: f32 = 0.10;
pub const STATE_DRAGGED: f32 = 0.16;
pub const STATE_DISABLED_CONTENT: f32 = 0.38;
pub const STATE_DISABLED_CONTAINER: f32 = 0.12;

/// CirrusMusic Button.qml metrics: [height, side padding, icon size, icon gap,
/// square radius, pressed radius, outline width, label size, label weight].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonSize {
    Small,
    Medium,
    Large,
    XLarge,
    XXLarge,
}

pub fn button_size_metrics(size: ButtonSize) -> (f32, f32, f32, f32, f32, f32, f32, f32, u16) {
    match size {
        ButtonSize::Small => (32., 12., 20., 4., 12., 8., 1., 14., 500),
        ButtonSize::Medium => (40., 16., 20., 8., 12., 8., 1., 14., 500),
        ButtonSize::Large => (56., 24., 24., 8., 16., 12., 1., 16., 500),
        ButtonSize::XLarge => (96., 48., 32., 12., 28., 16., 2., 24., 400),
        ButtonSize::XXLarge => (136., 64., 40., 16., 28., 16., 3., 32., 400),
    }
}

pub fn shrink_limit(side_padding: f32) -> f32 {
    (2.0 * (side_padding - 4.0)).max(0.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVariant {
    Filled,
    Tonal,
    Outlined,
    Text,
    Elevated,
}

pub struct ButtonOptions<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub icon: Option<IconName>,
    pub trailing_icon: Option<IconName>,
    pub variant: ButtonVariant,
    pub size: ButtonSize,
    pub square: bool,
    pub checkable: bool,
    pub checked: bool,
    pub selection: f32,
    pub group: GroupPosition,
    pub width_delta: f32,
    pub width: f32,
    pub height: f32,
    pub outer_radius: f32,
    pub inner_radius: f32,
    pub hovered: bool,
    pub hover_progress: f32,
    pub pressed: bool,
    pub focused: bool,
    pub enabled: bool,
    pub container_tint: Option<Hsla>,
    pub tint: Option<Hsla>,
    pub ripple: AnyElement,
}

impl<'a> ButtonOptions<'a> {
    pub fn new(id: &'a str, label: &'a str, variant: ButtonVariant, size: ButtonSize) -> Self {
        let (h, _, _, _, _, _, _, _, _) = button_size_metrics(size);
        Self {
            id,
            label,
            icon: None,
            trailing_icon: None,
            variant,
            size,
            square: false,
            checkable: false,
            checked: false,
            selection: 0.0,
            group: GroupPosition::Alone,
            width_delta: 0.0,
            width: h,
            height: h,
            outer_radius: h * 0.5,
            inner_radius: h * 0.5,
            hovered: false,
            hover_progress: 0.0,
            pressed: false,
            focused: false,
            enabled: true,
            container_tint: None,
            tint: None,
            ripple: div().into_any_element(),
        }
    }
}

/// Exact colour rule from `ui/controls/Button.qml` mapped onto Kordwin's
/// MD3E Palette roles.
pub fn button_colors(
    p: &Palette,
    variant: ButtonVariant,
    checkable: bool,
    enabled: bool,
    selection: f32,
    container_tint: Option<Hsla>,
    tint: Option<Hsla>,
) -> (Hsla, Hsla) {
    let sel = selection.clamp(0.0, 1.0);
    let secondary_container = p.primary_container;
    let on_secondary_container = p.on_primary_container;
    let surface_container = p.card;
    if !enabled {
        let bg = match (variant, container_tint) {
            (ButtonVariant::Outlined, _) | (ButtonVariant::Text, _) if !checkable || sel < 0.5 => {
                transparent()
            }
            (_, Some(t)) if t.a > 0.0 => t.opacity(t.a * 0.5),
            _ => p.fg.opacity(STATE_DISABLED_CONTAINER),
        };
        let fg = (if tint.map(|t| t.a > 0.0).unwrap_or(false) {
            tint.unwrap()
        } else {
            p.fg
        })
        .opacity(STATE_DISABLED_CONTENT);
        return (bg, fg);
    }
    if let Some(tint_bg) = container_tint.filter(|t| t.a > 0.0) {
        let bg = mix(tint_bg, p.accent, sel);
        let fg = mix(
            tint.filter(|t| t.a > 0.0).unwrap_or(p.muted),
            p.on_accent,
            sel,
        );
        return (bg, fg);
    }
    match variant {
        ButtonVariant::Tonal => (
            mix(secondary_container, p.accent, sel),
            mix(on_secondary_container, p.on_accent, sel),
        ),
        ButtonVariant::Outlined => (mix(transparent(), p.fg, sel), mix(p.muted, p.card, sel)),
        ButtonVariant::Text => (
            transparent(),
            tint.filter(|t| t.a > 0.0).unwrap_or(p.accent),
        ),
        ButtonVariant::Elevated => (
            mix(surface_container, p.accent, sel),
            mix(p.accent, p.on_accent, sel),
        ),
        ButtonVariant::Filled => {
            if checkable {
                let unselected = checkable_filled_unselected_bg(p);
                (
                    mix(unselected, p.accent, sel),
                    mix(p.muted, p.on_accent, sel),
                )
            } else {
                (p.accent, p.on_accent)
            }
        }
    }
}

pub fn button_outline(p: &Palette, variant: ButtonVariant, selection: f32) -> Option<(f32, Hsla)> {
    if variant != ButtonVariant::Outlined {
        return None;
    }
    Some((1.0, mix(p.muted, transparent(), selection.clamp(0.0, 1.0))))
}

pub fn m3e_button(p: &Palette, o: ButtonOptions<'_>) -> Stateful<Div> {
    let (_, side_pad, icon_sz, icon_gap, _, _, outline_w, font_size, weight) =
        button_size_metrics(o.size);
    let w = o.width.max(o.height);
    let h = o.height;
    let bg_fg = button_colors(
        p,
        o.variant,
        o.checkable,
        o.enabled,
        o.selection,
        o.container_tint,
        o.tint,
    );
    let outline = button_outline(p, o.variant, o.selection);
    let mut radii = if o.group == GroupPosition::Alone {
        RoundedRadii::all(o.outer_radius.max(0.0))
    } else {
        let outer = o.outer_radius.max(0.0);
        let inner = o.inner_radius.max(0.0);
        let inner_left = matches!(o.group, GroupPosition::Middle | GroupPosition::Last);
        let inner_right = matches!(o.group, GroupPosition::Middle | GroupPosition::First);
        RoundedRadii {
            top_left: if inner_left { inner } else { outer },
            bottom_left: if inner_left { inner } else { outer },
            top_right: if inner_right { inner } else { outer },
            bottom_right: if inner_right { inner } else { outer },
        }
    };
    radii = radii.clamped_for(w, h);
    let _ = side_pad;
    let _ = icon_gap;
    widgets::button_m3e_surface(M3eButtonSpec {
        id: o.id,
        label: o.label,
        icon: o.icon,
        trailing_icon: o.trailing_icon,
        w,
        h,
        radii,
        bg: bg_fg.0,
        fg: bg_fg.1,
        state_color: bg_fg.1,
        icon_size: icon_sz,
        font_size,
        font_weight: FontWeight(weight as f32),
        hovered: o.hovered && o.enabled,
        hover_progress: o.hover_progress,
        focused: o.focused,
        pressed: o.pressed,
        enabled: o.enabled,
        outline: outline.map(|(ow, c)| (outline_w.min(ow), c)),
        ripple: o.ripple,
        focus_color: p.accent,
    })
}

pub fn m3e_chip(p: &Palette, o: widgets::ChipOptions<'_>) -> Stateful<Div> {
    widgets::chip_surface(
        p,
        M3eChipSpec {
            id: o.id,
            label: o.label,
            icon: o.icon,
            selected: o.selected,
            hovered: o.hovered,
            hover_progress: o.hover_progress,
            focused: o.focused,
            pressed: o.pressed,
            width: o.width,
            height: o.height,
            label_max_w: o.label_max_w,
            ripple: o.ripple,
        },
    )
}

/// NavigationRailItem.qml geometry: collapsed 56x32 indicator inside a 64-high
/// item; expanded 56-high indicator with 16+24+8+label+16 content.
pub fn nav_item_indicator(
    expanded: f32,
    collapsed_w: f32,
    expanded_w: f32,
    side_padding: f32,
) -> (f32, f32, f32, f32, f32) {
    let p = expanded.clamp(0.0, 1.0);
    let y = lerp(6.0, 0.0, p);
    let w = lerp(collapsed_w, expanded_w.max(collapsed_w), p);
    let h = lerp(32.0, 56.0, p);
    let x = side_padding;
    (x, y, w, h, lerp(64.0, 56.0, p))
}

pub fn nav_rail_item_surface(
    p: &Palette,
    id: &str,
    label: &str,
    icon: IconName,
    progress: f32,
    selected: f32,
    indicator_scale: f32,
    hovered: bool,
    hover_progress: f32,
    ripple: AnyElement,
) -> Stateful<Div> {
    let prog = progress.clamp(0.0, 1.0);
    let sel = selected.clamp(0.0, 1.0);
    let tab_w = crate::components::rail_width(prog);
    let collapsed_w = 56.0;
    let expanded_w = 176.0;
    let (ix, iy, iw, ih, item_h) = nav_item_indicator(prog, collapsed_w, expanded_w, 20.0);
    let ind_w = iw * indicator_scale.clamp(0.0, 1.0);
    let ind_x = ix + (iw - ind_w) * 0.5;
    let icon_color = mix(p.muted, p.on_primary_container, sel);
    let label_op_side = segment(prog, 0.6, 1.0);
    let label_op_below = 1.0 - segment(prog, 0.0, 0.3);
    let radii = RoundedRadii::all(ih * 0.5);
    let mut root = div()
        .id(id.to_string())
        .relative()
        .w(px(tab_w))
        .h(px(item_h))
        .flex_shrink_0()
        .cursor_pointer()
        .overflow_hidden();
    if sel * indicator_scale > 0.002 {
        root = root.child(
            div()
                .absolute()
                .left(px(ind_x))
                .top(px(iy))
                .w(px(ind_w.max(1.0)))
                .h(px(ih))
                .child(widgets::rounded_fill(
                    ind_w.max(1.0),
                    ih,
                    RoundedRadii::all(ih * 0.5),
                    p.primary_container.opacity(sel),
                )),
        );
    }
    root = root.child(
        div()
            .absolute()
            .left(px(ix))
            .top(px(iy))
            .w(px(iw))
            .h(px(ih))
            .child(widgets::state_layer_overlay_fixed(
                iw,
                ih,
                radii,
                if sel > 0.5 {
                    p.on_primary_container
                } else {
                    p.muted
                },
                hovered,
                hover_progress,
            ))
            .child(ripple),
    );
    root = root
        .child(
            div()
                .absolute()
                .left(px(ix + 16.0))
                .top(px(lerp(10.0, 16.0, prog)))
                .child(Icon::new(icon).with_size(px(24.)).text_color(icon_color)),
        )
        .when(label_op_below > 0.02, |r| {
            r.child(
                div()
                    .absolute()
                    .left(px(8.))
                    .right(px(8.))
                    .top(px(42.))
                    .text_align(TextAlign::Center)
                    .text_color(mix(p.muted, p.on_primary_container, sel))
                    .text_size(px(12.))
                    .font_weight(crate::fonts::floor_weight(FontWeight::MEDIUM))
                    .opacity(label_op_below)
                    .child(label.to_string()),
            )
        })
        .when(label_op_side > 0.02, |r| {
            r.child(
                div()
                    .absolute()
                    .left(px(ix + 16.0 + 24.0 + 8.0))
                    .top(px((item_h - 20.0) * 0.5))
                    .right(px(8.))
                    .text_color(icon_color)
                    .text_size(px(14.))
                    .font_weight(crate::fonts::floor_weight(FontWeight::MEDIUM))
                    .opacity(label_op_side)
                    .truncate()
                    .child(label.to_string()),
            )
        });
    root
}

/// CirrusMusic SidebarRow.qml: 44px row, 20px inset, h/2 radius, selected
/// secondaryContainer; glyph at x=36, label at x=72. Fades with rail progress.
pub fn sidebar_row_surface(
    p: &Palette,
    id: &str,
    label: &str,
    icon: IconName,
    progress: f32,
    selected: f32,
    hovered: bool,
    hover_progress: f32,
    ripple: AnyElement,
) -> Stateful<Div> {
    let sel = selected.clamp(0.0, 1.0);
    let h = 44.0;
    let w = crate::components::rail_width(progress.clamp(0.0, 1.0));
    let inner_w = (w - 40.0).max(1.0);
    let radii = RoundedRadii::all(h * 0.5);
    let content = mix(p.muted, p.on_primary_container, sel);
    div()
        .id(id.to_string())
        .relative()
        .w(px(w))
        .h(px(h))
        .flex_shrink_0()
        .overflow_hidden()
        .cursor_pointer()
        .child(
            div()
                .absolute()
                .left(px(20.))
                .top(px(0.))
                .w(px(inner_w))
                .h(px(h))
                .child(widgets::rounded_fill(
                    inner_w,
                    h,
                    radii,
                    p.primary_container.opacity(sel),
                ))
                .child(widgets::state_layer_overlay_fixed(
                    inner_w,
                    h,
                    radii,
                    content,
                    hovered,
                    hover_progress,
                ))
                .child(ripple),
        )
        .child(
            div()
                .absolute()
                .left(px(36.))
                .top(px((h - 24.0) * 0.5))
                .child(Icon::new(icon).with_size(px(24.)).text_color(content)),
        )
        .child(
            div()
                .absolute()
                .left(px(72.))
                .right(px(16.))
                .top(px((h - 20.0) * 0.5))
                .text_color(content)
                .text_size(px(14.))
                .font_weight(crate::fonts::floor_weight(FontWeight::MEDIUM))
                .truncate()
                .child(label.to_string()),
        )
}

pub fn search_bar_frame(
    p: &Palette,
    id: &str,
    width: f32,
    height: f32,
    hovered: bool,
    hover_progress: f32,
    focused: bool,
    focus_progress: f32,
    content: AnyElement,
    trailing: Option<AnyElement>,
) -> Stateful<Div> {
    let radius = height * 0.5;
    let radii = RoundedRadii::all(radius);
    let focus_ring = focused as u8 as f32 * focus_progress.clamp(0.0, 1.0);
    let mut root = div()
        .id(id.to_string())
        .relative()
        .w(px(width))
        .h(px(height))
        .flex_shrink_0();
    if focus_ring > 0.01 {
        root = root.child(div().absolute().inset_0().child(widgets::rounded_fill(
            width + 4.0,
            height + 4.0,
            RoundedRadii::all(radius + 2.0),
            p.accent.opacity(0.42 * focus_ring),
        )));
    }
    root = root
        .child(
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .rounded(px(radius))
                .bg(p.card)
                .child(widgets::state_layer_overlay_fixed(
                    width,
                    height,
                    radii,
                    p.fg,
                    hovered && !focused,
                    hover_progress,
                )),
        )
        .child(
            h_flex()
                .absolute()
                .inset_0()
                .items_center()
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w(px(0.))
                        .h_full()
                        .child(content),
                )
                .when_some(trailing, |r, t| {
                    r.child(
                        div()
                            .relative()
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .pr(px(8.))
                            .child(t),
                    )
                }),
        );
    root
}

pub fn menu_surface_frame(
    p: &Palette,
    id: &str,
    width: f32,
    scale: f32,
    opacity: f32,
    content: AnyElement,
) -> Stateful<Div> {
    let pad = 6.0 * scale;
    div()
        .id(id.to_string())
        .w(px(width * scale))
        .p(px(pad))
        .rounded(px(SHAPE_M * scale))
        .bg(p.floating)
        .shadow(crate::floating_shadow(p))
        .occlude()
        .opacity(opacity.clamp(0.0, 1.0))
        .child(content)
}

pub fn dialog_frame(
    p: &Palette,
    id: &str,
    width: f32,
    progress: f32,
    content: AnyElement,
) -> AnyElement {
    let prog = progress.clamp(0.0, 1.0);
    let scale = 0.88 + 0.12 * prog;
    let radii = RoundedRadii::all(SHAPE_XL * scale);
    let h_pad = 24.0;
    div()
        .id(id.to_string())
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .right(px(0.))
        .bottom(px(0.))
        .bg(gpui_kit::rgba(0x00000088))
        .opacity(prog)
        .flex()
        .items_center()
        .justify_center()
        .occlude()
        .child(
            div()
                .relative()
                .w(px(width * scale))
                .p(px(h_pad))
                .gap(px(12.))
                .rounded(px(SHAPE_XL * scale))
                .bg(p.card)
                .shadow(crate::floating_shadow(p))
                .child(widgets::rounded_fill_bounds(radii, p.card))
                .child(div().relative().child(content)),
        )
        .into_any_element()
}

pub fn snackbar_frame(
    p: &Palette,
    id: &str,
    progress: f32,
    label: &str,
    action: Option<AnyElement>,
) -> AnyElement {
    let prog = progress.clamp(0.0, 1.0);
    let h = 48.0;
    let oy = (1.0 - prog) * 16.0;
    let mut bar = h_flex()
        .id(id.to_string())
        .absolute()
        .left(px(50.))
        .right(px(50.))
        .bottom(px(24. + oy))
        .min_h(px(h))
        .px(px(16.))
        .py(px(10.))
        .rounded(px(12.))
        .bg(p.fg)
        .shadow(crate::floating_shadow(p))
        .opacity(prog)
        .gap(px(12.))
        .items_center()
        .justify_between()
        .child(
            div()
                .text_color(p.bg)
                .text_size(px(13.))
                .font_weight(crate::fonts::floor_weight(FontWeight::MEDIUM))
                .child(label.to_string()),
        );
    if let Some(action) = action {
        bar = bar.child(action);
    }
    bar.into_any_element()
}

pub fn shortcut_key_frame(p: &Palette, key: &str, compact: bool) -> AnyElement {
    let h = if compact { 22.0 } else { 26.0 };
    let pad = if compact { 6.0 } else { 9.0 };
    let w = (key.chars().count() as f32 * 7.0 + pad * 2.0).max(h + 4.0);
    div()
        .w(px(w))
        .h(px(h))
        .rounded(px(if compact { 6.0 } else { 8.0 }))
        .bg(p.bg.opacity(0.0))
        .flex()
        .items_center()
        .justify_center()
        .child(widgets::rounded_fill_bounds(
            RoundedRadii::all(if compact { 6.0 } else { 8.0 }),
            p.fg.opacity(0.10),
        ))
        .child(
            div()
                .relative()
                .text_color(p.muted)
                .text_size(px(if compact { 11.0 } else { 12.0 }))
                .font_weight(crate::fonts::floor_weight(FontWeight::MEDIUM))
                .child(key.to_string()),
        )
        .into_any_element()
}

pub fn chevron_down(color: Hsla, size: f32) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let x = bounds.origin.x.as_f32();
            let y = bounds.origin.y.as_f32();
            let s = size;
            let mut b = PathBuilder::stroke(px(2.2));
            b.move_to(point(px(x + s * 0.18), px(y + s * 0.36)));
            b.line_to(point(px(x + s * 0.50), px(y + s * 0.68)));
            b.line_to(point(px(x + s * 0.82), px(y + s * 0.36)));
            if let Ok(path) = b.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w(px(size))
    .h(px(size))
    .into_any_element()
}

pub fn progress_bar_frame(
    p: &Palette,
    width: f32,
    height: f32,
    value: f32,
    active: Hsla,
    track: Hsla,
) -> AnyElement {
    let v = value.clamp(0.0, 1.0);
    let r = height * 0.5;
    let w = width.max(1.0);
    div()
        .relative()
        .w(px(w))
        .h(px(height.max(1.0)))
        .rounded(px(r))
        .bg(track)
        .child(
            div()
                .absolute()
                .left(px(0.))
                .top(px(0.))
                .w(px((w * v).max(height.min(w))))
                .h(px(height.max(1.0)))
                .rounded(px(r))
                .bg(active),
        )
        .into_any_element()
}

pub fn circular_progress_frame(
    p: &Palette,
    size: f32,
    thickness: f32,
    value: f32,
    active: Hsla,
    track: Hsla,
) -> AnyElement {
    let v = value.clamp(0.0, 1.0);
    let s = size.max(8.0);
    canvas(
        move |_, _, _| {},
        move |bounds, _, window, _| {
            let ox = bounds.origin.x.as_f32();
            let oy = bounds.origin.y.as_f32();
            let cx = ox + s * 0.5;
            let cy = oy + s * 0.5;
            let rad = (s - thickness) * 0.5;
            let mut tr = PathBuilder::stroke(px(thickness));
            let pts: Vec<Point<Pixels>> = (0..48)
                .map(|i| {
                    let a = std::f32::consts::TAU * i as f32 / 48.0;
                    point(px(cx + rad * a.cos()), px(cy + rad * a.sin()))
                })
                .collect();
            for (i, pt) in pts.iter().enumerate() {
                if i == 0 {
                    tr.move_to(*pt);
                } else {
                    tr.line_to(*pt);
                }
            }
            if let Some(first) = pts.first() {
                tr.line_to(*first);
            }
            if let Ok(path) = tr.build() {
                window.paint_path(path, track);
            }
            let steps = ((48.0 * v).ceil() as usize).max(1);
            let mut ac = PathBuilder::stroke(px(thickness));
            let pts2: Vec<Point<Pixels>> = (0..=steps)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2
                        + std::f32::consts::TAU * (i as f32 / 48.0) * v.max(0.01);
                    point(px(cx + rad * a.cos()), px(cy + rad * a.sin()))
                })
                .collect();
            for (i, pt) in pts2.iter().enumerate() {
                if i == 0 {
                    ac.move_to(*pt);
                } else {
                    ac.line_to(*pt);
                }
            }
            if let Ok(path) = ac.build() {
                window.paint_path(path, active);
            }
        },
    )
    .relative()
    .w(px(s))
    .h(px(s))
    .into_any_element()
}

pub fn skeleton_bar(p: &Palette, width: f32, height: f32) -> AnyElement {
    div()
        .w(px(width))
        .h(px(height))
        .rounded(px(height * 0.5))
        .bg(p.fg.opacity(0.10))
        .into_any_element()
}

pub fn state_message_frame(
    p: &Palette,
    title: &str,
    body: &str,
    action: Option<AnyElement>,
) -> AnyElement {
    let mut col = v_flex().items_center().gap(px(10.)).child(
        div()
            .text_color(p.fg)
            .text_size(px(17.))
            .font_weight(crate::fonts::floor_weight(FontWeight::SEMIBOLD))
            .child(title.to_string()),
    );
    if !body.is_empty() {
        col = col.child(
            div()
                .text_color(p.muted)
                .text_size(px(12.))
                .child(body.to_string()),
        );
    }
    if let Some(a) = action {
        col = col.child(a);
    }
    col.into_any_element()
}

pub fn notice_bar_frame(p: &Palette, label: &str) -> AnyElement {
    h_flex()
        .w_full()
        .px(px(14.))
        .py(px(10.))
        .rounded(px(SHAPE_M))
        .bg(p.primary_container)
        .items_center()
        .gap(px(8.))
        .child(
            Icon::new(IconName::Info)
                .with_size(px(16.))
                .text_color(p.on_primary_container),
        )
        .child(
            div()
                .text_color(p.on_primary_container)
                .text_size(px(12.))
                .child(label.to_string()),
        )
        .into_any_element()
}

pub fn cover_art_frame(
    p: &Palette,
    radius: f32,
    path: Option<std::path::PathBuf>,
    fallback_glyph: IconName,
) -> AnyElement {
    if let Some(path) = path {
        img(path)
            .size_full()
            .rounded(px(radius))
            .object_fit(ObjectFit::Cover)
            .into_any_element()
    } else {
        div()
            .size_full()
            .rounded(px(radius))
            .bg(p.hover)
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(fallback_glyph)
                    .with_size(px(24.))
                    .text_color(p.muted),
            )
            .into_any_element()
    }
}

/// PlayerTones/CoverColors: derive readable light/dark page tone triplets from
/// the average RGB of the current cover.
#[derive(Clone, Copy, Debug)]
pub struct PlayerTones {
    pub bg_top: Hsla,
    pub bg_bottom: Hsla,
    pub ink: Hsla,
    pub ink_variant: Hsla,
    pub tray: Hsla,
    pub tray_button: Hsla,
}

pub fn player_tones_from_rgb(rgb: (u8, u8, u8), dark: bool) -> PlayerTones {
    let hex = ((rgb.0 as u32) << 16) | ((rgb.1 as u32) << 8) | rgb.2 as u32;
    let base: Hsla = gpui_kit::rgb(hex).into();
    let max = rgb.0.max(rgb.1).max(rgb.2) as f32;
    let min = rgb.0.min(rgb.1).min(rgb.2) as f32;
    let chroma = (max - min) / 255.0;
    // Desaturate quiet/greyscale covers toward the app's surface tone.
    let base = mix(
        base,
        if dark {
            gpui_kit::rgb(0x1B1F27).into()
        } else {
            gpui_kit::rgb(0xE7ECF6).into()
        },
        (0.35 - chroma).clamp(0.0, 0.35),
    );
    if dark {
        let bg_top = mix(base, gpui_kit::rgb(0x0E1117).into(), 0.72);
        let bg_bottom = mix(base, gpui_kit::rgb(0x151A22).into(), 0.82);
        let ink = mix(gpui_kit::rgb(0xF4F6FB).into(), base, 0.08);
        let ink_variant = ink.opacity(0.72);
        let tray = mix(base, gpui_kit::rgb(0x1C222C).into(), 0.68);
        let tray_button = mix(tray, ink, 0.12);
        PlayerTones {
            bg_top,
            bg_bottom,
            ink,
            ink_variant,
            tray,
            tray_button,
        }
    } else {
        let bg_top = mix(base, gpui_kit::rgb(0xFFFFFF).into(), 0.70);
        let bg_bottom = mix(base, gpui_kit::rgb(0xF4F6FA).into(), 0.82);
        let ink = mix(gpui_kit::rgb(0x18212F).into(), base, 0.18);
        let ink_variant = ink.opacity(0.72);
        let tray = mix(base, gpui_kit::rgb(0xFFFFFF).into(), 0.78);
        let tray_button = mix(tray, ink, 0.10);
        PlayerTones {
            bg_top,
            bg_bottom,
            ink,
            ink_variant,
            tray,
            tray_button,
        }
    }
}

pub fn default_player_tones(_p: &Palette, dark: bool) -> PlayerTones {
    player_tones_from_rgb(if dark { (59, 78, 118) } else { (227, 235, 250) }, dark)
}

/// Avg RGB of a cover PNG for PlayerTones; samples a small grid (no heavy decode
/// beyond one thumbnail read) and returns None if unreadable.
pub fn average_cover_rgb(path: &std::path::Path) -> Option<(u8, u8, u8)> {
    let img = image::open(path).ok()?;
    let rgb = img.to_rgb8();
    let (w, h) = (rgb.width().max(1), rgb.height().max(1));
    let step_x = (w / 12).max(1);
    let step_y = (h / 12).max(1);
    let mut sr = 0u64;
    let mut sg = 0u64;
    let mut sb = 0u64;
    let mut n = 0u64;
    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let px = rgb.get_pixel(x, y);
            sr += px[0] as u64;
            sg += px[1] as u64;
            sb += px[2] as u64;
            n += 1;
            x += step_x;
        }
        y += step_y;
    }
    if n == 0 {
        return None;
    }
    Some(((sr / n) as u8, (sg / n) as u8, (sb / n) as u8))
}

/// Canonical M3E Checkbox: 18px box, 2px border (unchecked) / filled accent
/// (checked), rounded 4, 48px hit row with hover StateLayer.
pub fn checkbox(
    p: &Palette,
    id: &str,
    checked: bool,
    hovered: bool,
    hover_progress: f32,
    label: &str,
) -> Stateful<Div> {
    let mut box_el = div()
        .relative()
        .w(px(18.))
        .h(px(18.))
        .rounded(px(4.))
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center();
    if checked {
        box_el = box_el.bg(p.accent).child(
            Icon::new(IconName::Check)
                .with_size(px(14.))
                .text_color(p.on_accent),
        );
    } else {
        box_el = box_el.bg(p.card).child(widgets::rounded_stroke(
            18.0,
            18.0,
            RoundedRadii::all(4.0),
            2.0,
            p.fg,
        ));
    }
    h_flex()
        .id(id.to_string())
        .relative()
        .h(px(32.))
        .px(px(8.))
        .gap(px(8.))
        .items_center()
        .rounded(px(8.))
        .cursor_pointer()
        .child(widgets::state_layer_overlay_radius_bounds(
            8.0,
            p.fg,
            hovered,
            hover_progress,
        ))
        .child(box_el)
        .child(
            div()
                .text_color(p.fg)
                .text_size(px(12.5))
                .child(label.to_string()),
        )
}

/// Canonical M3E RadioButton: 18px ring + 8px inner dot, 32px hit row.
pub fn radio_button(
    p: &Palette,
    id: &str,
    selected: bool,
    hovered: bool,
    hover_progress: f32,
    label: &str,
) -> Stateful<Div> {
    let mut ring = div()
        .relative()
        .w(px(18.))
        .h(px(18.))
        .rounded(px(9.))
        .flex()
        .items_center()
        .justify_center();
    ring = ring.child(widgets::rounded_stroke(
        18.0,
        18.0,
        RoundedRadii::all(9.0),
        2.0,
        if selected { p.accent } else { p.muted },
    ));
    if selected {
        ring = ring.child(div().w(px(8.)).h(px(8.)).rounded(px(4.)).bg(p.accent));
    }
    h_flex()
        .id(id.to_string())
        .relative()
        .h(px(32.))
        .px(px(8.))
        .gap(px(8.))
        .items_center()
        .rounded(px(8.))
        .cursor_pointer()
        .child(widgets::state_layer_overlay_radius_bounds(
            8.0,
            p.fg,
            hovered,
            hover_progress,
        ))
        .child(ring)
        .child(
            div()
                .text_color(p.fg)
                .text_size(px(12.5))
                .child(label.to_string()),
        )
}

pub fn tooltip_frame(p: &Palette, id: &str, label: &str) -> AnyElement {
    div()
        .id(id.to_string())
        .w(px(148.))
        .px(px(10.))
        .py(px(6.))
        .rounded(px(8.))
        .bg(p.floating)
        .shadow(crate::floating_shadow(p))
        .child(
            div()
                .text_color(p.fg)
                .text_size(px(11.5))
                .child(label.to_string()),
        )
        .into_any_element()
}

pub fn text_field_frame(
    p: &Palette,
    id: &str,
    text: &str,
    focused: bool,
    width: f32,
) -> Stateful<Div> {
    let radii = RoundedRadii::all(SHAPE_M);
    let mut root = div()
        .id(id.to_string())
        .relative()
        .w(px(width))
        .h(px(40.))
        .flex()
        .items_center()
        .px(px(12.))
        .gap(px(8.))
        .rounded(px(SHAPE_M))
        .bg(p.card)
        .cursor_pointer()
        .child(widgets::rounded_stroke(
            width,
            40.0,
            radii,
            if focused { 2.0 } else { 1.0 },
            if focused {
                p.accent
            } else {
                p.muted.opacity(0.42)
            },
        ))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .text_color(p.fg)
                .text_size(px(12.5))
                .truncate()
                .child(text.to_string()),
        );
    if focused {
        root = root.child(div().w(px(2.)).h(px(16.)).rounded(px(1.)).bg(p.accent));
    }
    root
}

pub fn page_stack_preview(p: &Palette, id: &str, page: usize, depth: usize) -> AnyElement {
    let mut stack = div().id(id.to_string()).relative().w(px(120.)).h(px(66.));
    for i in (0..depth.max(1)).rev() {
        let off = i as f32 * 5.0;
        stack = stack.child(
            div()
                .absolute()
                .left(px(off))
                .top(px(off))
                .w(px(92.))
                .h(px(52.))
                .rounded(px(10.))
                .bg(if i == page {
                    p.primary_container
                } else {
                    p.card
                })
                .child(
                    div()
                        .p(px(6.))
                        .text_color(p.muted)
                        .text_size(px(10.))
                        .child(format!("Page {}", i + 1)),
                ),
        );
    }
    div()
        .relative()
        .w(px(120.))
        .h(px(66.))
        .child(stack)
        .child(
            div()
                .absolute()
                .right(px(0.))
                .bottom(px(0.))
                .px(px(6.))
                .py(px(2.))
                .rounded(px(6.))
                .bg(p.accent)
                .text_color(p.on_accent)
                .text_size(px(10.))
                .child(format!("active P{}", page + 1)),
        )
        .into_any_element()
}

/// Canonical volume slider entry (CirrusMusic Slider.qml semantics).
/// Callers pass value/drag state only; colors and handle geometry live here.
pub fn volume_slider(
    p: &Palette,
    id: &str,
    width: f32,
    value: f32,
    dragging: bool,
) -> Stateful<Div> {
    let inactive = p.muted.opacity(0.38);
    widgets::volume_slider_surface(
        id,
        width,
        24.0,
        value.clamp(0.0, 1.0),
        dragging,
        p.accent,
        inactive,
        p.muted,
    )
}

/// Canonical wave seek slider entry (CirrusMusic Slider.qml): no track-wide
/// ripple/StateLayer; pressed feedback is the 2->4px handle width only.
pub fn wave_slider(
    p: &Palette,
    id: &str,
    width: Option<f32>,
    height: f32,
    pos: f32,
    pressed: bool,
    wave_amp: f32,
    wave_t: f32,
    loading_fill: Option<AnyElement>,
) -> Stateful<Div> {
    let inactive = p.muted.opacity(0.38);
    widgets::wave_slider_surface(widgets::WaveSliderSpec {
        id,
        width,
        height,
        pos: pos.clamp(0.0, 1.0),
        pressed,
        wave_amp,
        wave_t,
        active: p.accent,
        inactive,
        dot: inactive,
        ripple: div().into_any_element(),
        loading_fill,
    })
}

// ---------------------------------------------------------------------------
// ConnectedButtonGroup (CirrusMusic ui/controls/ConnectedButtonGroup.qml +
// Button.qml): canonical colors, 2px gap, outer ends h/2, toggled inner h/2,
// unselected inner 8, pressed inner 4, +15% press expansion, 4px inner padding.
// Callers only pass active / pressed / selection / hover / focus / ripple.
// ---------------------------------------------------------------------------

pub const CONNECTED_GROUP_GAP: f32 = 2.0;
pub const CONNECTED_GROUP_EXPAND_PCT: f32 = 15.0;
pub const CONNECTED_GROUP_INNER_RADIUS: f32 = 8.0;
pub const CONNECTED_GROUP_PRESSED_RADIUS: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectedGroupPos {
    Alone,
    First,
    Middle,
    Last,
}

impl ConnectedGroupPos {
    pub fn from_index(ix: usize, n: usize) -> Self {
        if n <= 1 {
            Self::Alone
        } else if ix == 0 {
            Self::First
        } else if ix + 1 == n {
            Self::Last
        } else {
            Self::Middle
        }
    }
}

/// CirrusMusic `groupButtonRadius` for a single group tab (without animation):
/// outer edges stay fully round; inner edges follow h/2 when toggled, 4 while
/// pressed, otherwise 8.
pub fn connected_group_radii(
    h: f32,
    pos: ConnectedGroupPos,
    active: bool,
    pressed: bool,
) -> RoundedRadii {
    let outer = h * 0.5;
    let inner = if active {
        outer
    } else if pressed {
        CONNECTED_GROUP_PRESSED_RADIUS
    } else {
        CONNECTED_GROUP_INNER_RADIUS
    };
    let left_inner = matches!(pos, ConnectedGroupPos::Middle | ConnectedGroupPos::Last);
    let right_inner = matches!(pos, ConnectedGroupPos::Middle | ConnectedGroupPos::First);
    RoundedRadii {
        top_left: if left_inner { inner } else { outer },
        bottom_left: if left_inner { inner } else { outer },
        top_right: if right_inner { inner } else { outer },
        bottom_right: if right_inner { inner } else { outer },
    }
}

pub struct ConnectedGroupTabSpec<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub width: f32,
    pub height: f32,
    pub position: ConnectedGroupPos,
    pub active: bool,
    pub pressed: bool,
    /// Animated selection value 0..1 (checkable Filled Button.qml color rule).
    pub selection: f32,
    pub hovered: bool,
    pub hover_progress: f32,
    pub focused: bool,
    pub enabled: bool,
    pub ripple: AnyElement,
}

pub fn connected_group_tab_surface(p: &Palette, spec: ConnectedGroupTabSpec<'_>) -> Stateful<Div> {
    let h = spec.height.max(1.0);
    let w = spec.width.max(h);
    let radii =
        connected_group_radii(h, spec.position, spec.active, spec.pressed).clamped_for(w, h);
    let (bg, fg) = button_colors(
        p,
        ButtonVariant::Filled,
        true,
        spec.enabled,
        spec.selection,
        None,
        None,
    );
    let label_weight = if spec.active {
        FontWeight::MEDIUM
    } else {
        FontWeight::NORMAL
    };
    widgets::button_m3e_surface(M3eButtonSpec {
        id: spec.id,
        label: spec.label,
        icon: None,
        trailing_icon: None,
        w,
        h,
        radii,
        bg,
        fg,
        state_color: fg,
        icon_size: 18.0,
        font_size: 12.5,
        font_weight: label_weight,
        hovered: spec.hovered && spec.enabled,
        hover_progress: spec.hover_progress,
        focused: spec.focused,
        pressed: spec.pressed,
        enabled: spec.enabled,
        outline: None,
        ripple: spec.ripple,
        focus_color: p.accent,
    })
}

/// Canonical Reveal wrapper: keeps the content mounted and animates only the
/// canonical 0..1 progress; callers pass the already-built content element.
pub fn reveal_frame_progress(
    p: &Palette,
    id: &str,
    progress: f32,
    content: gpui_kit::AnyElement,
) -> gpui_kit::AnyElement {
    let t = progress.clamp(0.0, 1.0);
    div()
        .id(id.to_string())
        .relative()
        .opacity(t)
        .h(px(18.0 * t))
        .overflow_hidden()
        .text_color(p.muted)
        .text_size(px(11.))
        .child(content)
        .into_any_element()
}

pub fn reveal_frame(
    p: &Palette,
    id: &str,
    open: bool,
    content: gpui_kit::AnyElement,
) -> gpui_kit::AnyElement {
    reveal_frame_progress(p, id, if open { 1.0 } else { 0.0 }, content)
}

/// Canonical CoverHandoff progress normalizer (single 0..1 progress).
pub fn cover_handoff_progress(p: f32) -> f32 {
    p.clamp(0.0, 1.0)
}

/// Shared mini→full cover handoff interpolator used by both the real player
/// transition and the Gallery CoverHandoff demo.
pub fn cover_handoff_lerp(from: f32, to: f32, p: f32) -> f32 {
    from + (to - from) * cover_handoff_progress(p)
}

/// PlaybackClock formatter (m:ss / mm:ss).
pub fn format_playback_clock(secs: f64) -> String {
    let total = secs.max(0.0).round() as u64;
    format!("{:02}:{:02}", total / 60, total % 60)
}

#[cfg(test)]
mod tests {
    use super::{button_size_metrics, nav_item_indicator, player_tones_from_rgb, ButtonSize};

    #[test]
    fn cirrus_button_size_table_matches_qml() {
        let (h, pad, icon, gap, sq, pressed, ow, fs, w) = button_size_metrics(ButtonSize::Small);
        assert_eq!(
            (h, pad, icon, gap, sq, pressed, ow, fs, w),
            (32., 12., 20., 4., 12., 8., 1., 14., 500)
        );
        let (h, pad, icon, gap, sq, pressed, ow, fs, w) = button_size_metrics(ButtonSize::Large);
        assert_eq!(
            (h, pad, icon, gap, sq, pressed, ow, fs, w),
            (56., 24., 24., 8., 16., 12., 1., 16., 500)
        );
    }

    #[test]
    fn nav_indicator_geometry_matches_design() {
        let (x, y, w, h, item_h) = nav_item_indicator(0.0, 56.0, 176.0, 20.0);
        assert_eq!((x, y, w, h, item_h), (20.0, 6.0, 56.0, 32.0, 64.0));
        let (_, y, w, h, item_h) = nav_item_indicator(1.0, 56.0, 176.0, 20.0);
        assert_eq!((y, w, h, item_h), (0.0, 176.0, 56.0, 56.0));
    }

    #[test]
    fn player_tones_follow_cover_and_mode() {
        let light = player_tones_from_rgb((180, 90, 60), false);
        let dark = player_tones_from_rgb((180, 90, 60), true);
        assert!(light.bg_top.l > dark.bg_top.l);
        assert!(light.ink.l < dark.ink.l);
        assert!(light.ink_variant.a < 1.0);
    }
}
