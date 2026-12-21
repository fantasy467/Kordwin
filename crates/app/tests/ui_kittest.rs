use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kordwin_app::boot;
use kordwin_app::form::FormField;
use kordwin_app::shell::{Route, SettingsTab};
use kordwin_app::ui::KordwinUi;
use kordwin_proxy::{ProxyConfigDoc, ProxyMode};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-ui-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn make_ui(dir: &std::path::Path) -> KordwinUi {
    let b = boot::boot(dir.to_path_buf());
    assert!(b.instance_lock.is_some());
    KordwinUi::new_headless(b, Instant::now())
}

fn harness_for(ui: KordwinUi) -> Harness<'static, KordwinUi> {
    let h = Harness::new_state(|ctx, ui: &mut KordwinUi| ui.ui(ctx), ui);
    kordwin_ui_kit::fonts::install_fonts(&h.ctx);
    h
}

fn set_field(harness: &mut Harness<'static, KordwinUi>, label: &str, text: &str) {
    harness.get_by_label(label).focus();
    harness.press_key_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.run();
    harness.get_by_label(label).type_text(text);
    harness.run();
}

fn wait_idle(harness: &mut Harness<'static, KordwinUi>, max_steps: usize) -> usize {
    let mut steps = 0;
    loop {
        harness.step();
        steps += 1;
        let done = {
            let s = harness.state();
            !s.pending_save && !s.pending_probe && s.diagnostics.is_some()
        };
        if done || steps >= max_steps {
            return steps;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[test]
fn offline_first_launch_onboarding_and_skip_to_home() {
    let dir = temp_dir("welcome");
    let ui = make_ui(&dir);
    assert!(ui.show_welcome, "fresh launch must show onboarding");
    let mut harness = harness_for(ui);
    harness.run();
    assert!(
        harness.query_by_label("欢迎使用 Kordwin").is_some(),
        "onboarding welcome title missing"
    );
    assert!(harness.query_by_label("中文").is_some());
    assert!(harness.query_by_label("English").is_some());
    assert!(harness.query_by_label("下一步").is_some());
    assert!(harness.query_by_label("跳过引导，直接进入").is_some());
    println!(
        "SNAPSHOT offline_first_launch labels=[欢迎使用 Kordwin, 中文, English, 下一步, 跳过引导，直接进入] route={:?} show_welcome={}",
        harness.state().state.route(),
        harness.state().show_welcome
    );
    harness.get_by_label("跳过引导，直接进入").click();
    harness.run();
    assert!(!harness.state().show_welcome);
    assert_eq!(harness.state().state.route(), Route::Home);
    assert!(
        harness.query_by_label("暂无缓存").is_some(),
        "home empty cache state missing"
    );
    // `onboarded` flag is persisted (background write); restart does not show it again.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        harness.step();
        if let Ok(Some(v)) = kordwin_store::Store::open(&dir.join("kordwin.db"))
            .unwrap()
            .get("onboarded")
        {
            if v == "1" {
                break;
            }
        }
        assert!(
            Instant::now() < deadline,
            "onboarded flag was never persisted"
        );
        std::thread::sleep(Duration::from_millis(15));
    }
    drop(harness);
    let ui2 = make_ui(&dir);
    assert!(!ui2.show_welcome, "onboarded=1 => restart skips onboarding");
    println!("after_skip: route=Home, home_label=暂无缓存, onboarded=1 persisted, restart_skips=1");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fill_proxy_save_persist_and_reopen_consistent() {
    let dir = temp_dir("save");
    let mut ui = make_ui(&dir);
    ui.show_welcome = false;
    ui.state.navigate(Route::Settings(SettingsTab::Network));
    let mut harness = harness_for(ui);
    harness.run();
    assert_eq!(
        harness.state().state.route(),
        Route::Settings(SettingsTab::Network)
    );
    harness.get_by_label("手动").click();
    harness.run();
    harness.get_by_label("地址").type_text("127.0.0.1");
    harness.run();
    set_field(&mut harness, "端口", "18080");
    harness.get_by_label("需要认证").click();
    harness.run();
    harness.get_by_label("用户名").type_text("alice");
    harness.run();
    harness.get_by_label("密码").type_text("UiPass_123");
    harness.run();
    harness.get_by_label("保存并应用").click();
    let steps = wait_idle(&mut harness, 300);
    let s = harness.state();
    assert!(
        s.diagnostics.is_some(),
        "diagnostics did not finish; pending_save={} status={:?} errors={:?}",
        s.pending_save,
        s.save_status,
        s.form.errors
    );
    assert_eq!(s.current_config.mode, ProxyMode::Manual);
    assert!(s
        .current_config
        .url
        .as_deref()
        .unwrap()
        .contains("127.0.0.1:18080"));
    assert!(s.current_config.auth.is_some());
    let saved_status = s.save_status.clone().unwrap_or_default();
    assert!(
        saved_status.contains("已保存并应用"),
        "status={saved_status}"
    );
    let form_host = s.form.host.clone();
    let form_port = s.form.port.clone();
    assert_eq!(form_host, "127.0.0.1");
    assert_eq!(form_port, "18080");
    assert!(
        s.form.password.is_empty(),
        "password must not stay in the form"
    );
    let diag_status = s.network.status;
    println!(
        "save_flow: steps={steps} save_status={saved_status} cfg={} diag_state={diag_status:?}",
        s.current_config.redacted_summary()
    );
    drop(harness);

    let store = kordwin_store::Store::open(&dir.join("kordwin.db")).unwrap();
    let raw = store
        .get(boot::PROXY_CONFIG_KEY)
        .unwrap()
        .expect("proxy.config persisted");
    assert!(
        !raw.contains("UiPass_123"),
        "password leaked into config JSON: {raw}"
    );
    let doc: ProxyConfigDoc = serde_json::from_str(&raw).unwrap();
    assert_eq!(doc.proxy.mode, ProxyMode::Manual);
    assert!(doc
        .proxy
        .url
        .as_deref()
        .unwrap()
        .contains("127.0.0.1:18080"));
    assert_eq!(doc.proxy.auth.as_ref().unwrap().target, "Kordwin/proxy");
    println!(
        "reopen: config matches, json_has_password=false, auth={:?}",
        doc.proxy.auth
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn validation_errors_are_inline_and_do_not_save() {
    let dir = temp_dir("validate");
    let mut ui = make_ui(&dir);
    ui.show_welcome = false;
    ui.state.navigate(Route::Settings(SettingsTab::Network));
    let mut harness = harness_for(ui);
    harness.run();
    harness.get_by_label("手动").click();
    harness.run();
    set_field(&mut harness, "端口", "99999");
    harness.get_by_label("需要认证").click();
    harness.run();
    harness.get_by_label("保存并应用").click();
    harness.run();
    let s = harness.state();
    let msgs: Vec<String> = s.form.errors.iter().map(|e| e.message.clone()).collect();
    assert!(s.form.errors.iter().any(|e| e.field == FormField::Address));
    assert!(s.form.errors.iter().any(|e| e.field == FormField::Port));
    assert!(s.form.errors.iter().any(|e| e.field == FormField::Username));
    assert!(!s.pending_save);
    assert!(harness.query_by_label("请填写代理地址").is_some());
    assert!(harness.query_by_label("端口必须在 1–65535 之间").is_some());
    assert!(harness.query_by_label("开启认证时必须填写用户名").is_some());
    let store = kordwin_store::Store::open(&dir.join("kordwin.db")).unwrap();
    assert!(
        store.get(boot::PROXY_CONFIG_KEY).unwrap().is_none(),
        "invalid form must not save"
    );
    println!("validation_errors={msgs:?} persisted=false");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn keyboard_ctrl_k_and_ctrl_comma() {
    let dir = temp_dir("keys");
    let ui = make_ui(&dir);
    let mut harness = harness_for(ui);
    harness.run();
    harness.press_key_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    harness.run();
    assert_eq!(harness.state().state.route(), Route::Search);
    harness.press_key_modifiers(egui::Modifiers::COMMAND, egui::Key::Comma);
    harness.run();
    assert_eq!(
        harness.state().state.route(),
        Route::Settings(SettingsTab::Account)
    );
    println!("keyboard: Ctrl+K => Search, Ctrl+, => Settings(Account)");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn offline_dead_port_flow_keeps_form_and_ui_responsive() {
    let dir = temp_dir("deadflow");
    let dead_port = {
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        l.local_addr().unwrap().port()
    };
    let mut ui = make_ui(&dir);
    ui.show_welcome = false;
    ui.state.navigate(Route::Settings(SettingsTab::Network));
    let mut harness = harness_for(ui);
    harness.run();
    assert_eq!(
        harness.state().state.route(),
        Route::Settings(SettingsTab::Network)
    );
    let frames_before = harness.state().frames;
    harness.get_by_label("手动").click();
    harness.run();
    harness.get_by_label("地址").type_text("127.0.0.1");
    harness.run();
    set_field(&mut harness, "端口", &dead_port.to_string());
    let t0 = Instant::now();
    harness.get_by_label("保存并应用").click();
    let mut steps = 0;
    let mut saw_probing = false;
    loop {
        harness.step();
        steps += 1;
        let s = harness.state();
        if s.network.status == kordwin_core::state::NetworkStatus::Probing || s.pending_probe {
            saw_probing = true;
        }
        if !s.pending_save && !s.pending_probe && s.diagnostics.is_some() {
            break;
        }
        if steps > 400 {
            panic!(
                "offline flow did not finish; status={:?} errors={:?}",
                s.network.status, s.form.errors
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let elapsed = t0.elapsed().as_millis();
    let s = harness.state();
    assert!(saw_probing, "must observe Probing transition");
    // D23-3④: 全部探测失败 = Degraded（离线），不再显示语义冲突的「本地」。
    assert_eq!(
        s.network.status,
        kordwin_core::state::NetworkStatus::Degraded,
        "dead proxy => Degraded (offline)"
    );
    assert_eq!(
        s.network.reason,
        kordwin_core::state::StatusReason::AllProbesFailed
    );
    assert!(
        elapsed <= 8000,
        "probe must finish within min(timeoutMs, 8000): {elapsed}ms"
    );
    assert!(
        s.last_probe_frames.unwrap_or(0) > 0,
        "UI frames must keep advancing during probe"
    );
    assert_eq!(
        s.form.host, "127.0.0.1",
        "form must not be cleared after failed probe"
    );
    assert_eq!(s.form.port, dead_port.to_string());
    let rep = s.diagnostics.as_ref().unwrap();
    assert!(rep.none_ok());
    let frames_during = s.last_probe_frames.unwrap();
    println!(
        "offline_dead_flow: ui_frames_total={} frames_before_save={} frames_during_probe={} probe_ms={:?} elapsed_total_ms={} state={:?} form_preserved=true diag={}",
        s.frames,
        frames_before,
        frames_during,
        s.last_probe_ms,
        elapsed,
        s.network.status,
        rep.copy_text(&s.current_config).lines().next().unwrap_or("")
    );
    let _ = std::fs::remove_dir_all(&dir);
}
