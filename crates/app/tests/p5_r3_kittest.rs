//! P5 Round 3 kittest: first-run onboarding (language → proxy test → optional
//! pear import → finish) + read-only pear-desktop config import + keyboard reach.
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kordwin_app::boot::{self, ONBOARDED_KEY, PROXY_CONFIG_KEY, THEME_STATE_KEY};
use kordwin_app::pear_import::{read_config_file, PearReadResult};
use kordwin_app::shell::{Route, SettingsTab};
use kordwin_app::ui::{KordwinUi, OnboardStep};
use kordwin_proxy::ProxyMode;
use kordwin_ui_kit::tokens::{lang, set_lang, Lang, ThemeId};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

static LOCK: Mutex<()> = Mutex::new(());

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-p5r3-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn harness_for(ui: KordwinUi) -> Harness<'static, KordwinUi> {
    let mut font_installed = false;
    Harness::new_state(
        move |ctx, u: &mut KordwinUi| {
            if !font_installed {
                font_installed = kordwin_ui_kit::fonts::install_cjk_font(ctx);
            }
            u.ui(ctx)
        },
        ui,
    )
}

/// Fresh profile: no `welcome.done` / `onboarded` → onboarding is shown.
fn make_fresh_ui(dir: &Path) -> KordwinUi {
    std::env::set_var("KORDWIN_DISABLE_LOGIN_WINDOW", "1");
    let b = boot::boot(dir.to_path_buf());
    let mut ui = KordwinUi::new_headless(b, Instant::now());
    ui.show_welcome = true;
    ui
}

/// Existing profile: `welcome.done=1` seeded, restart → onboarding skipped.
fn make_ready_ui(dir: &Path) -> KordwinUi {
    std::env::set_var("KORDWIN_DISABLE_LOGIN_WINDOW", "1");
    if let Some(s) = &boot::boot(dir.to_path_buf()).store {
        let _ = s.set(boot::WELCOME_DONE_KEY, "1");
    }
    let b = boot::boot(dir.to_path_buf());
    let mut ui = KordwinUi::new_headless(b, Instant::now());
    ui.show_welcome = false;
    ui
}

fn write_pear_fixture(dir: &Path, json: &str) -> PathBuf {
    let p = dir.join("pear-config.json");
    std::fs::write(&p, json).unwrap();
    p
}

fn inject_pear(ui: &mut KordwinUi, path: &Path) {
    ui.pear_config_path = Some(path.to_path_buf());
    ui.pear_read = read_config_file(path);
}

