//! P4-C i18n kittest: zh default → en instant switch (no restart, state kept),
//! persisted in Store `i18n.lang`, and restored on next boot.
//! Own integration-test binary: the UI language is process-global.
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kordwin_app::boot;
use kordwin_app::shell::{Route, SettingsTab};
use kordwin_app::ui::KordwinUi;
use kordwin_engine::queue::{QueueOp, TrackRef};
use kordwin_ui_kit::{lang, set_lang, Lang};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-r2-i18n-{tag}-{}-{}",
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
fn language_switch_is_instant_persisted_and_keeps_state() {
    set_lang(Lang::Zh);
    let dir = temp_dir("switch");
    let mut ui = make_ui(&dir);
    // Some live state that must survive the language switch.
    ui.player
        .handle_op(QueueOp::Enqueue(vec![TrackRef::new(
            "v1",
            "曲目 v1",
            "测试艺人",
            Some(120),
        )]))
        .unwrap();
    ui.state.navigate(Route::Settings(SettingsTab::Appearance));
    let mut harness = harness_for(ui);
    harness.run();
    assert_eq!(lang(), Lang::Zh, "zh is the default");
    assert!(harness.query_by_label("语言 / Language").is_some());
    assert!(harness.query_by_label("主题").is_some());
    let qlen_before = harness.state().player.core().queue.len();
    let route_before = harness.state().state.route();

    // Switch to English: instant, no restart, no state loss.
    harness.get_by_label("English").click();
    harness.run();
    assert_eq!(lang(), Lang::En);
    assert_eq!(harness.state().state.route(), route_before, "route kept");
    assert_eq!(
        harness.state().player.core().queue.len(),
        qlen_before,
        "queue kept"
    );
    assert!(
        harness.query_by_label("Theme").is_some(),
        "English applied instantly"
    );
    assert!(harness.query_by_label_contains("Live preview").is_some());
    assert!(
        harness.query_by_label("主题").is_none(),
        "old zh label gone"
    );
    assert!(
        harness.query_all_by_label("Settings").count() >= 1,
        "sidebar nav localized"
    );

    // Persisted in Store `i18n.lang` = en.
    let db = dir.join("kordwin.db");
    let mut raw = None;
    for _ in 0..100 {
        harness.step();
        raw = kordwin_store::Store::open(&db)
            .ok()
            .and_then(|s| s.get(boot::LANG_KEY).ok().flatten());
        if raw.as_deref() == Some("en") {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert_eq!(raw.as_deref(), Some("en"), "lang persisted");
    println!("R2_I18N switch=en instant=PASS state_kept=PASS persisted=PASS");

    // Switch back to Chinese works the same way.
    harness.get_by_label("中文").click();
    harness.run();
    assert_eq!(lang(), Lang::Zh);
    assert!(harness.query_by_label("主题").is_some());
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);

    // Reboot reads the persisted language (seed Store directly, then boot).
    let dir2 = temp_dir("reboot");
    {
        let s = kordwin_store::Store::open(&dir2.join("kordwin.db")).unwrap();
        boot::boot(dir2.clone()); // run migrations
        s.set(boot::LANG_KEY, "en").unwrap();
    }
    let b = boot::boot(dir2.clone());
    assert_eq!(b.lang, Lang::En);
    assert_eq!(lang(), Lang::En, "boot applies persisted language globally");
    println!("R2_I18N reboot_restore=PASS lang=en");
    set_lang(Lang::Zh);
    let _ = std::fs::remove_dir_all(&dir2);
}
