//! P2-E: virtualized list frame cost with 10k synthetic rows and a real 100-track album.
use egui_kittest::Harness;
use kordwin_app::boot;
use kordwin_app::shell::{DetailKind, Route};
use kordwin_app::ui::{DetailData, KordwinUi};
use std::path::PathBuf;
use std::time::Instant;
use ytm_api::{AlbumDetail, Thumbnail, TrackItem};

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-vlist-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn make_album(n: usize) -> AlbumDetail {
    let tracks = (0..n)
        .map(|i| TrackItem {
            video_id: Some(format!("vid{i}")),
            title: format!("合成曲目 {i:05}"),
            artists: vec!["测试艺人".into()],
            duration_secs: Some(180 + (i % 60) as u32),
            thumbnails: vec![Thumbnail {
                url: "https://sanitized.invalid/avatar.jpg".into(),
                width: Some(60),
                height: Some(60),
            }],
            ..Default::default()
        })
        .collect();
    AlbumDetail {
        browse_id: "synthetic".into(),
        title: "合成专辑".into(),
        artist: "测试艺人".into(),
        track_count: n,
        tracks,
        ..Default::default()
    }
}

fn sample_frames(album: AlbumDetail, label: &str) -> Vec<f64> {
    let dir = temp_dir(label);
    let b = boot::boot(dir.clone());
    let mut ui = KordwinUi::new_headless(b, Instant::now());
    ui.show_welcome = false;
    ui.state
        .navigate(Route::Detail(DetailKind::Album, "synthetic".into()));
    ui.detail.kind = Some(DetailKind::Album);
    ui.detail.id = "synthetic".into();
    ui.detail.data = Some(DetailData::Album(album));
    ui.detail.loading = false;
    let mut harness = Harness::new_state(|ctx, u: &mut KordwinUi| u.ui(ctx), ui);
    let mut samples = Vec::new();
    for _ in 0..40 {
        harness.step();
        if let Some(ms) = harness.state().last_list_frame_ms {
            samples.push(ms);
        }
    }
    drop(harness);
    let _ = std::fs::remove_dir_all(&dir);
    samples
}

fn p50_p95(mut a: Vec<f64>) -> (f64, f64) {
    a.sort_by(|x, y| x.partial_cmp(y).unwrap());
    let p50 = a[a.len() / 2];
    let k = (a.len() - 1) as f64 * 0.95;
    let f = k as usize;
    let c = (f + 1).min(a.len() - 1);
    let p95 = a[f] + (a[c] - a[f]) * (k - f as f64);
    (p50, p95)
}

#[test]
fn virtual_list_10k_rows_ui_frame_under_2ms() {
    let samples = sample_frames(make_album(10_000), "10k");
    assert!(!samples.is_empty(), "no frame samples");
    let (p50, p95) = p50_p95(samples.clone());
    println!(
        "VLIST_10K samples={} p50={:.3}ms p95={:.3}ms min={:.3} max={:.3}",
        samples.len(),
        p50,
        p95,
        samples.iter().cloned().fold(f64::INFINITY, f64::min),
        samples.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
    );
    // show_rows only builds visible rows; UI-thread update+layout must stay tiny.
    assert!(p95 <= 2.0, "10k-row virtual list p95 {p95:.3}ms > 2ms");
}

#[test]
fn virtual_list_real_100_tracks_records_frame() {
    let samples = sample_frames(make_album(100), "100");
    assert!(!samples.is_empty());
    let (p50, p95) = p50_p95(samples.clone());
    println!(
        "VLIST_100 samples={} p50={:.3}ms p95={:.3}ms",
        samples.len(),
        p50,
        p95
    );
    assert!(p95 <= 2.0, "100-track list p95 {p95:.3}ms > 2ms");
}
