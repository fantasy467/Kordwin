//! P7-F1 production-wiring kittest (no network):
//! - default `KordwinUi` playback backend is the real hidden bridge (lazy);
//!   without a local relay it must fail with a real what+next error, never a
//!   silent mock fallback;
//! - Track detail renders real metadata + hint (no deferred placeholder error);
//! - Login card copy no longer mentions the removed fixture.
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kordwin_app::boot;
use kordwin_app::shell::{DetailKind, Route};
use kordwin_app::ui::{DetailData, KordwinUi};
use kordwin_engine::queue::{QueueOp, QueueState, TrackRef};
use std::path::{Path, PathBuf};
use std::time::Instant;
use ytm_api::{Thumbnail, TrackDetail};

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-p7-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn make_production_ui(dir: &Path) -> KordwinUi {
    std::env::set_var("KORDWIN_DISABLE_LOGIN_WINDOW", "1");
    if let Some(s) = &boot::boot(dir.to_path_buf()).store {
        let _ = s.set(boot::WELCOME_DONE_KEY, "1");
    }
    let b = boot::boot(dir.to_path_buf());
    let mut ui = KordwinUi::new_headless(b, Instant::now());
    ui.show_welcome = false;
    // NOTE: deliberately do NOT replace ui.player — this exercises the real
    // production backend wiring (default in KordwinUi::new_inner).
    ui
}

fn harness_for(ui: KordwinUi) -> Harness<'static, KordwinUi> {
    let h = Harness::new_state(|ctx, u: &mut KordwinUi| u.ui(ctx), ui);
    kordwin_ui_kit::fonts::install_fonts(&h.ctx);
    h
}

#[test]
fn production_backend_without_relay_reports_real_error_not_mock() {
    let dir = temp_dir("backend");
    let mut ui = make_production_ui(&dir);
    assert_eq!(ui.network.status, kordwin_core::state::NetworkStatus::Local);
    ui.player
        .handle_op(QueueOp::Enqueue(vec![TrackRef::new(
            "real_vid",
            "真实曲目",
            "真实艺人",
            Some(200),
        )]))
        .unwrap();
    ui.player
        .handle_op(QueueOp::Play { index: Some(0) })
        .unwrap();
    let st = ui.player.state();
    let err = ui.player.core().last_error().unwrap_or("").to_string();
    assert_eq!(st, QueueState::Error, "no silent mock fallback: {st:?}");
    assert!(err.contains("本地中继未就绪"), "err={err}");
    assert!(
        err.contains("设置 · 网络与代理"),
        "err must include next step: {err}"
    );
    ui.state.navigate(Route::NowPlaying);
    let mut h = harness_for(ui);
    h.run();
    assert!(h.query_by_label("播放失败").is_some());
    println!("P7_F1_BACKEND no_relay=Error msg_has_next_step=PASS mock_fallback=0 PASS");
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn track_detail_shows_real_metadata_and_login_copy_has_no_fixture() {
    let dir = temp_dir("track");
    let mut ui = make_production_ui(&dir);
    ui.detail.kind = Some(DetailKind::Track);
    ui.detail.id = "abc123".into();
    ui.detail.loading = false;
    ui.detail.error = None;
    ui.detail.data = Some(DetailData::Track(TrackDetail {
        video_id: "abc123".into(),
        title: "真实单曲标题".into(),
        artists: "真实艺人".into(),
        album: Some("真实专辑".into()),
        duration_secs: Some(185),
        thumbnails: vec![Thumbnail {
            url: "https://example.invalid/t.jpg".into(),
            width: Some(544),
            height: Some(544),
        }],
    }));
    ui.state
        .navigate(Route::Detail(DetailKind::Track, "abc123".into()));
    let mut h = harness_for(ui);
    h.run();
    assert!(h.query_by_label("真实单曲标题").is_some());
    assert!(h.query_by_label("真实艺人").is_some());
    assert!(h.query_by_label("播放全部").is_some());
    assert!(h.query_by_label_contains("可用元数据").is_some());
    assert!(h.query_by_label_contains("deferred").is_none());
    // Login copy: real Google sign-in wording, no fixture mention.
    h.state_mut().state.navigate(Route::Library);
    h.run();
    assert!(h.query_by_label_contains("真实 Google 登录窗口").is_some());
    assert!(h.query_by_label_contains("fixture").is_none());
    println!("P7_F1_TRACK metadata=PASS hint=PASS deferred=0 login_copy_real=PASS PASS");
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
}
