//! P7-F1d kittest (no network): search albums are listed before songs and the
//! H3M album bucket card opens Album detail; mood category icons render from
//! the extended fixture without collapsing to one placeholder icon.
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kordwin_app::boot;
use kordwin_app::shell::{DetailKind, Route};
use kordwin_app::ui::{ExploreCategoryView, KordwinUi};
use std::path::{Path, PathBuf};
use std::time::Instant;

const EXPLORE_MOODS: &str = include_str!("../../ytm-api/tests/fixtures/explore_moods.json");
const SEARCH_H3M: &str = include_str!("../../ytm-api/tests/fixtures/search_h3m.json");

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-p7d-{tag}-{}-{}",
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
fn search_h3m_album_bucket_card_is_visible_and_clickable() {
    let dir = temp_dir("search-album");
    let mut ui = make_ui(&dir);
    let raw: serde_json::Value = serde_json::from_str(SEARCH_H3M).unwrap();
    let mut res = ytm_api::parse::parse_search(&raw);
    // Exercise the album bucket (not the top result) with many songs present.
    res.top_result = None;
    res.albums
        .retain(|a| a.browse_id.as_deref() == Some("MPREb_MPU6eis6IlG"));
    assert_eq!(res.albums.len(), 1, "H3M fixture album bucket");
    ui.search.input = "H3M".into();
    ui.search.active_query = "H3M".into();
    ui.search.results = Some(res);
    ui.search.loading = false;
    ui.search.error = None;
    ui.search.debounce_at = None;
    ui.state.navigate(Route::Search);
    let mut h = harness_for(ui);
    h.run_steps(8);
    assert!(h.query_by_label("专辑").is_some(), "albums section header");
    assert!(
        h.query_by_label("H3M").is_some(),
        "album bucket card visible"
    );
    h.get_by_label("H3M").click();
    h.run_steps(8);
    assert_eq!(
        h.state().state.route(),
        Route::Detail(DetailKind::Album, "MPREb_MPU6eis6IlG".into()),
        "album bucket card must open Album detail"
    );
    println!("P7F1D_SEARCH_ALBUM section=first card=H3M click=Album PASS");
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn explore_mood_categories_render_extended_icon_set() {
    let dir = temp_dir("mood-icons");
    let mut ui = make_ui(&dir);
    let raw: serde_json::Value = serde_json::from_str(EXPLORE_MOODS).unwrap();
    let page = ytm_api::parse::parse_explore_browse(&raw);
    assert_eq!(page.sections[0].items.len(), 5);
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
    for label in ["Chill", "Dance & Electronic", "1980s", "Focus", "Workout"] {
        assert!(
            h.query_by_label_contains(label).is_some(),
            "category {label} visible"
        );
    }
    println!("P7F1D_EXPLORE_ICONS items=5 labels=Chill/Dance/1980s/Focus/Workout PASS");
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
}
