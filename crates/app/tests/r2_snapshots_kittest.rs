//! P4-C (R2) snapshot evidence for the unified empty / error / loading states
//! across pages. Ignored in the regular gate (like the other snapshot tests);
//! regenerate with:
//!   UPDATE_SNAPSHOTS=1 CARGO_PROFILE_TEST_DEBUG=0 cargo test -p kordwin-app \
//!     --test r2_snapshots_kittest -- --ignored
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kordwin_app::boot;
use kordwin_app::shell::{DetailKind, Route};
use kordwin_app::ui::KordwinUi;
use kordwin_ytm_auth::SessionState;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-r2-snap-{tag}-{}-{}",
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
#[ignore]
fn snapshot_r2_states() {
    // Pin the build id so committed snapshots do not churn on every commit.
    std::env::set_var("KORDWIN_SNAPSHOT_BUILD_ID", "0000000");
    // 1) Home · error (diagnostics expanded).
    let dir = temp_dir("home-err");
    let mut ui = make_ui(&dir);
    ui.home_error = Some("HTTP 503：上游服务暂时不可用".into());
    let mut harness = harness_for(ui);
    harness.run();
    harness.get_by_label("诊断详情").click();
    harness.run();
    harness.snapshot("r2_home_error");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);

    // 2) Explore · error.
    let dir = temp_dir("explore-err");
    let mut ui = make_ui(&dir);
    ui.state.navigate(Route::Explore);
    let mut harness = harness_for(ui);
    harness.step();
    {
        let s = harness.state_mut();
        s.explore.loading = false;
        s.explore.page = None;
        s.explore.error = Some("timeout after 8s".into());
    }
    harness.step();
    harness.snapshot("r2_explore_error");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);

    // 3) Search · hint (no query yet).
    let dir = temp_dir("search-hint");
    let mut ui = make_ui(&dir);
    ui.state.navigate(Route::Search);
    let mut harness = harness_for(ui);
    harness.run();
    harness.snapshot("r2_search_hint");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);

    // 4) Search · loading.
    let dir = temp_dir("search-load");
    let mut ui = make_ui(&dir);
    ui.state.navigate(Route::Search);
    let mut harness = harness_for(ui);
    harness.step();
    {
        let s = harness.state_mut();
        s.search.loading = true;
        s.search.error = None;
        s.search.results = None;
    }
    harness.step();
    harness.snapshot("r2_search_loading");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);

    // 5) Search · error.
    let dir = temp_dir("search-err");
    let mut ui = make_ui(&dir);
    ui.state.navigate(Route::Search);
    let mut harness = harness_for(ui);
    harness.step();
    {
        let s = harness.state_mut();
        s.search.loading = false;
        s.search.results = None;
        s.search.error = Some("egress relay unreachable".into());
    }
    harness.step();
    harness.snapshot("r2_search_error");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);

    // 6) Detail · empty (no data, not loading, no error).
    let dir = temp_dir("detail-empty");
    let mut ui = make_ui(&dir);
    ui.state
        .navigate(Route::Detail(DetailKind::Album, "MPREb_empty".into()));
    let mut harness = harness_for(ui);
    harness.step();
    {
        let s = harness.state_mut();
        s.detail.loading = false;
        s.detail.data = None;
        s.detail.error = None;
    }
    harness.step();
    harness.snapshot("r2_detail_empty");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);

    // 7) Detail · error.
    let dir = temp_dir("detail-err");
    let mut ui = make_ui(&dir);
    ui.state
        .navigate(Route::Detail(DetailKind::Album, "MPREb_err".into()));
    let mut harness = harness_for(ui);
    harness.step();
    {
        let s = harness.state_mut();
        s.detail.loading = false;
        s.detail.data = None;
        s.detail.error = Some("parse error: missing field title".into());
    }
    harness.step();
    harness.snapshot("r2_detail_error");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);

    // 8) Library · error (authenticated, nothing cached).
    let dir = temp_dir("library-err");
    let mut ui = make_ui(&dir);
    ui.session = SessionState::Authenticated;
    ui.state.navigate(Route::Library);
    let mut harness = harness_for(ui);
    harness.step();
    {
        let s = harness.state_mut();
        s.library_loading = false;
        s.library = None;
        s.library_error = Some("HTTP 502：bad gateway".into());
    }
    harness.step();
    harness.snapshot("r2_library_error");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);

    // 9) Now Playing · empty (idle, nothing queued).
    let dir = temp_dir("np-empty");
    let mut ui = make_ui(&dir);
    ui.state.navigate(Route::NowPlaying);
    let mut harness = harness_for(ui);
    harness.run();
    harness.snapshot("r2_nowplaying_empty");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}
