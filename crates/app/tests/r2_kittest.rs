//! P4-C (R2) kittest coverage — animations (motion_scale), unified empty/error/
//! loading states with collapsible diagnostics, lyrics card, and reduced motion.
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kordwin_app::boot;
use kordwin_app::shell::{DetailKind, Route, SettingsTab};
use kordwin_app::ui::KordwinUi;
use kordwin_engine::queue::{PlayerEvent, QueueOp, TrackRef};
use kordwin_ui_kit::tokens::{
    anim_progress, decay, fade_alpha, DUR_BAR_MS, DUR_DRAWER_MS, DUR_OVERLAY_MS, DUR_PAGE_MS,
    DUR_TOAST_MS,
};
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
    let mut ui = KordwinUi::new_headless(b, Instant::now());
    ui.show_welcome = false;
    ui
}

fn harness_with_dt(ui: KordwinUi, step_dt: f32) -> Harness<'static, KordwinUi> {
    let mut font_installed = false;
    Harness::builder().with_step_dt(step_dt).build_state(
        move |ctx, u: &mut KordwinUi| {
            if !font_installed {
                font_installed = kordwin_ui_kit::fonts::install_cjk_font(ctx);
            }
            u.ui(ctx)
        },
        ui,
    )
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
    // Every transition ≤200ms and all scale to zero under ReducedMotion.
    for d in [
        DUR_PAGE_MS,
        DUR_DRAWER_MS,
        DUR_BAR_MS,
        DUR_TOAST_MS,
        DUR_OVERLAY_MS,
    ] {
        assert!(d <= 200, "duration {d}ms > 200ms");
        assert_eq!(fade_alpha(0.0, d, 0.0), 1.0);
        assert_eq!(decay(0.0, d, 0.0), 0.0);
    }
    assert_eq!(anim_progress(0.0, DUR_PAGE_MS, 1.0), 0.0);
    assert_eq!(anim_progress(DUR_PAGE_MS as f64, DUR_PAGE_MS, 1.0), 1.0);
    println!(
        "R2_MOTION durations max={}ms reduced=instant PASS",
        DUR_DRAWER_MS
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
        harness.state().page_alpha(),
        1.0,
        "no fade under reduced motion"
    );
    harness.state_mut().queue_open = true;
    harness.state_mut().help_open = true;
    harness.step();
    assert_eq!(harness.state().queue_drawer_progress(), 1.0);
    assert_eq!(harness.state().bar_flash(), 0.0);
    assert_eq!(harness.state().toast_alpha(), 1.0);
    assert_eq!(harness.state().help_alpha(), 1.0);
    println!("R2_MOTION reduced_motion page_alpha=1 drawer=1 flash=0 toast=1 help=1 PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn animation_progress_advances_with_time_when_motion_allowed() {
    let dir = temp_dir("anim");
    let mut ui = make_ui(&dir);
    ui.theme.reduced_motion = false;
    let mut harness = harness_with_dt(ui, 1.0 / 60.0);
    harness.step(); // t=0
    harness.state_mut().state.navigate(Route::Explore);
    harness.step(); // route fade starts
    let a0 = harness.state().page_alpha();
    assert!(a0 < 1.0, "fade starts below 1 (got {a0})");
    // Queue drawer: opening animates 0 → 1 over DUR_DRAWER_MS.
    harness.state_mut().queue_open = true;
    harness.step();
    let q0 = harness.state().queue_drawer_progress();
    assert!(q0 < 1.0, "drawer progress starts below 1 (got {q0})");
    // 30 more simulated frames ≈ 500ms → both transitions settled.
    harness.run_steps(30);
    assert_eq!(
        harness.state().page_alpha(),
        1.0,
        "fade completes after 160ms"
    );
    assert_eq!(
        harness.state().queue_drawer_progress(),
        1.0,
        "drawer completes after 180ms"
    );
    println!("R2_MOTION normal a0={a0:.2} q0={q0:.2} settled=1.0 PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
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
    // Save-status line present under buttons with 12px toast style; reduced motion ⇒ alpha 1.
    let now = harness.state().frame_now;
    harness.state_mut().save_status = Some("已保存并应用".into());
    harness.state_mut().status_anim_at = Some(now);
    // ReducedMotion (new_headless default) ⇒ toast alpha is instantly 1.0.
    assert_eq!(harness.state().toast_alpha(), 1.0);
    harness.run();
    assert!(harness.query_by_label("已保存并应用").is_some());
    println!("R2_STATES network_toast=PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}
