//! P7-F1f kittest (offline): About → 运行自检 with missing prerequisites marks
//! steps BLOCKED, writes self-test-report.txt + diagnostics zip (zip contains
//! the report), and renders summary + copy/open-folder buttons.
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
        "kordwin-p7f-{tag}-{}-{}",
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

fn harness_for(ui: KordwinUi) -> Harness<'static, KordwinUi> {
    let h = Harness::new_state(|ctx, u: &mut KordwinUi| u.ui(ctx), ui);
    kordwin_ui_kit::fonts::install_fonts(&h.ctx);
    h
}

/// Minimal kittest backend: immediately reports Playing/Paused events and
/// remembers seek position (unlike MockBackend, which never emits Playing).
#[derive(Default)]
struct SelfTestMockBackend {
    state: kordwin_engine::queue::QueueState,
    position: f64,
    events: Vec<kordwin_engine::queue::PlayerEvent>,
}

impl kordwin_engine::backend::PlayerBackend for SelfTestMockBackend {
    fn kind(&self) -> kordwin_engine::backend::BackendKind {
        kordwin_engine::backend::BackendKind::Bridge
    }
    fn load(
        &mut self,
        _track: &kordwin_engine::queue::TrackRef,
    ) -> Result<(), kordwin_engine::backend::BackendError> {
        self.state = kordwin_engine::queue::QueueState::Loading;
        self.position = 0.0;
        Ok(())
    }
    fn play(&mut self) -> Result<(), kordwin_engine::backend::BackendError> {
        self.state = kordwin_engine::queue::QueueState::Playing;
        self.events
            .push(kordwin_engine::queue::PlayerEvent::Playing);
        Ok(())
    }
    fn pause(&mut self) -> Result<(), kordwin_engine::backend::BackendError> {
        self.state = kordwin_engine::queue::QueueState::Paused;
        self.events.push(kordwin_engine::queue::PlayerEvent::Paused);
        Ok(())
    }
    fn seek(&mut self, secs: f64) -> Result<(), kordwin_engine::backend::BackendError> {
        self.position = secs.max(0.0);
        Ok(())
    }
    fn set_volume(&mut self, _volume: f32) -> Result<(), kordwin_engine::backend::BackendError> {
        Ok(())
    }
    fn set_muted(&mut self, _muted: bool) -> Result<(), kordwin_engine::backend::BackendError> {
        Ok(())
    }
    fn position(&self) -> Option<f64> {
        Some(self.position)
    }
    fn state(&self) -> kordwin_engine::queue::QueueState {
        self.state
    }
    fn stop(&mut self) -> Result<(), kordwin_engine::backend::BackendError> {
        self.state = kordwin_engine::queue::QueueState::Stopped;
        Ok(())
    }
    fn poll_events(&mut self) -> Vec<kordwin_engine::queue::PlayerEvent> {
        std::mem::take(&mut self.events)
    }
}

