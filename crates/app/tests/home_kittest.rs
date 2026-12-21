use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kordwin_app::boot;
use kordwin_app::shell::{DetailKind, Route};
use kordwin_app::ui::KordwinUi;
use kordwin_store::Store;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use ytm_api::HomePage;

const HOME_FIXTURE: &str = include_str!("../../ytm-api/tests/fixtures/home.json");

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-home-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn dead_port() -> u16 {
    let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    l.local_addr().unwrap().port()
}

fn seed(dir: &Path, with_cache: bool, dead: u16) {
    let store = Store::open(&dir.join("kordwin.db")).unwrap();
    store.set(boot::WELCOME_DONE_KEY, "1").unwrap();
    let cfg = kordwin_proxy::manual_config_from_url(
        &format!("socks5://127.0.0.1:{dead}"),
        &kordwin_core::cred::LinuxFileStore::new(dir),
    )
    .unwrap();
    let doc = kordwin_proxy::ProxyConfigDoc::new(cfg);
    store
        .set(
            boot::PROXY_CONFIG_KEY,
            &serde_json::to_string(&doc).unwrap(),
        )
        .unwrap();
    if with_cache {
        // Fixtures are raw InnerTube responses; parse them into the model first,
        // exactly like the live path does before writing cache_pages.
        let raw: serde_json::Value = serde_json::from_str(HOME_FIXTURE).unwrap();
        let page: HomePage = ytm_api::parse::parse_home(&raw);
        store
            .set_page(
                boot::HOME_CACHE_KEY,
                &serde_json::to_string(&page).unwrap(),
                Some(now_secs()),
            )
            .unwrap();
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn harness_for(ui: KordwinUi) -> Harness<'static, KordwinUi> {
    let h = Harness::new_state(|ctx, ui: &mut KordwinUi| ui.ui(ctx), ui);
    kordwin_ui_kit::fonts::install_fonts(&h.ctx);
    h
}

fn wait_home(harness: &mut Harness<'static, KordwinUi>, max_steps: usize) -> usize {
    let mut steps = 0;
    loop {
        harness.step();
        steps += 1;
        let done = !harness.state().home_loading;
        if done || steps >= max_steps {
            return steps;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn offline_cache_home_shows_content_notice_and_local_state() {
    let dir = temp_dir("offline");
    let dead = dead_port();
    seed(&dir, true, dead);
    let b = boot::boot(dir.clone());
    assert!(b.cached_home.is_some(), "boot must preload cached home");
    let ui = KordwinUi::new_headless(b, Instant::now());
    assert!(!ui.show_welcome, "welcome.done=1 => show home directly");
    assert!(ui.home_page.is_some());
    let mut harness = harness_for(ui);
    harness.run();
    let sections = harness.state().home_page.as_ref().unwrap().sections.len();
    let items = harness.state().home_page.as_ref().unwrap().total_items();
    let first_title = harness.state().home_page.as_ref().unwrap().sections[0]
        .title
        .clone();
    assert_eq!(harness.state().state.route(), Route::Home);
    assert!(
        harness.query_by_label(&first_title).is_some(),
        "shelf title {first_title:?} missing"
    );
    let cached_notice_before = harness.state().home_notice_text(now_secs());
    assert!(cached_notice_before
        .as_deref()
        .unwrap_or("")
        .starts_with("缓存 · "));

    // Trigger network refresh against the dead proxy: cached content must stay and notice flips.
    harness.state_mut().start_home_load();
    let steps = wait_home(&mut harness, 400);
    harness.run();
    let s = harness.state();
    assert!(
        s.home_page.is_some(),
        "cache must be kept after refresh failure"
    );
    assert!(s.home_offline, "offline flag must be set");
    assert_eq!(
        s.home_notice_text(now_secs()).as_deref(),
        Some("离线 · 显示缓存")
    );
    // D23-3④: 首页加载失败（全部探测失败）→ Degraded/离线。
    assert_eq!(
        s.network.status,
        kordwin_core::state::NetworkStatus::Degraded
    );
    assert!(harness.query_by_label("离线 · 显示缓存").is_some());
    assert!(harness.query_by_label("重试").is_some());
    // Reloaded page still shows the shelf title.
    assert!(harness.query_by_label(&first_title).is_some());
    println!(
        "OFFLINE_CACHE sections={} items={} cached_notice={:?} notice_after={:?} state={:?} wait_steps={} frames={}",
        sections,
        items,
        cached_notice_before,
        s.home_notice_text(now_secs()),
        s.network.status,
        steps,
        s.frames
    );
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn home_card_click_opens_detail_route() {
    let dir = temp_dir("click");
    seed(&dir, true, dead_port());
    let b = boot::boot(dir.clone());
    let ui = KordwinUi::new_headless(b, Instant::now());
    let mut harness = harness_for(ui);
    harness.run();
    let item = harness.state().home_page.as_ref().unwrap().sections[0].items[0].clone();
    let title = if item.title.chars().count() > 22 {
        format!("{}…", item.title.chars().take(22).collect::<String>())
    } else {
        item.title.clone()
    };
    assert!(
        harness.query_by_label(&title).is_some(),
        "card title button {title:?} missing"
    );
    harness.get_by_label(&title).click();
    // Finite steps: detail load runs in a background tokio task that kittest does
    // not auto-drive, so `run()` would spin on the loading repaint forever.
    for _ in 0..4 {
        harness.step();
    }
    let route = harness.state().state.route();
    match &route {
        Route::Detail(kind, id) => {
            assert!(
                matches!(
                    kind,
                    DetailKind::Playlist
                        | DetailKind::Album
                        | DetailKind::Artist
                        | DetailKind::Track
                ),
                "kind={kind:?}"
            );
            assert!(!id.is_empty());
            println!("CARD_CLICK route=Detail({kind:?}, {id}) title={title:?}");
        }
        other => panic!("expected Detail route, got {other:?}"),
    }
    // P2-R2: detail page is real now (skeleton / data / error), never the R1 placeholder.
    assert!(
        harness
            .query_by_label("详情页将在下一轮（R2）接入。")
            .is_none(),
        "R1 detail placeholder must be gone in R2"
    );
    assert!(harness.state().detail.id.starts_with("VL") || !harness.state().detail.id.is_empty());
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cold_home_without_cache_offline_shows_error_retry_and_empty_state() {
    let dir = temp_dir("coldfail");
    seed(&dir, false, dead_port());
    let b = boot::boot(dir.clone());
    let ui = KordwinUi::new_headless(b, Instant::now());
    let mut harness = harness_for(ui);
    harness.run();
    assert!(harness.state().home_page.is_none());
    harness.state_mut().start_home_load();
    let steps = wait_home(&mut harness, 400);
    harness.run();
    let s = harness.state();
    assert!(s.home_page.is_none());
    assert!(s.home_error.is_some(), "expected error text");
    assert!(harness.query_by_label("加载失败").is_some());
    assert!(harness.query_by_label("重试").is_some());
    assert!(harness.query_by_label("暂无缓存").is_some());
    let err = s.home_error.clone().unwrap_or_default();
    assert!(!err.trim().is_empty());
    println!(
        "COLD_OFFLINE error_present=true retry_present=true empty_state=暂无缓存 wait_steps={} state={:?}",
        steps, s.network.status
    );
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}
