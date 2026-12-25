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

/// True when `tail` (the part after the last `=` in the URL path segment)
/// looks like a Google image size directive: `w226-h226-l90-rj`, `w60`,
/// `s576-c-k-c0x00ffffff-no-rj`, `h90`, etc. Query parameters are stripped
/// before this check so `?sqp=...` is never mistaken for an image suffix.
fn looks_like_google_size_suffix(tail: &str) -> bool {
    let bytes = tail.as_bytes();
    if bytes.len() < 2 {
        return false;
    }
    let first = bytes[0].to_ascii_lowercase();
    if !matches!(first, b'w' | b's' | b'h') {
        return false;
    }
    if !bytes[1].is_ascii_digit() {
        return false;
    }
    // Only path-safe characters are valid in the size directive; anything
    // containing a slash or whitespace means this `=` was something else.
    !tail.contains('/') && !tail.chars().any(|c| c.is_whitespace())
}

/// Only these Google image CDN hosts understand the `=wNNN-hNNN...` /
/// `=sNNN...` size directives. Static images on other hosts (www.gstatic.com,
/// music.youtube.com, i.ytimg.com path-style thumbnails) must be left
/// untouched — appending a directive there produces a 404.
pub fn host_supports_google_size_suffix(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    h == "googleusercontent.com"
        || h.ends_with(".googleusercontent.com")
        || h == "ggpht.com"
        || h.ends_with(".ggpht.com")
}

/// Rewrite a thumbnail URL to the requested tier. Only Google image CDN hosts
/// (lh3/lh4/lh5/lh6/yt3.googleusercontent.com, *.ggpht.com) support the
/// `=wNNN-hNNN...` / `=sNNN-c-k-...` / `=wNNN...` suffix (possibly before a
/// `?sqp=...` query); there the suffix is replaced by the requested tier while
/// preserving the query, and a suffix-less URL gets the tier appended before
/// the query. Other hosts (www.gstatic.com static PNGs, i.ytimg.com path
/// images, music.youtube.com) are returned unchanged.
pub fn thumb_url(base: &str, size: ThumbSize) -> String {
    let host = url_host_for_log(base);
    if !host_supports_google_size_suffix(&host) {
        return base.to_string();
    }
    let (path, query) = match base.find('?') {
        Some(i) => (&base[..i], &base[i..]),
        None => (base, ""),
    };
    if let Some(slash) = path.rfind('/') {
        let seg = &path[slash + 1..];
        if let Some(eq) = seg.rfind('=') {
            let tail = &seg[eq + 1..];
            if looks_like_google_size_suffix(tail) {
                let prefix_end = slash + 1 + eq;
                return format!("{}{}{}", &path[..prefix_end], size.suffix(), query);
            }
        }
    }
    format!("{}{}{}", path, size.suffix(), query)
}

