use kordwin_core::cred::{CredStore, LinuxFileStore};
use kordwin_core::state::{NetworkStatus, StatusReason};
use kordwin_proxy::{
    manual_config_from_url, Egress, EgressManager, ProxyConfig, ProxyConfigDoc, ProxyMode,
    SystemProxySnapshot, DEFAULT_CRED_TARGET,
};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct MockHttp {
    port: u16,
    hits: Arc<AtomicUsize>,
    last_request_auth: Arc<Mutex<Option<String>>>,
    stop: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl MockHttp {
    fn start(bodies: Vec<&'static str>) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(AtomicUsize::new(0));
        let last_auth = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let (h, a, s) = (hits.clone(), last_auth.clone(), stop.clone());
        let bodies: Arc<Vec<String>> = Arc::new(bodies.into_iter().map(String::from).collect());
        let join = std::thread::spawn(move || {
            while !s.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(1500)));
                        let mut buf = Vec::new();
                        let mut tmp = [0u8; 1024];
                        loop {
                            match stream.read(&mut tmp) {
                                Ok(0) => break,
                                Ok(n) => {
                                    buf.extend_from_slice(&tmp[..n]);
                                    if let Some(pos) = find_headers_end(&buf) {
                                        let head = String::from_utf8_lossy(&buf[..pos]).to_string();
                                        if let Some(line) = head.lines().find(|l| {
                                            l.to_ascii_lowercase()
                                                .starts_with("proxy-authorization:")
                                        }) {
                                            *a.lock().unwrap() = Some(
                                                line.split_once(':')
                                                    .map(|x| x.1.trim().to_string())
                                                    .unwrap_or_default(),
                                            );
                                        }
                                        break;
                                    }
                                    if buf.len() > 8192 {
                                        break;
                                    }
                                }
                                Err(_) => break,
                            }
                        }
                        let n = h.fetch_add(1, Ordering::SeqCst);
                        let body = bodies
                            .get(n)
                            .cloned()
                            .or_else(|| bodies.last().cloned())
                            .unwrap_or_default();
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(3));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            port,
            hits,
            last_request_auth: last_auth,
            stop,
            join: Some(join),
        }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

impl Drop for MockHttp {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", {
            // waking listener is not needed due to nonblocking poll; just join
            self.port
        }));
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

