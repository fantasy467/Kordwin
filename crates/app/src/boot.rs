use kordwin_proxy::ProxyConfigDoc;
use kordwin_store::Store;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

pub const PROXY_CONFIG_KEY: &str = "proxy.config";
pub const WELCOME_DONE_KEY: &str = "welcome.done";
/// P5-F: first-run onboarding completed flag (`onboarded`); legacy `welcome.done=1` is honored.
pub const ONBOARDED_KEY: &str = "onboarded";
pub const HOME_CACHE_KEY: &str = "home";
pub const EXPLORE_CACHE_KEY: &str = "explore";
/// P7-F1d: cache key version bumped after the thumbnail parsing fix so old
/// cached playlists (without covers) are ignored and re-fetched.
pub const LIBRARY_CACHE_KEY: &str = "library:v2";
/// Legacy unversioned key; never read, only checked for a diagnostic log.
pub const LIBRARY_CACHE_KEY_V1: &str = "library";
/// Theme tier + reduced-motion overlay persisted as JSON in P6.
pub const THEME_STATE_KEY: &str = "theme.state";
/// P4-C: persisted UI language (`zh` / `en`).
pub const LANG_KEY: &str = "i18n.lang";

/// P7-F1d: a cached library whose playlist cards still have zero covers is
/// treated as stale (old parser result) and refreshed in the background.
pub fn library_cache_needs_refresh(page: &ytm_api::LibraryPage) -> bool {
    !page.playlists.is_empty() && page.playlists.iter().all(|p| p.thumbnails.is_empty())
}

pub struct Boot {
    pub data_dir: PathBuf,
    pub log_path: Option<PathBuf>,
    /// None when another instance holds the lock; main exits 0 in that case.
    pub instance_lock: Option<kordwin_core::instance::InstanceLock>,
    pub store: Option<Arc<Store>>,
    pub store_error: Option<String>,
    pub proxy_doc: ProxyConfigDoc,
    pub proxy_config_error: Option<String>,
    pub welcome_done: bool,
    /// P4-A theme state loaded from `theme.state` (or system default).
    pub theme_state: kordwin_ui_kit::theme::ThemeState,
    /// P4-C UI language loaded from `i18n.lang` (default zh; also applied globally).
    pub lang: kordwin_ui_kit::i18n::Lang,
    /// P5-D R2: raw persisted queue payload (`player.queue` kv), restored by UI.
    pub queue_raw: Option<String>,
    /// P5-E: user-configured update feed URL (`update.feed_url` kv); env var overrides.
    pub update_feed_url: Option<String>,
    /// P5-E: "auto check for updates on startup" switch (default off).
    pub update_auto_check: bool,
    /// P5-F: discovered pear-desktop `config.json` (read-only; None = not found).
    pub pear_config_path: Option<PathBuf>,
    /// P5-F: parsed (whitelisted) pear config; read once at boot, never in a UI frame.
    pub pear_read: crate::pear_import::PearReadResult,
    pub t_db_open_ms: f64,
    pub cached_home: Option<(ytm_api::HomePage, i64)>,
    pub visitor_data: Option<String>,
    /// Signed-in cookie header for music.youtube.com (from the cookie store).
    /// Value never logged. `None` = anonymous.
    pub session_cookie_header: Option<String>,
    /// SAPISID extracted from the jar (needed for SAPISIDHASH).
    pub session_sapisid: Option<String>,
    pub cached_library: Option<(ytm_api::LibraryPage, i64)>,
}

/// One-time startup work (before any UI frame): dirs, logging, single-instance lock,
/// SQLite open, stored config load. Failures are captured as user-visible error strings.
pub fn boot(data_dir: PathBuf) -> Boot {
    boot_with_lock(data_dir, kordwin_core::instance::DEFAULT_LOCK_NAME, false)
}

/// P8-R2a: Compose sidecar boot. Uses the dedicated `kordwin-cmp.lock` so an
/// old egui instance holding `instance.lock` does not block the new UI while
/// both share the same data directory during migration.
pub fn boot_cmp_sidecar(data_dir: PathBuf) -> Boot {
    boot_with_lock(data_dir, kordwin_core::instance::CMP_LOCK_NAME, true)
}