/// Host-only redaction for logs: never includes path, query or credentials.
pub fn url_host_for_log(url: &str) -> String {
    let after_scheme = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or(authority);
    host.split(':').next().unwrap_or(host).to_string()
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
                log::warn!(
                    "cover decode failed source=disk host={} reason=decode bytes={}",
                    url_host_for_log(url),
                    bytes.len()
                );
            }
            // Stale index row / unreadable file: drop it and fall through to network.
            let _ = self.store.delete_image(url);
        }

        // 3) network through Egress (single outbound entry point).
        let host = url_host_for_log(url);
        let resp = match self.egress.get(url).await {
            Ok(resp) => resp,
            Err(_) => {
                // Deliberately do not log the raw error/URL: it may contain
                // proxy endpoints or query parameters.
                log::warn!("cover fetch failed host={host} reason=network");
                return Err(ImageError::Placeholder);
            }
        };
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            log::warn!("cover fetch failed host={host} reason=http status={status}");
            return Err(ImageError::Placeholder);
        }
        let bytes = match resp.bytes().await {
            Ok(bytes) => bytes,
            Err(_) => {
                log::warn!("cover fetch failed host={host} reason=body");
                return Err(ImageError::Placeholder);
            }
        };
        let img = match decode(&bytes) {
            Ok(img) => img,
            Err(e) => {
                log::warn!(
                    "cover decode failed source=network host={host} reason=decode bytes={} error={e}",
                    bytes.len()
                );
                return Err(ImageError::Placeholder);
            }
        };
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

    /// Drop one decoded RGBA entry after its bytes have been persisted to a
    /// file. UI callers that render from file paths must not keep a second
    /// long-lived RGBA copy in memory.
    pub fn remove_memory(&self, url: &str) {
        let key = cache_key(url);
        if let Ok(mut mem) = self.mem.lock() {
            mem.remove(&key);
        }
    }

    /// Release all decoded RGBA images (e.g. when minimizing to tray). Disk
    /// files and the index stay intact so covers can be re-read on restore.
    pub fn clear_memory(&self) {
        if let Ok(mut mem) = self.mem.lock() {
            mem.clear();
        }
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
        assert_eq!(
            thumb_url(base, ThumbSize::W60),
            "https://lh3.googleusercontent.com/abc=w60-h60-l90-rj"
        );
        assert_eq!(
            thumb_url(base, ThumbSize::W226),
            "https://lh3.googleusercontent.com/abc=w226-h226-l90-rj"
        );
        assert_eq!(
            thumb_url(base, ThumbSize::W544),
            "https://lh3.googleusercontent.com/abc=w544-h544-l90-rj"
        );
        // yt3 =sNNN-c-k-... suffix must be replaced, never double-appended.
        let yt3 = "https://yt3.googleusercontent.com/xyz=s576-c-k-c0x00ffffff-no-rj";
        let tiered = thumb_url(yt3, ThumbSize::W226);
        assert_eq!(
            tiered,
            "https://yt3.googleusercontent.com/xyz=w226-h226-l90-rj"
        );
        assert!(!tiered.contains("=s576"));
        assert!(!tiered.contains("=="));
        // Already-tiered URL with ?sqp= query: replace suffix before query.
        let with_q = "https://lh3.googleusercontent.com/pl=w226-h226-l90-rj?sqp=abc123&rs=def";
        assert_eq!(
            thumb_url(with_q, ThumbSize::W544),
            "https://lh3.googleusercontent.com/pl=w544-h544-l90-rj?sqp=abc123&rs=def"
        );
        // yt3 with query.
        let yt3_q = "https://yt3.googleusercontent.com/p=s576-c-k-c0x00ffffff-no-rj?sqp=xyz";
        assert_eq!(
            thumb_url(yt3_q, ThumbSize::W226),
            "https://yt3.googleusercontent.com/p=w226-h226-l90-rj?sqp=xyz"
        );
        // wNNN-only suffix.
        assert_eq!(
            thumb_url("https://lh3.googleusercontent.com/p=w120", ThumbSize::W60),
            "https://lh3.googleusercontent.com/p=w60-h60-l90-rj"
        );
        // Static gstatic PNG (auto-generated "Liked music"/"Recap" playlists):
        // returned verbatim, never with an appended =w226 suffix.
        let gstatic =
            "https://www.gstatic.com/youtube/media/ytm/images/pbx/playlist_liked_music.png";
        assert_eq!(thumb_url(gstatic, ThumbSize::W226), gstatic);
        let gstatic_q = "https://www.gstatic.com/ytm/recap_2025.png?v=2";
        assert_eq!(thumb_url(gstatic_q, ThumbSize::W226), gstatic_q);
        // Path-style i.ytimg.com thumbnails are also returned unchanged.
        let ytimg = "https://i.ytimg.com/vi/xxx/hqdefault.jpg";
        assert_eq!(thumb_url(ytimg, ThumbSize::W226), ytimg);
        assert_eq!(
            thumb_url(
                "https://i.ytimg.com/vi/abc/hqdefault.jpg?sig=abc=",
                ThumbSize::W60
            ),
            "https://i.ytimg.com/vi/abc/hqdefault.jpg?sig=abc="
        );
        assert_eq!(
            thumb_url("https://music.youtube.com/static/logo.png", ThumbSize::W544),
            "https://music.youtube.com/static/logo.png"
        );
        // A non-Google host without suffix is left untouched too.
        assert_eq!(
            thumb_url("https://example.com/a=b/cover.jpg", ThumbSize::W60),
            "https://example.com/a=b/cover.jpg"
        );
        // Supported host without suffix still gets the tier appended before query.
        assert_eq!(
            thumb_url("https://lh4.googleusercontent.com/abc", ThumbSize::W226),
            "https://lh4.googleusercontent.com/abc=w226-h226-l90-rj"
        );
        assert_eq!(
            thumb_url(
                "https://lh5.googleusercontent.com/abc?sqp=keep",
                ThumbSize::W60
            ),
            "https://lh5.googleusercontent.com/abc=w60-h60-l90-rj?sqp=keep"
        );
        assert_eq!(
            thumb_url(
                "https://yt3.ggpht.com/abc=s176-c-k-c0x00ffffff-no-rj",
                ThumbSize::W226
            ),
            "https://yt3.ggpht.com/abc=w226-h226-l90-rj"
        );
        // Host redaction for failure logs drops path/query/userinfo.
        assert_eq!(
            url_host_for_log("https://user:pw@yt3.googleusercontent.com/a/b=s576?sqp=secret"),
            "yt3.googleusercontent.com"
        );
        assert_eq!(url_host_for_log("not a url?token=x"), "not a url");
        println!("THUMB_URL lh3/yt3_s576/query/w_only/gstatic_static/ytimg_path/plain PASS");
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
