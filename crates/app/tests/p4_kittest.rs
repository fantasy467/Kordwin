//! P6-R2 kittest coverage (fully offline, migrated from P4):
//! - M3E theme tiers (DynamicDark / DynamicLight / HighContrast) + ReducedMotion.
//! - P4-B: immersive now-playing three states, lyrics visibility, queue, keyboard
//!   full chain (search → play → next → settings), focus ring, `?` help + Esc.
//! - D23-3: G2 screenshot defect regressions (①–⑦).
use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, SnapshotOptions};
use kordwin_app::boot;
use kordwin_app::shell::{Route, SettingsTab};
use kordwin_app::ui::KordwinUi;
use kordwin_engine::queue::{PlayerEvent, QueueOp, TrackRef};
use kordwin_ui_kit::theme::{roles_ctx, ThemeId, ThemeState};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const SEARCH_FIXTURE: &str = include_str!("../../ytm-api/tests/fixtures/search.json");

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-p4-{tag}-{}-{}",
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

fn wait_for(
    harness: &mut Harness<'static, KordwinUi>,
    max_steps: usize,
    cond: impl Fn(&KordwinUi) -> bool,
) -> usize {
    let mut steps = 0;
    loop {
        harness.step();
        steps += 1;
        if cond(harness.state()) || steps >= max_steps {
            return steps;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[test]
fn theme_four_tiers_switch_apply_and_persist() {
    let dir = temp_dir("theme");
    let mut ui = make_ui(&dir);
    // new_headless defaults to ReducedMotion (instant end-states).
    assert!(ui.theme.reduced_motion);
    assert_eq!(ui.theme.id, ThemeId::DynamicDark);
    ui.state.navigate(Route::Settings(SettingsTab::Appearance));
    let mut harness = harness_for(ui);
    harness.run();
    for label in [
        "主题",
        "动态暗色",
        "动态亮色",
        "高对比",
        "减少动态",
        "封面动态取色：从当前播放封面提取主色，切歌时全部色彩平滑过渡",
    ] {
        assert!(
            harness.query_by_label(label).is_some(),
            "missing UI label {label}"
        );
    }
    for gone in ["深色玻璃", "启用玻璃效果", "玻璃材质"] {
        assert!(
            harness.query_by_label(gone).is_none(),
            "legacy glass UI label still present: {gone}"
        );
    }
    // DynamicLight: M3E roles switch immediately after the effect spring settles.
    harness.get_by_label("动态亮色").click();
    harness.run();
    assert_eq!(harness.state().theme.id, ThemeId::DynamicLight);
    let roles = roles_ctx(&harness.ctx);
    assert_eq!(roles, harness.state().theme.roles_for_default_seed());
    assert!(
        kordwin_ui_kit::theme::contrast_pairs(&roles)
            .iter()
            .all(|(_, c)| *c >= 4.5),
        "DynamicLight roles must stay >=4.5:1"
    );
    // HighContrast (tonal, not pure black).
    harness.get_by_label("高对比").click();
    harness.run();
    assert_eq!(harness.state().theme.id, ThemeId::HighContrast);
    let hc = roles_ctx(&harness.ctx);
    assert_eq!(hc, harness.state().theme.roles_for_default_seed());
    assert_ne!(hc.surface, egui::Color32::BLACK);
    // ReducedMotion overlay toggles orthogonally (off then back on).
    harness.get_by_label("减少动态").click();
    harness.step();
    assert!(!harness.state().theme.reduced_motion);
    harness.get_by_label("减少动态").click();
    harness.run();
    assert!(harness.state().theme.reduced_motion);
    // Back to DynamicLight and persist check via Store (no second instance lock).
    harness.get_by_label("动态亮色").click();
    harness.run();
    let db = dir.join("kordwin.db");
    let steps = wait_for(&mut harness, 200, |_| {
        kordwin_store::Store::open(&db)
            .ok()
            .and_then(|s| s.get(boot::THEME_STATE_KEY).ok().flatten())
            .map(|raw| raw.contains("DynamicLight") && raw.contains("\"reduced_motion\":true"))
            .unwrap_or(false)
    });
    let raw = kordwin_store::Store::open(&db)
        .unwrap()
        .get(boot::THEME_STATE_KEY)
        .unwrap()
        .expect("theme.state persisted");
    assert!(
        raw.contains("DynamicLight") && raw.contains("\"reduced_motion\":true"),
        "raw={raw}"
    );
    println!("P4A_THEME switch=PASS persist=PASS steps={steps} raw={raw}");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);

    // Fresh boot from the same data dir restores the persisted theme.
    let dir = temp_dir("theme-reboot");
    {
        let s = kordwin_store::Store::open(&dir.join("kordwin.db")).unwrap();
        boot::boot(dir.clone()); // ensures migrations exist
        s.set(
            boot::THEME_STATE_KEY,
            &ThemeState {
                id: ThemeId::DynamicLight,
                reduced_motion: true,
            }
            .to_store_json(),
        )
        .unwrap();
    }
    let b = boot::boot(dir.clone());
    assert_eq!(b.theme_state.id, ThemeId::DynamicLight);
    assert!(b.theme_state.reduced_motion);
    println!("P4A_THEME reboot_restore=PASS id={:?}", b.theme_state.id);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn glass_degrade_chain_and_tokens_kittest() {
    // Renamed semantics in P6-R2: glass has been removed at source level; the
    // M3E tonal surface ladder + ReducedMotion instant end-state replace it.
    let dir = temp_dir("m3e");
    let mut ui = make_ui(&dir);
    ui.player
        .handle_op(QueueOp::Enqueue(vec![tr("a"), tr("b")]))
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
    assert!(harness.query_by_label("曲目 a").is_some());
    assert!(harness.query_by_label("播放/暂停").is_some());
    // Pure tonal ladder in DynamicDark (ascending container tones, no #000000).
    let dark = roles_ctx(&harness.ctx);
    let lum = |c: egui::Color32| kordwin_ui_kit::color::relative_luminance(c);
    assert!(lum(dark.surface_container_lowest) < lum(dark.surface_container_low));
    assert!(lum(dark.surface_container_low) < lum(dark.surface_container));
    assert!(lum(dark.surface_container) < lum(dark.surface_container_high));
    assert!(lum(dark.surface_container_high) < lum(dark.surface_container_highest));
    assert_ne!(dark.surface, egui::Color32::BLACK);
    // Appearance shows the new M3E controls and no glass toggle/degrade copy.
    harness
        .state_mut()
        .state
        .navigate(Route::Settings(SettingsTab::Appearance));
    harness.run_steps(8);
    assert!(harness.query_by_label("动态暗色").is_some());
    assert!(harness.query_by_label_contains("已降级").is_none());
    assert!(harness.query_by_label("启用玻璃效果").is_none());
    // ReducedMotion switches theme/roles instantly (no intermediate frame).
    let mut rm_ui = make_ui(&dir);
    rm_ui.theme.reduced_motion = false;
    rm_ui.theme.id = ThemeId::DynamicDark;
    let mut rm_h = harness_for(rm_ui);
    rm_h.run_steps(8);
    let before = roles_ctx(&rm_h.ctx);
    rm_h.state_mut().theme = ThemeState {
        id: ThemeId::DynamicLight,
        reduced_motion: true,
    };
    rm_h.step();
    let after = roles_ctx(&rm_h.ctx);
    assert_ne!(before.surface, after.surface);
    assert_eq!(
        after,
        ThemeState {
            id: ThemeId::DynamicLight,
            reduced_motion: true
        }
        .roles_for_default_seed()
    );
    println!("P4A_M3E tonal_ladder=PASS no_glass_ui=PASS reduced_motion_instant=PASS");
    drop(rm_h);
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn now_playing_three_states_lyrics_and_queue() {
    let dir = temp_dir("np");
    let mut ui = make_ui(&dir);
    // Plain MockBackend (no auto-handoff) so the loading state is deterministic.
    ui.player = kordwin_engine::PlayerController::new(
        Box::new(kordwin_engine::backend::MockBackend::new()),
        kordwin_core::events::EventBus::new(),
    );
    ui.player
        .handle_op(QueueOp::Enqueue(vec![tr("v1"), tr("v2")]))
        .unwrap();
    ui.player
        .handle_op(QueueOp::Play { index: Some(0) })
        .unwrap();
    ui.state.navigate(Route::NowPlaying);
    let mut harness = harness_for(ui);
    harness.step();
    // Loading state.
    assert!(
        harness.query_by_label("正在加载播放…").is_some(),
        "loading state visible"
    );
    // Playing state.
    harness
        .state_mut()
        .player
        .handle_event(PlayerEvent::Playing);
    harness.step();
    assert!(harness.query_by_label("曲目 v1").is_some());
    assert!(harness.query_by_label("播放/暂停").is_some());
    assert!(harness.query_by_label("播放队列").is_some());
    assert!(harness.query_by_label("▶ 曲目 v1 · 测试艺人").is_some());
    assert!(
        harness.query_by_label("歌词").is_none(),
        "lyrics entry hidden when unavailable (no dead button)"
    );
    // Lyrics card appears when lyrics exist (plain text scroll).
    harness.state_mut().lyrics = Some("第一行歌词\n第二行歌词\n第三行歌词".into());
    harness.step();
    assert!(harness.query_by_label("歌词").is_some());
    assert!(harness.query_by_label_contains("第二行歌词").is_some());
    // Queue click switches the current track.
    harness.get_by_label("曲目 v2 · 测试艺人").click();
    harness.step();
    assert_eq!(harness.state().player.core().queue.pos, Some(1));
    // Failure state.
    harness.state_mut().player.handle_event(PlayerEvent::Error {
        message: "播放通道不可用".into(),
    });
    harness.step();
    assert!(harness.query_by_label("播放失败").is_some());
    assert!(harness.query_by_label("重试").is_some());
    assert!(harness
        .query_by_label("打开「设置 · 网络与代理」")
        .is_some());
    println!(
        "P4B_NOWPLAYING loading=PASS playing=PASS lyrics_show_hide=PASS queue_jump=PASS error=PASS"
    );
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn keyboard_full_chain_search_play_next_settings() {
    let dir = temp_dir("kbchain");
    let mut ui = make_ui(&dir);
    // Pre-seed one track so "下一首" has a real switch target.
    ui.player
        .handle_op(QueueOp::Enqueue(vec![tr("warmup")]))
        .unwrap();
    let mut harness = harness_for(ui);
    harness.run();

    // 1) 搜索: Ctrl+K focuses the top search box; type + Enter submits to Search.
    harness.press_key_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    harness.run();
    assert_eq!(harness.state().state.route(), Route::Search);
    harness
        .input_mut()
        .events
        .push(egui::Event::Text("kordwin".into()));
    harness.step();
    assert_eq!(harness.state().search_text, "kordwin");
    harness.press_key(egui::Key::Enter);
    harness.step();
    assert_eq!(harness.state().search.input, "kordwin");
    // Inject offline fixture results for the query (sandbox has no network).
    let raw: serde_json::Value = serde_json::from_str(SEARCH_FIXTURE).unwrap();
    let res = ytm_api::parse::parse_search(&raw);
    let first = res.songs.first().cloned().expect("fixture has songs");
    {
        let s = harness.state_mut();
        s.search.debounce_at = None;
        s.search.loading = false;
        s.search.error = None;
        s.search.active_query = "kordwin".into();
        s.search.results = Some(res);
    }
    harness.run();
    assert!(
        harness.query_by_label(&first.title).is_some(),
        "search results rendered for {}",
        first.title
    );
    // 2) 播放: focus the result button and activate with the keyboard (Enter).
    harness.get_by_label(&first.title).focus();
    harness.run();
    harness.press_key(egui::Key::Enter);
    harness.run_steps(6);
    assert_eq!(harness.state().state.route(), Route::NowPlaying);
    let qlen = harness.state().player.core().queue.len();
    let pos_before = harness.state().player.core().queue.pos;
    assert!(qlen >= 2, "track enqueued and playing (len={qlen})");
    // 3) 切歌: append a tail track so Next has a target, focus "下一首" and Enter.
    harness
        .state_mut()
        .player
        .handle_op(QueueOp::Enqueue(vec![tr("tail")]))
        .unwrap();
    harness
        .state_mut()
        .player
        .handle_event(PlayerEvent::Playing);
    harness.run_steps(5);
    {
        let node = harness
            .query_all_by_label("下一首")
            .last()
            .expect("next button");
        node.focus();
    }
    harness.run_steps(5);
    harness.press_key(egui::Key::Enter);
    harness.run_steps(6);
    let pos_after = harness.state().player.core().queue.pos;
    assert_ne!(pos_before, pos_after, "Next switched the current track");
    // 4) 打开设置: Ctrl+, opens Settings.
    harness.press_key_modifiers(egui::Modifiers::COMMAND, egui::Key::Comma);
    harness.run_steps(5);
    assert_eq!(
        harness.state().state.route(),
        Route::Settings(SettingsTab::Account)
    );
    println!(
        "P4B_KEYBOARD search=PASS play=PASS next=PASS(pos {pos_before:?}->{pos_after:?}) settings=PASS"
    );
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn space_toggles_play_pause_when_not_in_text_input() {
    let dir = temp_dir("space");
    let mut ui = make_ui(&dir);
    ui.player
        .handle_op(QueueOp::Enqueue(vec![tr("v1")]))
        .unwrap();
    ui.player
        .handle_op(QueueOp::Play { index: Some(0) })
        .unwrap();
    ui.player.handle_event(PlayerEvent::Playing);
    let mut harness = harness_for(ui);
    harness.run_steps(5);
    assert_eq!(
        harness.state().player.state(),
        kordwin_engine::queue::QueueState::Playing
    );
    harness.press_key(egui::Key::Space);
    harness.run_steps(5);
    assert_eq!(
        harness.state().player.state(),
        kordwin_engine::queue::QueueState::Paused,
        "Space toggles play/pause when no text input/widget has focus"
    );
    println!("P4B_SPACE play_pause=PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn help_overlay_questionmark_opens_escape_closes() {
    let dir = temp_dir("help");
    let ui = make_ui(&dir);
    let mut harness = harness_for(ui);
    harness.run();
    assert!(harness.query_by_label("快捷键").is_none());
    harness.press_key(egui::Key::Questionmark);
    harness.run();
    assert!(
        harness.state().help_open,
        "? opens the shortcut help overlay"
    );
    assert!(harness.query_by_label("快捷键").is_some());
    assert!(harness.query_by_label("Space").is_some());
    assert!(harness.query_by_label("Esc").is_some());
    harness.press_key(egui::Key::Escape);
    harness.run();
    assert!(!harness.state().help_open, "Esc closes the overlay");
    assert!(harness.query_by_label("快捷键").is_none());
    // Top-bar "?" button is the menu entry.
    harness.get_by_label("?").click();
    harness.run();
    assert!(harness.state().help_open);
    harness.get_by_label("关闭").click();
    harness.run();
    assert!(!harness.state().help_open);
    println!("P4B_HELP questionmark_open=PASS esc_close=PASS button_open=PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn focus_ring_is_visible_on_focused_widget() {
    // Pure style assertion: focused widgets resolve to `active` visuals whose
    // bg_stroke is a ≥2px focus_ring stroke (P4-B accessibility).
    let ctx = egui::Context::default();
    let state = ThemeState {
        id: ThemeId::DynamicLight,
        reduced_motion: true,
    };
    kordwin_ui_kit::theme::set_theme(&ctx, state);
    let roles = state.roles_for_default_seed();
    let v = &ctx.style().visuals;
    assert!(v.widgets.active.bg_stroke.width >= 2.0);
    assert_eq!(v.widgets.active.bg_stroke.color, roles.focus_ring);
    assert!(v.selection.stroke.width >= 2.0);

    // kittest: a focused button reports focused state and draws (snapshot).
    let dir = temp_dir("focus");
    let ui = make_ui(&dir);
    let mut harness = harness_for(ui);
    harness.run();
    harness.get_by_label("设置").focus();
    harness.run();
    let node = harness.get_by_label("设置");
    assert!(node.is_focused(), "focused widget has keyboard focus");
    println!(
        "P4B_FOCUS ring_width={:.1}px color={:?} focused=PASS",
        v.widgets.active.bg_stroke.width, v.widgets.active.bg_stroke.color
    );
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn d23_3_defects_regressions_home() {
    let dir = temp_dir("d233home");
    let ui = make_ui(&dir);
    let mut harness = harness_for(ui);
    harness.run();
    // ① 左下角版本/阶段标签：当前阶段 + 构建标识，不再是 P1。
    let ver = kordwin_app::version_label();
    let expected_prefix = format!("Kordwin v0.1.0 · {} · ", kordwin_app::APP_STAGE);
    assert!(!kordwin_app::APP_STAGE.is_empty());
    assert!(ver.starts_with(&expected_prefix), "ver={ver}");
    let hash = ver.rsplit(" · ").next().unwrap_or("");
    assert!(
        hash.len() >= 7 && hash.chars().all(|c| c.is_ascii_hexdigit()),
        "build id should be a real short git hash, got `{hash}` (ver={ver})"
    );
    assert!(
        harness.query_by_label_contains(&ver).is_some(),
        "version label `{ver}` shown in sidebar"
    );
    assert!(harness.query_by_label_contains("v0.1.0 · P1").is_none());
    // ② 播放条空态正式文案，不再出现「播放条占位」。
    assert!(harness.query_by_label("未在播放").is_some());
    assert!(harness
        .query_by_label("从首页或搜索选择一首歌开始播放")
        .is_some());
    assert!(harness.query_by_label_contains("播放条占位").is_none());
    // ③ 空态按钮置灰（disabled）。
    assert!(
        harness.get_by_label("上一首").is_disabled(),
        "prev disabled when empty"
    );
    assert!(
        harness.get_by_label("▶").is_disabled(),
        "play disabled when empty"
    );
    assert!(
        harness.get_by_label("下一首").is_disabled(),
        "next disabled when empty"
    );
    // ⑦ 侧栏不再重复「搜索」入口；其余导航项保留。
    assert!(
        harness.query_by_label("搜索").is_none(),
        "sidebar duplicate Search entry removed (top bar is the single quick search)"
    );
    for label in ["首页", "探索", "曲库", "设置"] {
        assert!(
            harness.query_all_by_label(label).count() >= 1,
            "nav {label}"
        );
    }
    // ④ 状态胶囊：本地 → 全失败时显示 离线/Degraded。
    harness.state_mut().network = kordwin_core::state::NetworkState::degraded(
        kordwin_core::state::StatusReason::AllProbesFailed,
    );
    harness.run();
    assert!(harness.query_by_label("离线").is_some());
    assert!(harness.query_by_label("本地").is_none());
    println!("D233 home: 1=PASS 2=PASS 3=disabled 4=degraded_label 7=PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn d23_3_defects_regressions_network_page() {
    let dir = temp_dir("d233net");
    let mut ui = make_ui(&dir);
    let mk = |name: &'static str| kordwin_proxy::TargetResult {
        name,
        host: "music.youtube.com".into(),
        via_proxy: true,
        dns_ms: None,
        tcp_ms: None,
        tls_ms: None,
        http_status: None,
        total_ms: 3000,
        ok: false,
        failure: Some(kordwin_proxy::FailureKind::Timeout),
        detail: String::new(),
        reason_zh: "连接超时或连接失败：目标或代理在限定时间内没有响应。".into(),
        suggestion_zh:
            "检查代理是否在运行、地址与端口是否一致；也可以先切换到「跟随系统」或直连再试。".into(),
    };
    ui.diagnostics = Some(kordwin_proxy::DiagnosisReport {
        targets: vec![mk("main"), mk("backup"), mk("probe-3")],
        timeout_ms: 3000,
    });
    ui.save_status = Some("已保存并应用".into());
    ui.state.navigate(Route::Settings(SettingsTab::Network));
    let mut harness = harness_for(ui);
    harness.run();
    // ⑤ 相同 timeout 建议聚合去重 → 建议文本只出现 1 次（3 个目标共用）。
    let dup = harness
        .query_all_by_label_contains("检查代理是否在运行")
        .count();
    assert_eq!(dup, 1, "identical timeout suggestion aggregated once");
    assert_eq!(
        harness
            .query_all_by_label_contains("连接超时或连接失败")
            .count(),
        1,
        "identical reason aggregated once"
    );
    // ⑥ 「已保存并应用」是按钮下方的状态行，而不是与按钮同一行的「第三个按钮」。
    let btn = harness.get_by_label("保存并应用").raw_bounds().unwrap();
    let status = harness.get_by_label("已保存并应用").raw_bounds().unwrap();
    assert!(
        status.y0 >= btn.y1,
        "save status below buttons: status={status:?} button={btn:?}"
    );
    println!(
        "D233 network: 5=dedupe_1 6=status_below_buttons(y {:.0} >= {:.0})",
        status.y0, btn.y1
    );
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Visual evidence (run with `UPDATE_SNAPSHOTS=1 cargo test -p kordwin-app --test p4_kittest -- --ignored`).
#[test]
#[ignore]
fn snapshot_p4_states() {
    // Pin the build id so committed snapshots do not churn on every commit.
    std::env::set_var("KORDWIN_SNAPSHOT_BUILD_ID", "0000000");
    // Focus ring on a focused sidebar button.
    let dir = temp_dir("snap-focus");
    let ui = make_ui(&dir);
    let mut harness = harness_for(ui);
    harness.run();
    harness.get_by_label("设置").focus();
    harness.run();
    harness.snapshot("p4_focus_ring");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);

    // Help overlay.
    let dir = temp_dir("snap-help");
    let ui = make_ui(&dir);
    let mut harness = harness_for(ui);
    harness.run();
    harness.press_key(egui::Key::Questionmark);
    harness.run();
    harness.snapshot("p4_help_overlay");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);

    // Light theme appearance settings.
    let dir = temp_dir("snap-appearance");
    let mut ui = make_ui(&dir);
    ui.theme = ThemeState {
        id: ThemeId::DynamicLight,
        reduced_motion: true,
    };
    ui.state.navigate(Route::Settings(SettingsTab::Appearance));
    let mut harness = harness_for(ui);
    harness.run();
    // Mesa/llvmpipe 22 vs 24 rounds stacked rounded/translucent edges by ±1–2/255
    // (184 sub-threshold pixels; max YIQ²=1.35). 1.5 ignores only that rounding
    // noise across wgpu backends while still catching any real visual change.
    harness.snapshot_options(
        "p4_appearance_light",
        &SnapshotOptions::new().threshold(1.5),
    );
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);

    // High contrast immersive playing page (flat by design).
    let dir = temp_dir("snap-hc");
    let mut ui = make_ui(&dir);
    ui.theme = ThemeState {
        id: ThemeId::HighContrast,
        reduced_motion: true,
    };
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
    harness.snapshot("p4_nowplaying_hc");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}
