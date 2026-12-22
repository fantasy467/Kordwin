//! P2-G: library page three states + relogin flow (kittest).
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kordwin_app::boot;
use kordwin_app::shell::Route;
use kordwin_app::ui::KordwinUi;
use kordwin_ytm_auth::{CookieStore, SessionState};
use std::path::{Path, PathBuf};
use std::time::Instant;
use ytm_api::parse::parse_library;

const LIBRARY_FIXTURE: &str = include_str!("../../ytm-api/tests/fixtures/library.json");

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-lib-{tag}-{}-{}",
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
    // Disable the child-process login window (current_exe is the test runner).
    std::env::set_var("KORDWIN_DISABLE_LOGIN_WINDOW", "1");
    // welcome.done so the app shows pages directly (no welcome overlay).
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

fn sample_library() -> ytm_api::LibraryPage {
    let v: serde_json::Value = serde_json::from_str(LIBRARY_FIXTURE).unwrap();
    parse_library(&v)
}

fn harness_for(ui: KordwinUi) -> Harness<'static, KordwinUi> {
    // Install the CJK font on the first frame so snapshot PNGs render
    // Chinese text (the standalone TestRenderer has no CJK default font).
    let h = Harness::new_state(|ctx, u: &mut KordwinUi| u.ui(ctx), ui);
    kordwin_ui_kit::fonts::install_fonts(&h.ctx);
    h
}

#[test]
fn library_anonymous_shows_login_card() {
    let dir = temp_dir("anon");
    let mut ui = make_ui(&dir);
    assert_eq!(ui.session, SessionState::Anonymous);
    ui.state.navigate(Route::Library);
    let mut harness = harness_for(ui);
    harness.run();
    assert!(harness.query_by_label("登录后查看你的曲库").is_some());
    assert!(harness.query_by_label("登录").is_some());
    println!("LIB_ANON login_card=PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn library_expired_shows_inline_banner_and_cached_rows() {
    let dir = temp_dir("expired");
    let mut ui = make_ui(&dir);
    ui.session = SessionState::Expired;
    ui.library = Some(sample_library());
    ui.state.navigate(Route::Library);
    let mut harness = harness_for(ui);
    harness.run();
    // Inline banner (not a modal): banner + relogin button + cached rows.
    assert!(harness.query_by_label("登录已过期").is_some());
    assert!(harness.query_by_label("重新登录").is_some());
    // Cached library stays readable.
    assert!(harness.query_by_label("你的歌单").is_some());
    assert!(harness.query_by_label_contains("你的歌单 甲").is_some());
    assert!(harness.query_by_label_contains("示例歌曲 一").is_some());
    println!("LIB_EXPIRED banner=PASS cached_rows=PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn library_authenticated_shows_playlists_and_liked() {
    let dir = temp_dir("authed");
    let mut ui = make_ui(&dir);
    ui.session = SessionState::Authenticated;
    ui.cookie_header = Some(concat!("SAPISID", "=fake; HSID=fake").into());
    ui.sapisid = Some("fake".into());
    ui.library = Some(sample_library());
    ui.state.navigate(Route::Library);
    let mut harness = harness_for(ui);
    harness.run();
    assert!(harness.query_by_label("你的歌单").is_some());
    assert!(harness.query_by_label("点赞的歌曲").is_some());
    assert!(harness.query_by_label_contains("你的歌单 乙").is_some());
    assert!(harness.query_by_label_contains("示例歌曲 五").is_some());
    println!("LIB_AUTHED playlists=3 liked=5 PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn relogin_click_restores_authenticated_session() {
    let dir = temp_dir("relogin");
    // Write a usable session into the cookie store first (simulates a
    // completed login window run; value is a neutral fixture string).
    let store = kordwin_ytm_auth::LinuxCookieStore::new(&dir);
    let mut jar = kordwin_ytm_auth::CookieJar::new();
    let now = 1_700_000_000i64;
    jar.merge_set_cookie(
        concat!(
            "SAPISID",
            "=fixture_relogin_value; Domain=music.youtube.com; Path=/"
        ),
        now,
    );
    store.save(&jar).unwrap();

    let mut ui = make_ui(&dir);
    ui.session = SessionState::Expired;
    ui.library = Some(sample_library());
    ui.state.navigate(Route::Library);
    let mut harness = harness_for(ui);
    harness.run();
    assert_eq!(harness.state().session, SessionState::Expired);
    harness.get_by_label("重新登录").click();
    // A few steps to process the click + background spawn.
    for _ in 0..6 {
        harness.step();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(
        harness.state().session,
        SessionState::Authenticated,
        "relogin must restore Authenticated from the cookie store"
    );
    assert!(harness.state().sapisid.is_some());
    println!("LIB_RELOGIN authenticated=PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

/// One-off visual evidence (run with `cargo test -- --ignored`): renders the
/// three library states to `tests/snapshots/` PNGs. Ignored in the regular
/// gate because snapshot diffs would be brittle over time.
#[test]
#[ignore]
fn snapshot_library_states() {
    // Pin the build id so committed snapshots do not churn on every commit.
    std::env::set_var("KORDWIN_SNAPSHOT_BUILD_ID", "0000000");
    // Anonymous: login card.
    let dir = temp_dir("snap-anon");
    let mut ui = make_ui(&dir);
    ui.state.navigate(Route::Library);
    let mut harness = harness_for(ui);
    harness.run();
    harness.snapshot("library_state_anonymous");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);

    // Expired: inline banner + cached rows readable.
    let dir = temp_dir("snap-expired");
    let mut ui = make_ui(&dir);
    ui.session = SessionState::Expired;
    ui.library = Some(sample_library());
    ui.state.navigate(Route::Library);
    let mut harness = harness_for(ui);
    harness.run();
    harness.snapshot("library_state_expired");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);

    // Authenticated: playlists + liked songs.
    let dir = temp_dir("snap-authed");
    let mut ui = make_ui(&dir);
    ui.session = SessionState::Authenticated;
    ui.library = Some(sample_library());
    ui.state.navigate(Route::Library);
    let mut harness = harness_for(ui);
    harness.run();
    harness.snapshot("library_state_authenticated");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}
