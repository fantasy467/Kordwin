use kordwin_core::cred::LinuxFileStore;
use kordwin_core::state::{NetworkStatus, StatusReason};
use kordwin_proxy::{
    diagnose, manual_config_from_url, Egress, EgressManager, FailureKind, ProbeTarget, ProxyConfig,
    ProxyMode, SystemProxySnapshot,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-diag-{tag}-{}-{}",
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

async fn http_status_server(status: u16, body: &'static str) -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf).await;
                let resp = format!(
                    "HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    status,
                    body.len(),
                    body
                );
                let _ = s.write_all(resp.as_bytes()).await;
                let _ = s.shutdown().await;
            });
        }
    });
    port
}

async fn silent_tcp_server() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                let _ = s.shutdown().await;
            });
        }
    });
    port
}

async fn garbage_tcp_server() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\n\r\nnot-tls-garbage").await;
                let _ = s.shutdown().await;
            });
        }
    });
    port
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn classifies_timeout_auth_tls_http_and_dns() {
    let dir = temp_dir("classes");
    let store = LinuxFileStore::new(&dir);
    let egress = Egress::build(direct_cfg(), &store, SystemProxySnapshot::default(), 1).unwrap();

    // timeout: server accepts but never replies
    let slow = silent_tcp_server().await;
    let r = diagnose(
        &egress,
        400,
        &[ProbeTarget::new(
            "timeout",
            format!("http://127.0.0.1:{slow}/"),
            false,
        )],
    )
    .await;
    let t = &r.targets[0];
    println!(
        "CLASS timeout: ok={} failure={:?} total={}ms reason={} suggestion={}",
        t.ok, t.failure, t.total_ms, t.reason_zh, t.suggestion_zh
    );
    assert_eq!(t.failure, Some(FailureKind::Timeout));
    assert!(t.total_ms <= 800);
    assert!(t.reason_zh.contains("超时"));

    // auth_failed: HTTP 401
    let auth = http_status_server(401, "unauthorized").await;
    let r = diagnose(
        &egress,
        1500,
        &[ProbeTarget::new(
            "auth",
            format!("http://127.0.0.1:{auth}/"),
            false,
        )],
    )
    .await;
    let t = &r.targets[0];
    println!(
        "CLASS auth_failed: http={:?} failure={:?} total={}ms reason={} suggestion={}",
        t.http_status, t.failure, t.total_ms, t.reason_zh, t.suggestion_zh
    );
    assert_eq!(t.failure, Some(FailureKind::AuthFailed));
    assert_eq!(t.http_status, Some(401));

    // http_rejected: HTTP 403
    let rej = http_status_server(403, "forbidden").await;
    let r = diagnose(
        &egress,
        1500,
        &[ProbeTarget::new(
            "rejected",
            format!("http://127.0.0.1:{rej}/"),
            false,
        )],
    )
    .await;
    let t = &r.targets[0];
    println!(
        "CLASS http_rejected: http={:?} failure={:?} total={}ms reason={} suggestion={}",
        t.http_status, t.failure, t.total_ms, t.reason_zh, t.suggestion_zh
    );
    assert_eq!(t.failure, Some(FailureKind::HttpRejected));
    assert_eq!(t.http_status, Some(403));

    // tls_error: plain TCP garbage on an https URL
    let garbage = garbage_tcp_server().await;
    let r = diagnose(
        &egress,
        1500,
        &[ProbeTarget::new(
            "tls",
            format!("https://127.0.0.1:{garbage}/"),
            false,
        )],
    )
    .await;
    let t = &r.targets[0];
    println!("CLASS tls_error: failure={:?} dns={:?} tcp={:?} tls={:?} total={}ms reason={} suggestion={}", t.failure, t.dns_ms, t.tcp_ms, t.tls_ms, t.total_ms, t.reason_zh, t.suggestion_zh);
    assert_eq!(
        t.failure,
        Some(FailureKind::TlsError),
        "detail={}",
        t.detail
    );

    // dns_error (optional): .invalid host
    let r = diagnose(
        &egress,
        1500,
        &[ProbeTarget::new(
            "dns",
            "http://kordwin-does-not-exist.invalid/",
            false,
        )],
    )
    .await;
    let t = &r.targets[0];
    println!(
        "CLASS dns: ok={} failure={:?} dns={:?} total={}ms detail={} reason={}",
        t.ok, t.failure, t.dns_ms, t.total_ms, t.detail, t.reason_zh
    );
    assert!(
        matches!(
            t.failure,
            Some(FailureKind::DnsError) | Some(FailureKind::Timeout)
        ),
        "dns probe got {:?}",
        t.failure
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn state_machine_online_degraded_local() {
    let dir = temp_dir("states");
    let store = LinuxFileStore::new(&dir);
    let mgr = EgressManager::new(
        Egress::build(direct_cfg(), &store, SystemProxySnapshot::default(), 1).unwrap(),
        SystemProxySnapshot::default(),
    );
    let ok1 = http_status_server(200, "ok").await;
    let ok2 = http_status_server(200, "ok").await;
    let ok3 = http_status_server(200, "ok").await;
    let bad = http_status_server(403, "no").await;
    let mk = |ports: &[u16]| -> Vec<ProbeTarget> {
        ports
            .iter()
            .map(|p| ProbeTarget::new("local", format!("http://127.0.0.1:{p}/"), false))
            .collect()
    };
    // all ok -> Online
    let rep = mgr.run_diagnostics_with(&mk(&[ok1, ok2, ok3]), 1500).await;
    assert!(rep.all_ok());
    assert_eq!(mgr.state().status, NetworkStatus::Online);
    println!(
        "STATE all_ok => Online total={}ms",
        rep.targets.iter().map(|t| t.total_ms).max().unwrap_or(0)
    );
    // partial -> Degraded
    let rep = mgr.run_diagnostics_with(&mk(&[ok1, ok2, bad]), 1500).await;
    assert_eq!(rep.status(), NetworkStatus::Degraded);
    assert_eq!(mgr.state().status, NetworkStatus::Degraded);
    println!(
        "STATE partial => Degraded ok={}/{}",
        rep.targets.iter().filter(|t| t.ok).count(),
        rep.targets.len()
    );
    // all fail -> Degraded (D23-3④: 全失败 = 离线/Degraded，不是「本地」)
    let rep = mgr.run_diagnostics_with(&mk(&[bad, bad, bad]), 1500).await;
    assert_eq!(rep.status(), NetworkStatus::Degraded);
    assert_eq!(mgr.state().status, NetworkStatus::Degraded);
    assert_eq!(mgr.state().reason, StatusReason::AllProbesFailed);
    println!("STATE all_fail => Degraded reason=AllProbesFailed ok=0/3");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn parallel_three_targets_and_copy_text_is_safe_and_short() {
    let dir = temp_dir("copy");
    let store = LinuxFileStore::new(&dir);
    let sentinel = "DiagSentinel_77";
    let raw = format!("http://u:{sentinel}@127.0.0.1:1");
    let cfg = manual_config_from_url(&raw, &store).unwrap();
    // Use direct egress for the local targets so the test is deterministic.
    let egress = Egress::build(direct_cfg(), &store, SystemProxySnapshot::default(), 1).unwrap();
    let ok = http_status_server(200, "ok").await;
    let bad = http_status_server(403, "no").await;
    let targets = vec![
        ProbeTarget::new("a.ok", format!("http://127.0.0.1:{ok}/"), false),
        ProbeTarget::new("b.ok", format!("http://127.0.0.1:{ok}/"), false),
        ProbeTarget::new("c.bad", format!("http://127.0.0.1:{bad}/"), false),
    ];
    let t0 = std::time::Instant::now();
    let rep = diagnose(&egress, 1500, &targets).await;
    let elapsed = t0.elapsed().as_millis();
    assert_eq!(rep.targets.len(), 3);
    assert_eq!(rep.status(), NetworkStatus::Degraded);
    println!(
        "PARALLEL 3 targets elapsed={elapsed}ms status={:?}",
        rep.status()
    );
    let text = rep.copy_text(&cfg);
    let lines: Vec<&str> = text.lines().collect();
    println!(
        "--- copy_text begin ---\n{}\n--- copy_text end (lines={}) ---",
        text,
        lines.len()
    );
    assert!(lines.len() <= 20, "copy text too long: {}", lines.len());
    assert!(!text.contains(sentinel));
    assert!(!text.contains("DiagSentinel"));
    assert!(text.contains("原因：") && text.contains("建议："));
    let _ = std::fs::remove_dir_all(&dir);
}
