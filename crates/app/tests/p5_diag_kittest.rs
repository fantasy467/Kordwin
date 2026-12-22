//! P5-C kittest: About page "导出诊断包" triggers a real local bundle export
//! (background thread), shows status, and the produced zip contains the
//! whitelisted diagnostics while excluding cookies/db/secrets.
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kordwin_app::boot;
use kordwin_app::shell::{Route, SettingsTab};
use kordwin_app::ui::KordwinUi;
use kordwin_core::zip::read_entries;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-{tag}-{}-{}",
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

#[test]
fn about_page_exports_local_redacted_diag_bundle() {
    let dir = temp_dir("diag-ui");
    // Plant secrets that must NEVER reach the bundle.
    std::fs::create_dir_all(dir.join("auth")).unwrap();
    std::fs::write(
        dir.join("auth/cookies.bin"),
        b"fake_cookie_marker_1 raw cookie jar",
    )
    .unwrap();
    std::fs::write(dir.join("kordwin.db"), b"db fake_cookie_marker_1").unwrap();
    let logs = dir.join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::write(
        logs.join("kordwin.log"),
        concat!(
            "INFO kordwin_app start ok\nCookie: SID=fake_cookie_marker_1; ",
            "SAPISID",
            "=fake_sapisid_marker\n"
        ),
    )
    .unwrap();
    std::fs::write(
        logs.join("crash-20261221-221500.txt"),
        "Kordwin crash report\npanic: plain crash line\n",
    )
    .unwrap();

    let mut ui = make_ui(&dir);
    ui.gpu_adapter_desc = Some("llvmpipe test adapter".into());
    ui.state.navigate(Route::Settings(SettingsTab::About));
    let mut harness = harness_for(ui);
    harness.run();
    // About: new diagnostics section visible.
    assert!(harness.query_by_label("诊断与崩溃记录").is_some());
    assert!(harness.query_by_label("导出诊断包").is_some());
    assert!(harness
        .query_by_label_contains("不含 Cookie、账号、数据库或代理凭据")
        .is_some());
    assert!(harness
        .query_by_label_contains("logs/crash-*.txt")
        .is_some());

    harness.get_by_label("导出诊断包").click();
    harness.run();
    // The background export thread may finish before this assertion on fast
    // CI runners, so accept either the in-progress or completed state here;
    // completion and bundle contents are still verified below.
    assert!(
        harness.state().diag_exporting || harness.state().diag_export_status.is_some(),
        "clicking export should start (or already finish) the export"
    );
    // Wait for the background export thread to report back.
    let mut done = false;
    for _ in 0..300 {
        harness.step();
        if !harness.state().diag_exporting && harness.state().diag_export_status.is_some() {
            done = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(done, "diagnostics export did not finish in time");
    let status = harness.state().diag_export_status.clone().unwrap();
    assert!(harness.state().diag_export_ok, "status={status}");
    assert!(status.starts_with("已导出："), "status={status}");
    let zip_path = status.trim_start_matches("已导出：").to_string();
    assert!(Path::new(&zip_path).is_file(), "zip missing: {zip_path}");
    assert!(zip_path.starts_with(&dir.join("diag-exports").to_string_lossy().to_string()));

    // Verify contents & exclusion from the UI-produced bundle.
    let bytes = std::fs::read(&zip_path).unwrap();
    let entries = read_entries(&bytes).unwrap();
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    for want in [
        "logs/kordwin.log",
        "logs/crash-20261221-221500.txt",
        "system.txt",
        "MANIFEST.txt",
    ] {
        assert!(names.contains(&want), "missing {want} in {names:?}");
    }
    for bad in ["kordwin.db", "auth/", "cookies.bin", "cookies.json"] {
        assert!(
            !names.iter().any(|n| n.contains(bad)),
            "excluded item leaked: {bad}"
        );
    }
    let mut text = String::new();
    for e in &entries {
        text.push_str(&String::from_utf8_lossy(&e.data));
        text.push('\n');
    }
    assert!(!text.contains("fake_cookie_marker_1"), "cookie leaked");
    assert!(!text.contains("fake_sapisid_marker"), "sapisid leaked");
    assert!(text.contains("start ok"), "plain log line kept");
    assert!(text.contains("plain crash line"));
    assert!(text.contains("gpu_adapter: llvmpipe test adapter"));
    assert!(text.contains("zero telemetry"));
    assert!(text.contains("kordwin.db"));
    // UI shows the done status line too.
    harness.run();
    assert!(harness.query_by_label_contains("已导出：").is_some());
    // P7-F1d: path + copy/open-folder buttons appear after a successful export.
    assert_eq!(
        harness.state().diag_export_path.as_deref(),
        Some(Path::new(&zip_path)),
        "exported path stored for hand-off buttons"
    );
    assert!(harness.query_by_label("复制路径").is_some());
    assert!(harness.query_by_label("打开所在文件夹").is_some());
    harness.get_by_label("复制路径").click();
    harness.run();
    assert!(harness.state().diag_path_copied);
    assert!(harness.query_by_label("已复制路径").is_some());
    println!(
        "DIAG_UI export=PASS files={} bytes={} sentinel_hits=0 status_below_button=PASS copy_btn=PASS open_folder_btn=PASS",
        entries.len(),
        bytes.len()
    );
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}
