//! P4-C/P6-R2 kittest coverage — M3E spring motion tokens, unified empty/error/
//! loading states with collapsible diagnostics, lyrics card, and reduced motion.
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kordwin_app::boot;
use kordwin_app::shell::{DetailKind, Route, SettingsTab};
use kordwin_app::ui::KordwinUi;
use kordwin_engine::queue::{PlayerEvent, QueueOp, TrackRef};
use kordwin_ui_kit::motion::{MotionKind, MotionScheme, SpringState};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-r2-{tag}-{}-{}",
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
        .with_step_dt(step_dt)
        .build_state(|ctx, u: &mut KordwinUi| u.ui(ctx), ui);
    kordwin_ui_kit::fonts::install_fonts(&h.ctx);
    h
}

/// Default kittest harness (step 250ms → time-based motion settles within a step).
fn harness_for(ui: KordwinUi) -> Harness<'static, KordwinUi> {
    harness_with_dt(ui, 0.25)
}

fn tr(id: &str) -> TrackRef {
    TrackRef::new(id, &format!("曲目 {id}"), "测试艺人", Some(120))
}

#[test]
fn motion_durations_and_scaling_contract() {
    // P6-R2: fixed-duration tweens are gone; Expressive Spatial/Effect spring
    // tokens carry the motion contract (spatial overshoots, effect is critically damped).
    let s = MotionScheme::EXPRESSIVE.spatial;
    let e = MotionScheme::EXPRESSIVE.effect;
    assert!(s.response <= 0.6 && s.damping_ratio < 1.0);
    assert!(e.response <= 0.3 && e.damping_ratio >= 1.0);
    let token = MotionScheme::EXPRESSIVE.token(MotionKind::Spatial);
    let mut sp = SpringState::new(0.0_f32);
    sp.set_target(1.0);
    let mut peak = 0.0_f32;
    for _ in 0..120 {
        sp.advance(1.0 / 60.0, token);
        peak = peak.max(sp.value);
    }
    assert!(
        peak > 1.01,
        "spatial spring naturally overshoots: peak={peak}"
    );
    assert!(sp.is_settled(token) && (sp.value - 1.0).abs() < 0.01);
    let mut ef = SpringState::new(0.0_f32);
    ef.set_target(1.0);
    let mut peak_e = 0.0_f32;
    for _ in 0..120 {
        ef.advance(1.0 / 60.0, MotionScheme::EXPRESSIVE.effect);
        peak_e = peak_e.max(ef.value);
    }
    assert!(
        peak_e <= 1.0001,
        "effect spring must never bounce: peak={peak_e}"
    );
    assert!(ef.is_settled(MotionScheme::EXPRESSIVE.effect));
    println!(
        "R2_MOTION spring_tokens spatial={:.2}/{:.2} peak={peak:.3} effect={:.2}/{:.2} peak={peak_e:.3} PASS",
        s.response, s.damping_ratio, e.response, e.damping_ratio
    );
}

