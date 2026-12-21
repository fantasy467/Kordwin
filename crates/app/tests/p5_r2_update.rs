//! P5-E integration: verified update feed over a real loopback HTTP fixture
//! server through `Egress` (direct mode for 127.0.0.1), using ephemeral
//! Ed25519 keys (the real signing key never appears in tests/repo).
use kordwin_app::update::{
    check_update_feed, check_update_feed_with_key, download_update_to, UpdateCheckOutcome,
    UpdateErrorKind, UpdateFailure,
};
use kordwin_core::update::{canonical_payload, encode_hex, sha256_hex, UpdateManifest};
use kordwin_proxy::{Egress, ProxyConfig, SystemProxySnapshot};
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-p5r2-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

type Routes = Arc<Mutex<HashMap<String, (u16, Vec<u8>)>>>;

struct Fixture {
    base: String,
    requests: Arc<Mutex<Vec<String>>>,
    routes: Routes,
}

impl Fixture {
    fn add(&self, path: &str, status: u16, body: Vec<u8>) {
        self.routes
            .lock()
            .unwrap()
            .insert(path.to_string(), (status, body));
    }
}

/// Minimal loopback HTTP/1.1 fixture: GET <path> → (status, body).
fn serve(routes: HashMap<String, (u16, Vec<u8>)>) -> Fixture {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let routes: Routes = Arc::new(Mutex::new(routes));
    let req2 = requests.clone();
    let routes2 = routes.clone();
    std::thread::Builder::new()
        .name("fixture-http".into())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { break };
                let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(2)));
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                loop {
                    match s.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&chunk[..n]);
                            if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 16 * 1024 {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                let raw = String::from_utf8_lossy(&buf).to_string();
                req2.lock().unwrap().push(raw.clone());
                let path = raw
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/")
                    .to_string();
                let (status, body) = routes2
                    .lock()
                    .unwrap()
                    .get(&path)
                    .cloned()
                    .unwrap_or((404, b"not found".to_vec()));
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body);
                let _ = s.flush();
            }
        })
        .ok();
    Fixture {
        base: format!("http://127.0.0.1:{}", addr.port()),
        requests,
        routes,
    }
}

fn egress(tmp: &Path) -> Egress {
    let creds = kordwin_platform_win::default_cred_store(tmp);
    Egress::build(
        ProxyConfig::default(),
        creds.as_ref(),
        SystemProxySnapshot::default(),
        1,
    )
    .unwrap()
}

fn keypair() -> (Ed25519KeyPair, String) {
    let rng = ring::rand::SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
    let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
    let pk_hex = encode_hex(kp.public_key().as_ref());
    (kp, pk_hex)
}

fn manifest_obj(version: &str, url: &str, sha: &str, notes: &str) -> UpdateManifest {
    UpdateManifest {
        version: version.into(),
        notes: notes.into(),
        url: url.into(),
        sha256: sha.into(),
        published_at: "2026-12-21T00:00:00Z".into(),
        signature: None,
    }
}

