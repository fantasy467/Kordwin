//! Pure CLI classification for the `kordwin-sidecar` binary.
//!
//! The same executable hosts two completely different process modes:
//! - the long-lived stdio JSON-RPC sidecar (default);
//! - the hidden playback bridge child spawned by `kordwin-engine` with
//!   `--bridge-window --bridge-url ... --bridge-relay ...`.
//!
//! Keeping classification pure and unit-tested prevents the bridge child from
//! accidentally falling through into `sidecar::run` (which would try to take
//! `kordwin-cmp.lock` and exit 1 while the parent already holds it).

use kordwin_engine::bridge_process::BridgeArgs;
use std::net::SocketAddr;
use std::path::PathBuf;

pub const BRIDGE_RELAY_REQUIRED: &str = "--bridge-window needs --bridge-relay host:port";
pub const BAD_RELAY_ADDRESS: &str = "bad --bridge-relay address (expected host:port)";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeInvocation {
    pub url: Option<String>,
    pub fixture: bool,
    pub relay_addr: SocketAddr,
    pub visible: bool,
    pub profile: Option<PathBuf>,
}

impl BridgeInvocation {
    pub fn into_bridge_args(self) -> BridgeArgs {
        BridgeArgs {
            url: self.url,
            fixture: self.fixture,
            relay_addr: self.relay_addr,
            visible: self.visible,
            profile: self.profile,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Invocation {
    Sidecar { data_dir: Option<PathBuf> },
    Bridge(BridgeInvocation),
    Help,
    Invalid(String),
}

fn needs_value(flag: &str) -> Invocation {
    Invocation::Invalid(format!("{flag} needs a value"))
}

/// Classify raw argv (without argv[0]). Unknown flags are ignored for
/// compatibility with the old entrypoints; only flags owned by this binary
/// are interpreted.
pub fn classify_args(args: &[String]) -> Invocation {
    let mut data_dir: Option<PathBuf> = None;
    let mut bridge_url: Option<String> = None;
    let mut bridge_relay: Option<String> = None;
    let mut bridge_profile: Option<PathBuf> = None;
    let mut bridge_visible = false;
    #[cfg(feature = "dev-fixtures")]
    let mut bridge_fixture = false;

    let mut i = 0;
    while i < args.len() {
        let raw = &args[i];
        let (key, inline) = match raw.split_once('=') {
            Some((k, v)) => (k, Some(v.to_string())),
            None => (raw.as_str(), None),
        };
        match key {
            "--data-dir" => {
                // Preserve the sidecar's historical tolerant behavior: a bare
                // --data-dir without a path simply keeps the default data dir.
                if let Some(v) = inline {
                    if !v.is_empty() {
                        data_dir = Some(PathBuf::from(v));
                    }
                } else if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                    i += 1;
                    data_dir = Some(PathBuf::from(&args[i]));
                }
            }
            "--bridge-window" => {
                // Recognized flag; window visibility is controlled by
                // --bridge-visible / platform defaults inside bridge_process.
                if inline.is_some() {
                    return Invocation::Invalid(
                        "--bridge-window does not take a value".to_string(),
                    );
                }
            }
            "--bridge-url" => {
                let value = match inline {
                    Some(v) if !v.is_empty() => v,
                    Some(_) => return needs_value("--bridge-url"),
                    None => {
                        if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                            i += 1;
                            args[i].clone()
                        } else {
                            return needs_value("--bridge-url");
                        }
                    }
                };
                bridge_url = Some(value);
            }
            "--bridge-relay" => {
                let value = match inline {
                    Some(v) if !v.is_empty() => v,
                    Some(_) => return needs_value("--bridge-relay"),
                    None => {
                        if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                            i += 1;
                            args[i].clone()
                        } else {
                            return Invocation::Invalid(BRIDGE_RELAY_REQUIRED.to_string());
                        }
                    }
                };
                bridge_relay = Some(value);
            }
            "--bridge-profile" => {
                let value = match inline {
                    Some(v) if !v.is_empty() => v,
                    Some(_) => return needs_value("--bridge-profile"),
                    None => {
                        if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                            i += 1;
                            args[i].clone()
                        } else {
                            return needs_value("--bridge-profile");
                        }
                    }
                };
                bridge_profile = Some(PathBuf::from(value));
            }
            "--bridge-visible" => {
                if inline.is_some() {
                    return Invocation::Invalid(
                        "--bridge-visible does not take a value".to_string(),
                    );
                }
                bridge_visible = true;
            }
            #[cfg(feature = "dev-fixtures")]
            "--bridge-fixture" => {
                bridge_fixture = true;
            }
            "--help" | "-h" => return Invocation::Help,
            _ => {}
        }
        i += 1;
    }

    #[cfg(not(feature = "dev-fixtures"))]
    let bridge_fixture = false;

    // Mirrors the legacy egui entrypoint: bridge mode is selected by
    // --bridge-url (or the dev-only fixture flag), never by sidecar flags.
    if bridge_url.is_some() || bridge_fixture {
        let Some(relay_raw) = bridge_relay else {
            return Invocation::Invalid(BRIDGE_RELAY_REQUIRED.to_string());
        };
        let relay_addr = match relay_raw.parse::<SocketAddr>() {
            Ok(addr) => addr,
            Err(_) => return Invocation::Invalid(BAD_RELAY_ADDRESS.to_string()),
        };
        return Invocation::Bridge(BridgeInvocation {
            url: bridge_url,
            fixture: bridge_fixture,
            relay_addr,
            visible: bridge_visible,
            profile: bridge_profile,
        });
    }
    Invocation::Sidecar { data_dir }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn bridge_args_classify_with_all_fields_preserved() {
        let inv = classify_args(&argv(&[
            "--bridge-window",
            "--bridge-url",
            "https://music.youtube.com/watch?v=x",
            "--bridge-relay",
            "127.0.0.1:1080",
            "--bridge-profile",
            r"C:\tmp\webview2",
            "--bridge-visible",
        ]));
        let Invocation::Bridge(b) = inv else {
            panic!("expected bridge invocation, got {inv:?}");
        };
        assert_eq!(
            b.url.as_deref(),
            Some("https://music.youtube.com/watch?v=x")
        );
        assert!(!b.fixture);
        assert_eq!(
            b.relay_addr,
            "127.0.0.1:1080".parse::<SocketAddr>().unwrap()
        );
        assert_eq!(b.profile, Some(PathBuf::from(r"C:\tmp\webview2")));
        assert!(b.visible);
        let args = b.into_bridge_args();
        assert_eq!(args.relay_addr.port(), 1080);
        assert_eq!(args.profile, Some(PathBuf::from(r"C:\tmp\webview2")));
        assert!(args.visible);
    }

    #[test]
    fn bridge_url_without_relay_returns_clear_error() {
        let inv = classify_args(&argv(&[
            "--bridge-window",
            "--bridge-url",
            "https://music.youtube.com/watch?v=x",
        ]));
        let Invocation::Invalid(msg) = inv else {
            panic!("expected invalid invocation, got {inv:?}");
        };
        assert_eq!(msg, BRIDGE_RELAY_REQUIRED);
        assert!(msg.contains("--bridge-relay"));
    }

    #[test]
    fn invalid_bridge_relay_returns_clear_error() {
        let inv = classify_args(&argv(&[
            "--bridge-window",
            "--bridge-url",
            "https://music.youtube.com/watch?v=x",
            "--bridge-relay",
            "not-an-address",
        ]));
        let Invocation::Invalid(msg) = inv else {
            panic!("expected invalid invocation, got {inv:?}");
        };
        assert_eq!(msg, BAD_RELAY_ADDRESS);
    }

    #[test]
    fn sidecar_args_and_empty_args_are_not_bridge() {
        let Invocation::Sidecar { data_dir } = classify_args(&argv(&["--data-dir", "/tmp/kx"]))
        else {
            panic!("expected sidecar with data-dir");
        };
        assert_eq!(data_dir, Some(PathBuf::from("/tmp/kx")));

        let Invocation::Sidecar { data_dir } = classify_args(&argv(&[])) else {
            panic!("expected default sidecar for empty args");
        };
        assert_eq!(data_dir, None);

        let Invocation::Sidecar { data_dir } =
            classify_args(&argv(&["--data-dir=/tmp/eq", "--unknown"]))
        else {
            panic!("expected sidecar with inline data-dir");
        };
        assert_eq!(data_dir, Some(PathBuf::from("/tmp/eq")));
    }

    #[test]
    fn bridge_and_sidecar_modes_are_mutually_exclusive() {
        let Invocation::Bridge(b) = classify_args(&argv(&[
            "--data-dir",
            "/tmp/kx",
            "--bridge-window",
            "--bridge-url",
            "https://music.youtube.com/watch?v=x",
            "--bridge-relay",
            "127.0.0.1:1080",
        ])) else {
            panic!("bridge args must not classify as sidecar");
        };
        assert!(b.profile.is_none());
        assert!(!b.visible);

        let Invocation::Sidecar { data_dir } = classify_args(&argv(&[
            "--bridge-relay",
            "127.0.0.1:1080",
            "--data-dir",
            "/tmp/kx",
        ])) else {
            panic!("relay without --bridge-url must not classify as bridge");
        };
        assert_eq!(data_dir, Some(PathBuf::from("/tmp/kx")));
    }

    #[test]
    fn help_flag_is_recognized() {
        assert_eq!(classify_args(&argv(&["--help"])), Invocation::Help);
        assert_eq!(classify_args(&argv(&["-h"])), Invocation::Help);
    }
}
