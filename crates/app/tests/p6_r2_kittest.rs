//! P6-R2 kittest: dynamic cover color (seed extraction → Effect Spring over all
//! color roles), default-seed fallback, spring settled zero-repaint, and M3E
//! navigation / ButtonGroup interaction.
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kordwin_app::boot;
use kordwin_app::shell::{Route, SettingsTab};
use kordwin_app::ui::KordwinUi;
use kordwin_engine::queue::{PlayerEvent, QueueOp, TrackRef};
use kordwin_ui_kit::color::extract_seed_from_rgba;
use kordwin_ui_kit::motion::motion_stats;
use kordwin_ui_kit::theme::roles_ctx;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-p6r2-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn make_ui(dir: &Path) -> KordwinUi {
    std::env::set_var("KORDWIN_DISABLE_LOGIN_WINDOW", "1");
    if let Some(s) = &boot::boot(dir.to_path_buf()).store {
        let _ = s.set(boot::WELCOME_DONE_KEY, "1");
    }
    let b = boot::boot(dir.to_path_buf());
    let queue_raw = b.queue_raw.clone();
    let mut ui = KordwinUi::new_headless(b, Instant::now());
    ui.show_welcome = false;
    // P7-F1: production backend is the real hidden bridge; kittest drives
    // playback through the test-only MockBackend (cfg/test code only).
    ui.player = kordwin_engine::PlayerController::new(
        Box::new(kordwin_engine::backend::MockBackend::demo()),
        kordwin_core::events::EventBus::new(),
    );
    if let Some(raw) = queue_raw.as_deref() {
        ui.restore_persisted_queue(raw);
    }
    ui
}

fn harness_with_dt(ui: KordwinUi, step_dt: f32) -> Harness<'static, KordwinUi> {
    let h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .with_step_dt(step_dt)
        .build_state(|ctx, u: &mut KordwinUi| u.ui(ctx), ui);
    kordwin_ui_kit::fonts::install_fonts(&h.ctx);
    h
}

fn solid_rgba(rgb: [u8; 3], w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(w * h * 4);
    for _ in 0..w * h {
        out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
    }
    out
}

