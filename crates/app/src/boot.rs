use pearl_proxy::ProxyConfigDoc;
use pearl_store::Store;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const PROXY_CONFIG_KEY: &str = "proxy.config";

#[allow(dead_code)] // fields are consumed by the Round 2 settings page (P1-G) and tests
pub struct Boot {
    pub data_dir: PathBuf,
    pub log_path: Option<PathBuf>,
    /// None when another instance holds the lock; main exits 0 in that case.
    pub instance_lock: Option<pearl_core::instance::InstanceLock>,
    pub store: Option<Arc<Store>>,
    pub store_error: Option<String>,
    pub proxy_doc: ProxyConfigDoc,
    pub proxy_config_error: Option<String>,
}

/// One-time startup work (before any UI frame): dirs, logging, single-instance lock,
/// SQLite open, stored proxy config load. Failures are captured as user-visible
/// error strings instead of panicking.
pub fn boot(data_dir: PathBuf) -> Boot {
    let _ = std::fs::create_dir_all(&data_dir);
    let log_path = pearl_core::logging::init_global(&data_dir).ok();
    log::info!("pearl starting data_dir={}", data_dir.display());

    let instance_lock = match pearl_core::instance::acquire(&data_dir) {
        Ok(lock) => lock,
        Err(e) => {
            log::warn!("instance lock error: {e}");
            None
        }
    };
    if instance_lock.is_none() {
        log::info!("another Pearl instance is already running; exiting");
        return Boot {
            data_dir,
            log_path,
            instance_lock: None,
            store: None,
            store_error: None,
            proxy_doc: ProxyConfigDoc::new(Default::default()),
            proxy_config_error: None,
        };
    }

    let db_path = data_dir.join("pearl.db");
    let (store, store_error) = match Store::open(&db_path) {
        Ok(s) => (Some(Arc::new(s)), None),
        Err(e) => {
            log::error!("store open failed: {e:#}");
            (None, Some(e.to_string()))
        }
    };

    let mut proxy_doc = ProxyConfigDoc::new(Default::default());
    let mut proxy_config_error = None;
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
    }

    Boot {
        data_dir,
        log_path,
        instance_lock,
        store,
        store_error,
        proxy_doc,
        proxy_config_error,
    }
}

#[allow(dead_code)]
/// Persist a proxy config document; returns Err when store is unavailable/unwritable.
pub fn save_proxy_doc(store: &Store, doc: &ProxyConfigDoc) -> anyhow::Result<()> {
    let json = serde_json::to_string(doc)?;
    store.set(PROXY_CONFIG_KEY, &json)?;
    log::info!("proxy config saved: {}", doc.proxy.redacted_summary());
    Ok(())
}

#[allow(dead_code)]
/// Load a proxy config document from a database path (used by tests/tools).
pub fn load_proxy_doc(path: &Path) -> anyhow::Result<ProxyConfigDoc> {
    let store = Store::open(path)?;
    match store.get(PROXY_CONFIG_KEY)? {
        Some(raw) => Ok(serde_json::from_str(&raw)?),
        None => Ok(ProxyConfigDoc::new(Default::default())),
    }
}
