//! P7-F1c kittest (no network): playback Error recovery does not lock the
//! Now Playing page; explore mood categories render from fixtures; the H3M
//! search top result is clickable and routes to Album detail.
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kordwin_app::boot;
use kordwin_app::shell::{DetailKind, Route};
use kordwin_app::ui::{ExploreCategoryView, KordwinUi};
use kordwin_engine::queue::{PlayerEvent, QueueOp, QueueState, TrackRef};
use std::path::{Path, PathBuf};
use std::time::Instant;

const EXPLORE_MOODS: &str = include_str!("../../ytm-api/tests/fixtures/explore_moods.json");
const SEARCH_H3M: &str = include_str!("../../ytm-api/tests/fixtures/search_h3m.json");

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-p7c-{tag}-{}-{}",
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

#[test]
fn error_state_recovers_to_playing_controls_and_transport_is_not_locked() {
    let dir = temp_dir("recover");
    let mut ui = make_ui(&dir);
    ui.player
        .handle_op(QueueOp::Enqueue(vec![TrackRef::new(
            "vid_f1c",
            "恢复测试曲",
            "艺人",
            Some(180),
        )]))
        .unwrap();
    ui.player
        .handle_op(QueueOp::Play { index: Some(0) })
        .unwrap();
    assert_eq!(ui.player.state(), QueueState::Error);
    // Transport in Error re-issues Started instead of returning an illegal-op error.
    assert!(ui.player.handle_op(QueueOp::PlayPause).is_ok());
    // Simulate the bridge reporting real playback: Error clears automatically.
    ui.player.handle_event(PlayerEvent::Playing);
    assert_eq!(ui.player.state(), QueueState::Playing);
    assert_eq!(ui.player.core().last_error(), None);
    ui.state.navigate(Route::NowPlaying);
    let mut h = harness_for(ui);
    h.run_steps(8);
    assert!(
        h.query_by_label("播放失败").is_none(),
        "playing page must not show error"
    );
    assert!(
        h.query_by_label("播放/暂停").is_some(),
        "normal controls must render"
    );
    println!("P7F1C_ERROR_RECOVERY error->playing=auto controls=PASS PASS");
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn explore_mood_category_renders_categories_with_back() {
    let dir = temp_dir("mood");
    let mut ui = make_ui(&dir);
    let raw: serde_json::Value = serde_json::from_str(EXPLORE_MOODS).unwrap();
    let page = ytm_api::parse::parse_explore_browse(&raw);
    ui.explore.category = Some(ExploreCategoryView {
        title: "心情与流派".into(),
        browse_id: "FEmusic_moods_and_genres".into(),
        params: None,
        loading: false,
        error: None,
        page: Some(page),
    });
    ui.state.navigate(Route::Explore);
    let mut h = harness_for(ui);
    h.run_steps(8);
    assert!(h.query_by_label_contains("心情与流派").is_some());
    assert!(h.query_by_label("流派").is_some());
    assert!(h.query_by_label_contains("Chill").is_some());
    assert!(h.query_by_label_contains("返回").is_some());
    println!("P7F1C_EXPLORE_CATEGORY title=心情与流派 items=Chill back=PASS PASS");
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn search_h3m_top_result_click_routes_to_album_detail() {
    let dir = temp_dir("h3m");
    let mut ui = make_ui(&dir);
    let raw: serde_json::Value = serde_json::from_str(SEARCH_H3M).unwrap();
    let mut res = ytm_api::parse::parse_search(&raw);
    // Keep only the top result so the card is unique for the click query.
    res.songs.clear();
    res.videos.clear();
    res.albums.clear();
    res.artists.clear();
    res.playlists.clear();
    ui.search.input = "H3M".into();
    ui.search.active_query = "H3M".into();
    ui.search.results = Some(res);
    ui.search.loading = false;
    ui.search.error = None;
    ui.search.debounce_at = None;
    ui.state.navigate(Route::Search);
    let mut h = harness_for(ui);
    h.run_steps(8);
    h.get_by_label("H3M").click();
    h.run_steps(8);
    assert_eq!(
        h.state().state.route(),
        Route::Detail(DetailKind::Album, "MPREb_MPU6eis6IlG".into()),
        "H3M top result must open Album detail"
    );
    println!("P7F1C_SEARCH_H3M click=Album detail_route=PASS PASS");
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
}
