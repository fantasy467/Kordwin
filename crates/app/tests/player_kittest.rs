//! P3-C: playback bar / queue drawer / now-playing three states (kittest,
//! offline — the demo MockBackend drives progress without any network).
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kordwin_app::boot;
use kordwin_app::shell::Route;
use kordwin_app::ui::KordwinUi;
use kordwin_engine::queue::{PlayerEvent, QueueOp, TrackRef};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-player-{tag}-{}-{}",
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

fn tr(id: &str) -> TrackRef {
    TrackRef::new(id, &format!("曲目 {id}"), "测试艺人", Some(120))
}

fn harness_for(ui: KordwinUi) -> Harness<'static, KordwinUi> {
    let h = Harness::new_state(|ctx, u: &mut KordwinUi| u.ui(ctx), ui);
    kordwin_ui_kit::fonts::install_fonts(&h.ctx);
    h
}

#[test]
fn playbar_playing_shows_controls_and_progress() {
    let dir = temp_dir("playing");
    let mut ui = make_ui(&dir);
    ui.player
        .handle_op(QueueOp::Enqueue(vec![tr("v1"), tr("v2")]))
        .unwrap();
    ui.player
        .handle_op(QueueOp::Play { index: Some(0) })
        .unwrap();
    ui.player.handle_event(PlayerEvent::Playing);
    let mut harness = harness_for(ui);
    // A few frames so the demo backend ticks progress.
    for _ in 0..5 {
        harness.step();
    }
    assert!(harness.query_by_label("上一首").is_some());
    assert!(harness.query_by_label("下一首").is_some());
    assert!(harness.query_by_label("队列").is_some());
    assert!(
        harness.query_by_label("⏸").is_some(),
        "playing state shows pause glyph"
    );
    let st = harness.state().player.state();
    assert_eq!(st, kordwin_engine::queue::QueueState::Playing);
    println!("PLAYBAR playing=PASS state={st:?}");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn playbar_paused_shows_play_glyph() {
    let dir = temp_dir("paused");
    let mut ui = make_ui(&dir);
    ui.player
        .handle_op(QueueOp::Enqueue(vec![tr("v1")]))
        .unwrap();
    ui.player
        .handle_op(QueueOp::Play { index: Some(0) })
        .unwrap();
    ui.player.handle_event(PlayerEvent::Playing);
    ui.player.handle_op(QueueOp::PlayPause).unwrap(); // pause
    let mut harness = harness_for(ui);
    harness.step();
    assert!(
        harness.query_by_label("▶").is_some(),
        "paused state shows play glyph"
    );
    assert_eq!(
        harness.state().player.state(),
        kordwin_engine::queue::QueueState::Paused
    );
    println!("PLAYBAR paused=PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn now_playing_error_state_shows_retry_and_settings() {
    let dir = temp_dir("error");
    let mut ui = make_ui(&dir);
    // P7-F1c: real playback progress now auto-recovers Error → Playing, so use
    // a non-ticking mock here to hold the genuine error state for UI assertions.
    ui.player = kordwin_engine::PlayerController::new(
        Box::new(kordwin_engine::backend::MockBackend::new()),
        kordwin_core::events::EventBus::new(),
    );
    ui.player
        .handle_op(QueueOp::Enqueue(vec![tr("v1")]))
        .unwrap();
    ui.player
        .handle_op(QueueOp::Play { index: Some(0) })
        .unwrap();
    // Backend failure → Error (same path the bridge backend feeds).
    ui.player.handle_event(PlayerEvent::Error {
        message: "播放通道不可用".into(),
    });
    ui.state.navigate(Route::NowPlaying);
    let mut harness = harness_for(ui);
    harness.run();
    assert!(harness.query_by_label("播放失败").is_some());
    assert!(harness.query_by_label("重试").is_some());
    assert!(harness
        .query_by_label("打开「设置 · 网络与代理」")
        .is_some());
    assert_eq!(
        harness.state().player.state(),
        kordwin_engine::queue::QueueState::Error
    );
    println!("NOWPLAYING error=PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn queue_drawer_lists_items_with_current_marker() {
    let dir = temp_dir("drawer");
    let mut ui = make_ui(&dir);
    ui.player
        .handle_op(QueueOp::Enqueue(vec![tr("v1"), tr("v2"), tr("v3")]))
        .unwrap();
    ui.player
        .handle_op(QueueOp::Play { index: Some(1) })
        .unwrap();
    ui.queue_open = true;
    let mut harness = harness_for(ui);
    // Playing state repaints every frame (progress ticks) — bounded steps.
    for _ in 0..6 {
        harness.step();
    }
    assert!(harness.query_by_label("播放队列").is_some());
    assert!(
        harness.query_by_label("▶ 曲目 v2 · 测试艺人").is_some(),
        "current track marked"
    );
    assert!(harness.query_by_label("曲目 v1 · 测试艺人").is_some());
    println!("QUEUE drawer=PASS current_marker=PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn now_playing_playing_state_shows_track_info() {
    let dir = temp_dir("np");
    let mut ui = make_ui(&dir);
    ui.player
        .handle_op(QueueOp::Enqueue(vec![tr("v1")]))
        .unwrap();
    ui.player
        .handle_op(QueueOp::Play { index: Some(0) })
        .unwrap();
    ui.player.handle_event(PlayerEvent::Playing);
    ui.state.navigate(Route::NowPlaying);
    let mut harness = harness_for(ui);
    for _ in 0..4 {
        harness.step();
    }
    assert!(
        harness.query_by_label("曲目 v1").is_some(),
        "track title shown"
    );
    assert!(harness.query_by_label("播放/暂停").is_some());
    // Failure hint must NOT be visible in playing state.
    assert!(harness.query_by_label("播放失败").is_none());
    println!("NOWPLAYING playing=PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

/// One-off visual evidence (run with `UPDATE_SNAPSHOTS=1 cargo test -- --ignored`):
/// playback bar playing / queue drawer / now-playing failure state.
#[test]
#[ignore]
fn snapshot_player_states() {
    // Pin the build id so committed snapshots do not churn on every commit.
    std::env::set_var("KORDWIN_SNAPSHOT_BUILD_ID", "0000000");
    // Playing (bar + now playing page).
    let dir = temp_dir("snap-playing");
    let mut ui = make_ui(&dir);
    ui.player
        .handle_op(QueueOp::Enqueue(vec![tr("v1"), tr("v2")]))
        .unwrap();
    ui.player
        .handle_op(QueueOp::Play { index: Some(0) })
        .unwrap();
    ui.player.handle_event(PlayerEvent::Playing);
    ui.state.navigate(Route::NowPlaying);
    let mut harness = harness_for(ui);
    for _ in 0..4 {
        harness.step();
    }
    harness.snapshot("player_state_playing");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);

    // Queue drawer.
    let dir = temp_dir("snap-drawer");
    let mut ui = make_ui(&dir);
    ui.player
        .handle_op(QueueOp::Enqueue(vec![tr("v1"), tr("v2"), tr("v3")]))
        .unwrap();
    ui.player
        .handle_op(QueueOp::Play { index: Some(1) })
        .unwrap();
    ui.player.handle_event(PlayerEvent::Playing);
    ui.queue_open = true;
    let mut harness = harness_for(ui);
    for _ in 0..6 {
        harness.step();
    }
    harness.snapshot("player_state_drawer");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);

    // Failure state.
    let dir = temp_dir("snap-error");
    let mut ui = make_ui(&dir);
    ui.player
        .handle_op(QueueOp::Enqueue(vec![tr("v1")]))
        .unwrap();
    ui.player
        .handle_op(QueueOp::Play { index: Some(0) })
        .unwrap();
    ui.player.handle_event(PlayerEvent::Error {
        message: "播放通道不可用".into(),
    });
    ui.state.navigate(Route::NowPlaying);
    let mut harness = harness_for(ui);
    for _ in 0..6 {
        harness.step();
    }
    harness.snapshot("player_state_error");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}
