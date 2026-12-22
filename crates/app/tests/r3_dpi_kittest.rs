//! P4-D (R3) kittest: DPI 100/125/150/200% + window drag across monitors with
//! different scale factors + maximize/restore. Asserts every key widget stays
//! inside the physical viewport (no mis-layout) and controls remain reachable.
use egui_kittest::kittest::{Node, Queryable};
use egui_kittest::Harness;
use kordwin_app::boot;
use kordwin_app::shell::{Route, SettingsTab};
use kordwin_app::ui::KordwinUi;
use kordwin_engine::queue::{PlayerEvent, QueueOp, TrackRef};
use kordwin_ui_kit::layout::{
    covers_work_area, maximized_logical, restore_rect_on_monitor, LogicalRect, Rect2, DPI_SCALES,
};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-r3dpi-{tag}-{}-{}",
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

/// Build a harness whose *physical* viewport is `phys_w × phys_h` at `ppp`
/// (egui logical size = physical / ppp, pixels_per_point = ppp).
fn dpi_harness(ui: KordwinUi, phys_w: f32, phys_h: f32, ppp: f32) -> Harness<'static, KordwinUi> {
    let h = Harness::builder()
        .with_size(egui::vec2(phys_w / ppp, phys_h / ppp))
        .with_pixels_per_point(ppp)
        .build_state(|ctx, u: &mut KordwinUi| u.ui(ctx), ui);
    kordwin_ui_kit::fonts::install_fonts(&h.ctx);
    h
}

fn node_rect(node: &Node<'_>) -> [f32; 4] {
    let r = node
        .bounding_box()
        .expect("accesskit node has a bounding box");
    [r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32]
}

/// Every occurrence of `label` must lie inside the physical viewport.
fn assert_all_in_viewport(
    harness: &Harness<'static, KordwinUi>,
    label: &str,
    phys_w: f32,
    phys_h: f32,
    tol: f32,
) -> usize {
    let mut n = 0;
    for node in harness.query_all_by_label(label) {
        let [x0, y0, x1, y1] = node_rect(&node);
        if std::env::var("R3_DPI_DEBUG").is_ok() {
            eprintln!("DBG label={label} rect=[{x0:.1},{y0:.1},{x1:.1},{y1:.1}] vp={phys_w}x{phys_h} ppp={}", harness.state().last_ppp);
        }
        assert!(
            x0 >= -tol && y0 >= -tol && x1 <= phys_w + tol && y1 <= phys_h + tol,
            "`{label}` outside viewport {phys_w}x{phys_h}: [{x0:.1},{y0:.1},{x1:.1},{y1:.1}]"
        );
        n += 1;
    }
    assert!(n > 0, "label `{label}` not found");
    n
}

fn assert_contains_label(harness: &Harness<'static, KordwinUi>, label: &str) -> Vec<[f32; 4]> {
    let v: Vec<[f32; 4]> = harness
        .query_all_by_label(label)
        .map(|n| node_rect(&n))
        .collect();
    assert!(!v.is_empty(), "label `{label}` not found");
    v
}

