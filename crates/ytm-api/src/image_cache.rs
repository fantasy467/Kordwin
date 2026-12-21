//! P2-F cover image three-tier LRU cache.
//!
//! All network traffic goes through `Egress`. This module owns:
//!   - thumbnail URL tiering (w60 / w226 / w544) and sha256 cache keys;
//!   - a disk LRU (256 MB) backed by `image_lru` + files on disk;
//!   - an in-memory decoded-RGBA LRU (64 MB) that the UI builds egui textures from.
//!
//! 404 / offline / decode failures yield `ImageError::Placeholder` so callers
//! draw a placeholder instead of spinning. Nothing here runs on the UI thread:
//! the app calls `load` from a background tokio task and gets RGBA bytes back.

use kordwin_proxy::Egress;
use kordwin_store::Store;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub const MEM_LIMIT_BYTES: usize = 64 * 1024 * 1024;
pub const DISK_LIMIT_BYTES: i64 = 256 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThumbSize {
    W60,
    W226,
    W544,
}

impl ThumbSize {
    pub fn suffix(self) -> &'static str {
        match self {
            ThumbSize::W60 => "=w60-h60-l90-rj",
            ThumbSize::W226 => "=w226-h226-l90-rj",
            ThumbSize::W544 => "=w544-h544-l90-rj",
        }
    }
}

/// Rewrite a thumbnail URL to the requested tier. Googleusercontent URLs end in
/// an `=wNNN-hNNN...` suffix; other URLs get the tier suffix appended.
pub fn thumb_url(base: &str, size: ThumbSize) -> String {
    if let Some(pos) = base.rfind('=') {
        let tail = &base[pos + 1..];
        if tail.starts_with("w") && tail.contains("-h") {
            return format!("{}{}", &base[..pos], size.suffix());
        }
    }
    format!("{}{}", base, size.suffix())
}

/// Stable sha256 hex cache key for a URL.
pub fn cache_key(url: &str) -> String {
    let mut h = Sha256::new();
    h.update(url.as_bytes());
    format!("{:x}", h.finalize())
}

#[derive(Clone, Debug)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    /// RGBA8 bytes, length = width * height * 4.
    pub rgba: Arc<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageError {
    /// 404 / non-2xx / offline / decode failure — draw a placeholder.
    Placeholder,
    /// Store/disk I/O problem (still degrades to placeholder at the UI layer).
    Io(String),
}

/// A decoded image plus the monotonic last-used sequence used for LRU eviction.
struct MemEntry {
    image: DecodedImage,
    last_used: u64,
}

/// Cover cache. Cheap to clone (all shared state behind Arc/Mutex).
#[derive(Clone)]
pub struct ImageCache {
    egress: Arc<Egress>,
    store: Arc<Store>,
    disk_dir: PathBuf,
    mem_limit: usize,
    disk_limit: i64,
    mem: Arc<Mutex<HashMap<String, MemEntry>>>,
    seq: Arc<AtomicU64>,
    /// Number of network downloads performed (exposed for tests / metrics).
    downloads: Arc<AtomicU64>,
    /// Number of times a disk hit avoided a network download (tests / metrics).
    disk_hits: Arc<AtomicU64>,
}