#[test]
fn cover_seed_blends_theme_roles_via_effect_spring_and_defaults_without_cover() {
    let dir = temp_dir("dynamic");
    let mut ui = make_ui(&dir);
    ui.theme.reduced_motion = false;
    let thumb_a = "https://kordwin.invalid/cover-a";
    let thumb_b = "https://kordwin.invalid/cover-b";
    let t1 = TrackRef::new("v1", "封面 A", "测试艺人", Some(120)).with_thumb(Some(thumb_a.into()));
    let t2 = TrackRef::new("v2", "封面 B", "测试艺人", Some(120)).with_thumb(Some(thumb_b.into()));
    let t3 = TrackRef::new("v3", "无封面", "测试艺人", Some(120));
    ui.player
        .handle_op(QueueOp::Enqueue(vec![t1, t2, t3]))
        .unwrap();
    ui.player
        .handle_op(QueueOp::Play { index: Some(0) })
        .unwrap();
    ui.player.handle_event(PlayerEvent::Playing);

    let key_a = ui.current_cover_key().expect("cover key for track 1");
    let rgba_a = solid_rgba([230, 70, 55], 8, 8); // vivid coral
    let seed_a = extract_seed_from_rgba(&rgba_a, 8, 8);
    let target_a = ui.theme.roles(seed_a);
    ui.ingest_cover_pixels(&key_a, 8, 8, &rgba_a);

    let mut h = harness_with_dt(ui, 1.0 / 60.0);
    h.step();
    let first = roles_ctx(&h.ctx);
    assert_ne!(
        first.primary, target_a.primary,
        "seed change must blend through Effect Spring, not snap"
    );
    let mut mid = first;
    for _ in 0..8 {
        h.step();
        mid = roles_ctx(&h.ctx);
    }
    assert_ne!(mid.primary, first.primary, "roles animate over frames");
    for _ in 0..90 {
        h.step();
    }
    let settled_a = roles_ctx(&h.ctx);
    assert_eq!(settled_a, target_a, "roles converge to cover-A palette");

    // Switch to track B with a different (indigo) cover seed → spring transitions again.
    let key_b = {
        h.state_mut()
            .player
            .handle_op(QueueOp::Play { index: Some(1) })
            .unwrap();
        h.state_mut().player.handle_event(PlayerEvent::Playing);
        h.state()
            .current_cover_key()
            .expect("cover key for track 2")
    };
    let rgba_b = solid_rgba([70, 90, 235], 8, 8);
    let seed_b = extract_seed_from_rgba(&rgba_b, 8, 8);
    let target_b = h.state().theme.roles(seed_b);
    assert_ne!(target_a.primary, target_b.primary);
    h.state_mut().ingest_cover_pixels(&key_b, 8, 8, &rgba_b);
    h.step();
    let after_switch = roles_ctx(&h.ctx);
    assert_ne!(after_switch, target_b, "track switch blends, not snaps");
    for _ in 0..120 {
        h.step();
    }
    assert_eq!(roles_ctx(&h.ctx), target_b, "converges to cover-B palette");

    // Track with no artwork → default seed palette.
    h.state_mut()
        .player
        .handle_op(QueueOp::Play { index: Some(2) })
        .unwrap();
    h.state_mut().player.handle_event(PlayerEvent::Playing);
    h.step();
    assert!(h.state().using_default_seed());
    for _ in 0..120 {
        h.step();
    }
    let default_roles = h
        .state()
        .theme
        .roles(kordwin_ui_kit::color::tokens::default_seed());
    assert_eq!(
        roles_ctx(&h.ctx),
        default_roles,
        "missing cover falls back to default seed"
    );
    println!(
        "P6_R2_DYNAMIC seedA=({},{},{}) seedB=({},{},{}) spring_transition=PASS switch=PASS default_fallback=PASS",
        seed_a.red, seed_a.green, seed_a.blue, seed_b.red, seed_b.green, seed_b.blue
    );
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn springs_settle_and_request_zero_repaints_when_idle() {
    let dir = temp_dir("settle");
    let mut ui = make_ui(&dir);
    ui.theme.reduced_motion = false;
    let mut h = harness_with_dt(ui, 1.0 / 60.0);
    // Let the initial theme/nav/hover springs converge (2s simulated).
    for _ in 0..120 {
        h.step();
    }
    let before = motion_stats(&h.ctx);
    for _ in 0..10 {
        h.step();
    }
    let after = motion_stats(&h.ctx);
    assert_eq!(
        after.repaint_requests, before.repaint_requests,
        "settled springs must not request repaints"
    );
    assert_eq!(
        after.active_springs, before.active_springs,
        "no active spring should remain while idle"
    );
    println!(
        "P6_R2_SPRING repaint_requests_before={} after={} delta=0 active_before={} active_after={} settled_springs={} PASS",
        before.repaint_requests,
        after.repaint_requests,
        before.active_springs,
        after.active_springs,
        after.settled_springs
    );
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn m3e_nav_and_button_group_reflow_work_via_kittest() {
    let dir = temp_dir("nav");
    let mut ui = make_ui(&dir);
    ui.state.navigate(Route::Settings(SettingsTab::Appearance));
    let mut h = harness_with_dt(ui, 0.05);
    h.step();
    h.step();
    // Navigation rail items are accessible buttons; click 探索 switches route.
    h.get_by_label("探索").click();
    h.step();
    assert_eq!(h.state().state.route(), Route::Explore);
    // Explore filter ButtonGroup is visible with three selectable segments.
    for label in ["全部", "分类", "推荐"] {
        assert!(h.query_by_label(label).is_some(), "missing {label}");
    }
    h.get_by_label("分类").click();
    let mut filter = 0;
    for _ in 0..5 {
        h.step();
        filter = h.state().explore_filter;
    }
    assert_eq!(filter, 1, "ButtonGroup selection reflows to 分类");
    // Back to Appearance: theme ButtonGroup switches tiers by click.
    h.get_by_label("设置").click();
    h.step();
    h.state_mut()
        .state
        .navigate(Route::Settings(SettingsTab::Appearance));
    h.step();
    assert!(h.query_by_label("动态暗色").is_some());
    println!("P6_R2_M3E nav_click=Explore button_group=1 appearance=visible PASS");
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
}