fn signed_bytes(kp: &Ed25519KeyPair, m: &UpdateManifest) -> Vec<u8> {
    let mut m = m.clone();
    let sig = kp.sign(&canonical_payload(&m));
    m.signature = Some(encode_hex(sig.as_ref()));
    serde_json::to_vec(&m).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn verified_feed_available_then_up_to_date_and_remote_older() {
    let tmp = temp_dir("feed-ok");
    let eg = egress(&tmp);
    let (kp, pk_hex) = keypair();
    let installer = b"MZ fake installer payload v0.2.0".to_vec();
    let sha = sha256_hex(&installer);
    let fx = serve(HashMap::new());
    let m_new = manifest_obj(
        "0.2.0",
        &format!("{}/installer.exe", fx.base),
        &sha,
        "fixes\nnotes",
    );
    let m_old = manifest_obj("0.0.9", &format!("{}/installer.exe", fx.base), &sha, "old");
    fx.add("/feed.json", 200, signed_bytes(&kp, &m_new));
    fx.add("/old.json", 200, signed_bytes(&kp, &m_old));
    fx.add("/installer.exe", 200, installer);

    let out = check_update_feed_with_key(&eg, &format!("{}/feed.json", fx.base), &pk_hex, "0.1.0")
        .await
        .unwrap();
    match out {
        UpdateCheckOutcome::Available { manifest } => {
            assert_eq!(manifest.version, "0.2.0");
            assert_eq!(manifest.sha256, sha);
        }
        other => panic!("expected Available, got {other:?}"),
    }
    let same = check_update_feed_with_key(&eg, &format!("{}/feed.json", fx.base), &pk_hex, "0.2.0")
        .await
        .unwrap();
    assert!(
        matches!(same, UpdateCheckOutcome::UpToDate { .. }),
        "{same:?}"
    );
    let older = check_update_feed_with_key(&eg, &format!("{}/old.json", fx.base), &pk_hex, "0.1.0")
        .await
        .unwrap();
    assert!(
        matches!(older, UpdateCheckOutcome::RemoteOlder { .. }),
        "{older:?}"
    );
    // Unknown path → 404 classification through the same fixture.
    let e404 = check_update_feed_with_key(&eg, &format!("{}/nope.json", fx.base), &pk_hex, "0.1.0")
        .await
        .unwrap_err();
    assert_eq!(e404.kind(), UpdateErrorKind::HttpStatus(404));
    println!("UPD_FEED available=0.2.0 up_to_date=0.2.0 remote_older=0.0.9 feed_404=HttpStatus(404) PASS");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tampered_missing_signature_wrong_key_and_bad_json_are_rejected() {
    let tmp = temp_dir("feed-reject");
    let eg = egress(&tmp);
    let (kp, pk_hex) = keypair();
    let (_, other_pk) = keypair();
    let m = manifest_obj(
        "0.2.0",
        "https://updates.example/kordwin.exe",
        &sha256_hex(b"x"),
        "notes",
    );
    let good = String::from_utf8(signed_bytes(&kp, &m)).unwrap();
    // ① Tampered notes after signing.
    let tampered = good.replace("\"notes\":\"notes\"", "\"notes\":\"evil\"");
    assert_ne!(tampered, good);
    // ② Missing signature (null / absent).
    let unsigned = serde_json::to_string(&manifest_obj(
        "0.2.0",
        "https://updates.example/kordwin.exe",
        &sha256_hex(b"x"),
        "notes",
    ))
    .unwrap();
    let mut routes = HashMap::new();
    routes.insert(
        "/tampered.json".to_string(),
        (200u16, tampered.into_bytes()),
    );
    routes.insert(
        "/unsigned.json".to_string(),
        (200u16, unsigned.into_bytes()),
    );
    routes.insert("/badjson.json".to_string(), (200u16, b"{not json".to_vec()));
    let fx = serve(routes);

    let e1 =
        check_update_feed_with_key(&eg, &format!("{}/tampered.json", fx.base), &pk_hex, "0.1.0")
            .await
            .unwrap_err();
    assert_eq!(e1.kind(), UpdateErrorKind::InvalidSignature, "{e1:?}");
    let e2 =
        check_update_feed_with_key(&eg, &format!("{}/unsigned.json", fx.base), &pk_hex, "0.1.0")
            .await
            .unwrap_err();
    assert_eq!(e2.kind(), UpdateErrorKind::MissingSignature, "{e2:?}");
    let e3 =
        check_update_feed_with_key(&eg, &format!("{}/badjson.json", fx.base), &pk_hex, "0.1.0")
            .await
            .unwrap_err();
    assert_eq!(e3.kind(), UpdateErrorKind::InvalidManifest, "{e3:?}");
    // Wrong pubkey against a genuine signature → InvalidSignature.
    let mut routes2 = HashMap::new();
    routes2.insert("/feed.json".to_string(), (200u16, good.into_bytes()));
    let fx2 = serve(routes2);
    let e4 =
        check_update_feed_with_key(&eg, &format!("{}/feed.json", fx2.base), &other_pk, "0.1.0")
            .await
            .unwrap_err();
    assert_eq!(e4.kind(), UpdateErrorKind::InvalidSignature, "{e4:?}");
    // Embedded production key must reject a manifest signed by a test key
    // (trust anchor is really the embedded constant, not a test key).
    let e5 = check_update_feed(&eg, &format!("{}/feed.json", fx2.base), "0.1.0")
        .await
        .unwrap_err();
    assert_eq!(e5.kind(), UpdateErrorKind::InvalidSignature, "{e5:?}");
    println!("UPD_REJECT tampered=InvalidSignature unsigned=MissingSignature badjson=InvalidManifest wrong_key=InvalidSignature embedded_key_mismatch=InvalidSignature PASS");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn http_404_network_failure_and_bad_feed_url_are_classified() {
    let tmp = temp_dir("feed-err");
    let eg = egress(&tmp);
    let (kp, pk_hex) = keypair();
    let fx = serve(HashMap::new());
    let url404 = format!("{}/missing.json", fx.base);
    let e404 = check_update_feed_with_key(&eg, &url404, &pk_hex, "0.1.0")
        .await
        .unwrap_err();
    assert_eq!(e404.kind(), UpdateErrorKind::HttpStatus(404), "{e404:?}");
    // Closed port → Network.
    let closed = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let p = l.local_addr().unwrap().port();
        drop(l);
        format!("http://127.0.0.1:{p}/feed.json")
    };
    let enet = check_update_feed_with_key(&eg, &closed, &pk_hex, "0.1.0")
        .await
        .unwrap_err();
    assert_eq!(enet.kind(), UpdateErrorKind::Network, "{enet:?}");
    // Plain http to a non-loopback host is refused before any request.
    let eurl = check_update_feed_with_key(
        &eg,
        "http://updates.example.com/feed.json",
        &pk_hex,
        "0.1.0",
    )
    .await
    .unwrap_err();
    assert_eq!(eurl.kind(), UpdateErrorKind::InvalidFeedUrl, "{eurl:?}");
    let _ = kp;
    println!("UPD_ERR http404=HttpStatus(404) closed_port=Network http_remote=InvalidFeedUrl PASS");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn download_verifies_sha256_rejects_mismatch_and_sends_no_identifiers() {
    let tmp = temp_dir("download");
    let eg = egress(&tmp);
    let installer = b"MZ fake installer bytes for sha256 check - minimal PE stub".to_vec();
    let good_sha = sha256_hex(&installer);
    let mut routes = HashMap::new();
    routes.insert("/installer.exe".to_string(), (200u16, installer.clone()));
    let fx = serve(routes);

    // ① Valid hash → file saved under updates dir, .part cleaned.
    let m_ok = manifest_obj(
        "0.2.0",
        &format!("{}/installer.exe", fx.base),
        &good_sha,
        "n",
    );
    let out_dir = tmp.join("updates");
    let path = download_update_to(&eg, &m_ok, &out_dir).await.unwrap();
    assert_eq!(
        path.file_name().unwrap().to_string_lossy(),
        "kordwin-setup-0.2.0.exe"
    );
    assert_eq!(std::fs::read(&path).unwrap(), installer);
    assert!(!out_dir.join("kordwin-setup-0.2.0.exe.part").exists());

    // ② Hash mismatch → rejected AND bad file deleted (neither .part nor final left).
    let out_bad = tmp.join("updates-bad");
    let m_bad = manifest_obj(
        "0.2.1",
        &format!("{}/installer.exe", fx.base),
        &sha256_hex(b"different bytes"),
        "n",
    );
    let err = download_update_to(&eg, &m_bad, &out_bad).await.unwrap_err();
    assert!(matches!(err, UpdateFailure::HashMismatch { .. }), "{err:?}");
    assert_eq!(err.kind(), UpdateErrorKind::HashMismatch);
    let leftover: Vec<_> = std::fs::read_dir(&out_bad)
        .map(|d| d.filter_map(|e| e.ok()).map(|e| e.file_name()).collect())
        .unwrap_or_default();
    assert!(
        leftover.is_empty(),
        "bad download must be deleted: {leftover:?}"
    );

    // ③ HTTP 404 on installer URL → HttpStatus(404), nothing written.
    let out_404 = tmp.join("updates-404");
    let m_404 = manifest_obj("0.2.2", &format!("{}/nope.exe", fx.base), &good_sha, "n");
    let e404 = download_update_to(&eg, &m_404, &out_404).await.unwrap_err();
    assert_eq!(e404.kind(), UpdateErrorKind::HttpStatus(404));

    // ④ Zero telemetry: the only requests are plain GETs with no Cookie /
    //    Authorization / device or user id headers.
    let reqs = fx.requests.lock().unwrap().clone();
    assert!(reqs.len() >= 3, "requests={}", reqs.len());
    for r in &reqs {
        let lower = r.to_ascii_lowercase();
        assert!(r.starts_with("GET /") && r.contains(" HTTP/1.1"), "req={r}");
        for banned in [
            "cookie:",
            "authorization:",
            "x-device",
            "x-user",
            "sapisid",
            "kordwin-id",
        ] {
            assert!(
                !lower.contains(banned),
                "unexpected identifying header `{banned}` in: {r}"
            );
        }
    }
    let first = reqs[0].lines().next().unwrap_or("").to_string();
    println!(
        "UPD_DOWNLOAD valid_sha256=PASS bytes={} mismatch_rejected=HashMismatch bad_file_deleted=1 http404=HttpStatus(404) requests={} first_line={:?} identifying_headers=0 PASS",
        installer.len(),
        reqs.len(),
        first
    );
    let _ = std::fs::remove_dir_all(&tmp);
}
