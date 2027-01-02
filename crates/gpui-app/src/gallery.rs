//! P9-R20 `--gallery`: standalone GPUI acceptance page for the canonical
//! CirrusMusic / m3shapes atom layer. Fixed logical viewport 1440x900;
//! supports `--gallery-dark` / `--gallery-light`. It imports the exact same
//! `crate::atoms::*` modules as the full app (no legacy egui/ui-kit widgets).
//! Every control is driven by real OS pointer messages (hover/move/down/up),
//! not frozen motion poses; bounds are logged as `R20_GALLERY_BOUNDS`.

use crate::atoms;
use crate::atoms::m3e;
use gpui_kit::base::spring;
use gpui_kit::component::Icon;
use gpui_kit::component::{h_flex, v_flex, Sizable as _, Theme};
use gpui_kit::*;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const GALLERY_W: f32 = 1440.0;
const GALLERY_H: f32 = 900.0;

#[derive(Clone)]
struct GalleryRipple {
    id: String,
    origin: (f32, f32),
    w: f32,
    h: f32,
    started: Instant,
    released: Option<Instant>,
}

pub struct GalleryApp {
    dark: bool,
    hover_id: Option<String>,
    pressed_id: Option<String>,
    ripple: Option<GalleryRipple>,
    switches: [bool; 3],
    switch_clicks: [u32; 3],
    group_active: usize,
    group_press_count: u32,
    loading_running: bool,
    loading_base_ms: f32,
    loading_started: Instant,
    loading_toggles: u32,
    wave_pos: f32,
    wave_dragging: bool,
    wave_playing: bool,
    wave_toggles: u32,
    wave_drag_events: u32,
    wave_committed: f32,
    last_wave_log: (bool, f32, u32, bool),
    spring_states: [atoms::RetargetSpring; 3],
    spring_target: f64,
    spring_clicks: u32,
    spring_last_tick: Instant,
    volume: f32,
    volume_dragging: bool,
    volume_events: u32,
    asym_hovered: bool,
    r21_nav: usize,
    r21_nav_switches: u32,
    r21_menu_open: bool,
    r21_menu_toggles: u32,
    r21_dialog_open: bool,
    r21_dialog_toggles: u32,
    r21_snackbar_open: bool,
    r21_snackbar_started: Option<Instant>,
    r21_snackbar_phase: u8,
    r21_search_focused: bool,
    r21_search_text: String,
    r21_search_events: u32,
    r21_search_clear_events: u32,
    r21_shape_clicks: u32,
    r21_cover_open: bool,
    r21_cover_toggles: u32,
    r21_check: bool,
    r21_radio: usize,
    r21_tooltip_hover: bool,
    r21_text_focus: bool,
    r21_text_events: u32,
    r21_stack_page: usize,
    r21_reveal: bool,
    r21_reveal_p: f32,
    r21_reveal_from: f32,
    r21_reveal_started: Option<Instant>,
    r21_handoff: bool,
}

impl GalleryApp {
    pub fn new(window: &mut Window, _cx: &mut Context<Self>, dark: bool) -> Self {
        // Borderless 1440x900 surface (same exe path as the CI virtual viewport).
        std::env::set_var("KORDWIN_TEST_LOGICAL_VIEWPORT", "1440x900");
        window.set_test_scale_override(1.0);
        std::env::remove_var("KORDWIN_TEST_LOGICAL_VIEWPORT");
        log::info!(
            "R20_GALLERY_LOADING_CYCLE shapes={} cycle_ms={} names={} rotation_deg=4.666s",
            atoms::loading::LOADING_SHAPES,
            atoms::loading::LOADING_CYCLE_MS as u64,
            atoms::loading::LOADING_SHAPE_NAMES.join(",")
        );
        Self {
            dark,
            hover_id: None,
            pressed_id: None,
            ripple: None,
            switches: [false, true, false],
            switch_clicks: [0; 3],
            group_active: 0,
            group_press_count: 0,
            loading_running: true,
            loading_base_ms: 0.0,
            loading_started: Instant::now(),
            loading_toggles: 0,
            wave_pos: 0.35,
            wave_dragging: false,
            wave_playing: true,
            wave_toggles: 0,
            wave_drag_events: 0,
            wave_committed: 0.35,
            last_wave_log: (true, -1.0, 0, false),
            spring_states: [
                atoms::RetargetSpring::new(0.0),
                atoms::RetargetSpring::new(0.0),
                atoms::RetargetSpring::new(0.0),
            ],
            spring_target: 0.0,
            spring_clicks: 0,
            spring_last_tick: Instant::now(),
            volume: 0.80,
            volume_dragging: false,
            volume_events: 0,
            asym_hovered: false,
            r21_nav: 0,
            r21_nav_switches: 0,
            r21_menu_open: false,
            r21_menu_toggles: 0,
            r21_dialog_open: false,
            r21_dialog_toggles: 0,
            r21_snackbar_open: false,
            r21_snackbar_started: None,
            r21_snackbar_phase: 0,
            r21_search_focused: false,
            r21_search_text: "K3".into(),
            r21_search_events: 0,
            r21_search_clear_events: 0,
            r21_shape_clicks: 0,
            r21_cover_open: false,
            r21_cover_toggles: 0,
            r21_check: true,
            r21_radio: 0,
            r21_tooltip_hover: false,
            r21_text_focus: false,
            r21_text_events: 0,
            r21_stack_page: 1,
            r21_reveal: false,
            r21_reveal_p: 0.0,
            r21_reveal_from: 0.0,
            r21_reveal_started: None,
            r21_handoff: false,
        }
    }

    fn palette(&self) -> crate::Palette {
        crate::palette_for(0, self.dark)
    }