#[test]
fn about_self_test_blocked_writes_report_and_zip_with_handoff_buttons() {
    let dir = temp_dir("blocked");
    let mut ui = make_ui(&dir);
    assert_eq!(ui.session, kordwin_ytm_auth::SessionState::Anonymous);
    ui.state.navigate(Route::Settings(SettingsTab::About));
    let mut h = harness_for(ui);
    h.run_steps(8);
    assert!(h.query_by_label("一键自检").is_some());
    assert!(h.query_by_label("运行自检").is_some());
    h.get_by_label("运行自检").click();
    h.run_steps(4);
    // Wait for the background finalize thread (report + diag zip).
    let mut done = false;
    for _ in 0..400 {
        h.step();
        if h.state().self_test_result.is_some() && !h.state().self_test_finalizing {
            done = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(done, "self-test finalize did not finish");
    let fin = h.state().self_test_result.clone().unwrap();
    assert!(!fin.cancelled);
    assert!(
        fin.pass_count() >= 2,
        "log_audit/report_export should pass: {:?}",
        fin.steps
    );
    assert!(
        fin.blocked_count() >= 10,
        "playback/covers blocked: {:?}",
        fin.steps
    );
    let env_login = fin.steps.iter().find(|s| s.name == "env_login").unwrap();
    assert_eq!(env_login.status.as_str(), "BLOCKED");
    assert!(env_login.detail.contains("login_missing"));
    let covers = fin.steps.iter().find(|s| s.name == "covers").unwrap();
    assert_eq!(covers.status.as_str(), "BLOCKED");
    let report_path = fin.report_path.clone();
    assert!(
        report_path.is_file(),
        "report file {}",
        report_path.display()
    );
    assert!(report_path.starts_with(dir.join("logs")));
    let report = std::fs::read_to_string(&report_path).unwrap();
    assert!(
        report.starts_with(&format!("KORDWIN SELF-TEST {} ", kordwin_app::APP_STAGE)),
        "report={report}"
    );
    assert!(report.contains("STEP env_login BLOCKED"));
    assert!(report.contains("STEP covers BLOCKED"));
    assert!(report.contains("STEP report_export PASS"));
    assert!(!report.contains("http"));
    let zip = fin.zip_path.clone().expect("diagnostics zip");
    assert!(zip.is_file());
    let bytes = std::fs::read(&zip).unwrap();
    let entries = read_entries(&bytes).unwrap();
    assert!(entries
        .iter()
        .any(|e| e.name == "logs/self-test-report.txt"));
    // UI summary + report/zip paths + buttons.
    h.run();
    assert!(h.query_by_label_contains("自检完成").is_some());
    assert!(h.query_by_label_contains("BLOCKED").is_some());
    assert!(h.query_by_label_contains("自检报告：").is_some());
    assert!(h.query_by_label_contains("诊断包：").is_some());
    assert!(h.query_by_label("复制路径").is_some());
    assert!(h.query_by_label("打开所在文件夹").is_some());
    h.get_by_label("复制路径").click();
    h.run();
    assert!(h.state().self_test_report_copied);
    assert!(h.query_by_label("已复制路径").is_some());
    println!(
        "P7F1F_SELFTEST_UI pass={} fail={} blocked={} report=PASS zip_has_report=true copy_btn=PASS",
        fin.pass_count(),
        fin.fail_count(),
        fin.blocked_count()
    );
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn about_self_test_runs_playback_chain_and_restores_queue() {
    let dir = temp_dir("play");
    // Manual proxy config so EgressManager has a local relay; upstream can be
    // dead because the playback backend is MockBackend::demo in kittest.
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let dead = listener.local_addr().unwrap().port();
    drop(listener);
    {
        let store = kordwin_store::Store::open(&dir.join("kordwin.db")).unwrap();
        store.set(boot::WELCOME_DONE_KEY, "1").unwrap();
        let cfg = kordwin_proxy::manual_config_from_url(
            &format!("socks5://127.0.0.1:{dead}"),
            &kordwin_core::cred::LinuxFileStore::new(&dir),
        )
        .unwrap();
        let doc = kordwin_proxy::ProxyConfigDoc::new(cfg);
        store
            .set(
                boot::PROXY_CONFIG_KEY,
                &serde_json::to_string(&doc).unwrap(),
            )
            .unwrap();
    }
    let b = boot::boot(dir.to_path_buf());
    let mut ui = KordwinUi::new_headless(b, Instant::now());
    ui.show_welcome = false;
    ui.session = kordwin_ytm_auth::SessionState::Authenticated;
    ui.cookie_header = Some("SAPISID=fake; HSID=fake".into());
    ui.player = kordwin_engine::PlayerController::new(
        Box::new(SelfTestMockBackend::default()),
        kordwin_core::events::EventBus::new(),
    );
    let song = |id: &str, title: &str| ytm_api::TrackItem {
        video_id: Some(id.into()),
        title: title.into(),
        artists: vec!["Artist".into()],
        duration_secs: Some(200),
        ..Default::default()
    };
    ui.library = Some(ytm_api::LibraryPage {
        liked_songs: vec![song("vid_a", "Song A"), song("vid_b", "Song B")],
        ..Default::default()
    });
    ui.state.navigate(Route::Settings(SettingsTab::About));
    let mut h = harness_for(ui);
    h.run_steps(8);
    assert!(h.state().manager.relay_addr().is_some(), "relay configured");
    h.get_by_label("运行自检").click();
    h.run_steps(4);
    let mut done = false;
    for _ in 0..900 {
        h.step();
        if h.state().self_test_result.is_some() && !h.state().self_test_finalizing {
            done = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(done, "self-test did not finish");
    let fin = h.state().self_test_result.clone().unwrap();
    for name in [
        "env_login",
        "env_relay",
        "env_bridge",
        "play_initial",
        "play_next",
        "play_prev",
        "play_pause",
        "play_resume",
        "play_seek",
        "play_volume",
        "play_mute",
    ] {
        let s = fin.steps.iter().find(|s| s.name == name).unwrap();
        assert_eq!(s.status.as_str(), "PASS", "step {name}: {s:?}");
    }
    // No playlists in the seeded library → covers fails without touching network.
    let covers = fin.steps.iter().find(|s| s.name == "covers").unwrap();
    assert_eq!(covers.status.as_str(), "FAIL");
    assert!(covers.detail.contains("no_playlists"));
    // Original (empty) queue + volume restored after the temporary test queue.
    assert!(h.state().player.core().queue.is_empty());
    assert_eq!(
        h.state().player.state(),
        kordwin_engine::queue::QueueState::Stopped
    );
    assert!(h.state().self_test_result.is_some());
    h.run();
    assert!(h.query_by_label_contains("自检完成").is_some());
    println!(
        "P7F1F_SELFTEST_PLAY initial/next/prev/pause/resume/seek/volume/mute=PASS queue_restored=true covers=FAIL(no_playlists)"
    );
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
}
