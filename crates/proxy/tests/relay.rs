use base64::Engine;
use kordwin_core::cred::LinuxFileStore;
use kordwin_proxy::{
    manual_config_from_url, Egress, EgressManager, ProxyConfig, ProxyMode, SystemProxySnapshot,
};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-relay-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn direct_cfg() -> ProxyConfig {
    ProxyConfig {
        mode: ProxyMode::Direct,
        ..Default::default()
    }
}

async fn start_target(body: &'static str) -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = listener.accept().await else {
                break;
            };
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf).await;
            h.fetch_add(1, Ordering::SeqCst);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = s.write_all(resp.as_bytes()).await;
            let _ = s.shutdown().await;
        }
    });
    (port, hits)
}

struct SocksMock {
    port: u16,
    creds: Arc<std::sync::Mutex<Option<(String, String)>>>,
    hits: Arc<AtomicUsize>,
}

async fn start_socks5_auth_mock(require_auth: bool) -> SocksMock {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let creds = Arc::new(std::sync::Mutex::new(None));
    let hits = Arc::new(AtomicUsize::new(0));
    let (c, h) = (creds.clone(), hits.clone());
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = listener.accept().await else {
                break;
            };
            let (cred_ref, hit_ref) = (c.clone(), h.clone());
            tokio::spawn(async move {
                let mut hd = [0u8; 2];
                if s.read_exact(&mut hd).await.is_err() {
                    return;
                }
                let mut methods = vec![0u8; hd[1] as usize];
                if s.read_exact(&mut methods).await.is_err() {
                    return;
                }
                if require_auth {
                    if !methods.contains(&2) {
                        let _ = s.write_all(&[5, 0xFF]).await;
                        return;
                    }
                    let _ = s.write_all(&[5, 2]).await;
                    let mut v = [0u8; 1];
                    if s.read_exact(&mut v).await.is_err() {
                        return;
                    }
                    let mut ul = [0u8; 1];
                    if s.read_exact(&mut ul).await.is_err() {
                        return;
                    }
                    let mut u = vec![0u8; ul[0] as usize];
                    let _ = s.read_exact(&mut u).await;
                    let mut pl = [0u8; 1];
                    let _ = s.read_exact(&mut pl).await;
                    let mut p = vec![0u8; pl[0] as usize];
                    let _ = s.read_exact(&mut p).await;
                    *cred_ref.lock().unwrap() = Some((
                        String::from_utf8_lossy(&u).to_string(),
                        String::from_utf8_lossy(&p).to_string(),
                    ));
                    hit_ref.fetch_add(1, Ordering::SeqCst);
                    let _ = s.write_all(&[1, 0]).await;
                } else {
                    if !methods.contains(&0) {
                        let _ = s.write_all(&[5, 0xFF]).await;
                        return;
                    }
                    let _ = s.write_all(&[5, 0]).await;
                    hit_ref.fetch_add(1, Ordering::SeqCst);
                }
                let mut req = [0u8; 4];
                if s.read_exact(&mut req).await.is_err() {
                    return;
                }
                let host = match req[3] {
                    1 => {
                        let mut b = [0u8; 4];
                        let _ = s.read_exact(&mut b).await;
                        std::net::Ipv4Addr::from(b).to_string()
                    }
                    3 => {
                        let mut l = [0u8; 1];
                        let _ = s.read_exact(&mut l).await;
                        let mut b = vec![0u8; l[0] as usize];
                        let _ = s.read_exact(&mut b).await;
                        String::from_utf8_lossy(&b).to_string()
                    }
                    _ => return,
                };
                let mut p = [0u8; 2];
                let _ = s.read_exact(&mut p).await;
                let port = u16::from_be_bytes(p);
                match TcpStream::connect((host.as_str(), port)).await {
                    Ok(mut upstream) => {
                        let _ = s.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await;
                        let _ = tokio::io::copy_bidirectional(&mut s, &mut upstream).await;
                    }
                    Err(_) => {
                        let _ = s.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).await;
                    }
                }
            });
        }
    });
    SocksMock { port, creds, hits }
}