impl ImageCache {
    pub fn new(egress: Arc<Egress>, store: Arc<Store>, disk_dir: PathBuf) -> Self {
        std::fs::create_dir_all(&disk_dir).ok();
        Self {
            egress,
            store,
            disk_dir,
            mem_limit: MEM_LIMIT_BYTES,
            disk_limit: DISK_LIMIT_BYTES,
            mem: Arc::new(Mutex::new(HashMap::new())),
            seq: Arc::new(AtomicU64::new(1)),
            downloads: Arc::new(AtomicU64::new(0)),
            disk_hits: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn with_limits(mut self, mem_limit: usize, disk_limit: i64) -> Self {
        self.mem_limit = mem_limit;
        self.disk_limit = disk_limit;
        self
    }

    pub fn downloads(&self) -> u64 {
        self.downloads.load(Ordering::Relaxed)
    }
    pub fn disk_hits(&self) -> u64 {
        self.disk_hits.load(Ordering::Relaxed)
    }

    fn next_seq(&self) -> u64 {
        self.seq.fetch_add(1, Ordering::Relaxed)
    }

    /// Build an egui-friendly tiered URL from a raw thumbnail URL.
    pub fn tiered(&self, base: &str, size: ThumbSize) -> String {
        thumb_url(base, size)
    }

    /// Load a decoded image: memory → disk → network (through Egress).
    pub async fn load(&self, url: &str) -> Result<DecodedImage, ImageError> {
        let key = cache_key(url);

        // 1) memory hit — no IO, no download.
        {
            let mut mem = self.mem.lock().map_err(|e| ImageError::Io(e.to_string()))?;
            if let Some(entry) = mem.get_mut(&key) {
                entry.last_used = self.next_seq();
                return Ok(entry.image.clone());
            }
        }

        // 2) disk hit — read + decode, no network.
        if let Ok(Some((path, _bytes, _ts))) = self.store.get_image(url) {
            let p = PathBuf::from(path);
            if let Ok(bytes) = std::fs::read(&p) {
                if let Ok(img) = decode(&bytes) {
                    self.insert_memory(key.clone(), img.clone());
                    let _ = self.store.touch_image(url, now_secs());
                    self.disk_hits.fetch_add(1, Ordering::Relaxed);
                    return Ok(img);
                }
            }
            // Stale index row / unreadable file: drop it and fall through to network.
            let _ = self.store.delete_image(url);
        }

        // 3) network through Egress (single outbound entry point).
        let resp = self
            .egress
            .get(url)
            .await
            .map_err(|_| ImageError::Placeholder)?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(ImageError::Placeholder);
        }
        let bytes = resp.bytes().await.map_err(|_| ImageError::Placeholder)?;
        let img = decode(&bytes).map_err(|_| ImageError::Placeholder)?;
        self.downloads.fetch_add(1, Ordering::Relaxed);

        // Persist to disk + index (best effort; a failed write must not break the UI).
        let path = self.disk_dir.join(format!("{}.img", key));
        if std::fs::write(&path, &bytes).is_ok() {
            let _ =
                self.store
                    .put_image(url, &path.to_string_lossy(), bytes.len() as i64, now_secs());
        }
        self.insert_memory(key, img.clone());
        Ok(img)
    }

    fn insert_memory(&self, key: String, image: DecodedImage) {
        {
            let mut mem = self.mem.lock().expect("mem mutex poisoned");
            let last_used = self.next_seq();
            mem.insert(key, MemEntry { image, last_used });
        }
        self.evict_memory();
    }

    /// Evict least-recently-used decoded images until under the byte budget.
    pub fn evict_memory(&self) {
        let mut mem = self.mem.lock().expect("mem mutex poisoned");
        let mut total: usize = mem.values().map(|e| e.image.rgba.len()).sum();
        while total > self.mem_limit && !mem.is_empty() {
            let victim = mem
                .iter()
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone());
            let Some(k) = victim else { break };
            if let Some(e) = mem.remove(&k) {
                total = total.saturating_sub(e.image.rgba.len());
            }
        }
    }

    /// Async disk cleanup: evict oldest rows until the disk budget is met.
    /// Returns the number of files removed.
    pub fn cleanup_disk(&self) -> usize {
        let Ok(mut rows) = self.store.images_oldest_first() else {
            return 0;
        };
        let Ok(mut total) = self.store.image_dir_total_bytes() else {
            return 0;
        };
        let mut removed = 0usize;
        while total > self.disk_limit && !rows.is_empty() {
            let (url, path, bytes) = rows.remove(0);
            let _ = std::fs::remove_file(Path::new(&path));
            let _ = self.store.delete_image(&url);
            total -= bytes;
            removed += 1;
        }
        removed
    }

    /// Current in-memory decoded byte count (for tests / metrics).
    pub fn memory_bytes(&self) -> usize {
        self.mem
            .lock()
            .map(|m| m.values().map(|e| e.image.rgba.len()).sum())
            .unwrap_or(0)
    }

    /// Number of decoded images currently resident in memory.
    pub fn memory_len(&self) -> usize {
        self.mem.lock().map(|m| m.len()).unwrap_or(0)
    }
}

