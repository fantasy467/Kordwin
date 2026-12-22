//! P8-R1: sidecar stdio protocol purity + basic routing over a real child process.
//! Every stdout line must be a valid JSON-RPC 2.0 frame (no log/print noise).

use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!(
        "kordwin-sidecar-it-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn sidecar_stdout_is_pure_jsonrpc_ndjson() {
    let dir = temp_dir("stdout");
    let exe = env!("CARGO_BIN_EXE_kordwin-sidecar");
    let mut child = Command::new(exe)
        .arg("--data-dir")
        .arg(&dir)
        .env("KORDWIN_DATA_DIR", &dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn kordwin-sidecar");
    {
        let stdin = child.stdin.as_mut().unwrap();
        for req in [
            json!({"jsonrpc":"2.0","id":1,"method":"app.hello","params":{}}),
            json!({"jsonrpc":"2.0","id":2,"method":"auth.status"}),
            json!({"jsonrpc":"2.0","id":3,"method":"playback.get_state"}),
            json!({"jsonrpc":"2.0","id":4,"method":"nope"}),
            json!({"jsonrpc":"2.0","id":5,"method":"app.shutdown"}),
        ] {
            writeln!(stdin, "{}", serde_json::to_string(&req).unwrap()).unwrap();
        }
        stdin.flush().unwrap();
    }
    drop(child.stdin.take());
    let out = child.wait_with_output().expect("wait sidecar");
    assert!(
        out.status.success(),
        "sidecar exit={:?} stderr={}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).expect("stdout utf-8");
    let lines: Vec<&str> = text.lines().collect();
    assert!(!lines.is_empty(), "expected protocol output");
    let mut responses = 0usize;
    for line in &lines {
        assert!(
            line.starts_with('{') && line.ends_with('}'),
            "non-JSON stdout line: {line:?}"
        );
        let v: Value = serde_json::from_str(line).unwrap_or_else(|_| panic!("bad json: {line:?}"));
        assert_eq!(v["jsonrpc"], "2.0", "not JSON-RPC 2.0: {line}");
        if v.get("id").is_some() {
            responses += 1;
        }
    }
    assert_eq!(responses, 5, "expected 5 responses, lines={lines:?}");
    let hello = lines
        .iter()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|v| v["id"] == 1)
        .unwrap();
    assert_eq!(hello["result"]["protocol_version"], "1.0");
    assert_eq!(hello["result"]["stage"], kordwin_app::APP_STAGE);
    let auth = lines
        .iter()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|v| v["id"] == 2)
        .unwrap();
    assert_eq!(auth["result"]["state"], "anonymous");
    let nope = lines
        .iter()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|v| v["id"] == 4)
        .unwrap();
    assert_eq!(nope["error"]["code"], -32601);
    let _ = std::fs::remove_dir_all(&dir);
    println!(
        "SIDECAR_STDOUT_PURITY lines={} responses=5 all_jsonrpc_2=true PASS",
        lines.len()
    );
}