fn boot_with_lock(data_dir: PathBuf, lock_name: &str, cmp_sidecar: bool) -> Boot {
    let _ = std::fs::create_dir_all(&data_dir);
    let log_path = kordwin_core::logging::init_global(&data_dir).ok();
    log::info!("kordwin starting data_dir={}", data_dir.display());
    if cmp_sidecar {
        let old_held = kordwin_core::instance::is_locked_by_other(
            &data_dir,
            kordwin_core::instance::DEFAULT_LOCK_NAME,
        );
        log::info!("old_egui_lock_present={old_held} (ignored for cmp sidecar)");
    }

    let instance_lock = match kordwin_core::instance::acquire_named(&data_dir, lock_name) {
        Ok(lock) => lock,
        Err(e) => {
            log::warn!("instance lock error: {e}");
            None
        }
    };
    if instance_lock.is_none() {
        log::info!("another Kordwin instance is already running lock={lock_name}; exiting");
        return Boot {
            data_dir,
            log_path,
            instance_lock: None,
            store: None,
            store_error: None,
            proxy_doc: ProxyConfigDoc::new(Default::default()),
            proxy_config_error: None,
            welcome_done: true,
            theme_state: default_theme_state(),
            lang: kordwin_ui_kit::i18n::Lang::Zh,
            queue_raw: None,
            update_feed_url: None,
            update_auto_check: false,
            pear_config_path: None,
            pear_read: crate::pear_import::PearReadResult::NotFound,
            t_db_open_ms: 0.0,
            cached_home: None,
            visitor_data: None,
            session_cookie_header: None,
            session_sapisid: None,
            cached_library: None,
        };
    }

    let db_path = data_dir.join("kordwin.db");
    let t_db = Instant::now();
    let open_res = Store::open(&db_path);
    let t_db_open_ms = t_db.elapsed().as_secs_f64() * 1000.0;
    let (store, store_error) = match open_res {
        Ok(s) => (Some(Arc::new(s)), None),
        Err(e) => {
            log::error!("store open failed: {e:#}");
            (None, Some(e.to_string()))
        }
    };

    let mut proxy_doc = ProxyConfigDoc::new(Default::default());
    let mut proxy_config_error = None;
    let mut welcome_done = false;
    let mut onboarded = false;
    let mut theme_state = default_theme_state();
    let mut lang = kordwin_ui_kit::i18n::Lang::Zh;
    let mut queue_raw: Option<String> = None;
    let mut update_feed_url: Option<String> = None;
    let mut update_auto_check = false;
    let mut cached_home = None;
    let mut visitor_data = None;
    let mut session_cookie_header = None;
    let mut session_sapisid = None;
    let mut cached_library = None;

    // Cookie store (P2-G): read the jar; values are never logged.
    // P5-F: read-only discovery of pear-desktop config (never creates/modifies).
    let pear_config_path =
        crate::pear_import::discover(&crate::pear_import::default_candidate_paths());
    let pear_read = match &pear_config_path {
        Some(p) => {
            log::info!("pear-desktop config detected at {}", p.display());
            crate::pear_import::read_config_file(p)
        }
        None => crate::pear_import::PearReadResult::NotFound,
    };

    let cookie_store = kordwin_ytm_auth::default_store(&data_dir).ok();
    if let Some(cs) = &cookie_store {
        match cs.load() {
            Ok(jar) if !jar.is_empty() => {
                let header = jar.export_for_domain("music.youtube.com");
                let sapisid = jar
                    .value("music.youtube.com", "SAPISID")
                    .map(|s| s.to_string());
                if !header.is_empty() {
                    session_cookie_header = Some(header);
                }
                session_sapisid = sapisid;
                log::info!("cookie jar loaded cookies={}", jar.len());
            }
            Ok(_) => {}
            Err(e) => {
                log::warn!("cookie store load failed: {e:#}");
            }
        }
    }

    if let Some(s) = &store {
        match s.get(PROXY_CONFIG_KEY) {
            Ok(Some(raw)) => match serde_json::from_str::<ProxyConfigDoc>(&raw) {
                Ok(doc) => proxy_doc = doc,
                Err(e) => {
                    proxy_config_error = Some(format!("代理配置无法解析: {e}"));
                    log::error!("proxy config parse failed: {e}");
                }
            },
            Ok(None) => {}
            Err(e) => {
                proxy_config_error = Some(format!("读取代理配置失败: {e}"));
                log::error!("proxy config read failed: {e}");
            }
        }
        welcome_done = s
            .get(WELCOME_DONE_KEY)
            .ok()
            .flatten()
            .map(|v| v == "1")
            .unwrap_or(false);
        if let Ok(Some(raw)) = s.get(LANG_KEY) {
            if let Some(l) = kordwin_ui_kit::i18n::Lang::parse(&raw) {
                lang = l;
            }
        }
        if let Ok(Some(raw)) = s.get(THEME_STATE_KEY) {
            match kordwin_ui_kit::theme::ThemeState::from_store_json(&raw) {
                Some(st) => theme_state = st,
                None => log::warn!("theme state parse failed; using default"),
            }
        }
        if let Ok(Some(page)) = s.get_page(HOME_CACHE_KEY) {
            if let Ok(parsed) = serde_json::from_str::<ytm_api::HomePage>(&page.json) {
                cached_home = Some((parsed, page.fetched_at));
            }
        }
        if let Ok(Some(page)) = s.get_page(LIBRARY_CACHE_KEY) {
            if let Ok(parsed) = serde_json::from_str::<ytm_api::LibraryPage>(&page.json) {
                cached_library = Some((parsed, page.fetched_at));
            }
        } else if matches!(s.get_page(LIBRARY_CACHE_KEY_V1), Ok(Some(_))) {
            log::info!("library cache v1 ignored (key version bumped to library:v2)");
        }
        visitor_data = s.get_meta("visitor_data").ok().flatten();
        queue_raw = s.get(crate::queue_store::QUEUE_KEY).ok().flatten();
        update_feed_url = s.get(crate::update::KV_FEED_URL).ok().flatten();
        update_auto_check = s
            .get(crate::update::KV_AUTO_CHECK)
            .ok()
            .flatten()
            .map(|v| v == "1")
            .unwrap_or(false);
        // P5-F: new onboarding flag; legacy `welcome.done=1` keeps old installs onboarded.
        onboarded = s
            .get(ONBOARDED_KEY)
            .ok()
            .flatten()
            .map(|v| v == "1")
            .unwrap_or(false)
            || welcome_done;
    }

    if onboarded {
        welcome_done = true;
    }
    // Apply the loaded language process-wide before any UI text is rendered.
    kordwin_ui_kit::set_lang(lang);
    Boot {
        data_dir,
        log_path,
        instance_lock,
        store,
        store_error,
        proxy_doc,
        proxy_config_error,
        welcome_done,
        theme_state,
        lang,
        queue_raw,
        update_feed_url,
        update_auto_check,
        pear_config_path,
        pear_read,
        t_db_open_ms,
        cached_home,
        visitor_data,
        session_cookie_header,
        session_sapisid,
        cached_library,
    }
}