fn decode(bytes: &[u8]) -> Result<DecodedImage, image::ImageError> {
    let img = image::load_from_memory(bytes)?.to_rgba8();
    let (w, h) = img.dimensions();
    Ok(DecodedImage {
        width: w,
        height: h,
        rgba: Arc::new(img.into_raw()),
    })
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tier_urls_and_sha256_keys() {
        let base = "https://lh3.googleusercontent.com/abc=w100-h100-l90-rj";
        assert!(thumb_url(base, ThumbSize::W60).ends_with("=w60-h60-l90-rj"));
        assert!(thumb_url(base, ThumbSize::W226).ends_with("=w226-h226-l90-rj"));
        assert!(thumb_url(base, ThumbSize::W544).ends_with("=w544-h544-l90-rj"));
        let plain = "https://i.ytimg.com/vi/abc/hqdefault.jpg";
        assert!(thumb_url(plain, ThumbSize::W60).ends_with("=w60-h60-l90-rj"));
        let k = cache_key("https://x/y");
        assert_eq!(k.len(), 64);
        assert_eq!(k, cache_key("https://x/y"));
        assert_ne!(k, cache_key("https://x/z"));
    }

    #[test]
    fn memory_lru_evicts_oldest_when_over_budget() {
        let tmp = std::env::temp_dir().join(format!(
            "kordwin-img-mem-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        let store = Arc::new(Store::open(&tmp.join("kordwin.db")).unwrap());
        // No network needed: build a cache and insert decoded images directly.
        let dir = tmp.join("imgs");
        let cache = test_cache(store, dir);
        let img = |v: u8| DecodedImage {
            width: 2,
            height: 2,
            rgba: Arc::new(vec![v; 16]),
        };
        // Budget = 16*2 = 32 bytes; insert 3 images => one eviction.
        let cache = cache.with_limits(32, DISK_LIMIT_BYTES);
        cache.insert_memory("a".into(), img(1));
        cache.insert_memory("b".into(), img(2));
        cache.insert_memory("c".into(), img(3));
        assert_eq!(cache.memory_len(), 2);
        assert!(cache.memory_bytes() <= 32);
        // "a" was least recently used and must be gone.
        {
            let m = cache.mem.lock().unwrap();
            assert!(!m.contains_key("a"));
            assert!(m.contains_key("b") && m.contains_key("c"));
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn disk_lru_removes_oldest_and_clears_index() {
        let tmp = std::env::temp_dir().join(format!(
            "kordwin-img-disk-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        let store = Arc::new(Store::open(&tmp.join("kordwin.db")).unwrap());
        let dir = tmp.join("imgs");
        std::fs::create_dir_all(&dir).unwrap();
        let p1 = dir.join("old.img");
        let p2 = dir.join("new.img");
        std::fs::write(&p1, vec![0u8; 100]).unwrap();
        std::fs::write(&p2, vec![0u8; 100]).unwrap();
        store
            .put_image("old", &p1.to_string_lossy(), 100, 1000)
            .unwrap();
        store
            .put_image("new", &p2.to_string_lossy(), 100, 2000)
            .unwrap();
        let cache = test_cache(store.clone(), dir).with_limits(MEM_LIMIT_BYTES, 150);
        let removed = cache.cleanup_disk();
        assert_eq!(removed, 1);
        assert!(store.get_image("old").unwrap().is_none());
        assert!(store.get_image("new").unwrap().is_some());
        assert!(!p1.exists());
        assert!(p2.exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn placeholder_on_missing_and_never_panics() {
        // A direct egress to a dead port must degrade to Placeholder, not error/panic.
        let tmp = std::env::temp_dir().join(format!(
            "kordwin-img-ph-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        let store = Arc::new(Store::open(&tmp.join("kordwin.db")).unwrap());
        let cfg = kordwin_proxy::manual_config_from_url(
            "http://127.0.0.1:1",
            &kordwin_core::cred::LinuxFileStore::new(&tmp),
        )
        .unwrap();
        let egress = Arc::new(
            Egress::build(
                cfg,
                &kordwin_core::cred::LinuxFileStore::new(&tmp),
                Default::default(),
                1,
            )
            .unwrap(),
        );
        let cache = ImageCache::new(egress, store, tmp.join("imgs"));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let res = rt.block_on(cache.load("http://127.0.0.1:1/nope.png"));
        assert_eq!(res.unwrap_err(), ImageError::Placeholder);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Build a cache with a direct Egress (no network used by the pure tests above).
    fn test_cache(store: Arc<Store>, dir: PathBuf) -> ImageCache {
        let tmp = dir.parent().unwrap().to_path_buf();
        let egress = Arc::new(
            Egress::build(
                kordwin_proxy::ProxyConfig::default(),
                &kordwin_core::cred::LinuxFileStore::new(&tmp),
                Default::default(),
                1,
            )
            .unwrap(),
        );
        ImageCache::new(egress, store, dir)
    }
}