async fn start_http_connect_mock(
    expected_basic: Option<&'static str>,
) -> (u16, Arc<std::sync::Mutex<Option<String>>>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(std::sync::Mutex::new(None));
    let seen2 = seen.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = listener.accept().await else {
                break;
            };
            let seen3 = seen2.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 512];
                loop {
                    let Ok(n) = s.read(&mut tmp).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                let head = String::from_utf8_lossy(&buf).to_string();
                let auth = head.lines().find_map(|l| {
                    let low = l.to_ascii_lowercase();
                    low.starts_with("proxy-authorization:").then(|| {
                        l.split_once(':')
                            .map(|x| x.1.trim().to_string())
                            .unwrap_or_default()
                    })
                });
                if let Some(a) = &auth {
                    *seen3.lock().unwrap() = Some(a.clone());
                }
                let authorized = match expected_basic {
                    Some(exp) => auth.as_deref() == Some(exp),
                    None => true,
                };
                if !authorized {
                    let _ = s.write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\nConnection: close\r\n\r\n").await;
                    return;
                }
                let _ = s
                    .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                    .await;
                let mut payload = [0u8; 256];
                let _ = s.read(&mut payload).await; // consume tunneled request
                let body = "UPSTREAM_HTTP_OK";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = s.write_all(resp.as_bytes()).await;
                let _ = s.shutdown().await;
            });
        }
    });
    (port, seen)
}

