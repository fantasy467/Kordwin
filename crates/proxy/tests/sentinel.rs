//! Sentinel test: saving + applying + probing with a sentinel password must never
//! write that password (or derived values) into logs or persisted config JSON.

use kordwin_core::cred::LinuxFileStore;
use kordwin_core::logging::RollingLogger;
use kordwin_core::state::NetworkStatus;
use kordwin_proxy::{
    manual_config_from_url, Egress, EgressManager, ProxyConfigDoc, SystemProxySnapshot,
};
use log::LevelFilter;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sentinel_password_never_reaches_log_or_config_json() {
    let dir = std::env::temp_dir().join(format!("kordwin-sentinel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let logs = dir.join("logs");
    let logger =
        RollingLogger::new(&logs, "kordwin.log", 1_000_000, 3, LevelFilter::Trace).unwrap();
    static LOGGER: std::sync::OnceLock<&'static RollingLogger> = std::sync::OnceLock::new();
    // Keep logger alive for 'static by leaking (test process exits soon).
    let leaked: &'static RollingLogger = Box::leak(Box::new(logger));
    let _ = LOGGER.set(leaked);
    let _ = log::set_logger(LOGGER.get().unwrap());
    log::set_max_level(LevelFilter::Trace);

    let sentinel = "SentinelPass_9f3a_CookieNoCookie";
    let store = LinuxFileStore::new(&dir);
    let raw = format!("socks5h://kordwinuser:{sentinel}@127.0.0.1:1");
    let cfg = manual_config_from_url(&raw, &store).unwrap();
    let json = serde_json::to_string(&ProxyConfigDoc::new(cfg.clone())).unwrap();
    assert!(!json.contains(sentinel), "config JSON leaked sentinel");
    assert!(!json.contains("kordwinuser"), "config JSON leaked username");

    let egress = Egress::build(cfg.clone(), &store, SystemProxySnapshot::default(), 1).unwrap();
    let mgr = EgressManager::new(egress, SystemProxySnapshot::default());
    // Dead port: fail fast, exercising error/log paths.
    let _ = mgr.apply(cfg, &store).unwrap();
    assert_eq!(mgr.snapshot().generation(), 2);
    let res = mgr.snapshot().get("http://kordwin.test/x").await;
    assert!(res.is_err());
    mgr.set_state(kordwin_core::state::NetworkState::local(
        kordwin_core::state::StatusReason::AllProbesFailed,
    ));
    assert_eq!(mgr.state().status, NetworkStatus::Local);

    let log_text = std::fs::read_to_string(logs.join("kordwin.log")).unwrap_or_default();
    assert!(
        !log_text.contains(sentinel),
        "log leaked sentinel: {log_text}"
    );
    assert!(
        !log_text.contains("kordwinuser"),
        "log leaked username: {log_text}"
    );
    // Log must contain at least the redacted apply line, proving logging is active.
    assert!(
        log_text.contains("egress hot-switched"),
        "expected log content missing: {log_text}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