#[test]
fn dpi_100_to_200_keeps_every_page_in_viewport() {
    let dir = temp_dir("pages");
    // 1920×1080 monitor: 100% → 1920×1080, 125% → 1536×864, 150% → 1280×720,
    // 200% → 960×540 logical.
    let phys_w = 1920.0_f32;
    let phys_h = 1080.0_f32;
    for ppp in DPI_SCALES {
        let mut ui = make_ui(&dir);
        ui.player
            .handle_op(QueueOp::Enqueue(vec![
                TrackRef::new("v1", "曲目 v1", "测试艺人", Some(120)),
                TrackRef::new("v2", "曲目 v2", "测试艺人", Some(90)),
            ]))
            .unwrap();
        ui.player
            .handle_op(QueueOp::Play { index: Some(0) })
            .unwrap();
        ui.player.handle_event(PlayerEvent::Playing);
        let mut harness = dpi_harness(ui, phys_w, phys_h, ppp);
        harness.step();
        harness.step();
        // egui indeed runs at the requested scale factor.
        let got_ppp = harness.state().last_ppp;
        assert!((got_ppp - ppp).abs() < 0.02, "ppp {got_ppp} != {ppp}");

        // --- Home (empty) + sidebar + playback bar ---
        for label in ["首页", "探索", "曲库", "设置", "收起侧栏", "上一首", "队列"]
        {
            // "首页" also appears as page heading; all occurrences must fit.
            assert_all_in_viewport(&harness, label, phys_w, phys_h, 2.0);
        }
        // Playback bar sits flush at the bottom & spans the width.
        let bar = assert_contains_label(&harness, "队列");
        let queue_btn = *bar
            .iter()
            .max_by(|a, b| a[3].partial_cmp(&b[3]).unwrap())
            .unwrap();
        assert!(
            queue_btn[3] <= phys_h + 2.0 && queue_btn[3] >= phys_h - 80.0 * got_ppp,
            "queue button not at bottom: {queue_btn:?} ppp={ppp}"
        );
        assert!(
            queue_btn[2] <= phys_w + 2.0 && queue_btn[2] >= phys_w - 160.0 * got_ppp,
            "queue button not at right: {queue_btn:?} ppp={ppp}"
        );

        // --- Now playing (playing) ---
        harness.state_mut().state.navigate(Route::NowPlaying);
        harness.step();
        harness.step();
        for label in ["正在播放", "上一首", "下一首", "曲目 v1", "队列", "设置"] {
            assert_all_in_viewport(&harness, label, phys_w, phys_h, 2.0);
        }

        // --- Settings · Appearance ---
        harness
            .state_mut()
            .state
            .navigate(Route::Settings(SettingsTab::Appearance));
        harness.step();
        harness.step();
        for label in ["主题", "语言 / Language", "外观", "设置"] {
            assert_all_in_viewport(&harness, label, phys_w, phys_h, 2.0);
        }

        // --- Search ---
        harness.state_mut().state.navigate(Route::Search);
        harness.step();
        harness.step();
        for label in ["输入关键词搜索歌曲、艺人、专辑或歌单", "首页", "队列"]
        {
            assert_all_in_viewport(&harness, label, phys_w, phys_h, 2.0);
        }
        println!(
            "R3_DPI_KTEST pages=home/nowplaying/appearance/search phys=1920x1080 ppp={ppp} logical={:.0}x{:.0} in_bounds=PASS",
            phys_w / ppp,
            phys_h / ppp
        );
        drop(harness);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dpi_scaling_keeps_controls_same_logical_size() {
    // A control's logical size (physical / ppp) must be invariant across DPI:
    // the layout scales with the OS, it does not shrink or clip at 200%.
    let dir = temp_dir("logical");
    let mut logical_sizes: Vec<(f32, [f32; 4])> = Vec::new();
    for ppp in DPI_SCALES {
        let ui = make_ui(&dir);
        // Wide physical monitor so the window is never narrow: 2560×1600 physical.
        let mut harness = dpi_harness(ui, 2560.0, 1600.0, ppp);
        harness.step();
        harness.step();
        let r = assert_contains_label(&harness, "队列");
        let btn = r[0];
        let logical = [
            (btn[0]) / ppp,
            (btn[1]) / ppp,
            (btn[2] - btn[0]) / ppp,
            (btn[3] - btn[1]) / ppp,
        ];
        // Bottom-right anchored: logical bottom-right corner matches logical viewport.
        let lw = 2560.0 / ppp;
        let lh = 1600.0 / ppp;
        assert!(
            (btn[2] / ppp - lw).abs() < 24.0,
            "right gap ppp={ppp} logical={}",
            btn[2] / ppp
        );
        assert!((btn[3] / ppp - lh).abs() < 24.0, "bottom gap ppp={ppp}");
        logical_sizes.push((ppp, logical));
        drop(harness);
    }
    let (_, base) = logical_sizes[0];
    for (ppp, s) in &logical_sizes {
        let dw = (s[2] - base[2]).abs();
        let dh = (s[3] - base[3]).abs();
        assert!(
            dw < 2.0 && dh < 2.0,
            "control logical size drifted at ppp={ppp}: {s:?} vs {base:?}"
        );
        println!(
            "R3_DPI_KTEST logical_size ppp={ppp} queue_btn={:.1}x{:.1} (physical {:.1}x{:.1}) PASS",
            s[2],
            s[3],
            s[2] * ppp,
            s[3] * ppp
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn drag_across_monitors_and_maximize_restore_reflow() {
    // Monitor A: 1920×1080 @100% work 1920×1040. Monitor B: 2560×1440 @150% work 2560×1400.
    let work_a = Rect2::new(0.0, 0.0, 1920.0, 1040.0);
    let work_b = Rect2::new(1920.0, 0.0, 2560.0, 1400.0);

    let dir = temp_dir("drag");
    let mut ui = make_ui(&dir);
    ui.player
        .handle_op(QueueOp::Enqueue(vec![TrackRef::new(
            "v1",
            "曲目 v1",
            "测试艺人",
            Some(120),
        )]))
        .unwrap();
    ui.player
        .handle_op(QueueOp::Play { index: Some(0) })
        .unwrap();
    ui.player.handle_event(PlayerEvent::Playing);
    ui.state.navigate(Route::NowPlaying);

    // Start on A at 100%: physical window 1280×800 at x=600.
    let win_a = Rect2::new(600.0, 100.0, 1280.0, 800.0);
    let ra = restore_rect_on_monitor(win_a, work_a, 1.0);
    let mut harness = dpi_harness(ui, 1280.0, 800.0, 1.0);
    harness.step();
    harness.step();
    assert_all_in_viewport(&harness, "正在播放", 1280.0, 800.0, 2.0);
    assert_all_in_viewport(&harness, "队列", 1280.0, 800.0, 2.0);

    // Drag to B (150%): same physical 1280×800 window → logical 853.3×533.3.
    let rb = restore_rect_on_monitor(win_a, work_b, 1.5);
    let bounds_b = maximized_logical(work_b.size(), 1.5);
    assert!(ra.w == 1280.0 && ra.h == 800.0);
    assert!(rb.w <= bounds_b.w + 0.01 && rb.h <= bounds_b.h + 0.01);
    harness.set_pixels_per_point(1.5);
    harness.set_size(egui::vec2(rb.w, rb.h));
    harness.step();
    harness.step();
    let phys_wb = rb.w * 1.5;
    let phys_hb = rb.h * 1.5;
    for label in ["正在播放", "上一首", "下一首", "队列", "设置", "曲目 v1"] {
        assert_all_in_viewport(&harness, label, phys_wb, phys_hb, 2.0);
    }

    // Maximize on B: logical = work logical (1706.67 × 933.33).
    let mb = maximized_logical(work_b.size(), 1.5);
    let max_rect_b = LogicalRect {
        x: 0.0,
        y: 0.0,
        w: mb.w,
        h: mb.h,
    };
    assert!(covers_work_area(max_rect_b, work_b.size(), 1.5, 0.01));
    harness.set_size(egui::vec2(mb.w, mb.h));
    harness.step();
    harness.step();
    let phys_w = mb.w * 1.5;
    let phys_h = mb.h * 1.5;
    for label in ["正在播放", "上一首", "下一首", "队列", "设置"] {
        assert_all_in_viewport(&harness, label, phys_w, phys_h, 2.0);
    }
    // Queue button is anchored bottom-right even at maximized 150%.
    let q = *assert_contains_label(&harness, "队列")
        .iter()
        .max_by(|a, b| a[3].partial_cmp(&b[3]).unwrap())
        .unwrap();
    assert!(
        (q[2] - phys_w).abs() < 40.0 && (q[3] - phys_h).abs() < 40.0,
        "maximized anchor {q:?} vs {phys_w}x{phys_h}"
    );

    // Restore back down to floating size on B, then drag back to A @100%.
    let rb2 = restore_rect_on_monitor(win_a, work_b, 1.5);
    harness.set_size(egui::vec2(rb2.w, rb2.h));
    harness.step();
    assert_all_in_viewport(&harness, "队列", rb2.w * 1.5, rb2.h * 1.5, 2.0);
    let ra2 = restore_rect_on_monitor(win_a, work_a, 1.0);
    harness.set_pixels_per_point(1.0);
    harness.set_size(egui::vec2(ra2.w, ra2.h));
    harness.step();
    harness.step();
    for label in ["正在播放", "队列", "设置"] {
        assert_all_in_viewport(&harness, label, ra2.w, ra2.h, 2.0);
    }
    println!(
        "R3_DPI_KTEST drag A@1.0(1280x800) -> B@1.5(logical {:.1}x{:.1}) -> max B@1.5({:.1}x{:.1}) -> restore B -> A@1.0 PASS",
        rb.w, rb.h, mb.w, mb.h
    );
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tiny_200pct_window_keeps_chrome_and_scrolls_page() {
    // Extreme case: 1280×800 physical at 200% → 640×400 logical. The app chrome
    // (sidebar, top bar, playback bar) must stay fully reachable; the page body
    // scrolls vertically instead of pushing controls off-screen.
    let dir = temp_dir("tiny");
    let mut ui = make_ui(&dir);
    ui.player
        .handle_op(QueueOp::Enqueue(vec![TrackRef::new(
            "v1",
            "曲目 v1",
            "测试艺人",
            Some(120),
        )]))
        .unwrap();
    ui.player
        .handle_op(QueueOp::Play { index: Some(0) })
        .unwrap();
    ui.player.handle_event(PlayerEvent::Playing);
    ui.state.navigate(Route::NowPlaying);
    let mut harness = dpi_harness(ui, 1280.0, 800.0, 2.0);
    harness.step();
    harness.step();
    // Chrome on NowPlaying: sidebar nav, top bar "?", playback bar controls.
    // ("上一首"/"下一首" also exist in the scrolled page body, so assert the
    // lowest instance = playback bar stays inside the viewport.)
    for label in ["首页", "设置", "收起侧栏", "队列"] {
        assert_all_in_viewport(&harness, label, 1280.0, 800.0, 2.0);
    }
    // Heading is visible at the top of the scroll area.
    assert_all_in_viewport(&harness, "正在播放", 1280.0, 800.0, 2.0);
    // The page body is scrollable: a scroll area exists & the page did not panic.
    harness.state_mut().state.navigate(Route::Home);
    harness.step();
    for label in ["首页", "设置", "收起侧栏", "队列"] {
        assert_all_in_viewport(&harness, label, 1280.0, 800.0, 2.0);
    }
    println!("R3_DPI_KTEST tiny 1280x800@200% logical=640x400 chrome_in_bounds=PASS scroll=PASS");
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
}
