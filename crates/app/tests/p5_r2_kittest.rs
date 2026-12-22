//! P5 Round 2 kittest.
//!
//! Covers queue persistence across restart (items + current index + playback
//! position) and About Software Update UX (not configured / manual check ->
//! download -> install failure on non-Windows / opt-in auto check).
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kordwin_app::boot;
use kordwin_app::queue_store::{PersistedQueue, QUEUE_KEY};
use kordwin_app::shell::{Route, SettingsTab};
use kordwin_app::ui::KordwinUi;
use kordwin_app::update::{UpdateUiState, KV_AUTO_CHECK, KV_FEED_URL};
use kordwin_core::update::{canonical_payload, encode_hex, sha256_hex, UpdateManifest};
use kordwin_engine::queue::{QueueOp, RepeatMode, TrackRef};
use kordwin_engine::PlayerEvent;
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-p5r2-{tag}-{}-{}",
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

fn tr(id: &str, title: &str) -> TrackRef {
    TrackRef::new(id, title, "艺人", Some(180))
}

// ---------- loopback feed fixture (per-path responses, records raw requests) ----------
type Routes = Arc<Mutex<HashMap<String, (u16, Vec<u8>)>>>;

struct Fixture {
    base: String,
    requests: Arc<Mutex<Vec<String>>>,
    routes: Routes,
}

impl Fixture {
    fn add(&self, path: &str, status: u16, body: Vec<u8>) {
        self.routes
            .lock()
            .unwrap()
            .insert(path.to_string(), (status, body));
    }
    fn hits(&self, path: &str) -> usize {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| {
                r.lines()
                    .next()
                    .map(|l| l.contains(&format!("GET {path} ")))
                    .unwrap_or(false)
            })
            .count()
    }
}

fn serve() -> Fixture {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let routes: Routes = Arc::new(Mutex::new(HashMap::new()));
    let req2 = requests.clone();
    let routes2 = routes.clone();
    std::thread::Builder::new()
        .name("fixture-http".into())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { break };
                let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                loop {
                    match s.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&chunk[..n]);
                            if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 16 * 1024 {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                let raw = String::from_utf8_lossy(&buf).to_string();
                req2.lock().unwrap().push(raw.clone());
                let path = raw
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/")
                    .to_string();
                let (status, body) = routes2
                    .lock()
                    .unwrap()
                    .get(&path)
                    .cloned()
                    .unwrap_or((404, b"not found".to_vec()));
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body);
                let _ = s.flush();
            }
        })
        .ok();
    Fixture {
        base,
        requests,
        routes,
    }
}

fn keypair() -> (Ed25519KeyPair, String) {
    let rng = ring::rand::SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
    let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
    let pk_hex = encode_hex(kp.public_key().as_ref());
    (kp, pk_hex)
}

fn signed_manifest(
    kp: &Ed25519KeyPair,
    version: &str,
    url: &str,
    sha: &str,
    notes: &str,
) -> Vec<u8> {
    let mut m = UpdateManifest {
        version: version.into(),
        notes: notes.into(),
        url: url.into(),
        sha256: sha.into(),
        published_at: "2026-12-21T00:00:00Z".into(),
        signature: None,
    };
    let sig = kp.sign(&canonical_payload(&m));
    m.signature = Some(encode_hex(sig.as_ref()));
    serde_json::to_vec(&m).unwrap()
}

