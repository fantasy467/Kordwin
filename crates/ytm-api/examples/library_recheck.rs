//! One-shot online library recheck (D20-4-②) using the REAL app code path:
//! Egress(egress-proxy) + YtmClient + Session(cookie+sapisid). Temporary tool.
use kordwin_proxy::{Egress, ProxyConfig};
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let proxy = std::fs::read_to_string("/root/.kordwin-test-proxy")
        .unwrap_or_default()
        .trim()
        .to_string();
    if proxy.is_empty() {
        println!("LIBRARY_RECHECK BLOCKED no proxy url");
        return;
    }
    let cfg = ProxyConfig {
        mode: kordwin_proxy::config::ProxyMode::Manual,
        url: Some(proxy),
        ..Default::default()
    };
    let creds =
        kordwin_core::cred::LinuxFileStore::new(std::path::Path::new("/tmp/kordwin-lib-recheck"));
    let egress = Arc::new(Egress::build(cfg, &creds, Default::default(), 1).expect("egress"));

    // Cookie jar from the test cookie file (values never printed).
    let cookie_raw = std::fs::read_to_string("/root/.kordwin-test-cookie").unwrap_or_default();
    let mut jar = kordwin_ytm_auth::CookieJar::new();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    for pair in cookie_raw.split(';') {
        let pair = pair.trim();
        if let Some((n, v)) = pair.split_once('=') {
            let synthetic = format!("{}={}; Domain=.youtube.com; Path=/", n.trim(), v.trim());
            jar.merge_set_cookie(&synthetic, now);
        }
    }
    let header = jar.export_for_domain("music.youtube.com");
    let sapisid = jar
        .value("music.youtube.com", "SAPISID")
        .unwrap_or_default()
        .to_string();
    if sapisid.is_empty() {
        println!("LIBRARY_RECHECK BLOCKED no SAPISID in cookie file");
        return;
    }

    let mut client = ytm_api::YtmClient::new(egress, ytm_api::ClientConfig::default());
    client.set_session(ytm_api::client::Session {
        cookie_header: header,
        sapisid,
    });
    // Bootstrap visitor data first (real app flow).
    if let Err(e) = client.bootstrap_visitor().await {
        println!("LIBRARY_RECHECK bootstrap_failed err_kind={e}");
    }
    match client.library().await {
        Ok(page) => {
            println!(
                "LIBRARY_RECHECK OK playlists={} liked={} skipped={}",
                page.playlists.len(),
                page.liked_songs.len(),
                page.skipped_renderers
            );
            for p in page.playlists.iter().take(5) {
                println!(
                    "  playlist: {} (browse={:?})",
                    p.title,
                    p.browse_id.as_deref().map(|s| &s[..8.min(s.len())])
                );
            }
            for l in page.liked_songs.iter().take(5) {
                println!("  liked: {} dur={:?}", l.title, l.duration_secs);
            }
        }
        Err(e) => {
            println!("LIBRARY_RECHECK err={e}");
            // Structural error detail only (no cookies/values in scope here).
            if let ytm_api::ApiError::Http(code) = &e {
                println!("  http_status={code}");
            }
        }
    }
}
