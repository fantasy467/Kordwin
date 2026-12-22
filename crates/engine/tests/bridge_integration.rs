//! P3-B bridge integration test (feature `bridge`, needs Xvfb/WebKitGTK):
//! child-process bridge + local fixture page + command flow + relay
//! self-evidence. Runs the real `kordwin --bridge-window` binary (set
//! KORDWIN_BRIDGE_EXE; falls back to ./target/debug/kordwin).
#![cfg(feature = "bridge")]

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use kordwin_engine::bridge_process::{spawn_bridge_process, BridgeConfig};
use kordwin_engine::bridge_protocol::BridgeBackend;
use kordwin_engine::queue::{QueueState, TrackRef};
use kordwin_engine::PlayerBackend;
use kordwin_proxy::relay::{Relay, UpstreamProxy};

fn mock_relay(handle: &tokio::runtime::Handle) -> Relay {
    // Upstream = the sandbox test proxy (egress-proxy restarted per D19-5). The
    // relay ACCEPTS + COUNTS every client connection before forwarding, which
    // is the self-evidence (bridge page traffic went through the relay).
    // Note: WebKitGTK proxies the fixture page itself through the relay too,
    // so the upstream must actually reach it (dead upstream = page load fails).
    let raw = std::fs::read_to_string(std::path::Path::new("/root/.kordwin-test-proxy"))
        .unwrap_or_default()
        .trim()
        .to_string();
    assert!(
        !raw.is_empty(),
        "test proxy url missing (~/.kordwin-test-proxy) — BLOCKED, needs PM to ask user once"
    );
    let parsed = url::Url::parse(&raw).expect("parse test proxy url");
    let up = UpstreamProxy {
        scheme: parsed.scheme().to_ascii_lowercase(),
        host: parsed.host_str().unwrap_or("127.0.0.1").to_string(),
        port: parsed.port_or_known_default().unwrap_or(8080),
        username: None,
        password: None,
    };
    Relay::start(up, handle).unwrap()
}

fn bridge_exe() -> std::path::PathBuf {
    std::env::var_os("KORDWIN_BRIDGE_EXE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            // cargo test cwd is the package root; workspace target is two up.
            let t = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .nth(2)
                .unwrap()
                .join("target/debug/kordwin");
            if t.exists() {
                t
            } else {
                std::path::PathBuf::from("target/debug/kordwin")
            }
        })
}

#[test]
fn bridge_fixture_full_flow_with_relay_evidence() {
    // Runtime guard: needs an explicit opt-in (Xvfb runs set KORDWIN_BRIDGE_IT=1;
    // a sandbox DISPLAY like :0 may exist but be unusable).
    if std::env::var("KORDWIN_BRIDGE_IT").ok().as_deref() != Some("1") {
        eprintln!("BRIDGE_IT_SKIPPED (set KORDWIN_BRIDGE_IT=1 under Xvfb for the real test)");
        return;
    }
    let exe = bridge_exe();
    assert!(
        exe.exists(),
        "bridge child exe missing: {:?} (cargo build -p kordwin-app first)",
        exe
    );
    std::env::set_var("KORDWIN_BRIDGE_EXE", &exe);

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let handle = rt.handle().clone();
    let relay = mock_relay(&handle);
    let relay_addr: SocketAddr = relay.local_addr();
    assert_eq!(relay.served(), 0, "fresh relay has zero connections");

    let cfg = BridgeConfig {
        url: None,
        fixture: true,
        relay_addr,
        visible: false,
        profile_dir: None,
    };
    let handles = spawn_bridge_process(&cfg).expect("spawn bridge child");

    let mut backend = BridgeBackend::from_handles(
        handles.cmd_tx.clone(),
        handles.shared.clone(),
        handles.timeouts.clone(),
    );

    let track = TrackRef::new("vid_fixture_1", "桥测试曲", "fixture", Some(120));
    backend.load(&track).expect("load command accepted");
    backend.play().expect("play command accepted");

    // Poll until Playing with advancing position (fixture ticks 0.5s/500ms).
    let deadline = Instant::now() + Duration::from_secs(25);
    let (mut saw_playing, mut pos) = (false, 0.0f64);
    let mut progress_samples = Vec::new();
    let mut diag_at = Instant::now();
    while Instant::now() < deadline {
        backend.poll_events();
        if backend.state() == QueueState::Playing {
            saw_playing = true;
            if let Some(p) = backend.position() {
                if p > pos {
                    pos = p;
                    progress_samples.push(p);
                }
            }
        }
        if progress_samples.len() >= 3 {
            break;
        }
        if diag_at.elapsed() >= Duration::from_secs(3) {
            diag_at = Instant::now();
            let snap = handles.shared.lock().unwrap().clone();
            eprintln!(
                "[diag] state={:?} pos={:?} dur={:?} updated={:?} timeouts={} relay_served={} fixture_port={}",
                snap.state,
                snap.position_secs,
                snap.duration_secs,
                snap.updated_at.is_some(),
                handles.timeouts.load(std::sync::atomic::Ordering::Relaxed),
                relay.served(),
                handles.fixture_port.load(std::sync::atomic::Ordering::Relaxed)
            );
        }
        std::thread::sleep(Duration::from_millis(120));
    }
    assert!(saw_playing, "fixture page must reach Playing state");
    assert!(pos > 0.0, "fixture position must advance, got {pos}");
    println!(
        "BRIDGE_FIXTURE playing=true pos={pos:.1}s samples={progress_samples:?} cmd_timeouts={}",
        handles.timeouts.load(std::sync::atomic::Ordering::Relaxed)
    );

    // Pause flow.
    backend.pause().unwrap();
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        backend.poll_events();
        if backend.state() == QueueState::Paused {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(
        backend.state(),
        QueueState::Paused,
        "pause must reach Paused"
    );

    // Self-evidence: page-initiated fetch went through the relay.
    let served = relay.served();
    println!("RELAY_SERVED={served}");
    assert!(
        served > 0,
        "relay must show accepted connections (bridge page traffic proxied)"
    );

    relay.stop();
    let _ = handles.child.lock().unwrap().kill();
}