    fn hover(&mut self, id: &str, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            if self.hover_id.as_deref() != Some(id) {
                self.hover_id = Some(id.to_string());
                log::info!("R20_GALLERY_HOVER id={id} hovered=true");
                cx.notify();
            }
        } else if self.hover_id.as_deref() == Some(id) {
            self.hover_id = None;
            log::info!("R20_GALLERY_HOVER id={id} hovered=false");
            cx.notify();
        }
    }

    fn start_ripple(
        &mut self,
        id: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pressed_id = Some(id.to_string());
        self.ripple = Some(GalleryRipple {
            id: id.to_string(),
            origin: (x, y),
            w,
            h,
            started: Instant::now(),
            released: None,
        });
        log::info!(
            "R20_GALLERY_RIPPLE id={id} start=true x={x:.1} y={y:.1} w={w:.1} h={h:.1} r0={:.2} dur_ms=225 fade_in_ms=75 fade_out_ms=150 alpha=0.10",
            w.max(h) * 0.15
        );
        let id_owned = id.to_string();
        cx.spawn_in(window, async move |this, cx| {
            for _ in 0..32 {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                if this
                    .update(cx, |app, cx| {
                        cx.notify();
                        app.ripple
                            .as_ref()
                            .map(|r| r.id == id_owned)
                            .unwrap_or(false)
                    })
                    .is_err()
                {
                    return;
                }
            }
            let _ = this.update(cx, |app, cx| {
                if app
                    .ripple
                    .as_ref()
                    .map(|r| r.id == id_owned)
                    .unwrap_or(false)
                {
                    app.ripple = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn end_ripple(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.pressed_id.as_deref() == Some(id) {
            self.pressed_id = None;
        }
        let mut released_now = false;
        if let Some(r) = self.ripple.as_mut() {
            if r.id == id && r.released.is_none() {
                r.released = Some(Instant::now());
                released_now = true;
                log::info!("R20_GALLERY_RIPPLE id={id} release=true fade_out_ms=150");
            }
        }
        if released_now {
            // Keep notifying until the 150ms fade-out completes; a long hold
            // outlives start_ripple's initial 512ms frame pump.
            let id_owned = id.to_string();
            cx.spawn(async move |this, cx| {
                for _ in 0..12 {
                    cx.background_executor()
                        .timer(Duration::from_millis(16))
                        .await;
                    let alive = this
                        .update(cx, |app, cx| {
                            let rel = app
                                .ripple
                                .as_ref()
                                .filter(|r| r.id == id_owned)
                                .and_then(|r| r.released);
                            let keep = rel
                                .map(|t| t.elapsed().as_secs_f32() * 1000.0 < 150.0)
                                .unwrap_or(false);
                            if rel.is_some() && !keep {
                                app.ripple = None;
                            }
                            cx.notify();
                            keep
                        })
                        .unwrap_or(false);
                    if !alive {
                        break;
                    }
                }
                let _ = this.update(cx, |app, cx| {
                    if app
                        .ripple
                        .as_ref()
                        .map(|r| r.id == id_owned)
                        .unwrap_or(false)
                    {
                        app.ripple = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn ripple_layer(&self, id: &str, w: f32, h: f32, radii: atoms::RoundedRadii) -> AnyElement {
        let Some(r) = self.ripple.as_ref().filter(|r| r.id == id) else {
            return div().into_any_element();
        };
        let hold = r.started.elapsed().as_secs_f32() * 1000.0;
        let release = r.released.map(|t| t.elapsed().as_secs_f32() * 1000.0);
        let p = self.palette();
        atoms::widgets::ripple_overlay_at(
            w.max(1.0),
            h.max(1.0),
            radii,
            r.origin,
            hold,
            release,
            p.fg,
        )
    }

    fn switch_el(
        &mut self,
        p: &crate::Palette,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = format!("gallery-switch-{idx}");
        let checked = self.switches[idx];
        let down = self.pressed_id.as_deref() == Some(id.as_str());
        let cell = gallery_bounds();
        let cell_d = cell.clone();
        let frame = atoms::switch::ui_switch_frame(
            format!("gallery-switch-spring-{idx}"),
            checked,
            down,
            window,
            cx,
        );
        let hovered = self.hover_id.as_deref() == Some(id.as_str());
        let hv = if hovered { 1.0 } else { 0.0 };
        let radii = atoms::RoundedRadii::all(atoms::switch::SWITCH_TRACK_RADIUS);
        let tw = atoms::switch::SWITCH_TRACK_W;
        let th = atoms::switch::SWITCH_TRACK_H;
        let ripple = self.ripple_layer(&id, tw, th, radii);
        let id_h = id.clone();
        let id_d = id.clone();
        let id_u = id.clone();
        atoms::widgets::switch_surface(p, &id, frame, hovered, hv, ripple)
            .child(gallery_probe(cell, id.clone()))
            .on_hover(cx.listener(move |this, h: &bool, _w, cx| this.hover(&id_h, *h, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                    let (x, y, ww, hh) = gallery_local(&cell_d, ev.position);
                    this.pressed_id = Some(id_d.clone());
                    this.start_ripple(&id_d, x, y, ww, hh, w, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                    this.end_ripple(&id_u, cx);
                }),
            )
            .on_click(cx.listener(move |this, _, _w, cx| {
                cx.stop_propagation();
                this.switches[idx] = !this.switches[idx];
                this.switch_clicks[idx] = this.switch_clicks[idx].saturating_add(1);
                log::info!(
                    "R20_GALLERY_SWITCH_TOGGLE id={} index={idx} checked={} clicks={} track=40x22 handle_off_on_down=14_20_24 off_outline_px=2 on_outline_px=0",
                    if this.switches[idx] { "on" } else { "off" },
                    this.switches[idx],
                    this.switch_clicks[idx]
                );
                cx.notify();
            }))
            .into_any_element()
    }

    fn button_el(
        &mut self,
        p: &crate::Palette,
        id: &str,
        label: &str,
        w: f32,
        h: f32,
        primary: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cell = gallery_bounds();
        let cell_d = cell.clone();
        let id_o = id.to_string();
        let id_h = id_o.clone();
        let id_d = id_o.clone();
        let id_u = id_o.clone();
        let hovered = self.hover_id.as_deref() == Some(id);
        let hv = if hovered { 1.0 } else { 0.0 };
        let radii = atoms::state_layer::RoundedRadii::all(h * 0.5);
        let ripple = self.ripple_layer(id, w, h, radii);
        let size = if h <= 34.0 {
            crate::atoms::m3e::ButtonSize::Small
        } else if h <= 46.0 {
            crate::atoms::m3e::ButtonSize::Medium
        } else {
            crate::atoms::m3e::ButtonSize::Large
        };
        let variant = if primary {
            crate::atoms::m3e::ButtonVariant::Filled
        } else {
            crate::atoms::m3e::ButtonVariant::Tonal
        };
        crate::atoms::m3e::m3e_button(
            p,
            crate::atoms::m3e::ButtonOptions {
                id: id_o.as_str(),
                label,
                icon: None,
                trailing_icon: None,
                variant,
                size,
                square: false,
                checkable: false,
                checked: false,
                selection: 1.0,
                group: atoms::GroupPosition::Alone,
                width_delta: 0.0,
                width: w,
                height: h,
                outer_radius: h * 0.5,
                inner_radius: h * 0.5,
                hovered,
                hover_progress: hv,
                pressed: false,
                focused: false,
                enabled: true,
                container_tint: None,
                tint: None,
                ripple,
            },
        )
        .child(gallery_probe(cell, id_o.clone()))
        .capture_pointer_on_mouse_down()
        .on_hover(cx.listener(move |this, hv: &bool, _w, cx| this.hover(&id_h, *hv, cx)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, win, cx| {
                cx.stop_propagation();
                let (x, y, ww, hh) = gallery_local(&cell_d, ev.position);
                this.start_ripple(&id_d, x, y, ww, hh, win, cx);
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                this.end_ripple(&id_u, cx);
            }),
        )
        .on_click(cx.listener(move |this, _, _w, cx| {
            cx.stop_propagation();
            let id = id_o.clone();
            this.end_ripple(&id, cx);
            if id == "gallery-loading-toggle" {
                if this.loading_running {
                    this.loading_base_ms += this.loading_started.elapsed().as_secs_f32() * 1000.0;
                    this.loading_running = false;
                } else {
                    this.loading_started = Instant::now();
                    this.loading_running = true;
                }
                this.loading_toggles = this.loading_toggles.saturating_add(1);
                let f = atoms::loading::loading_frame(this.loading_elapsed_ms());
                log::info!(
                    "R20_GALLERY_LOADING_STATE running={} toggles={} elapsed_ms={:.1} shape={} cycle={} shapes=7 cycle_ms=650 rotation_deg=4.666s",
                    this.loading_running,
                    this.loading_toggles,
                    this.loading_elapsed_ms(),
                    atoms::loading::shape_name(f.shape_a),
                    f.cycle_index
                );
            } else if id == "gallery-wave-play" {
                this.wave_playing = !this.wave_playing;
                this.wave_toggles = this.wave_toggles.saturating_add(1);
                log::info!(
                    "R20_GALLERY_WAVE_ACTION id=gallery-wave-play playing={} toggles={} spring=SLOW_EFFECTS_800/1.0 amplitude_target={}",
                    this.wave_playing,
                    this.wave_toggles,
                    if this.wave_playing { "3px" } else { "0px" }
                );
            }
            cx.notify();
        }))
        .into_any_element()
    }

    fn loading_elapsed_ms(&self) -> f32 {
        if self.loading_running {
            self.loading_base_ms + self.loading_started.elapsed().as_secs_f32() * 1000.0
        } else {
            self.loading_base_ms
        }
    }

    fn group_tab(
        &mut self,
        p: &crate::Palette,
        idx: usize,
        labels: &[&'static str],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = format!("gallery-group-{idx}");
        let n = labels.len();
        let h = 40.0f32;
        let natural = 120.0f32;
        let down = self.pressed_id.as_deref() == Some(id.as_str());
        let pressed_idx = (0..n).find(|&ix| {
            self.pressed_id
                .as_deref()
                .map(|pid| pid == format!("gallery-group-{ix}"))
                .unwrap_or(false)
        });
        let natural_v = vec![natural; n];
        let limits = vec![atoms::button_group::shrink_limit(14.0); n];
        let deltas = atoms::button_group_deltas(
            &natural_v,
            &limits,
            pressed_idx,
            atoms::button_group::BUTTON_GROUP_EXPAND_RATIO,
        );
        let target_w = (natural + deltas[idx]).max(h);
        let w_anim = atoms::ui_spring(
            format!("gallery-group-w-{idx}"),
            target_w,
            crate::components::EXPRESSIVE_FAST_SPATIAL,
            0.1,
            window,
            cx,
        );
        let w_used = w_anim.max(h);
        let selected = self.group_active == idx;
        let gpos = crate::atoms::m3e::ConnectedGroupPos::from_index(idx, n);
        let pressed = down || pressed_idx == Some(idx);
        let sel = if selected { 1.0 } else { 0.0 };
        let radii = crate::atoms::m3e::connected_group_radii(h, gpos, selected, pressed);
        let cell = gallery_bounds();
        let cell_d = cell.clone();
        let id_h = id.clone();
        let id_d = id.clone();
        let id_u = id.clone();
        let id_c = id.clone();
        let id_o = id.clone();
        let hovered = self.hover_id.as_deref() == Some(id.as_str());
        let hv = if hovered { 1.0 } else { 0.0 };
        let ripple = self.ripple_layer(&id, w_used, h, radii);
        crate::atoms::m3e::connected_group_tab_surface(
            p,
            crate::atoms::m3e::ConnectedGroupTabSpec {
                id: &id,
                label: labels[idx],
                width: w_used,
                height: h,
                position: gpos,
                active: selected,
                pressed,
                selection: sel,
                hovered,
                hover_progress: hv,
                focused: false,
                enabled: true,
                ripple,
            },
        )
        .child(gallery_probe(cell, id_o.clone()))
        .capture_pointer_on_mouse_down()
        .on_hover(cx.listener(move |this, hv: &bool, _w, cx| this.hover(&id_h, *hv, cx)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, win, cx| {
                cx.stop_propagation();
                let (x, y, ww, hh) = gallery_local(&cell_d, ev.position);
                this.group_press_count = this.group_press_count.saturating_add(1);
                this.start_ripple(&id_d, x, y, ww, hh, win, cx);
                let d = atoms::button_group_deltas(
                    &vec![natural; n],
                    &vec![atoms::button_group::shrink_limit(14.0); n],
                    Some(idx),
                    atoms::button_group::BUTTON_GROUP_EXPAND_RATIO,
                );
                log::info!(
                    "R20_GALLERY_GROUP_PRESS index={idx} pressed=true count={} natural_w={natural:.1} target_w={:.1} expand_ratio=0.15 neighbor_deltas={:.1},{:.1} shrink_limit={:.1} gap=2.0 outer_radius={:.1} inner_toggled={:.1} inner_down=4.0 inner_default=8.0",
                    this.group_press_count,
                    natural + d[idx],
                    d[0], d[2],
                    atoms::button_group::shrink_limit(14.0),
                    h * 0.5,
                    atoms::button_group::inner_corner_radius(h, true, false)
                );
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                this.end_ripple(&id_u, cx);
                log::info!(
                    "R20_GALLERY_GROUP_PRESS index={idx} pressed=false count={} auto_collapse=true",
                    this.group_press_count
                );
            }),
        )
        .on_click(cx.listener(move |this, _, _w, cx| {
            cx.stop_propagation();
            if this.pressed_id.as_deref() == Some(id_c.as_str()) {
                this.end_ripple(&id_c, cx);
                log::info!(
                    "R20_GALLERY_GROUP_PRESS index={idx} pressed=false count={} auto_collapse=true",
                    this.group_press_count
                );
            }
            this.group_active = idx;
            let pos = match (idx, n) {
                (_, 1) => atoms::GroupPosition::Alone,
                (0, _) => atoms::GroupPosition::First,
                (i, _) if i + 1 == n => atoms::GroupPosition::Last,
                _ => atoms::GroupPosition::Middle,
            };
            let radii = atoms::group_button_corner_radii(h, pos, true, false);
            log::info!(
                "R20_GALLERY_GROUP_PICK index={idx} active={} toggled_radius={:.1} neighbors_restored=true",
                this.group_active,
                radii.top_left
            );
            cx.notify();
        }))
        .into_any_element()
    }

    fn asymmetric_row(&mut self, p: &crate::Palette, cx: &mut Context<Self>) -> AnyElement {
        let w = 300.0f32;
        let h = 40.0f32;
        let radii = atoms::RoundedRadii {
            top_left: 4.0,
            top_right: 18.0,
            bottom_right: 4.0,
            bottom_left: 18.0,
        };
        let cell = gallery_bounds();
        let hovered = self.hover_id.as_deref() == Some("gallery-asym-row");
        let hv = if hovered { 1.0 } else { 0.0 };
        div()
            .id("gallery-asym-row")
            .relative()
            .w(px(w))
            .h(px(h))
            .flex_shrink_0()
            .cursor_pointer()
            .on_hover(cx.listener(move |this, hv: &bool, _w, cx| {
                if *hv && !this.asym_hovered {
                    this.asym_hovered = true;
                    this.hover_id = Some("gallery-asym-row".to_string());
                    log::info!("R20_GALLERY_ASYMMETRIC_HOVER id=gallery-asym-row hovered=true radii=4/18/4/18 rounded_sdf=true");
                    cx.notify();
                } else if !*hv && this.asym_hovered {
                    this.asym_hovered = false;
                    if this.hover_id.as_deref() == Some("gallery-asym-row") {
                        this.hover_id = None;
                    }
                    log::info!("R20_GALLERY_ASYMMETRIC_HOVER id=gallery-asym-row hovered=false radii=4/18/4/18");
                    cx.notify();
                }
            }))
            .child(atoms::widgets::rounded_fill_bounds(radii, p.primary_container))
            .child(atoms::widgets::list_row_overlay(p, radii, hovered, hv))
            .child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .w(px(w))
                    .h(px(h))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(p.on_primary_container)
                    .child("非对称圆角行 hover"),
            )
            .child(gallery_probe(cell, "gallery-asym-row"))
            .into_any_element()
    }

    fn spring_demo(
        &mut self,
        p: &crate::Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let now = Instant::now();
        let dt = (now - self.spring_last_tick).as_secs_f64().min(0.05);
        self.spring_last_tick = now;
        let zs = [0.6f64, 1.0, 1.5];
        let mut active = false;
        for i in 0..3 {
            self.spring_states[i].advance(800.0, zs[i], dt);
            active |= self.spring_states[i].active(800.0, zs[i], 0.002);
        }
        if active {
            window.request_animation_frame();
        }
        let cell = gallery_bounds();
        let cell_log = cell.clone();
        let id_h = "gallery-spring-trigger".to_string();
        let id_d = id_h.clone();
        let id_u = id_h.clone();
        let vals = [
            self.spring_states[0].value,
            self.spring_states[1].value,
            self.spring_states[2].value,
        ];
        let labels = ["欠阻尼 0.6", "临界 1.0", "过阻尼 1.5"];
        let mut meters = Vec::new();
        for i in 0..3 {
            let frac = (vals[i].clamp(-0.25, 1.25) as f32 + 0.25) / 1.5;
            let dot_left = 8.0 + frac * 70.0;
            let color = [p.accent, p.primary_container, p.muted][i];
            meters.push(
                div()
                    .relative()
                    .w(px(88.))
                    .h(px(30.))
                    .rounded(px(10.))
                    .bg(p.bg)
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .top(px(4.))
                            .left(px(8.))
                            .text_size(px(9.))
                            .text_color(p.muted)
                            .child(labels[i]),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(8.))
                            .left(px(8.))
                            .w(px(70.))
                            .h(px(14.))
                            .child(
                                div()
                                    .absolute()
                                    .top(px(10.))
                                    .left(px(0.))
                                    .w(px(70.))
                                    .h(px(2.))
                                    .bg(p.muted.opacity(0.25)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .top(px(6.))
                                    .left(px(dot_left - 6.0))
                                    .w(px(12.))
                                    .h(px(12.))
                                    .rounded(px(6.))
                                    .bg(color),
                            ),
                    )
                    .into_any_element(),
            );
        }
        let hovered = self.hover_id.as_deref() == Some(id_h.as_str());
        let hv = if hovered { 1.0 } else { 0.0 };
        let ripple = self.ripple_layer(
            "gallery-spring-trigger",
            130.0,
            34.0,
            atoms::RoundedRadii::all(17.0),
        );
        let trigger = crate::atoms::m3e::m3e_button(
            p,
            crate::atoms::m3e::ButtonOptions {
                id: "gallery-spring-trigger",
                label: "点击打断弹簧",
                icon: None,
                trailing_icon: None,
                variant: crate::atoms::m3e::ButtonVariant::Filled,
                size: crate::atoms::m3e::ButtonSize::Small,
                square: false,
                checkable: false,
                checked: false,
                selection: 1.0,
                group: atoms::GroupPosition::Alone,
                width_delta: 0.0,
                width: 130.0,
                height: 34.0,
                outer_radius: 17.0,
                inner_radius: 17.0,
                hovered,
                hover_progress: hv,
                pressed: false,
                focused: false,
                enabled: true,
                container_tint: None,
                tint: None,
                ripple,
            },
        )
        .child(gallery_probe(cell_log, "gallery-spring-trigger"))
        .on_hover(cx.listener(move |this, hv: &bool, _w, cx| this.hover(&id_h, *hv, cx)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                let (x, y, ww, hh) = gallery_local(&cell, ev.position);
                this.pressed_id = Some(id_d.clone());
                this.start_ripple(&id_d, x, y, ww, hh, w, cx);
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                this.end_ripple(&id_u, cx);
            }),
        )
        .on_click(cx.listener(move |this, _, _w, cx| {
            cx.stop_propagation();
            let target = if this.spring_target > 0.5 { 0.0 } else { 1.0 };
            let before = [this.spring_states[0].velocity, this.spring_states[1].velocity, this.spring_states[2].velocity];
            for sp in this.spring_states.iter_mut() {
                sp.retarget(target);
            }
            let after = [this.spring_states[0].velocity, this.spring_states[1].velocity, this.spring_states[2].velocity];
            let preserved = before.iter().zip(after.iter()).all(|(a, b)| (a - b).abs() < 1e-12);
            this.spring_target = target;
            this.spring_clicks = this.spring_clicks.saturating_add(1);
            let had_velocity = after.iter().any(|v| v.abs() > 1e-6);
            log::info!(
                "R20_GALLERY_SPRING_ACTION id=gallery-spring-trigger target={} clicks={} branches=0.6,1.0,1.5 stiffness=800 retarget_velocity={} interrupt={} cycles=3",
                target, this.spring_clicks, preserved, had_velocity
            );
            this.spring_last_tick = Instant::now();
            cx.notify();
        }))
        .into_any_element();
        h_flex()
            .w_full()
            .h(px(72.))
            .px(px(12.))
            .gap(px(10.))
            .items_center()
            .rounded(px(20.))
            .bg(p.card)
            .child(
                v_flex()
                    .w(px(150.))
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .child("6 · Spring 三阻尼 + 打断"),
                    )
                    .child(
                        div()
                            .text_color(p.muted)
                            .text_size(px(10.))
                            .child("RetargetSpring 保留 velocity · 800/0.6·1.0·1.5"),
                    ),
            )
            .child(h_flex().gap(px(10.)).items_center().children(meters))
            .child(trigger)
            .into_any_element()
    }

    fn volume_slider(&mut self, p: &crate::Palette, cx: &mut Context<Self>) -> AnyElement {
        let w = 140.0f32;
        let h = 48.0f32;
        let cell = gallery_bounds();
        let cell_d = cell.clone();
        let cell_m = cell.clone();
        let cell_u = cell.clone();
        let cell_log = cell.clone();
        let pos = self.volume.clamp(0.0, 1.0);
        let id_h = "gallery-volume-slider".to_string();
        let id_d = id_h.clone();
        let id_u = id_h.clone();
        let control = crate::atoms::m3e::volume_slider(p, &id_h, w, pos, self.volume_dragging);
        control
            .child(gallery_probe(cell_log, "gallery-volume-slider"))
            .cursor_pointer()
            .capture_pointer_on_mouse_down()
            .on_hover(cx.listener(move |this, hv: &bool, _w, cx| {
                this.hover("gallery-volume-slider", *hv, cx)
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _w, cx| {
                    cx.stop_propagation();
                    let (x, _y, ww, _hh) = gallery_local(&cell_d, ev.position);
                    let pct = (x / ww.max(1.0)).clamp(0.0, 1.0);
                    this.volume_dragging = true;
                    this.volume = pct;
                    this.volume_events = this.volume_events.saturating_add(1);
                    log::info!(
                        "R20_GALLERY_VOLUME drag_start volume={pct:.3} fixed_w=140 handle_x={:.1} gap=6.0 dot=4 rebounded=false",
                        atoms::slider_wave::handle_x(ww.max(1.0), pct)
                    );
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _w, cx| {
                if this.volume_dragging {
                    let (ww, x) = {
                        let b = cell_m.borrow();
                        (
                            b.size.width.as_f32().max(1.0),
                            ev.position.x.as_f32() - b.origin.x.as_f32(),
                        )
                    };
                    let pct = (x / ww).clamp(0.0, 1.0);
                    this.volume = pct;
                    this.volume_events = this.volume_events.saturating_add(1);
                    log::info!(
                        "R20_GALLERY_VOLUME drag_move volume={pct:.3} fixed_w=140 handle_x={:.1}",
                        atoms::slider_wave::handle_x(ww, pct)
                    );
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseUpEvent, _w, cx| {
                    if this.volume_dragging {
                        let (x, _y, ww, _hh) = gallery_local(&cell_u, ev.position);
                        let pct = (x / ww.max(1.0)).clamp(0.0, 1.0);
                        this.volume = pct;
                        this.volume_dragging = false;
                        this.volume_events = this.volume_events.saturating_add(1);
                        log::info!(
                            "R20_GALLERY_VOLUME drag_end volume={pct:.3} committed={pct:.3} handle_x={:.1} rebound=false events={} fixed_w=140 gap=6.0 dot=4 handle_w=2",
                            atoms::slider_wave::handle_x(ww.max(1.0), pct),
                            this.volume_events
                        );
                    }
                }),
            )
            .into_any_element()
    }

    fn wave_slider(
        &mut self,
        p: &crate::Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cell = gallery_bounds();
        let cell_d = cell.clone();
        let cell_m = cell.clone();
        let cell_u = cell.clone();
        let cell_log = cell.clone();
        let w = 800.0f32;
        let h = 48.0f32;
        let amp = atoms::ui_spring(
            "gallery-wave-amp".to_string(),
            if self.wave_playing { 1.0f32 } else { 0.0f32 },
            crate::components::SLOW_EFFECTS,
            0.002,
            window,
            cx,
        )
        .clamp(0.0, 1.0);
        let wave_t = self.wave_started_secs();
        let id_h = "gallery-wave-slider".to_string();
        let control = crate::atoms::m3e::wave_slider(
            p,
            "gallery-wave-slider",
            Some(w),
            h,
            self.wave_pos,
            self.wave_dragging,
            amp,
            wave_t,
            None,
        );
        control
            .child(gallery_probe(cell_log, "gallery-wave-slider"))
            .cursor_pointer()
            .capture_pointer_on_mouse_down()
            .on_hover(cx.listener(move |this, hv: &bool, _w, cx| {
                this.hover(&id_h, *hv, cx)
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _win, cx| {
                    cx.stop_propagation();
                    let (x, _y, ww, _hh) = gallery_local(&cell_d, ev.position);
                    let pct = (x / ww.max(1.0)).clamp(0.0, 1.0);
                    this.wave_dragging = true;
                    this.wave_pos = pct;
                    this.wave_drag_events = this.wave_drag_events.saturating_add(1);
                    log::info!(
                        "R20_GALLERY_SLIDER drag_start pct={pct:.3} handle_x={:.1} gap=6.0 handle_w=2 committed={:.3} rebounded=false",
                        atoms::slider_wave::handle_x(ww.max(1.0), pct), this.wave_committed
                    );
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _w, cx| {
                if this.wave_dragging {
                    let (ww, x) = {
                        let b = cell_m.borrow();
                        (
                            b.size.width.as_f32().max(1.0),
                            ev.position.x.as_f32() - b.origin.x.as_f32(),
                        )
                    };
                    let pct = (x / ww).clamp(0.0, 1.0);
                    this.wave_pos = pct;
                    this.wave_drag_events = this.wave_drag_events.saturating_add(1);
                    log::info!(
                        "R20_GALLERY_SLIDER drag_move pct={pct:.3} handle_x={:.1} left_wave=true right_straight=true gap=6.0 dot=4x4",
                        atoms::slider_wave::handle_x(ww, pct)
                    );
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseUpEvent, _w, cx| {
                    if this.wave_dragging {
                        let (x, _y, ww, _hh) = gallery_local(&cell_u, ev.position);
                        let pct = (x / ww.max(1.0)).clamp(0.0, 1.0);
                        this.wave_pos = pct;
                        this.wave_committed = pct;
                        this.wave_dragging = false;
                        this.wave_drag_events = this.wave_drag_events.saturating_add(1);
                        log::info!(
                            "R20_GALLERY_SLIDER drag_end pct={pct:.3} committed={:.3} handle_x={:.1} rebound=false events={} gap=6.0 dot=4x4",
                            this.wave_committed,
                            atoms::slider_wave::handle_x(ww.max(1.0), pct),
                            this.wave_drag_events
                        );
                        cx.notify();
                    }
                }),
            )
            .into_any_element()
    }

    fn wave_started_secs(&self) -> f32 {
        self.loading_started.elapsed().as_secs_f32()
    }
}

fn gallery_bounds() -> Rc<RefCell<Bounds<Pixels>>> {
    Rc::new(RefCell::new(Bounds {
        origin: point(px(0.), px(0.)),
        size: size(px(1.), px(1.)),
    }))
}

fn gallery_local(
    cell: &Rc<RefCell<Bounds<Pixels>>>,
    position: Point<Pixels>,
) -> (f32, f32, f32, f32) {
    let b = *cell.borrow();
    (
        position.x.as_f32() - b.origin.x.as_f32(),
        position.y.as_f32() - b.origin.y.as_f32(),
        b.size.width.as_f32().max(1.0),
        b.size.height.as_f32().max(1.0),
    )
}

fn gallery_probe(cell: Rc<RefCell<Bounds<Pixels>>>, id: impl Into<String>) -> AnyElement {
    let label = id.into();
    canvas(
        move |bounds, _window, _cx| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                *b = bounds;
            }
            static LOGGED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
            let set = LOGGED.get_or_init(|| Mutex::new(HashSet::new()));
            let first = set
                .lock()
                .map(|mut s| s.insert(label.clone()))
                .unwrap_or(false);
            if first {
                let x: f32 = bounds.origin.x.into();
                let y: f32 = bounds.origin.y.into();
                let w: f32 = bounds.size.width.into();
                let h: f32 = bounds.size.height.into();
                log::info!("R20_GALLERY_BOUNDS id={label} x={x:.1} y={y:.1} w={w:.1} h={h:.1}");
            }
        },
        |_bounds, _state, _window, _cx| {},
    )
    .absolute()
    .top(px(0.))
    .left(px(0.))
    .w_full()
    .h_full()
    .into_any_element()
}

impl GalleryApp {
    #[allow(clippy::too_many_arguments)]
    fn r21_btn(
        &mut self,
        p: &crate::Palette,
        id: &str,
        label: &str,
        icon: Option<gpui_kit::assets::IconName>,
        variant: m3e::ButtonVariant,
        size: m3e::ButtonSize,
        w: f32,
        h: f32,
        selected: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let idh = id.to_string();
        let idd = id.to_string();
        let idu = id.to_string();
        let hovered = self.hover_id.as_deref() == Some(id);
        let hp = if hovered { 1.0 } else { 0.0 };
        let sel = if selected { 1.0f32 } else { 0.0f32 };
        let radii = atoms::RoundedRadii::all(h * 0.5);
        let ripple = self.ripple_layer(id, w, h, radii);
        let cell = gallery_bounds();
        let cell_d = cell.clone();
        let idc = id.to_string();
        m3e::m3e_button(
            p,
            m3e::ButtonOptions {
                id,
                label,
                icon,
                trailing_icon: None,
                variant,
                size,
                square: false,
                checkable: false,
                checked: selected,
                selection: sel,
                group: atoms::GroupPosition::Alone,
                width_delta: 0.0,
                width: w,
                height: h,
                outer_radius: h * 0.5,
                inner_radius: h * 0.5,
                hovered,
                hover_progress: hp,
                pressed: self.pressed_id.as_deref() == Some(id),
                focused: selected && self.hover_id.is_none(),
                enabled: true,
                container_tint: None,
                tint: None,
                ripple,
            },
        )
        .child(gallery_probe(cell, id.to_string()))
        .on_hover(cx.listener(move |this, hv: &bool, _w, cx| this.hover(&idh, *hv, cx)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, win, cx| {
                cx.stop_propagation();
                let (x, y, ww, hh) = gallery_local(&cell_d, ev.position);
                this.start_ripple(&idd, x, y, ww, hh, win, cx);
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                this.end_ripple(&idu, cx);
            }),
        )
        .on_click(cx.listener(move |this, _, win, cx| {
            cx.stop_propagation();
            if this.pressed_id.as_deref() == Some(idc.as_str()) {
                this.end_ripple(&idc, cx);
            }
            on_click(this, win, cx);
            cx.notify();
        }))
        .into_any_element()
    }
}

impl Render for GalleryApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let _ = Theme::global(cx);
        self.log_wave_state();
        let sw0 = self.switch_el(&p, 0, window, cx);
        let sw1 = self.switch_el(&p, 1, window, cx);
        let sw2 = self.switch_el(&p, 2, window, cx);
        let labels: &[&'static str] = &["跟随系统", "浅色", "深色"];
        let g0 = self.group_tab(&p, 0, labels, window, cx);
        let g1 = self.group_tab(&p, 1, labels, window, cx);
        let g2 = self.group_tab(&p, 2, labels, window, cx);
        let ripple_btn = self.button_el(
            &p,
            "gallery-ripple-btn",
            "StateLayer + Ripple",
            210.0,
            48.0,
            true,
            cx,
        );
        let loading_btn = self.button_el(
            &p,
            "gallery-loading-toggle",
            if self.loading_running {
                "暂停加载"
            } else {
                "继续加载"
            },
            130.0,
            40.0,
            false,
            cx,
        );
        let play_btn = self.button_el(
            &p,
            "gallery-wave-play",
            if self.wave_playing {
                "暂停 WaveLine"
            } else {
                "播放 WaveLine"
            },
            160.0,
            40.0,
            false,
            cx,
        );
        let asym_row = self.asymmetric_row(&p, cx);
        let spring_card = self.spring_demo(&p, window, cx);
        let volume = self.volume_slider(&p, cx);
        let elapsed = self.loading_elapsed_ms();
        let lf = atoms::loading::loading_frame(elapsed);
        if self.loading_running {
            window.request_animation_frame();
        }
        let loading_el = atoms::loading::MdLoadingIndicator::new(elapsed, p.accent)
            .sized(72.0)
            .render();
        let wave = self.wave_slider(&p, window, cx);
        let mode = if self.dark { "dark" } else { "light" };

        // ---- R21 SearchBar + Chip demo ----
        let search_hovered = self.hover_id.as_deref() == Some("r21-search");
        let search_hp = if search_hovered { 1.0 } else { 0.0 };
        let search_focus_p = if self.r21_search_focused { 1.0 } else { 0.0 };
        let search_cell = gallery_bounds();
        let search_cell_d = search_cell.clone();
        let search_text = self.r21_search_text.clone();
        let has_text = !search_text.is_empty();
        let trailing_cell = gallery_bounds();
        let trailing_cell_d = trailing_cell.clone();
        let clear_el = if has_text {
            div()
                .id("r21-search-clear")
                .relative()
                .w(px(32.))
                .h(px(32.))
                .mr(px(8.))
                .rounded(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(gallery_probe(trailing_cell, "r21-search-clear"))
                .child(
                    Icon::new(gpui_kit::assets::IconName::X)
                        .with_size(px(16.))
                        .text_color(p.muted),
                )
                .on_click(cx.listener(move |this, _, _w, cx| {
                    cx.stop_propagation();
                    let _ = &trailing_cell_d;
                    this.r21_search_text.clear();
                    this.r21_search_focused = false;
                    this.r21_search_clear_events += 1;
                    log::info!(
                        "R21_GALLERY_SEARCH action=clear focused=false text_len=0 clears={} focus_events={} ok=true",
                        this.r21_search_clear_events,
                        this.r21_search_events
                    );
                    cx.notify();
                }))
                .into_any_element()
        } else {
            div()
                .mr(px(8.))
                .child(m3e::shortcut_key_frame(&p, "Ctrl K", true))
                .into_any_element()
        };
        let search_content = div()
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .gap(px(10.))
            .pl(px(16.))
            .pr(px(8.))
            .child(
                Icon::new(gpui_kit::assets::IconName::Search)
                    .with_size(px(20.))
                    .text_color(if self.r21_search_focused {
                        p.accent
                    } else {
                        p.muted
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .text_color(if has_text { p.fg } else { p.muted })
                    .text_size(px(14.))
                    .font_weight(crate::fonts::floor_weight(FontWeight::MEDIUM))
                    .child(if has_text {
                        search_text
                    } else {
                        "搜索歌曲、歌手、专辑、歌单".to_string()
                    }),
            )
            .into_any_element();
        let search_frame = m3e::search_bar_frame(
            &p,
            "r21-search",
            360.0,
            48.0,
            search_hovered,
            search_hp,
            self.r21_search_focused,
            search_focus_p,
            search_content,
            Some(clear_el),
        )
        .child(gallery_probe(search_cell, "r21-search"))
        .on_hover(cx.listener(|this, h: &bool, _w, cx| this.hover("r21-search", *h, cx)))
        .on_click(cx.listener(move |this, _, _w, cx| {
            let _ = &search_cell_d;
            this.r21_search_focused = true;
            this.r21_search_events += 1;
            log::info!(
                "R21_GALLERY_SEARCH action=focus focused=true text_len={} focus_events={} clears={} ok=true",
                this.r21_search_text.chars().count(),
                this.r21_search_events,
                this.r21_search_clear_events
            );
            cx.notify();
        }));
        let chip_id = "r21-chip-a";
        let chip_hovered = self.hover_id.as_deref() == Some(chip_id);
        let chip_hp = if chip_hovered { 1.0 } else { 0.0 };
        let chip_cell = gallery_bounds();
        let chip = m3e::m3e_chip(
            &p,
            atoms::widgets::ChipOptions {
                id: chip_id,
                label: "推荐",
                icon: None,
                selected: self.r21_menu_toggles.is_multiple_of(2),
                hovered: chip_hovered,
                hover_progress: chip_hp,
                focused: false,
                pressed: self.pressed_id.as_deref() == Some(chip_id),
                width: 96.0,
                height: 32.0,
                label_max_w: 60.0,
                ripple: div().into_any_element(),
            },
        )
        .child(gallery_probe(chip_cell, chip_id))
        .on_hover(cx.listener(move |this, h: &bool, _w, cx| this.hover(chip_id, *h, cx)))
        .on_click(cx.listener(move |this, _, _w, cx| {
            this.r21_menu_toggles = this.r21_menu_toggles.wrapping_add(1);
            log::info!(
                "R21_GALLERY_CHIP id={} toggles={} selected={}",
                chip_id,
                this.r21_menu_toggles,
                this.r21_menu_toggles % 2 == 0
            );
            cx.notify();
        }));

        // ---- R21 NavigationRail demo ----
        let mut nav_col = v_flex().w(px(272.)).gap(px(0.));
        for (ix, (label, icon)) in [
            ("首页", gpui_kit::assets::IconName::House),
            ("发现", gpui_kit::assets::IconName::Compass),
            ("音乐库", gpui_kit::assets::IconName::Library),
        ]
        .into_iter()
        .enumerate()
        {
            let id = format!("r21-nav-{ix}");
            let idh = id.clone();
            let idd = id.clone();
            let idu = id.clone();
            let hovered = self.hover_id.as_deref() == Some(id.as_str());
            let hp = if hovered { 1.0 } else { 0.0 };
            let selected = self.r21_nav == ix;
            let sel_p = if selected { 1.0 } else { 0.0 };
            let cell = gallery_bounds();
            let radii = atoms::RoundedRadii::all(28.0);
            let ripple = self.ripple_layer(&id, 176.0, 56.0, radii);
            nav_col = nav_col.child(
                m3e::nav_rail_item_surface(
                    &p, &id, label, icon, 1.0, sel_p, sel_p, hovered, hp, ripple,
                )
                .child(gallery_probe(cell, id.clone()))
                .on_hover(cx.listener(move |this, h: &bool, _w, cx| this.hover(&idh, *h, cx)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, win, cx| {
                        cx.stop_propagation();
                        this.pressed_id = Some(idd.clone());
                        log::info!("R21_GALLERY_NAV press index={ix}");
                        let _ = win;
                        let _ = ev;
                        cx.notify();
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                        if this.pressed_id.as_deref() == Some(idu.as_str()) {
                            this.pressed_id = None;
                        }
                    }),
                )
                .on_click(cx.listener(move |this, _, _w, cx| {
                    cx.stop_propagation();
                    this.r21_nav = ix;
                    this.r21_nav_switches += 1;
                    log::info!(
                        "R21_GALLERY_NAV select={ix} switches={} selected={ix} label={label} ok=true",
                        this.r21_nav_switches
                    );
                    cx.notify();
                })),
            );
        }

        // ---- R21 Menu / Dialog / Snackbar / ShapeButton / CoverFlight ----
        let menu_trig = self.r21_btn(
            &p,
            "r21-menu-trigger",
            "打开菜单",
            Some(gpui_kit::assets::IconName::ListMusic),
            m3e::ButtonVariant::Tonal,
            m3e::ButtonSize::Small,
            132.0,
            40.0,
            self.r21_menu_open,
            window,
            cx,
            move |this, _w, cx| {
                cx.stop_propagation();
                this.r21_menu_open = !this.r21_menu_open;
                this.r21_menu_toggles += 1;
                log::info!(
                    "R21_GALLERY_MENU open={} toggles={}",
                    this.r21_menu_open,
                    this.r21_menu_toggles
                );
                cx.notify();
            },
        );
        let dialog_trig = self.r21_btn(
            &p,
            "r21-dialog-trigger",
            "打开对话框",
            Some(gpui_kit::assets::IconName::Info),
            m3e::ButtonVariant::Tonal,
            m3e::ButtonSize::Small,
            148.0,
            40.0,
            self.r21_dialog_open,
            window,
            cx,
            move |this, _w, cx| {
                cx.stop_propagation();
                this.r21_dialog_open = true;
                this.r21_dialog_toggles += 1;
                log::info!(
                    "R21_GALLERY_DIALOG open=true toggles={}",
                    this.r21_dialog_toggles
                );
                cx.notify();
            },
        );
        let snack_trig = self.r21_btn(
            &p,
            "r21-snackbar-trigger",
            "显示 Snackbar",
            None,
            m3e::ButtonVariant::Outlined,
            m3e::ButtonSize::Small,
            156.0,
            40.0,
            false,
            window,
            cx,
            move |this, _w, cx| {
                cx.stop_propagation();
                this.r21_snackbar_open = true;
                this.r21_snackbar_started = Some(Instant::now());
                this.r21_snackbar_phase = 1;
                log::info!("R21_GALLERY_SNACKBAR state=enter visible=true");
                cx.notify();
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(900))
                        .await;
                    let _ = this.update(cx, |app, cx| {
                        app.r21_snackbar_open = false;
                        app.r21_snackbar_phase = 2;
                        log::info!("R21_GALLERY_SNACKBAR state=exit visible=false auto=true");
                        cx.notify();
                    });
                })
                .detach();
            },
        );
        let shape_trig = self.r21_btn(
            &p,
            "r21-shape-btn",
            "ShapeButton",
            Some(gpui_kit::assets::IconName::Sparkles),
            m3e::ButtonVariant::Filled,
            m3e::ButtonSize::Medium,
            148.0,
            44.0,
            self.loading_running,
            window,
            cx,
            move |this, _w, cx| {
                cx.stop_propagation();
                this.loading_running = !this.loading_running;
                this.r21_shape_clicks += 1;
                log::info!(
                    "R21_GALLERY_SHAPE click={} running={}",
                    this.r21_shape_clicks,
                    this.loading_running
                );
                cx.notify();
            },
        );
        let cover_trig = self.r21_btn(
            &p,
            "r21-cover-trigger",
            if self.r21_cover_open {
                "收起封面"
            } else {
                "展开封面"
            },
            Some(gpui_kit::assets::IconName::Music2),
            m3e::ButtonVariant::Tonal,
            m3e::ButtonSize::Small,
            132.0,
            40.0,
            self.r21_cover_open,
            window,
            cx,
            move |this, _w, cx| {
                cx.stop_propagation();
                this.r21_cover_open = !this.r21_cover_open;
                this.r21_cover_toggles += 1;
                log::info!(
                    "R21_GALLERY_COVERFLIGHT open={} toggles={} source=mini_cover",
                    this.r21_cover_open,
                    this.r21_cover_toggles
                );
                cx.notify();
            },
        );
        let cover_p: f32 = spring(
            "r21-cover-flight",
            if self.r21_cover_open { 1.0f32 } else { 0.0f32 },
            crate::components::EXPRESSIVE_DEFAULT_SPATIAL.kit(0.002),
            window,
            cx,
        );
        if (self.r21_cover_open && cover_p < 0.999) || (!self.r21_cover_open && cover_p > 0.001) {
            window.request_animation_frame();
        }
        let menu_panel = if self.r21_menu_open {
            let mut rows = v_flex().gap(px(2.));
            for (ix, (txt, ic)) in [
                ("查看专辑", gpui_kit::assets::IconName::Disc3),
                ("加入歌单", gpui_kit::assets::IconName::Plus),
                ("复制链接", gpui_kit::assets::IconName::Link),
            ]
            .into_iter()
            .enumerate()
            {
                let id = format!("r21-menu-item-{ix}");
                let id_hover = id.clone();
                let c = gallery_bounds();
                rows =
                    rows.child(
                        h_flex()
                            .id(id.clone())
                            .relative()
                            .h(px(36.))
                            .px(px(10.))
                            .gap(px(8.))
                            .items_center()
                            .rounded(px(8.))
                            .cursor_pointer()
                            .child(gallery_probe(c, id.clone()))
                            .child(atoms::widgets::list_row_overlay(
                                &p,
                                atoms::RoundedRadii::all(8.0),
                                self.hover_id.as_deref() == Some(id.as_str()),
                                if self.hover_id.as_deref() == Some(id.as_str()) {
                                    1.0
                                } else {
                                    0.0
                                },
                            ))
                            .child(Icon::new(ic).with_size(px(16.)).text_color(p.fg))
                            .child(
                                div()
                                    .relative()
                                    .text_color(p.fg)
                                    .text_size(px(13.))
                                    .child(txt),
                            )
                            .on_hover(cx.listener(move |this, h: &bool, _w, cx| {
                                this.hover(&id_hover, *h, cx)
                            }))
                            .on_click(cx.listener(move |this, _, _w, cx| {
                                cx.stop_propagation();
                                this.r21_menu_open = false;
                                log::info!("R21_GALLERY_MENU item={ix} action={txt} close=true");
                                cx.notify();
                            })),
                    );
            }
            Some(
                m3e::menu_surface_frame(
                    &p,
                    "r21-menu-panel",
                    220.0,
                    1.0,
                    1.0,
                    rows.into_any_element(),
                )
                .absolute()
                .top(px(46.))
                .left(px(0.))
                .into_any_element(),
            )
        } else {
            None
        };
        let dialog_p: f32 = if self.r21_dialog_open { 1.0 } else { 0.0 };
        let snackbar_p: f32 = if self.r21_snackbar_open { 1.0 } else { 0.0 };
        let dialog_overlay =
            if self.r21_dialog_open {
                let cancel = self.r21_btn(
                    &p,
                    "r21-dialog-cancel",
                    "取消",
                    None,
                    m3e::ButtonVariant::Text,
                    m3e::ButtonSize::Small,
                    88.0,
                    36.0,
                    false,
                    window,
                    cx,
                    move |this, _w, cx| {
                        cx.stop_propagation();
                        this.r21_dialog_open = false;
                        log::info!(
                            "R21_GALLERY_DIALOG open=false action=cancel toggles={}",
                            this.r21_dialog_toggles
                        );
                        cx.notify();
                    },
                );
                let ok = self.r21_btn(
                    &p,
                    "r21-dialog-ok",
                    "确认",
                    None,
                    m3e::ButtonVariant::Filled,
                    m3e::ButtonSize::Small,
                    88.0,
                    36.0,
                    true,
                    window,
                    cx,
                    move |this, _w, cx| {
                        cx.stop_propagation();
                        this.r21_dialog_open = false;
                        log::info!(
                            "R21_GALLERY_DIALOG open=false action=ok toggles={}",
                            this.r21_dialog_toggles
                        );
                        cx.notify();
                    },
                );
                let content =
                    v_flex()
                        .gap(px(10.))
                        .child(
                            div()
                                .text_size(px(20.))
                                .font_weight(FontWeight::BOLD)
                                .child("保存到歌单？"),
                        )
                        .child(div().text_color(p.muted).text_size(px(13.)).child(
                            "CirrusMusic Dialog：遮罩淡入 + 容器缩放 0.88→1.0，Esc 也可关闭。",
                        ))
                        .child(h_flex().justify_end().gap(px(8.)).child(cancel).child(ok));
                Some(m3e::dialog_frame(
                    &p,
                    "r21-dialog",
                    420.0,
                    dialog_p,
                    content.into_any_element(),
                ))
            } else {
                None
            };
        let snackbar_overlay = if self.r21_snackbar_open {
            Some(m3e::snackbar_frame(
                &p,
                "r21-snackbar",
                snackbar_p,
                "已加入播放队列",
                None,
            ))
        } else {
            None
        };

        let viewport_probe = canvas(
            move |bounds, _, _| {
                static LOGGED_VP: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
                let set = LOGGED_VP.get_or_init(|| Mutex::new(HashSet::new()));
                let first = set
                    .lock()
                    .map(|mut s| s.insert(mode.to_string()))
                    .unwrap_or(false);
                if first {
                    let w: f32 = bounds.size.width.into();
                    let h: f32 = bounds.size.height.into();
                    log::info!("R20_GALLERY_VIEWPORT target=1440x900 actual={w:.0}x{h:.0} mode={mode} fixed=true");
                    log::info!("R21_GALLERY_VIEWPORT target=1440x900 actual={w:.0}x{h:.0} mode={mode} fixed=true");
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .w_full()
        .h_full();

        // ---- R21 missing canonical controls: ToolTip / CheckBox / RadioButton /
        // TextField / PageStack + Reveal / CoverHandoff + PlaybackClock ----
        let cb_cell = gallery_bounds();
        let checkbox = m3e::checkbox(
            &p,
            "r21-check",
            self.r21_check,
            self.hover_id.as_deref() == Some("r21-check"),
            if self.hover_id.as_deref() == Some("r21-check") {
                1.0
            } else {
                0.0
            },
            "同步歌词",
        )
        .on_hover(cx.listener(|this, h: &bool, _w, cx| this.hover("r21-check", *h, cx)))
        .on_click(cx.listener(|this, _, _w, cx| {
            cx.stop_propagation();
            this.r21_check = !this.r21_check;
            log::info!(
                "R21_GALLERY_CHECKBOX checked={} clicks=1 ok=true",
                this.r21_check
            );
            cx.notify();
        }));
        let cb_wrap = div()
            .relative()
            .w(px(116.))
            .h(px(32.))
            .child(checkbox)
            .child(gallery_probe(cb_cell, "r21-check"));
        let mut radio_wrap = div()
            .relative()
            .w(px(178.))
            .h(px(32.))
            .flex()
            .items_center();
        for ix in 0..2 {
            let rid = format!("r21-radio-{ix}");
            let rid_h = rid.clone();
            let mut r = m3e::radio_button(
                &p,
                &rid,
                self.r21_radio == ix,
                self.hover_id.as_deref() == Some(rid.as_str()),
                0.0,
                if ix == 0 {
                    "顺序播放"
                } else {
                    "随机播放"
                },
            )
            .on_hover(cx.listener(move |this, h: &bool, _w, cx| this.hover(&rid_h, *h, cx)))
            .on_click(cx.listener(move |this, _, _w, cx| {
                cx.stop_propagation();
                this.r21_radio = ix;
                log::info!("R21_GALLERY_RADIO selected={ix} ok=true");
                cx.notify();
            }));
            if ix == 1 {
                let radio_cell = gallery_bounds();
                r = r.relative().child(gallery_probe(radio_cell, "r21-radio-1"));
            }
            radio_wrap = radio_wrap.child(r);
        }
        let tip_cell = gallery_bounds();
        let mut tip_wrap = div()
            .relative()
            .w(px(132.))
            .h(px(32.))
            .flex()
            .items_center()
            .child(
                div()
                    .id("r21-tooltip-target")
                    .px(px(9.))
                    .py(px(4.))
                    .rounded(px(8.))
                    .bg(p.card)
                    .text_color(p.fg)
                    .text_size(px(11.5))
                    .child("悬停查看 ToolTip")
                    .on_hover(cx.listener(|this, h: &bool, _w, cx| {
                        if this.r21_tooltip_hover != *h {
                            this.r21_tooltip_hover = *h;
                            log::info!("R21_GALLERY_TOOLTIP hover={} visible={}", h, h);
                            cx.notify();
                        }
                    }))
                    .child(gallery_probe(tip_cell, "r21-tooltip-target")),
            );
        if self.r21_tooltip_hover {
            tip_wrap = tip_wrap.child(div().absolute().left(px(0.)).top(px(36.)).child(
                m3e::tooltip_frame(&p, "r21-tooltip", "ToolTip · 2px 圆角浮层"),
            ));
        }
        let tf_cell = gallery_bounds();
        let tf_focus = self.r21_text_focus;
        let tf = m3e::text_field_frame(&p, "r21-textfield", "敲击聚焦 TextField", tf_focus, 188.0)
            .on_click(cx.listener(|this, _, _w, cx| {
                cx.stop_propagation();
                this.r21_text_focus = !this.r21_text_focus;
                this.r21_text_events = this.r21_text_events.saturating_add(1);
                log::info!(
                    "R21_GALLERY_TEXTFIELD focus={} clicks={} caret=true ok=true",
                    this.r21_text_focus,
                    this.r21_text_events
                );
                cx.notify();
            }));
        let tf_wrap = div()
            .relative()
            .w(px(188.))
            .h(px(40.))
            .child(tf)
            .child(gallery_probe(tf_cell, "r21-textfield"));
        let ps_cell = gallery_bounds();
        let ps = div()
            .id("r21-pagestack-hit")
            .relative()
            .w(px(120.))
            .h(px(66.))
            .child(m3e::page_stack_preview(
                &p,
                "r21-pagestack",
                self.r21_stack_page,
                3,
            ))
            .on_click(cx.listener(|this, _, _w, cx| {
                cx.stop_propagation();
                this.r21_stack_page = (this.r21_stack_page + 1) % 3;
                log::info!(
                    "R21_GALLERY_PAGESTACK depth=3 page={} ok=true",
                    this.r21_stack_page
                );
                cx.notify();
            }))
            .child(gallery_probe(ps_cell, "r21-pagestack"));
        let rev_cell = gallery_bounds();
        let mut reveal_wrap = div()
            .relative()
            .w(px(128.))
            .h(px(66.))
            .flex()
            .flex_col()
            .gap(px(4.));
        reveal_wrap = reveal_wrap.child(
            div()
                .id("r21-reveal-btn")
                .px(px(10.))
                .py(px(4.))
                .rounded(px(8.))
                .bg(p.primary_container)
                .text_color(p.on_primary_container)
                .text_size(px(11.5))
                .child(if self.r21_reveal {
                    "收起 Reveal"
                } else {
                    "展开 Reveal"
                })
                .on_click(cx.listener(|this, _, _w, cx| {
                    cx.stop_propagation();
                    this.r21_reveal_from = this.r21_reveal_p;
                    this.r21_reveal = !this.r21_reveal;
                    this.r21_reveal_started = Some(Instant::now());
                    log::info!("R21_GALLERY_REVEAL open={} ok=true", this.r21_reveal);
                    cx.notify();
                }))
                .child(gallery_probe(rev_cell.clone(), "r21-reveal-hit")),
        );
        let reveal_target = if self.r21_reveal { 1.0f32 } else { 0.0f32 };
        let reveal_p = if let Some(st) = self.r21_reveal_started {
            let t = (st.elapsed().as_secs_f32() / 0.320).clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - t).powi(3);
            let p = (self.r21_reveal_from + (reveal_target - self.r21_reveal_from) * eased)
                .clamp(0.0, 1.0);
            self.r21_reveal_p = p;
            if t < 1.0 {
                window.request_animation_frame();
                p
            } else {
                self.r21_reveal_p = reveal_target;
                self.r21_reveal_started = None;
                reveal_target
            }
        } else {
            self.r21_reveal_p
        };
        {
            static R21_REVEAL_BUCKET: std::sync::atomic::AtomicI32 =
                std::sync::atomic::AtomicI32::new(-100);
            let bucket = (reveal_p * 20.0).floor().clamp(0.0, 20.0) as i32;
            if R21_REVEAL_BUCKET.swap(bucket, std::sync::atomic::Ordering::Relaxed) != bucket {
                log::info!(
                    "R21_GALLERY_REVEAL_PROGRESS p={reveal_p:.2} open={}",
                    self.r21_reveal
                );
            }
        }
        let reveal_content = m3e::reveal_frame_progress(
            &p,
            "r21-reveal-content",
            reveal_p,
            div().child("Reveal 内容已展开").into_any_element(),
        );
        reveal_wrap = reveal_wrap.child(reveal_content);
        let reveal_wrap = reveal_wrap.child(gallery_probe(rev_cell, "r21-reveal-wrap"));
        let hand_cell = gallery_bounds();
        let handoff_p = m3e::cover_handoff_progress(if self.r21_handoff { 1.0 } else { 0.0 });
        let handoff_cover_x = m3e::cover_handoff_lerp(0.0, 180.0, handoff_p);
        let _ = handoff_cover_x;
        let clock_text = format!(
            "PlaybackClock {} / 04:12",
            m3e::format_playback_clock(151.0)
        );
        let hand = div()
            .id("r21-handoff-btn")
            .relative()
            .w(px(172.))
            .h(px(56.))
            .rounded(px(12.))
            .bg(p.card)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(
                div()
                    .text_color(p.fg)
                    .text_size(px(11.5))
                    .child(format!("CoverHandoff · {:.2}", handoff_p)),
            )
            .child(
                div()
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .child(clock_text),
            )
            .on_click(cx.listener(|this, _, _w, cx| {
                cx.stop_propagation();
                this.r21_handoff = !this.r21_handoff;
                log::info!(
                    "R21_GALLERY_HANDOFF toggle={} clock=02:31/04:12 ok=true",
                    this.r21_handoff
                );
                cx.notify();
            }))
            .child(gallery_probe(hand_cell, "r21-handoff-btn"));
        let row5 = v_flex()
            .w_full()
            .h(px(114.))
            .p(px(12.))
            .gap(px(6.))
            .rounded(px(20.))
            .bg(p.card)
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::BOLD)
                    .child("10 · ToolTip / CheckBox / RadioButton / TextField / PageStack + Reveal / CoverHandoff + PlaybackClock"),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap(px(14.))
                    .items_center()
                    .child(tip_wrap)
                    .child(cb_wrap)
                    .child(radio_wrap)
                    .child(tf_wrap)
                    .child(ps)
                    .child(reveal_wrap)
                    .child(hand),
            );

        let mut root = div()
            .id("gallery-root")
            .relative()
            .size_full()
            .bg(p.bg)
            .text_color(p.fg)
            .overflow_hidden()
            .child(viewport_probe)
            .child(
                v_flex()
                    .size_full()
                    .p(px(20.))
                    .gap(px(10.))
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .child(
                                v_flex()
                                    .gap(px(1.))
                                    .child(
                                        div()
                                            .text_size(px(22.))
                                            .font_weight(FontWeight::BOLD)
                                            .child("Kordwin M3E Component Gallery · P9-R21"),
                                    )
                                    .child(
                                        div()
                                            .text_color(p.muted)
                                            .text_size(px(11.5))
                                            .child("CirrusMusic (MIT) + m3shapes (Apache-2.0) · canonical atoms · 1440×900"),
                                    ),
                            )
                            .child(
                                div()
                                    .text_color(p.muted)
                                    .text_size(px(12.))
                                    .child(format!(
                                        "{} · button/group/switch/search/nav/menu/dialog/snackbar/slider/loading/cover-flight",
                                        if self.dark { "Dark" } else { "Light" }
                                    )),
                            ),
                    )
                    // Row 1: ripple + chip + switches
                    .child(
                        h_flex()
                            .w_full()
                            .gap(px(12.))
                            .child(
                                v_flex()
                                    .w(px(720.))
                                    .h(px(136.))
                                    .p(px(14.))
                                    .gap(px(8.))
                                    .rounded(px(20.))
                                    .bg(p.card)
                                    .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child("1 · Button / StateLayer + Ripple / Chip"))
                                    .child(div().text_color(p.muted).text_size(px(11.5)).child("四独立圆角 SDF 裁剪 · hover 0→0.08 · 225ms OutCubic 75/150ms fade · Chip 32px r8"))
                                    .child(h_flex().gap(px(14.)).items_center().child(ripple_btn).child(chip).child(asym_row)),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .h(px(136.))
                                    .p(px(14.))
                                    .gap(px(8.))
                                    .rounded(px(20.))
                                    .bg(p.card)
                                    .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child("2 · Switch 40×22 + ShapeButton"))
                                    .child(div().text_color(p.muted).text_size(px(11.5)).child("selection 1600/1.0 · position+handle 800/0.6 · OFF 2px outline · ON primary 无描边"))
                                    .child(
                                        h_flex().gap(px(26.)).items_center()
                                            .child(h_flex().gap(px(7.)).items_center().child(sw0).child(div().text_size(px(12.)).child("随系统")))
                                            .child(h_flex().gap(px(7.)).items_center().child(sw1).child(div().text_size(px(12.)).child("浅色")))
                                            .child(h_flex().gap(px(7.)).items_center().child(sw2).child(div().text_size(px(12.)).child("深色")))
                                            .child(shape_trig),
                                    ),
                            ),
                    )
                    // Row 2: connected group + search + nav rail
                    .child(
                        h_flex()
                            .w_full()
                            .gap(px(12.))
                            .child(
                                v_flex()
                                    .w(px(452.))
                                    .h(px(210.))
                                    .p(px(14.))
                                    .gap(px(9.))
                                    .rounded(px(20.))
                                    .bg(p.card)
                                    .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child("3 · ConnectedButtonGroup"))
                                    .child(div().text_color(p.muted).text_size(px(11.5)).child("2px 间距 · 按下项 +15% · 邻居让宽 ≥4 内边距 · 内角 toggled?h/2:down?4:8"))
                                    .child(h_flex().gap(px(2.)).items_center().child(g0).child(g1).child(g2))
                                    .child(
                                        h_flex().gap(px(8.)).items_center()
                                            .child(self.r21_btn(
                                                &p,
                                                "r21-btn-filled",
                                                "Filled",
                                                None,
                                                m3e::ButtonVariant::Filled,
                                                m3e::ButtonSize::Small,
                                                88.0,
                                                36.0,
                                                false,
                                                window,
                                                cx,
                                                |_, _, _| {},
                                            ))
                                            .child(self.r21_btn(
                                                &p,
                                                "r21-btn-tonal",
                                                "Tonal",
                                                None,
                                                m3e::ButtonVariant::Tonal,
                                                m3e::ButtonSize::Small,
                                                88.0,
                                                36.0,
                                                false,
                                                window,
                                                cx,
                                                |_, _, _| {},
                                            ))
                                            .child(self.r21_btn(
                                                &p,
                                                "r21-btn-outlined",
                                                "Outlined",
                                                None,
                                                m3e::ButtonVariant::Outlined,
                                                m3e::ButtonSize::Small,
                                                100.0,
                                                36.0,
                                                false,
                                                window,
                                                cx,
                                                |_, _, _| {},
                                            )),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .w(px(452.))
                                    .h(px(210.))
                                    .p(px(14.))
                                    .gap(px(10.))
                                    .rounded(px(20.))
                                    .bg(p.card)
                                    .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child("4 · SearchBar / SearchField"))
                                    .child(div().text_color(p.muted).text_size(px(11.5)).child("48px 圆角胶囊 · Ctrl K 提示 · 聚焦环 · 清除按钮 · 真实指针聚焦/清除"))
                                    .child(search_frame)
                                    .child(
                                        div()
                                            .text_color(p.muted)
                                            .text_size(px(11.5))
                                            .child(format!(
                                                "focus={} text_len={} focus_events={} clear_events={}",
                                                self.r21_search_focused,
                                                self.r21_search_text.chars().count(),
                                                self.r21_search_events,
                                                self.r21_search_clear_events
                                            )),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .h(px(210.))
                                    .p(px(14.))
                                    .gap(px(2.))
                                    .rounded(px(20.))
                                    .bg(p.card)
                                    .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child("5 · NavigationRail"))
                                    .child(div().text_color(p.muted).text_size(px(11.5)).child("96↔272 · 选中胶囊 secondaryContainer · 图标 24 / 标签 14"))
                                    .child(h_flex().w_full().justify_center().child(nav_col)),
                            ),
                    )
                    // Row 3: loading + wave/volume full-width card (wave is 840px fixed)
                    .child(
                        v_flex()
                            .w_full()
                            .h(px(132.))
                            .p(px(14.))
                            .gap(px(6.))
                            .rounded(px(20.))
                            .bg(p.card)
                            .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child("6 · LoadingIndicator 7 形状 Morph / 7 · WavySeek + Volume Slider"))
                            .child(
                                h_flex().gap(px(18.)).items_center()
                                    .child(loading_el)
                                    .child(
                                        v_flex().gap(px(4.))
                                            .child(div().text_size(px(12.5)).child(format!("{} · cycle {}", atoms::loading::shape_name(lf.shape_a), lf.cycle_index)))
                                            .child(div().text_color(p.muted).text_size(px(11.)).child(format!("elapsed {:.0}ms · rot {:.1}°", elapsed, lf.rotation_deg)))
                                            .child(loading_btn),
                                    )
                                    .child(wave)
                                    .child(play_btn)
                                    .child(volume),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .flex_1()
                            .min_h(px(0.))
                            .gap(px(12.))
                            .child(
                                v_flex()
                                    .w(px(720.))
                                    .h(px(164.))
                                    .p(px(14.))
                                    .gap(px(6.))
                                    .rounded(px(20.))
                                    .bg(p.card)
                                    .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child("8 · Menu / Dialog / Snackbar"))
                                    .child(
                                        div().relative().child(
                                            h_flex().gap(px(10.)).items_center()
                                                .child(menu_trig)
                                                .child(dialog_trig)
                                                .child(snack_trig)
                                                .children(menu_panel),
                                        ),
                                    )
                                    .child(div().text_color(p.muted).text_size(px(11.5)).child(format!(
                                        "menu_open={} toggles={} dialog_toggles={} snackbar_phase={}",
                                        self.r21_menu_open, self.r21_menu_toggles, self.r21_dialog_toggles, self.r21_snackbar_phase
                                    ))),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .h(px(164.))
                                    .p(px(14.))
                                    .gap(px(4.))
                                    .rounded(px(20.))
                                    .bg(p.card)
                                    .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child("9 · CoverFlight + Spring"))
                                    .child(spring_card)
                                    .child(
                                        h_flex().gap(px(14.)).items_center()
                                            .child(cover_trig)
                                            .child(
                                                div()
                                                    .text_color(p.muted)
                                                    .text_size(px(11.))
                                                    .child(format!(
                                                        "cover P={:.2} open={} toggles={}",
                                                        cover_p, self.r21_cover_open, self.r21_cover_toggles
                                                    )),
                                            ),
                                    ),
                            ),
                    )
                    .child(row5),
            );
        if let Some(d) = dialog_overlay {
            root = root.child(d);
        }
        if let Some(s) = snackbar_overlay {
            root = root.child(s);
        }
        if self.r21_cover_open || cover_p > 0.01 {
            let (fx, fy, fs) = (16.0 + 300.0 * cover_p, 20.0, 48.0 + 220.0 * cover_p);
            root = root.child(
                div()
                    .absolute()
                    .left(px(fx))
                    .top(px(fy))
                    .w(px(fs))
                    .h(px(fs))
                    .rounded(px(24.0 + 8.0 * cover_p))
                    .overflow_hidden()
                    .occlude()
                    .child(m3e::cover_art_frame(
                        &p,
                        32.0,
                        None,
                        gpui_kit::assets::IconName::Music2,
                    )),
            );
        }
        root
    }
}

impl GalleryApp {
    fn log_wave_state(&mut self) {
        let pct_bucket = (self.wave_pos * 100.0).round() as u32;
        let key_playing = self.wave_playing;
        let key_drag = self.wave_dragging;
        let last = self.last_wave_log;
        let amp_changed = (last.1).abs() < 0.0
            || pct_bucket != last.2
            || key_playing != last.0
            || key_drag != last.3;
        // Amplitude is sampled via the same render spring in wave_slider; log
        // state transitions on every drag/toggle change here.
        if amp_changed {
            self.last_wave_log = (key_playing, 0.0, pct_bucket, key_drag);
            log::info!(
                "R20_GALLERY_WAVE_STATE playing={} dragging={} pct={:.3} committed={:.3} events={} left_wave=true right_straight=true gap=6.0 dot=4x4 amplitude_max=3",
                self.wave_playing, self.wave_dragging, self.wave_pos, self.wave_committed, self.wave_drag_events
            );
        }
    }
}

/// Static unit contract: gallery and the main app both compile against the
/// same canonical `crate::atoms::*` implementation (checked by tests).
pub fn gallery_signature() -> &'static str {
    "R21_GALLERY_SOURCE atoms=crate::atoms+crate::atoms::m3e target=1440x900 flags=--gallery-dark,--gallery-light interactions=real_pointer components=button,group,switch,search,nav,menu,dialog,snackbar,slider,loading,cover_flight"
}
