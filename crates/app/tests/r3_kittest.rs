//! P4-D (R3) kittest: native shell wiring (tray menu actions, SMTC button
//! events, media hotkeys) → playback commands → engine queue ops.
use egui_kittest::Harness;
use kordwin_app::boot;
use kordwin_app::ui::KordwinUi;
use kordwin_engine::queue::{PlayerEvent, QueueOp, TrackRef};
use kordwin_platform_win::media_session::{
    command_for_hotkey, command_for_smtc_button, command_for_tray_action, MediaCommand, SmtcButton,
};
use kordwin_platform_win::native_shell::{HotkeyAction, PumpEvent, TrayAction};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-r3-{tag}-{}-{}",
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

fn harness_for(ui: KordwinUi) -> Harness<'static, KordwinUi> {
    let h = Harness::new_state(|ctx, u: &mut KordwinUi| u.ui(ctx), ui);
    kordwin_ui_kit::fonts::install_fonts(&h.ctx);
    h
}

fn tr(id: &str) -> TrackRef {
    TrackRef::new(id, &format!("曲目 {id}"), "测试艺人", Some(120))
}

#[test]
fn smtc_buttons_drive_play_pause_next_previous() {
    // Pure mapping first (logic layer).
    assert_eq!(
        command_for_smtc_button(SmtcButton::Play),
        Some(MediaCommand::PlayPause)
    );
    assert_eq!(
        command_for_smtc_button(SmtcButton::Pause),
        Some(MediaCommand::PlayPause)
    );
    assert_eq!(
        command_for_smtc_button(SmtcButton::Next),
        Some(MediaCommand::Next)
    );
    assert_eq!(
        command_for_smtc_button(SmtcButton::Previous),
        Some(MediaCommand::Previous)
    );
    assert_eq!(command_for_smtc_button(SmtcButton::Stop), None);

    let dir = temp_dir("smtc");
    let mut ui = make_ui(&dir);
    ui.player
        .handle_op(QueueOp::Enqueue(vec![tr("v1"), tr("v2"), tr("v3")]))
        .unwrap();
    ui.player
        .handle_op(QueueOp::Play { index: Some(0) })
        .unwrap();
    ui.player.handle_event(PlayerEvent::Playing);
    let mut harness = harness_for(ui);
    harness.step();
    let ctx = egui::Context::default();
    let now_id = |h: &Harness<'static, KordwinUi>| {
        h.state()
            .player
            .core()
            .queue
            .current()
            .map(|t| t.video_id.clone())
    };
    assert_eq!(now_id(&harness).as_deref(), Some("v1"));
    assert_eq!(
        harness.state().player.state(),
        kordwin_engine::queue::QueueState::Playing
    );

    // SMTC Pause → PlayPause.
    harness
        .state_mut()
        .handle_smtc_button(&ctx, SmtcButton::Pause);
    harness.step();
    assert_eq!(
        harness.state().player.state(),
        kordwin_engine::queue::QueueState::Paused,
        "Pause button pauses"
    );
    // SMTC Play → PlayPause resumes.
    harness
        .state_mut()
        .handle_smtc_button(&ctx, SmtcButton::Play);
    harness.step();
    assert_eq!(
        harness.state().player.state(),
        kordwin_engine::queue::QueueState::Playing,
        "Play button resumes"
    );
    // SMTC Next → next track; Previous → back.
    harness
        .state_mut()
        .handle_smtc_button(&ctx, SmtcButton::Next);
    harness.step();
    let idx_next = now_id(&harness);
    assert_eq!(
        idx_next.as_deref(),
        Some("v2"),
        "SMTC Next advances the queue"
    );
    harness
        .state_mut()
        .handle_smtc_button(&ctx, SmtcButton::Previous);
    harness.step();
    let idx_prev = now_id(&harness);
    assert_eq!(idx_prev.as_deref(), Some("v1"), "SMTC Previous goes back");
    // Stop is ignored (not a playback command).
    harness
        .state_mut()
        .handle_smtc_button(&ctx, SmtcButton::Stop);
    harness.step();
    assert_eq!(now_id(&harness).as_deref(), Some("v1"));
    println!("R3_SMTC play/pause->PlayPause next={idx_next:?} prev={idx_prev:?} stop=ignored PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tray_menu_and_hotkeys_drive_queue_and_window_actions() {
    // Mapping layer.
    assert_eq!(
        command_for_tray_action(TrayAction::PlayPause),
        Some(MediaCommand::PlayPause)
    );
    assert_eq!(
        command_for_tray_action(TrayAction::Next),
        Some(MediaCommand::Next)
    );
    assert_eq!(
        command_for_tray_action(TrayAction::Previous),
        Some(MediaCommand::Previous)
    );
    assert_eq!(command_for_tray_action(TrayAction::Show), None);
    assert_eq!(command_for_tray_action(TrayAction::Quit), None);
    assert_eq!(
        command_for_hotkey(HotkeyAction::PlayPause),
        MediaCommand::PlayPause
    );

    let dir = temp_dir("tray");
    let mut ui = make_ui(&dir);
    ui.player
        .handle_op(QueueOp::Enqueue(vec![tr("v1"), tr("v2"), tr("v3")]))
        .unwrap();
    ui.player
        .handle_op(QueueOp::Play { index: Some(0) })
        .unwrap();
    ui.player.handle_event(PlayerEvent::Playing);
    let mut harness = harness_for(ui);
    harness.step();
    let ctx = egui::Context::default();
    let now_id = |h: &Harness<'static, KordwinUi>| {
        h.state()
            .player
            .core()
            .queue
            .current()
            .map(|t| t.video_id.clone())
    };

    // Tray menu: 播放/暂停 → pause; 下一首 → v2; 上一首 → v1.
    harness
        .state_mut()
        .handle_tray_action(&ctx, TrayAction::PlayPause);
    harness.step();
    assert_eq!(
        harness.state().player.state(),
        kordwin_engine::queue::QueueState::Paused
    );
    harness
        .state_mut()
        .handle_tray_action(&ctx, TrayAction::Next);
    harness.step();
    let n = now_id(&harness);
    assert_eq!(n.as_deref(), Some("v2"));
    harness
        .state_mut()
        .handle_tray_action(&ctx, TrayAction::Previous);
    harness.step();
    assert_eq!(now_id(&harness).as_deref(), Some("v1"));

    // Media hotkey via the pump event path (Next).
    harness
        .state_mut()
        .handle_pump_event(&ctx, PumpEvent::Hotkey(HotkeyAction::Next));
    harness.step();
    assert_eq!(now_id(&harness).as_deref(), Some("v2"));
    // 显示主窗 / 退出 → window-level actions (counters + viewport commands).
    harness
        .state_mut()
        .handle_pump_event(&ctx, PumpEvent::Tray(TrayAction::Show));
    harness.step();
    assert_eq!(harness.state().native_show_requests, 1);
    harness
        .state_mut()
        .handle_pump_event(&ctx, PumpEvent::Tray(TrayAction::Quit));
    harness.step();
    assert_eq!(harness.state().native_quit_requests, 1);
    // Closed pump event is a harmless no-op.
    harness
        .state_mut()
        .handle_pump_event(&ctx, PumpEvent::Closed);
    harness.step();
    assert_eq!(harness.state().native_show_requests, 1);
    assert_eq!(harness.state().native_quit_requests, 1);
    println!("R3_TRAY/HOTKEY menu(playpause/next/prev) hotkey=next show_req=1 quit_req=1 PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}