async fn socks5_local_connect(relay_port: u16, host: &str, port: u16) -> TcpStream {
    let mut s = TcpStream::connect(("127.0.0.1", relay_port)).await.unwrap();
    s.write_all(&[5, 1, 0]).await.unwrap();
    let mut r = [0u8; 2];
    s.read_exact(&mut r).await.unwrap();
    assert_eq!(r, [5, 0], "local relay must accept NO_AUTH");
    let mut req = vec![5u8, 1, 0, 3, host.len() as u8];
    req.extend_from_slice(host.as_bytes());
    req.extend_from_slice(&port.to_be_bytes());
    s.write_all(&req).await.unwrap();
    let mut rep = [0u8; 10];
    s.read_exact(&mut rep).await.unwrap();
    assert_eq!(rep[0], 5);
    assert_eq!(rep[1], 0, "local relay connect should succeed");
    s
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn relay_to_socks5_upstream_with_auth_forwards_credentials_and_data() {
    let mock = start_socks5_auth_mock(true).await;
    let (target_port, target_hits) = start_target("TARGET_OK").await;
    let dir = temp_dir("socks");
    let store = LinuxFileStore::new(&dir);
    let raw = format!("socks5h://relayuser:RelaySecret_42@127.0.0.1:{}", mock.port);
    let cfg = manual_config_from_url(&raw, &store).unwrap();
    let mgr = EgressManager::new(
        Egress::build(direct_cfg(), &store, SystemProxySnapshot::default(), 1).unwrap(),
        SystemProxySnapshot::default(),
    );
    mgr.apply(cfg, &store).unwrap();
    let addr = mgr
        .relay_addr()
        .expect("relay must start for manual config");
    assert_eq!(
        addr.ip().to_string(),
        "127.0.0.1",
        "relay must bind loopback only"
    );
    println!("relay_addr={addr}");

    // ss proof: only 127.0.0.1:<port>, never 0.0.0.0:<port>
    let ss = std::process::Command::new("ss")
        .args(["-ltnp"])
        .output()
        .unwrap();
    let ss_text = String::from_utf8_lossy(&ss.stdout).to_string();
    let loop_line = ss_text
        .lines()
        .find(|l| l.contains(&format!("127.0.0.1:{}", addr.port())))
        .unwrap_or("")
        .trim()
        .to_string();
    println!("ss_line={loop_line}");
    assert!(!loop_line.is_empty(), "ss must show 127.0.0.1:<port>");
    assert!(!ss_text.contains(&format!("0.0.0.0:{}", addr.port())));
    assert!(!ss_text.contains(&format!("*:{}", addr.port())));

    let mut client = socks5_local_connect(addr.port(), "127.0.0.1", target_port).await;
    client.write_all(b"GET / HTTP/1.0\r\n\r\n").await.unwrap();
    let mut resp = Vec::new();
    client.read_to_end(&mut resp).await.unwrap();
    let text = String::from_utf8_lossy(&resp);
    assert!(text.contains("TARGET_OK"), "resp: {text}");
    assert_eq!(target_hits.load(Ordering::SeqCst), 1);
    let got = mock
        .creds
        .lock()
        .unwrap()
        .clone()
        .expect("upstream must receive auth");
    assert_eq!(got, ("relayuser".to_string(), "RelaySecret_42".to_string()));
    assert_eq!(mock.hits.load(Ordering::SeqCst), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn relay_to_http_connect_upstream_with_basic_auth() {
    let user = "alice";
    let pass = "HttpSecret_77";
    let expected = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"))
    );
    let expected_static: &'static str = Box::leak(expected.into_boxed_str());
    let (proxy_port, seen) = start_http_connect_mock(Some(expected_static)).await;
    let dir = temp_dir("http");
    let store = LinuxFileStore::new(&dir);
    let raw = format!("http://{user}:{pass}@127.0.0.1:{proxy_port}");
    let cfg = manual_config_from_url(&raw, &store).unwrap();
    let mgr = EgressManager::new(
        Egress::build(direct_cfg(), &store, SystemProxySnapshot::default(), 1).unwrap(),
        SystemProxySnapshot::default(),
    );
    mgr.apply(cfg, &store).unwrap();
    let addr = mgr.relay_addr().unwrap();

    let mut client = socks5_local_connect(addr.port(), "music.youtube.com", 443).await;
    client.write_all(b"GET / HTTP/1.0\r\n\r\n").await.unwrap();
    let mut resp = Vec::new();
    client.read_to_end(&mut resp).await.unwrap();
    let text = String::from_utf8_lossy(&resp);
    assert!(text.contains("UPSTREAM_HTTP_OK"), "resp: {text}");
    assert_eq!(seen.lock().unwrap().as_deref(), Some(expected_static));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hot_switch_replaces_relay_port_and_closes_old_listener() {
    let mock_a = start_socks5_auth_mock(false).await;
    let mock_b = start_socks5_auth_mock(false).await;
    let (target_port, target_hits) = start_target("PORT_SWITCH_OK").await;
    let dir = temp_dir("switch");
    let store = LinuxFileStore::new(&dir);
    let mgr = EgressManager::new(
        Egress::build(direct_cfg(), &store, SystemProxySnapshot::default(), 1).unwrap(),
        SystemProxySnapshot::default(),
    );
    let cfg_a =
        manual_config_from_url(&format!("socks5h://127.0.0.1:{}", mock_a.port), &store).unwrap();
    let cfg_b =
        manual_config_from_url(&format!("socks5h://127.0.0.1:{}", mock_b.port), &store).unwrap();
    mgr.apply(cfg_a, &store).unwrap();
    let addr_a = mgr.relay_addr().unwrap();
    // open an existing connection through relay A and keep it alive
    let mut old_conn = socks5_local_connect(addr_a.port(), "127.0.0.1", target_port).await;
    old_conn
        .write_all(b"GET /1 HTTP/1.0\r\n\r\n")
        .await
        .unwrap();

    mgr.apply(cfg_b, &store).unwrap();
    let addr_b = mgr.relay_addr().unwrap();
    assert_ne!(
        addr_a.port(),
        addr_b.port(),
        "relay port must change on save"
    );
    // old listener must be closed for new connections. Closing is async (the
    // old relay task drops its listener after the stop signal), so allow a
    // short settle window — a single immediate probe is racy under load.
    let mut closed = false;
    for _ in 0..25 {
        if TcpStream::connect(("127.0.0.1", addr_a.port()))
            .await
            .is_err()
        {
            closed = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(closed, "old relay port must be closed");
    // new port works
    let mut c2 = socks5_local_connect(addr_b.port(), "127.0.0.1", target_port).await;
    c2.write_all(b"GET /2 HTTP/1.0\r\n\r\n").await.unwrap();
    let mut resp = Vec::new();
    c2.read_to_end(&mut resp).await.unwrap();
    assert!(String::from_utf8_lossy(&resp).contains("PORT_SWITCH_OK"));
    // old connection: whatever happens (finish or close) must not panic; drain it.
    let mut old_buf = Vec::new();
    let _ = tokio::time::timeout(
        std::time::Duration::from_millis(500),
        old_conn.read_to_end(&mut old_buf),
    )
    .await;
    assert!(target_hits.load(Ordering::SeqCst) >= 1);
    println!("relay_ports old={} new={}", addr_a.port(), addr_b.port());
    let _ = std::fs::remove_dir_all(&dir);
}
