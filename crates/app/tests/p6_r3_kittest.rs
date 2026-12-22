//! P6-R3 kittest: Wavy Progress pause flattens via Effect Spring (no overshoot)
//! and reduced motion snaps to end states; migrated playlist detail + library
//! keyboard activation and visible focus contract.
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kordwin_app::boot;
use kordwin_app::shell::{DetailKind, Route};
use kordwin_app::ui::KordwinUi;
use kordwin_engine::queue::{PlayerEvent, QueueOp, TrackRef};
use kordwin_ui_kit::motion::{motion_stats, SpringState};
use kordwin_ytm_auth::SessionState;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-p6r3-{tag}-{}-{}",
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

fn playing_now_playing(reduced_motion: bool, dir: &Path) -> KordwinUi {
    let mut ui = make_ui(dir);
    ui.theme.reduced_motion = reduced_motion;
    ui.player
        .handle_op(QueueOp::Enqueue(vec![TrackRef::new(
            "v1",
            "曲目 v1",
            "测试艺人",
            Some(180),
        )]))
        .unwrap();
    ui.player
        .handle_op(QueueOp::Play { index: Some(0) })
        .unwrap();
    ui.player.handle_event(PlayerEvent::Playing);
    ui.state.navigate(Route::NowPlaying);
    ui
}

fn wavy_amp(h: &Harness<'static, KordwinUi>) -> SpringState<f32> {
    let id = egui::Id::new("np_wavy_big").with("amplitude");
    h.ctx
        .data(|d| d.get_temp::<SpringState<f32>>(id))
        .expect("wavy progress amplitude spring exists")
}

#[test]
fn wavy_pause_flattens_via_effect_spring_and_reduced_motion_snaps() {
    let dir = temp_dir("wavy");
    let ui = playing_now_playing(false, &dir);
    let mut h = harness_with_dt(ui, 1.0 / 60.0);
    for _ in 0..80 {
        h.step();
    }
    let playing = wavy_amp(&h);
    assert!(
        playing.value > 4.5,
        "playing wave reaches full amplitude, got {}",
        playing.value
    );
    h.state_mut().player.handle_op(QueueOp::PlayPause).unwrap();
    h.step();
    let early = wavy_amp(&h);
    assert!(
        early.value > 0.0 && early.value < playing.value,
        "pause flattens through spring, not a snap (early={})",
        early.value
    );
    let mut min_amp = f32::INFINITY;
    for _ in 0..90 {
        h.step();
        min_amp = min_amp.min(wavy_amp(&h).value);
    }
    let settled = wavy_amp(&h);
    assert!(
        settled.value.abs() < 0.01 && settled.target == 0.0,
        "paused wave settles flat, got {}",
        settled.value
    );
    assert!(
        min_amp >= -0.001,
        "Effect Spring never overshoots: {min_amp}"
    );
    println!(
        "P6_R3_WAVY playing_amp={:.2} pause_early={:.2} pause_settled={:.4} min={:.4} PASS",
        playing.value, early.value, settled.value, min_amp
    );
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);

    let dir = temp_dir("wavy-rm");
    let ui = playing_now_playing(true, &dir);
    let mut hr = harness_with_dt(ui, 1.0 / 60.0);
    hr.step();
    let rm_play = wavy_amp(&hr);
    assert!(
        (rm_play.value - 5.0).abs() < 0.01,
        "reduced motion reaches full wave immediately, got {}",
        rm_play.value
    );
    hr.state_mut().player.handle_op(QueueOp::PlayPause).unwrap();
    hr.step();
    let rm_pause = wavy_amp(&hr);
    assert_eq!(rm_pause.value, 0.0, "reduced motion flattens in one frame");
    println!(
        "P6_R3_WAVY reduced_playing={:.2} reduced_paused={:.2} PASS",
        rm_play.value, rm_pause.value
    );
    drop(hr);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn migrated_detail_library_keyboard_activation_and_focus_ring() {
    let dir = temp_dir("kbd");
    let mut ui = make_ui(&dir);
    ui.seed_demo_detail(DetailKind::Playlist);
    ui.state.navigate(Route::Detail(
        DetailKind::Playlist,
        "demo-playlist".to_string(),
    ));
    let mut h = harness_with_dt(ui, 1.0 / 60.0);
    h.step();
    let main = h.get_by_label("播放全部");
    main.focus();
    h.step();
    h.press_key(egui::Key::Enter);
    h.step();
    assert!(
        !h.state().player.core().queue.items.is_empty(),
        "Enter on focused Split Button starts playlist playback"
    );
    let style = h.ctx.style();
    let ring = style.visuals.widgets.active.bg_stroke;
    assert!(
        ring.width >= 2.0,
        "focus ring width must be >=2px, got {}",
        ring.width
    );
    println!(
        "P6_R3_KBD detail_play_all=PASS focus_ring={:.1}px color={:?} PASS",
        ring.width, ring.color
    );
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);

    let dir = temp_dir("lib-kbd");
    let mut ui = make_ui(&dir);
    ui.seed_demo_library(SessionState::Authenticated);
    ui.state.navigate(Route::Library);
    let mut h2 = harness_with_dt(ui, 1.0 / 60.0);
    h2.step();
    let node = h2.get_by_label("深夜巡航");
    node.focus();
    h2.step();
    h2.press_key(egui::Key::Enter);
    h2.step();
    assert!(
        matches!(
            h2.state().state.route(),
            Route::Detail(DetailKind::Playlist, _)
        ),
        "Enter on focused library playlist opens its detail, got {:?}",
        h2.state().state.route()
    );
    let stats = motion_stats(&h2.ctx);
    println!(
        "P6_R3_KBD library_card_open=PASS active_springs={} settled_springs={} PASS",
        stats.active_springs, stats.settled_springs
    );
    drop(h2);
    let _ = std::fs::remove_dir_all(&dir);
}