fn find_headers_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-proxy-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn manual_cfg(url: String) -> ProxyConfig {
    ProxyConfig {
        mode: ProxyMode::Manual,
        url: Some(url),
        ..Default::default()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hot_switch_to_new_proxy_takes_effect_under_one_second() {
    let pa = MockHttp::start(vec!["exit=A"]);
    let pb = MockHttp::start(vec!["exit=B"]);
    let dir = temp_dir("hot");
    let store = LinuxFileStore::new(&dir);
    let system = SystemProxySnapshot::default();
    let initial = Egress::build(manual_cfg(pa.url()), &store, system.clone(), 1).unwrap();
    let mgr = EgressManager::new(initial, system);
    let body1 = mgr
        .snapshot()
        .get("http://kordwin.test/ip")
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(body1, "exit=A");
    assert_eq!(pa.hits.load(Ordering::SeqCst), 1);

    let t0 = Instant::now();
    let gen = mgr.apply(manual_cfg(pb.url()), &store).unwrap();
    let body2 = mgr
        .snapshot()
        .get("http://kordwin.test/ip")
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    let elapsed = t0.elapsed();
    assert_eq!(gen, 2);
    assert_eq!(body2, "exit=B");
    assert!(
        elapsed <= Duration::from_millis(1000),
        "hot switch took {elapsed:?}"
    );
    assert_eq!(
        pa.hits.load(Ordering::SeqCst),
        1,
        "old proxy must not receive the new request"
    );
    assert_eq!(pb.hits.load(Ordering::SeqCst), 1);
    assert_eq!(mgr.state().status, NetworkStatus::Probing);
    println!(
        "hot_switch_elapsed_ms={:.3}",
        elapsed.as_secs_f64() * 1000.0
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dead_proxy_fails_within_3s_and_never_connects_direct() {
    let target = MockHttp::start(vec!["DIRECT-HIT"]);
    // Bind then drop to obtain a definitely-closed local port.
    let dead_port = {
        let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        l.local_addr().unwrap().port()
    };
    let dir = temp_dir("dead");
    let store = LinuxFileStore::new(&dir);
    let mut cfg = manual_cfg(format!("http://127.0.0.1:{dead_port}"));
    cfg.timeout_ms = 1500;
    cfg.allow_direct_fallback = false;
    let egress = Egress::build(cfg, &store, SystemProxySnapshot::default(), 1).unwrap();
    let url = format!("http://127.0.0.1:{}/probe", target.port);
    let t0 = Instant::now();
    let res = egress.get(&url).await;
    let elapsed = t0.elapsed();
    assert!(res.is_err(), "dead proxy must fail");
    assert!(
        elapsed <= Duration::from_millis(3000),
        "dead proxy took {elapsed:?}"
    );
    assert_eq!(
        target.hits.load(Ordering::SeqCst),
        0,
        "must not silently fall back to direct"
    );
    println!(
        "dead_proxy_elapsed_ms={:.3} direct_hits=0",
        elapsed.as_secs_f64() * 1000.0
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn credentials_split_into_credstore_and_sent_to_proxy() {
    let proxy = MockHttp::start(vec!["AUTH-OK"]);
    let dir = temp_dir("auth");
    let store = LinuxFileStore::new(&dir);
    let raw = format!("http://alice:SecretSentinel_123@127.0.0.1:{}", proxy.port);
    let cfg = manual_config_from_url(&raw, &store).unwrap();
    let doc_json = serde_json::to_string(&ProxyConfigDoc::new(cfg.clone())).unwrap();
    assert!(!doc_json.contains("alice"));
    assert!(!doc_json.contains("SecretSentinel_123"));
    assert!(doc_json.contains(DEFAULT_CRED_TARGET));
    assert!(store.get(DEFAULT_CRED_TARGET).unwrap().is_some());

    let egress = Egress::build(cfg, &store, SystemProxySnapshot::default(), 1).unwrap();
    let body = egress
        .get("http://kordwin.test/ip")
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(body, "AUTH-OK");
    let auth = proxy
        .last_request_auth
        .lock()
        .unwrap()
        .clone()
        .expect("proxy should receive auth header");
    // base64("alice:SecretSentinel_123")
    assert_eq!(auth, "Basic YWxpY2U6U2VjcmV0U2VudGluZWxfMTIz");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn exit_ip_change_invalidates_cache_and_sets_probing() {
    let proxy = MockHttp::start(vec!["203.0.113.10", "198.51.100.20"]);
    let dir = temp_dir("exitip");
    let store = LinuxFileStore::new(&dir);
    let egress = Egress::build(
        manual_cfg(proxy.url()),
        &store,
        SystemProxySnapshot::default(),
        1,
    )
    .unwrap();
    let mgr = EgressManager::new(egress, SystemProxySnapshot::default());
    let first = mgr.check_exit_ip("http://ip.test/ip").await.unwrap();
    assert_eq!(first.ip, "203.0.113.10");
    assert!(!first.changed);
    assert_eq!(mgr.cache_generation(), 0);
    let second = mgr.check_exit_ip("http://ip.test/ip").await.unwrap();
    assert_eq!(second.ip, "198.51.100.20");
    assert!(second.changed);
    assert_eq!(second.cache_generation, 1);
    assert_eq!(mgr.cache_generation(), 1);
    let st = mgr.state();
    assert_eq!(st.status, NetworkStatus::Probing);
    assert_eq!(st.reason, StatusReason::EgressChanged);
    assert_eq!(st.egress_ip.as_deref(), Some("198.51.100.20"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn direct_rule_bypasses_proxy() {
    let target = MockHttp::start(vec!["direct-target"]);
    let proxy = MockHttp::start(vec!["via-proxy"]);
    let dir = temp_dir("rules");
    let store = LinuxFileStore::new(&dir);
    let mut cfg = manual_cfg(proxy.url());
    cfg.rules = vec![kordwin_proxy::Rule {
        pattern: "127.0.0.1".into(),
        action: kordwin_proxy::RuleAction::Direct,
    }];
    let egress = Egress::build(cfg, &store, SystemProxySnapshot::default(), 1).unwrap();
    let body = egress
        .get(&format!("http://127.0.0.1:{}/x", target.port))
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(body, "direct-target");
    assert_eq!(proxy.hits.load(Ordering::SeqCst), 0);
    assert_eq!(target.hits.load(Ordering::SeqCst), 1);
    let _ = std::fs::remove_dir_all(&dir);
}