/// Default theme: DynamicDark + system prefers-reduced-motion detection.
pub fn default_theme_state() -> kordwin_ui_kit::theme::ThemeState {
    let platform = kordwin_platform_win::system_prefers_reduced_motion();
    kordwin_ui_kit::theme::default_theme_state(platform)
}

/// Persist the theme state JSON into the Store kv `theme.state`.
pub fn save_theme_state(
    store: &Store,
    state: &kordwin_ui_kit::theme::ThemeState,
) -> anyhow::Result<()> {
    store.set(THEME_STATE_KEY, &state.to_store_json())?;
    Ok(())
}

/// Persist a proxy config document.
pub fn save_proxy_doc(store: &Store, doc: &ProxyConfigDoc) -> anyhow::Result<()> {
    let json = serde_json::to_string(doc)?;
    store.set(PROXY_CONFIG_KEY, &json)?;
    // Never log upstream proxy host/port/url; only non-identifying shape.
    log::info!(
        "proxy config saved: mode={:?} rules={} timeout_ms={}",
        doc.proxy.mode,
        doc.proxy.rules.len(),
        doc.proxy.timeout_ms
    );
    Ok(())
}

#[cfg(test)]
mod library_cache_tests {
    use super::*;
    use ytm_api::{LibraryPage, Thumbnail, TrackItem};

    #[test]
    fn library_cache_key_is_versioned_and_zero_cover_cache_is_stale() {
        assert_eq!(LIBRARY_CACHE_KEY, "library:v2");
        assert_ne!(LIBRARY_CACHE_KEY, LIBRARY_CACHE_KEY_V1);
        let mut page = LibraryPage::default();
        page.playlists.push(TrackItem {
            title: "赞过的音乐".into(),
            ..Default::default()
        });
        assert!(
            library_cache_needs_refresh(&page),
            "playlists with zero covers must be refreshed"
        );
        page.playlists[0].thumbnails.push(Thumbnail {
            url: "https://lh3.googleusercontent.com/x=w226-h226-l90-rj".into(),
            width: Some(226),
            height: Some(226),
        });
        assert!(!library_cache_needs_refresh(&page));
        let empty = LibraryPage::default();
        assert!(!library_cache_needs_refresh(&empty));
        println!("LIBRARY_CACHE key=library:v2 stale_zero_covers=true fresh_with_cover=false PASS");
    }
}