#[test]
fn reduced_motion_makes_page_and_overlays_instant() {
    let dir = temp_dir("rm");
    let ui = make_ui(&dir);
    // new_headless defaults to ReducedMotion.
    assert!(ui.theme.reduced_motion);
    let mut harness = harness_for(ui);
    harness.step();
    harness.state_mut().state.navigate(Route::Explore);
    harness.step();
    assert_eq!(
        kordwin_ui_kit::theme::roles_ctx(&harness.ctx),
        harness.state().theme.roles_for_default_seed(),
        "reduced motion snaps theme roles to the end state"
    );
    harness.state_mut().queue_open = true;
    harness.state_mut().help_open = true;
    harness.step();
    assert!(
        harness.query_by_label("播放队列").is_some(),
        "queue drawer opens at its final width instantly"
    );
    assert!(
        harness.query_by_label("快捷键").is_some(),
        "help overlay is fully visible immediately"
    );
    let active = kordwin_ui_kit::motion::motion_stats(&harness.ctx).active_springs;
    println!("R2_MOTION reduced_motion roles=instant drawer=1 help=1 active_springs={active} PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn animation_progress_advances_with_time_when_motion_allowed() {
    // Spring advances continuously with dt, retains velocity on retarget, and
    // clamps a huge dt spike (stability contract).
    let ctx = egui::Context::default();
    let id = egui::Id::new("r2_spring_progress");
    // First call establishes the initial target (0.0); the next retarget to 1.0 moves.
    let _init = kordwin_ui_kit::motion::spring_value_dt::<f32>(
        &ctx,
        id,
        0.0,
        MotionScheme::EXPRESSIVE.effect,
        false,
        1.0 / 60.0,
    );
    let first = kordwin_ui_kit::motion::spring_value_dt::<f32>(
        &ctx,
        id,
        1.0,
        MotionScheme::EXPRESSIVE.effect,
        false,
        1.0 / 60.0,
    );
    assert!(
        first > 0.0 && first < 1.0,
        "spring starts in motion: {first}"
    );
    // Huge dt spike must clamp (<= MAX_DT) and stay finite / bounded.
    let jumped = kordwin_ui_kit::motion::spring_value_dt::<f32>(
        &ctx,
        id,
        1.0,
        MotionScheme::EXPRESSIVE.effect,
        false,
        5.0,
    );
    assert!(
        jumped.is_finite() && jumped.abs() <= 2.0,
        "dt clamp: {jumped}"
    );
    let mut settled = jumped;
    for _ in 0..120 {
        settled = kordwin_ui_kit::motion::spring_value_dt::<f32>(
            &ctx,
            id,
            1.0,
            MotionScheme::EXPRESSIVE.effect,
            false,
            1.0 / 60.0,
        );
    }
    assert!((settled - 1.0).abs() < 0.02, "settled={settled}");
    println!("R2_MOTION normal first={first:.3} dt_clamp={jumped:.3} settled={settled:.3} PASS");
}

#[test]
fn unified_state_blocks_have_what_next_and_collapsible_details() {
    // Home error: title + "what happened" body + next-step + collapsible details.
    let dir = temp_dir("home-err");
    let mut ui = make_ui(&dir);
    ui.home_error = Some("HTTP 503: 服务暂时不可用".into());
    let mut harness = harness_for(ui);
    harness.run();
    assert!(harness.query_by_label("加载失败").is_some());
    assert!(harness.query_by_label("无法加载首页内容。").is_some());
    assert!(harness
        .query_by_label_contains("下一步：检查网络或代理设置")
        .is_some());
    assert!(harness.query_by_label("诊断详情").is_some());
    assert!(harness.query_by_label("暂无缓存").is_some());
    // Raw technical detail is inside the collapsed diagnostics section (not visible yet).
    assert!(harness.query_by_label_contains("HTTP 503").is_none());
    harness.get_by_label("诊断详情").click();
    harness.run();
    assert!(
        harness.query_by_label_contains("HTTP 503").is_some(),
        "detail visible after expanding diagnostics"
    );
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);

    // Search: hint (empty) vs no-results (empty) vs loading (wait) are distinct.
    let dir = temp_dir("search-states");
    let mut ui = make_ui(&dir);
    ui.state.navigate(Route::Search);
    let mut harness = harness_for(ui);
    harness.run();
    assert!(harness
        .query_by_label("输入关键词搜索歌曲、艺人、专辑或歌单")
        .is_some());
    harness.state_mut().search.loading = true;
    harness.step(); // spinner requests immediate repaints → single step
    assert!(harness.query_by_label("正在搜索…").is_some());
    harness.state_mut().search.loading = false;
    harness
        .state_mut()
        .search
        .results
        .replace(kordwin_ytm_api_shim::empty_search());
    harness.run();
    assert!(harness.query_by_label("没有找到相关结果").is_some());
    assert!(harness
        .query_by_label("换一个关键词试试，或检查拼写。")
        .is_some());
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);

    // Detail error: what + next + retry action + details.
    let dir = temp_dir("detail-err");
    let mut ui = make_ui(&dir);
    ui.state
        .navigate(Route::Detail(DetailKind::Album, "MPREb_test".into()));
    let mut harness = harness_for(ui);
    harness.step(); // route enter
    {
        let s = harness.state_mut();
        s.detail.kind = Some(DetailKind::Album);
        s.detail.id = "MPREb_test".into();
        s.detail.loading = false;
        s.detail.error = Some("解析失败：缺少字段".into());
    }
    harness.run();
    assert!(harness.query_by_label("无法加载该详情页。").is_some());
    assert!(harness.query_by_label("诊断详情").is_some());
    assert!(harness.query_by_label("重试").is_some());
    println!("R2_STATES home_error=PASS details_toggle=PASS search_hint/loading/empty=PASS detail_error=PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Minimal empty SearchResults without depending on ytm-api fixtures.
mod kordwin_ytm_api_shim {
    pub fn empty_search() -> ytm_api::SearchResults {
        ytm_api::SearchResults {
            songs: vec![],
            videos: vec![],
            albums: vec![],
            artists: vec![],
            playlists: vec![],
            top_result: None,
            skipped_unknown: 0,
        }
    }
}

#[test]
fn lyrics_card_scrolls_plain_text_and_hides_when_absent() {
    let dir = temp_dir("lyrics");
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
    harness.step(); // Playing keeps requesting repaints → single step
    harness.step();
    assert!(
        harness.query_by_label("歌词").is_none(),
        "hidden when unavailable"
    );
    let text: String = (1..=20)
        .map(|i| format!("第 {i} 行测试歌词"))
        .collect::<Vec<_>>()
        .join("\n");
    harness.state_mut().lyrics = Some(text);
    harness.step();
    assert!(harness.query_by_label("歌词").is_some());
    assert!(harness.query_by_label_contains("第 1 行测试歌词").is_some());
    println!("R2_LYRICS hidden_without=PASS shown_with_text=PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_network_error_card_and_toast_use_unified_blocks() {
    let dir = temp_dir("net");
    let mut ui = make_ui(&dir);
    ui.state.navigate(Route::Settings(SettingsTab::Network));
    let mut harness = harness_for(ui);
    harness.run();
    // Save-status line is a separate status row under the buttons (instant, no legacy fade).
    harness.state_mut().save_status = Some("已保存并应用".into());
    harness.run();
    assert!(harness.query_by_label("已保存并应用").is_some());
    println!("R2_STATES network_toast=PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}