fn wait_until<F: Fn(&KordwinUi) -> bool>(
    harness: &mut Harness<'static, KordwinUi>,
    what: &str,
    f: F,
) {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        harness.step();
        if f(harness.state()) {
            return;
        }
        if Instant::now() > deadline {
            panic!(
                "timeout waiting for {what}; state={:?}",
                harness.state().update_state
            );
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[test]
fn queue_persists_and_restores_items_index_and_position() {
    let dir = temp_dir("queue");
    let mut ui = make_ui(&dir);
    ui.player
        .handle_op(QueueOp::Enqueue(vec![
            tr("q1", "曲目 一"),
            tr("q2", "曲目 二"),
            tr("q3", "曲目 三"),
        ]))
        .unwrap();
    ui.player
        .handle_op(QueueOp::Play { index: Some(1) })
        .unwrap();
    ui.player.handle_event(PlayerEvent::Playing);
    ui.player.handle_op(QueueOp::Seek(42.5)).unwrap();
    let mut harness = harness_for(ui);
    // Persist runs on a background blocking task; wait for the kv payload.
    let deadline = Instant::now() + Duration::from_secs(5);
    let raw = loop {
        harness.step();
        if let Some(s) = &harness.state().store {
            if let Ok(Some(v)) = s.get(QUEUE_KEY) {
                break v;
            }
        }
        assert!(
            Instant::now() < deadline,
            "queue payload was never persisted"
        );
        std::thread::sleep(Duration::from_millis(15));
    };
    let pq = PersistedQueue::decode(&raw).expect("persisted payload decodes");
    assert_eq!(pq.version, 1);
    assert_eq!(pq.items.len(), 3);
    assert_eq!(pq.items[1].video_id, "q2");
    assert_eq!(pq.current_index, Some(1));
    // MockBackend auto-ticks +0.5s per polled frame while playing, so the
    // captured position is 42.5 + a few ticks; it must be >= the seek target.
    let recorded = pq.position_secs;
    assert!(
        (42.5..46.0).contains(&recorded),
        "persisted pos={recorded} (seek was 42.5 + auto-tick)"
    );
    assert!(!pq.shuffle);
    assert_eq!(pq.repeat, RepeatMode::Off);
    drop(harness);

    // Reopen from the same data dir → queue list + current index + position restored.
    let ui2 = make_ui(&dir);
    assert_eq!(ui2.player.core().queue.items.len(), 3);
    assert_eq!(ui2.player.core().queue.pos, Some(1));
    assert_eq!(ui2.player.core().queue.current().unwrap().video_id, "q2");
    assert_eq!(ui2.player.core().queue.current().unwrap().title, "曲目 二");
    assert!(
        (ui2.restored_position_secs - recorded).abs() < 0.01,
        "restored={} recorded={recorded}",
        ui2.restored_position_secs
    );
    assert_eq!(
        ui2.pending_restore_seek
            .clone()
            .map(|(id, p)| (id, p.round())),
        Some(("q2".to_string(), recorded.round()))
    );
    let mut h2 = harness_for(ui2);
    h2.step();
    // Still idle after restore (does not autoplay); user presses Play → the
    // restored position is sought on the restored current track.
    assert_eq!(
        h2.state().player.state(),
        kordwin_engine::queue::QueueState::Idle
    );
    h2.state_mut()
        .player
        .handle_op(QueueOp::Play { index: None })
        .unwrap();
    h2.state_mut().player.handle_event(PlayerEvent::Playing);
    h2.step();
    assert!(
        h2.state().pending_restore_seek.is_none(),
        "pending seek should be consumed"
    );
    let pos = h2.state().player.backend_position().unwrap_or(-1.0);
    assert!(
        pos >= recorded,
        "restored position not applied: backend pos={pos}, recorded={recorded}"
    );
    drop(h2);

    // Clearing the queue persists an empty payload; next boot restores nothing.
    let mut ui3 = make_ui(&dir);
    // (No user-facing Clear op yet: emulate emptying the queue via Remove.)
    ui3.player.core_mut().queue.pos = None;
    ui3.player.handle_op(QueueOp::Remove(2)).unwrap();
    ui3.player.handle_op(QueueOp::Remove(1)).unwrap();
    ui3.player.handle_op(QueueOp::Remove(0)).unwrap();
    assert!(ui3.player.core().queue.items.is_empty());
    let mut h3 = harness_for(ui3);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        h3.step();
        if let Some(s) = &h3.state().store {
            if let Ok(Some(v)) = s.get(QUEUE_KEY) {
                if let Some(p) = PersistedQueue::decode(&v) {
                    if p.items.is_empty() {
                        break;
                    }
                }
            }
        }
        assert!(
            Instant::now() < deadline,
            "empty queue payload not persisted"
        );
        std::thread::sleep(Duration::from_millis(15));
    }
    drop(h3);
    let ui4 = make_ui(&dir);
    assert!(
        ui4.player.core().queue.items.is_empty(),
        "cleared queue must stay cleared"
    );
    println!("QUEUE_KT seek=42.5 recorded_pos={recorded:.1} reopen_restored=1 idle_after_restore=1 play_seeks_at={pos:.1} empty_payload_persists=1 PASS");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn about_update_not_configured_then_manual_check_download_and_install_guard() {
    // ---------- Part A: no feed configured (default) ----------
    assert!(std::env::var("KORDWIN_UPDATE_FEED_URL").is_err());
    let dir0 = temp_dir("upd-none");
    let mut ui = make_ui(&dir0);
    ui.state.navigate(Route::Settings(SettingsTab::About));
    let mut h = harness_for(ui);
    h.run();
    assert_eq!(h.state().update_state, UpdateUiState::NotConfigured);
    assert!(h.query_by_label("软件更新").is_some());
    assert!(h
        .query_by_label_contains(
            "未配置更新源（设置环境变量 KORDWIN_UPDATE_FEED_URL 或配置 update.feed_url）"
        )
        .is_some());
    assert!(h.query_by_label("检查更新").is_some());
    assert!(h.query_by_label("自动检查更新（启动时）").is_some());
    // Clicking Check with no feed stays NotConfigured and does not crash.
    h.get_by_label("检查更新").click();
    h.run();
    assert_eq!(h.state().update_state, UpdateUiState::NotConfigured);
    drop(h);
    let _ = std::fs::remove_dir_all(&dir0);
    println!("UPDATE_UI not_configured_label=1 check_without_feed_stays=NotConfigured PASS");

    // ---------- Part B: local feed fixture, ephemeral test key ----------
    let dir = temp_dir("upd-e2e");
    let installer = b"MZ kittest installer payload v0.9.0".to_vec();
    let sha = sha256_hex(&installer);
    let (kp, pk_hex) = keypair();
    let fx = serve();
    fx.add(
        "/feed.json",
        200,
        signed_manifest(
            &kp,
            "0.9.0",
            &format!("{}/installer.exe", fx.base),
            &sha,
            "kittest notes",
        ),
    );
    fx.add("/installer.exe", 200, installer.clone());
    // Configure feed via Store kv (also proves `update.feed_url` is honored at boot).
    {
        let ui0 = make_ui(&dir);
        ui0.store
            .as_ref()
            .unwrap()
            .set(KV_FEED_URL, &format!("{}/feed.json", fx.base))
            .unwrap();
    }
    let mut ui = make_ui(&dir);
    ui.state.navigate(Route::Settings(SettingsTab::About));
    ui.update_pubkey_hex = pk_hex.clone();
    assert_eq!(ui.update_state, UpdateUiState::Idle);
    let mut h = harness_for(ui);
    h.run();
    assert!(h.query_by_label_contains("更新源：已配置").is_some());
    h.get_by_label("检查更新").click();
    h.run();
    wait_until(
        &mut h,
        "Available",
        |u| matches!(&u.update_state, UpdateUiState::Available { manifest } if manifest.version == "0.9.0"),
    );
    h.run();
    assert!(h
        .query_by_label_contains("发现新版本 0.9.0（当前 0.1.0）")
        .is_some());
    assert!(h
        .query_by_label_contains("更新说明：kittest notes")
        .is_some());
    assert!(h.query_by_label("下载更新").is_some());
    assert_eq!(fx.hits("/feed.json"), 1, "one manifest GET per check");

    // Download → SHA-256 verified file in <data_dir>/updates.
    h.get_by_label("下载更新").click();
    h.run();
    wait_until(&mut h, "Downloaded", |u| {
        matches!(u.update_state, UpdateUiState::Downloaded { .. })
    });
    h.run();
    let UpdateUiState::Downloaded { version, path } = h.state().update_state.clone() else {
        unreachable!()
    };
    assert_eq!(version, "0.9.0");
    assert_eq!(path, dir.join("updates").join("kordwin-setup-0.9.0.exe"));
    assert_eq!(std::fs::read(&path).unwrap(), installer);
    assert_eq!(sha256_hex(&std::fs::read(&path).unwrap()), sha);
    assert!(h
        .query_by_label_contains("下载完成并通过 SHA-256 校验")
        .is_some());
    assert!(h.query_by_label("安装更新").is_some());

    // Install on non-Windows: honest failure copy (what happened + next step),
    // raw detail stays collapsed inside 诊断详情.
    h.get_by_label("安装更新").click();
    h.run();
    match &h.state().update_state {
        UpdateUiState::Failed { kind, detail } => {
            assert_eq!(*kind, kordwin_app::update::UpdateErrorKind::Io);
            assert!(
                detail.contains("only supported on Windows"),
                "detail={detail}"
            );
        }
        other => panic!("expected Failed(Io) on non-Windows, got {other:?}"),
    }
    h.run();
    assert!(h
        .query_by_label_contains("更新失败：本地文件或启动安装程序出错")
        .is_some());
    assert!(h
        .query_by_label_contains("下一步：检查磁盘空间与权限后重试")
        .is_some());
    assert!(h.query_by_label("诊断详情").is_some());
    assert!(
        h.query_by_label_contains("installer launch is only supported on Windows")
            .is_none(),
        "technical detail must be collapsed by default"
    );
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
    println!("UPDATE_UI manual_check->Available(0.9.0)->Download(SHA256 ok)->Install(non-Windows Failed Io, detail collapsed) PASS");
}

#[test]
fn update_auto_check_default_off_toggle_persists_and_startup_runs_once() {
    let dir = temp_dir("upd-auto");
    let installer = b"MZ kittest installer auto".to_vec();
    let sha = sha256_hex(&installer);
    let (kp, pk_hex) = keypair();
    let fx = serve();
    fx.add(
        "/feed.json",
        200,
        signed_manifest(
            &kp,
            "0.1.0",
            &format!("{}/installer.exe", fx.base),
            &sha,
            "same version",
        ),
    );
    {
        let ui0 = make_ui(&dir);
        let s = ui0.store.as_ref().unwrap();
        s.set(KV_FEED_URL, &format!("{}/feed.json", fx.base))
            .unwrap();
        s.set(KV_AUTO_CHECK, "1").unwrap();
    }
    // Boot with auto-check ON → first frame triggers exactly one check → UpToDate.
    let mut ui = make_ui(&dir);
    assert!(ui.update_auto_check, "boot must read update.auto_check=1");
    ui.state.navigate(Route::Settings(SettingsTab::About));
    ui.update_pubkey_hex = pk_hex.clone();
    let mut h = harness_for(ui);
    h.run();
    assert!(
        h.state().update_auto_checked,
        "auto check must run on first frame"
    );
    wait_until(
        &mut h,
        "UpToDate auto",
        |u| matches!(&u.update_state, UpdateUiState::UpToDate { version } if version == "0.1.0"),
    );
    h.run();
    assert!(h.query_by_label_contains("已是最新版本（0.1.0）").is_some());
    for _ in 0..8 {
        h.step();
    }
    assert_eq!(
        fx.hits("/feed.json"),
        1,
        "auto check must run only once per launch"
    );

    // Toggle OFF via checkbox → persisted as "0"; reopen → auto check does not run.
    h.get_by_label("自动检查更新（启动时）").click();
    h.run();
    assert!(!h.state().update_auto_check);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        h.step();
        let s = h.state().store.as_ref().unwrap();
        if let Ok(Some(v)) = s.get(KV_AUTO_CHECK) {
            if v == "0" {
                break;
            }
        }
        assert!(Instant::now() < deadline, "auto_check=0 not persisted");
        std::thread::sleep(Duration::from_millis(15));
    }
    drop(h);
    let mut ui2 = make_ui(&dir);
    assert!(
        !ui2.update_auto_check,
        "boot must read persisted auto_check=0"
    );
    ui2.state.navigate(Route::Settings(SettingsTab::About));
    ui2.update_pubkey_hex = pk_hex.clone();
    let mut h2 = harness_for(ui2);
    for _ in 0..10 {
        h2.step();
    }
    assert!(
        !h2.state().update_auto_checked,
        "auto check must not run when switch is off"
    );
    assert_eq!(
        fx.hits("/feed.json"),
        1,
        "no new auto-check request when off"
    );
    assert_eq!(h2.state().update_state, UpdateUiState::Idle);
    drop(h2);
    let _ = std::fs::remove_dir_all(&dir);
    println!("UPDATE_UI auto_check default_off=1 enabled_startup_runs_once=1 requests=1 toggle_off_persisted=0 reopen_auto_off=1 PASS");
}