fn wait_kv(harness: &mut Harness<'static, KordwinUi>, key: &str, what: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        harness.step();
        if let Some(s) = &harness.state().store {
            if let Ok(Some(v)) = s.get(key) {
                if !v.is_empty() {
                    return v;
                }
            }
        }
        if Instant::now() > deadline {
            panic!("timeout waiting for kv `{key}` ({what})");
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn wait_probe_done(harness: &mut Harness<'static, KordwinUi>) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        harness.step();
        let s = harness.state();
        if !s.pending_save && !s.pending_probe && s.diagnostics.is_some() {
            return;
        }
        if Instant::now() > deadline {
            panic!(
                "probe did not finish; pending_save={} pending_probe={} status={:?}",
                s.pending_save, s.pending_probe, s.network.status
            );
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[test]
fn onboarding_full_flow_language_proxy_test_import_finish() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    set_lang(Lang::Zh);
    let dir = temp_dir("onboard");
    let dead_port = {
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        l.local_addr().unwrap().port()
    };
    let pear = write_pear_fixture(
        &dir,
        r#"{"options":{"proxy":"socks5://127.0.0.1:1080","theme":"light"},"plugins":{"x":{"enabled":true}}}"#,
    );
    let mut ui = make_fresh_ui(&dir);
    assert!(ui.show_welcome);
    assert_eq!(ui.onboard_step, OnboardStep::Welcome);
    assert!(!ui.pear_import_enabled, "pear import must default to OFF");
    inject_pear(&mut ui, &pear);
    let mut h = harness_for(ui);
    h.run();
    assert!(h.query_by_label("欢迎使用 Kordwin").is_some());
    assert!(h.query_by_label_contains("第 1 / 3 步").is_some());
    // ---- language toggle zh ↔ en (no restart, state kept) ----
    assert_eq!(lang(), Lang::Zh);
    h.get_by_label("English").click();
    h.run();
    assert_eq!(lang(), Lang::En);
    assert!(h.query_by_label("Welcome to Kordwin").is_some());
    assert!(h.query_by_label("Skip setup and continue").is_some());
    assert!(h.query_by_label("Language").is_some());
    h.get_by_label("中文").click();
    h.run();
    assert_eq!(lang(), Lang::Zh);
    assert!(h.query_by_label("欢迎使用 Kordwin").is_some());
    // ---- Welcome → Proxy step ----
    h.get_by_label("下一步").click();
    h.run();
    assert_eq!(h.state().onboard_step, OnboardStep::Proxy);
    assert!(h.query_by_label("代理优先").is_some());
    assert!(h.query_by_label("直连").is_some());
    assert!(h.query_by_label("跟随系统").is_some());
    assert!(h.query_by_label("手动").is_some());
    assert!(h.query_by_label("测试连接").is_some());
    assert!(h.query_by_label("跳过此步").is_some());
    // Manual dead loopback proxy → test connection runs real probe (offline → Degraded).
    h.get_by_label("手动").click();
    h.run();
    h.get_by_label("地址").type_text("127.0.0.1");
    h.run();
    h.get_by_label("端口").focus();
    h.press_key_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run();
    h.get_by_label("端口").type_text(dead_port.to_string());
    h.run();
    h.get_by_label("测试连接").click();
    h.step();
    wait_probe_done(&mut h);
    let s = h.state();
    assert_eq!(s.current_config.mode, ProxyMode::Manual);
    assert!(
        s.current_config
            .url
            .as_deref()
            .unwrap_or("")
            .contains(&format!("127.0.0.1:{dead_port}")),
        "cfg={}",
        s.current_config.redacted_summary()
    );
    assert_eq!(
        s.network.status,
        kordwin_core::state::NetworkStatus::Degraded,
        "dead proxy → Degraded (offline not blocking)"
    );
    assert_eq!(
        h.state().onboard_step,
        OnboardStep::Proxy,
        "stays on proxy step after test"
    );
    // ---- Proxy → PearImport step ----
    h.get_by_label("下一步").click();
    h.step();
    wait_probe_done(&mut h);
    assert_eq!(h.state().onboard_step, OnboardStep::PearImport);
    h.step();
    assert!(h.query_by_label("从 pear 导入（可选）").is_some());
    assert!(h
        .query_by_label_contains("代理：手动 socks5://127.0.0.1:1080")
        .is_some());
    assert!(h.query_by_label_contains("外观：亮色").is_some());
    assert!(
        !h.state().pear_import_enabled,
        "import checkbox default off"
    );
    assert!(h.query_by_label("从 pear 导入代理与外观配置").is_some());
    // Opt in then finish → proxy already saved during test (kept); appearance imported.
    h.get_by_label("从 pear 导入代理与外观配置").click();
    h.run();
    assert!(h.state().pear_import_enabled);
    h.get_by_label("完成并进入首页").click();
    h.step();
    assert!(!h.state().show_welcome);
    assert_eq!(h.state().state.route(), Route::Home);
    assert_eq!(h.state().theme.id, ThemeId::Light);
    let theme_json = wait_kv(&mut h, THEME_STATE_KEY, "theme imported");
    assert!(theme_json.contains("Light"), "theme_json={theme_json}");
    let onboarded = wait_kv(&mut h, ONBOARDED_KEY, "onboarded flag");
    assert_eq!(onboarded, "1");
    // Let the post-import background save/diagnostics finish (no pending stuck).
    wait_probe_done(&mut h);
    let st = h.state().pear_import_status.clone().unwrap();
    assert!(st.imported_appearance, "appearance imported: {st:?}");
    assert!(
        st.skipped_saved_proxy,
        "proxy already saved by test step is kept: {st:?}"
    );
    assert!(!st.imported_proxy);
    drop(h);
    // Restart: onboarded=1 → onboarding not shown again; imported theme persisted.
    let b2 = boot::boot(dir.to_path_buf());
    assert!(b2.welcome_done, "onboarded=1 => boot.welcome_done=true");
    let ui2 = KordwinUi::new_headless(b2, Instant::now());
    assert!(!ui2.show_welcome, "onboarded=1 → restart skips onboarding");
    assert_eq!(ui2.theme.id, ThemeId::Light);
    assert_eq!(ui2.current_config.mode, ProxyMode::Manual);
    println!("ONBOARD_KT language_toggle=1 proxy_test_degraded=1 import_default_off=1 finish_import_theme=Light proxy_kept=1 onboarded_persisted=1 restart_skips=1 PASS");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn onboarding_keyboard_enter_esc_and_tab() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    set_lang(Lang::Zh);
    // ① Enter activates focused button ("下一步" → Proxy step).
    let dir = temp_dir("kb1");
    let mut ui = make_fresh_ui(&dir);
    ui.pear_config_path = None;
    ui.pear_read = PearReadResult::NotFound;
    let mut h = harness_for(ui);
    h.run();
    h.get_by_label("下一步").focus();
    h.run();
    h.press_key(egui::Key::Enter);
    h.run();
    assert_eq!(
        h.state().onboard_step,
        OnboardStep::Proxy,
        "Enter on focused 下一步 should advance"
    );
    // ② Esc skips onboarding from any step → Home + persisted onboarded.
    h.press_key(egui::Key::Escape);
    h.run();
    assert!(!h.state().show_welcome, "Esc must skip onboarding");
    assert_eq!(h.state().state.route(), Route::Home);
    let _ = wait_kv(&mut h, ONBOARDED_KEY, "onboarded after Esc");
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
    // ③ Tab moves focus from "下一步" to the next control (we verify by
    // focusing 下一步, pressing Tab then Enter → the next button 跳过引导 fires).
    let dir2 = temp_dir("kb2");
    let mut ui2 = make_fresh_ui(&dir2);
    ui2.pear_config_path = None;
    ui2.pear_read = PearReadResult::NotFound;
    let mut h2 = harness_for(ui2);
    h2.run();
    h2.get_by_label("下一步").focus();
    h2.run();
    h2.press_key(egui::Key::Tab);
    h2.run();
    h2.press_key(egui::Key::Enter);
    h2.run();
    let skipped_by_tab = !h2.state().show_welcome && h2.state().state.route() == Route::Home;
    assert!(
        skipped_by_tab,
        "Tab from 下一步 should focus 跳过引导 and Enter should skip (step={:?})",
        h2.state().onboard_step
    );
    let _ = wait_kv(&mut h2, ONBOARDED_KEY, "onboarded after Tab+Enter");
    drop(h2);
    let _ = std::fs::remove_dir_all(&dir2);
    println!("ONBOARD_KB enter_next=1 esc_skip=1 tab_focus_next=1 onboarded_persisted=1 PASS");
}

#[test]
fn about_pear_import_readonly_default_and_idempotent() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    set_lang(Lang::Zh);
    let dir = temp_dir("pearabout");
    let pear = write_pear_fixture(
        &dir,
        r##"{
            "options": {
                "proxy": "http://alice:fake_password_marker_9@127.0.0.1:7890",
                "proxyBypass": "localhost,*.lan",
                "theme": "light",
                "reducedMotion": true,
                "accentColor": "#ff00ff",
                "cookies": "fake_cookie_marker_1",
                "sapisid": "fake_sapisid_marker"
            },
            "plugins": {"scrobbler": {"sessionKey": "fake_sapisid_marker"}}
        }"##,
    );
    let source_before = std::fs::read(&pear).unwrap();
    let mut ui = make_ready_ui(&dir);
    inject_pear(&mut ui, &pear);
    let PearReadResult::Parsed(plan) = ui.pear_read.clone() else {
        panic!("fixture must parse");
    };
    assert!(plan.proxy.as_ref().unwrap().credentials_skipped);
    assert!(plan
        .notes
        .contains(&kordwin_app::pear_import::ImportNote::ProxyCredentialsSkipped));
    assert!(plan
        .notes
        .contains(&kordwin_app::pear_import::ImportNote::AccentNotMappable));
    assert!(plan
        .notes
        .contains(&kordwin_app::pear_import::ImportNote::SensitiveFieldsIgnored));
    ui.state.navigate(Route::Settings(SettingsTab::About));
    let mut h = harness_for(ui);
    h.run();
    assert!(h.query_by_label("从 pear 桌面版导入").is_some());
    assert!(h
        .query_by_label_contains("代理：手动 http://127.0.0.1:7890 · 分流规则 2 条")
        .is_some());
    assert!(h
        .query_by_label_contains("外观：亮色 · 减少动态: 开")
        .is_some());
    assert!(h
        .query_by_label_contains("pear 代理地址包含用户名/密码：凭据未导入")
        .is_some());
    assert!(h.query_by_label_contains("自定义强调色未导入").is_some());
    assert!(h
        .query_by_label_contains("Cookie/账号/插件/播放记录等字段已忽略")
        .is_some());
    assert!(h.query_by_label("从 pear 导入").is_some());
    // First click → proxy + appearance imported (non-destructive; nothing saved in Kordwin yet).
    h.get_by_label("从 pear 导入").click();
    h.step();
    let s = h.state();
    assert_eq!(s.current_config.mode, ProxyMode::Manual);
    assert_eq!(
        s.current_config.url.as_deref(),
        Some("http://127.0.0.1:7890"),
        "sanitized URL without credentials"
    );
    assert!(s.current_config.auth.is_none());
    assert_eq!(s.current_config.rules.len(), 2);
    assert_eq!(s.theme.id, ThemeId::Light);
    assert!(s.theme.reduced_motion, "reducedMotion mapped");
    wait_probe_done(&mut h);
    let proxy_kv = wait_kv(&mut h, PROXY_CONFIG_KEY, "proxy imported");
    let theme_kv = wait_kv(&mut h, THEME_STATE_KEY, "theme imported");
    for (name, v) in [("proxy.config", &proxy_kv), ("theme.state", &theme_kv)] {
        for marker in [
            "alice",
            "fake_password_marker_9",
            "fake_cookie_marker_1",
            "fake_sapisid_marker",
        ] {
            assert!(
                !v.contains(marker),
                "sensitive marker {marker} leaked into {name}: {v}"
            );
        }
    }
    assert_eq!(
        std::fs::read(&pear).unwrap(),
        source_before,
        "pear config must never be modified (read-only)"
    );
    assert!(
        !dir.join("auth").exists(),
        "import must not create auth/cookies"
    );
    // Second click → idempotent: saved settings kept (no overwrite), status explains.
    h.get_by_label("从 pear 导入").click();
    h.step();
    let st = h.state().pear_import_status.clone().unwrap();
    assert!(
        st.skipped_saved_proxy && st.skipped_saved_appearance,
        "{st:?}"
    );
    assert!(!st.imported_proxy && !st.imported_appearance);
    assert_eq!(
        h.state().current_config.url.as_deref(),
        Some("http://127.0.0.1:7890")
    );
    assert_eq!(h.state().theme.id, ThemeId::Light);
    let proxy_kv2 = kordwin_store::Store::open(&dir.join("kordwin.db"))
        .unwrap()
        .get(PROXY_CONFIG_KEY)
        .unwrap()
        .unwrap();
    assert_eq!(
        proxy_kv, proxy_kv2,
        "idempotent: saved proxy config unchanged"
    );
    println!("PEAR_IMPORT_KT readonly_unchanged=1 imported_proxy=manual rules=2 creds_dropped=1 theme=Light reduced=1 second_noop=1 sensitive_leak=0 PASS");
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn onboarding_import_step_without_or_with_invalid_pear_config_is_readable() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    set_lang(Lang::Zh);
    // ① Not found → readable message, finish still works.
    let dir = temp_dir("pear-none");
    let mut ui = make_fresh_ui(&dir);
    ui.pear_config_path = None;
    ui.pear_read = PearReadResult::NotFound;
    let mut h = harness_for(ui);
    h.run();
    h.get_by_label("下一步").click();
    h.run();
    h.get_by_label("跳过此步").click();
    h.run();
    assert_eq!(h.state().onboard_step, OnboardStep::PearImport);
    assert!(h
        .query_by_label_contains("未检测到 pear 桌面版配置（已检查常见位置），本步可直接跳过。")
        .is_some());
    assert!(
        h.query_by_label("从 pear 导入代理与外观配置").is_none(),
        "no checkbox without importable config"
    );
    h.get_by_label("完成并进入首页").click();
    h.run();
    assert!(!h.state().show_welcome);
    let _ = wait_kv(&mut h, ONBOARDED_KEY, "onboarded after finish");
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
    // ② Bad JSON pear config → readable invalid message, never blocks.
    let dir2 = temp_dir("pear-bad");
    let bad = write_pear_fixture(&dir2, "{not valid json");
    let mut ui2 = make_fresh_ui(&dir2);
    inject_pear(&mut ui2, &bad);
    ui2.goto_onboard_step(OnboardStep::PearImport);
    let mut h2 = harness_for(ui2);
    h2.run();
    assert!(h2
        .query_by_label_contains(
            "发现 pear 配置但无法读取，已跳过：pear 配置文件格式不符（不是合法 JSON），已跳过。"
        )
        .is_some());
    h2.get_by_label("完成并进入首页").click();
    h2.run();
    assert!(!h2.state().show_welcome);
    drop(h2);
    let _ = std::fs::remove_dir_all(&dir2);
    println!(
        "ONBOARD_KT pear_not_found_readable=1 invalid_json_readable=1 finish_not_blocked=1 PASS"
    );
}
