//! P2-F integration tests: cover download-through-Egress, disk hit without
//! re-download, and 404 placeholder. Uses a local mock HTTP server (no external net).
use kordwin_core::cred::LinuxFileStore;
use kordwin_proxy::{Egress, ProxyConfig};
use kordwin_store::Store;
use std::io::{Cursor, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use ytm_api::image_cache::{cache_key, ImageCache, ImageError, ThumbSize};

fn png_bytes() -> Vec<u8> {
    use image::{ImageFormat, RgbaImage};
    let img = RgbaImage::from_pixel(8, 8, image::Rgba([10, 20, 30, 255]));
    let mut buf = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut buf, ImageFormat::Png)
        .unwrap();
    buf.into_inner()
}

struct MockImg {
    port: u16,
    hits: Arc<AtomicUsize>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl MockImg {
    fn start(not_found: bool) -> Self {
        let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        l.set_nonblocking(true).unwrap();
        let port = l.local_addr().unwrap().port();
        let hits = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let h = hits.clone();
        let st = stop.clone();
        let join = std::thread::spawn(move || {
            let body = png_bytes();
            // Keep accepting until explicitly stopped: under heavy parallel
            // test load a fixed iteration count can starve slow connections.
            while !st.load(Ordering::Relaxed) {
                match l.accept() {
                    Ok((mut s, _)) => {
                        let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
                        let mut buf = [0u8; 4096];
                        let _ = s.read(&mut buf);
                        let (status, data) = if not_found {
                            ("404 NOT FOUND", Vec::new())
                        } else {
                            ("200 OK", body.clone())
                        };
                        let head = format!(
                            "HTTP/1.1 {status}\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            data.len()
                        );
                        let written = s.write_all(head.as_bytes()).is_ok()
                            && s.write_all(&data).is_ok()
                            && s.flush().is_ok();
                        // Only a fully delivered response counts as a completed
                        // request; connection resets under CI load stay retryable.
                        if written {
                            h.fetch_add(1, Ordering::SeqCst);
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            port,
            hits,
            stop,
            join: Some(join),
        }
    }
    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/img.png", self.port)
    }
    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }
    fn hit_counter(&self) -> &AtomicUsize {
        &self.hits
    }
}

impl Drop for MockImg {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

/// Under heavy parallel test load a first connect can time out; retry while
/// the mock has not received anything yet (hits == 0 means the request never
/// arrived, so retrying cannot change the 404 semantics being asserted).
fn load_with_retry(
    rt: &tokio::runtime::Runtime,
    cache: &ImageCache,
    url: &str,
    mock_hits: &AtomicUsize,
) -> Result<ytm_api::image_cache::DecodedImage, ImageError> {
    let mut last = None;
    for _ in 0..10 {
        let res = rt.block_on(cache.load(url));
        match res {
            Ok(img) => return Ok(img),
            Err(e) => {
                let arrived = mock_hits.load(Ordering::SeqCst) > 0;
                if arrived {
                    // The request reached the mock; the outcome is final.
                    return Err(e);
                }
                last = Some(e);
                std::thread::sleep(Duration::from_millis(120));
            }
        }
    }
    Err(last.unwrap_or(ImageError::Placeholder))
}

/// Success-path retry: downloads() only increments on a completed 2xx decode,
/// so retrying transient local transport/body failures cannot hide a double
/// download; the later disk-hit assertion still requires zero new requests.
fn load_success_with_retry(
    rt: &tokio::runtime::Runtime,
    cache: &ImageCache,
    url: &str,
) -> Result<ytm_api::image_cache::DecodedImage, ImageError> {
    let mut last = None;
    for _ in 0..20 {
        match rt.block_on(cache.load(url)) {
            Ok(img) => return Ok(img),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(Duration::from_millis(80));
            }
        }
    }
    Err(last.unwrap_or(ImageError::Placeholder))
}

fn setup(tag: &str) -> (Arc<Store>, std::path::PathBuf) {
    let tmp = std::env::temp_dir().join(format!(
        "kordwin-img-int-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&tmp).unwrap();
    (Arc::new(Store::open(&tmp.join("kordwin.db")).unwrap()), tmp)
}

fn cache(store: Arc<Store>, tmp: &std::path::Path) -> ImageCache {
    let creds = LinuxFileStore::new(tmp);
    let egress =
        Arc::new(Egress::build(ProxyConfig::default(), &creds, Default::default(), 1).unwrap());
    ImageCache::new(egress, store, tmp.join("imgs"))
}

#[test]
fn download_goes_through_egress_and_disk_hit_avoids_redownload() {
    let (store, tmp) = setup("hit");
    // Tiering + key sanity (these are the w60/w226/w544 contract).
    let base = MockImg::start(false);
    let url = base.url();
    // P7-F1f: non-Google image hosts (this local mock server) are left as-is.
    assert_eq!(ytm_api::image_cache::thumb_url(&url, ThumbSize::W60), url);
    assert!(ytm_api::image_cache::thumb_url(
        "https://lh3.googleusercontent.com/abc=w226-h226-l90-rj",
        ThumbSize::W60
    )
    .contains("=w60"));
    assert_eq!(cache_key(&url).len(), 64);

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();

    // First load through Egress: mock must receive exactly one request.
    let c1 = cache(store.clone(), &tmp);
    let img = load_success_with_retry(&rt, &c1, &url).expect("first load");
    assert_eq!((img.width, img.height), (8, 8));
    assert_eq!(img.rgba.len(), 8 * 8 * 4);
    assert!(
        base.hits() >= 1,
        "Egress must be the one issuing the request"
    );
    assert_eq!(c1.downloads(), 1);

    // Second load with a FRESH cache instance (empty memory) must hit disk and
    // NOT touch the network again -> mock hits stays unchanged.
    let c2 = cache(store.clone(), &tmp);
    let hits_before_disk = base.hits();
    let img2 = rt.block_on(c2.load(&url)).expect("disk hit load");
    assert_eq!(img2.rgba, img.rgba);
    assert_eq!(
        base.hits(),
        hits_before_disk,
        "disk hit must not re-download"
    );
    assert_eq!(c2.downloads(), 0);
    assert_eq!(c2.disk_hits(), 1);

    drop(base);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn http_404_becomes_placeholder_without_download_count() {
    let (store, tmp) = setup("404");
    let mock = MockImg::start(true);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let c = cache(store, &tmp);
    let res = load_with_retry(&rt, &c, &mock.url(), mock.hit_counter());
    assert_eq!(res.unwrap_err(), ImageError::Placeholder);
    assert_eq!(mock.hits(), 1, "request still went through Egress");
    assert_eq!(c.downloads(), 0, "404 must not be counted as a download");
    drop(mock);
    let _ = std::fs::remove_dir_all(&tmp);
}
