//! Production playback backend: real hidden WebView2 playback bridge.
//!
//! Spawns the existing `kordwin --bridge-window` child protocol
//! (`crates/engine/src/bridge_process.rs`) lazily on the first command, loading
//! `https://music.youtube.com/` through the local SOCKS5 relay and the shared
//! persistent WebView profile (`<data_dir>/webview2`, on Windows
//! `%LOCALAPPDATA%\Kordwin\webview2`).
//!
//! There is NO mock/fixture fallback here: if the local relay is not running
//! or the hidden bridge cannot start, commands fail with a user-facing error
//! (rendered by the Now Playing error state with what happened + next step).

use kordwin_engine::backend::{BackendError, BackendKind, PlayerBackend};
use kordwin_engine::bridge_process::{
    append_bridge_log, spawn_bridge_process, webview_profile_dir, BridgeConfig, BridgeHandles,
};
use kordwin_engine::bridge_protocol::{nav_watchdog_action, BridgeBackend, NavWatchdogAction};
use kordwin_engine::queue::{PlayerEvent, QueueState, TrackRef};
use kordwin_proxy::EgressManager;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

struct LiveBridge {
    backend: BridgeBackend,
    child: std::process::Child,
}

/// Lazy real bridge backend. Holds the EgressManager so relay hot-switches and
/// login-window launches can drop the child and respawn with the current relay.
pub struct RealBridgeBackend {
    manager: Arc<EgressManager>,
    profile_dir: PathBuf,
    inner: Option<LiveBridge>,
    /// Last volume pushed by the controller; replayed after a watchdog restart.
    last_volume: f32,
    /// Automatic navigation restarts since the last Playing/Progress event.
    restart_attempts: u8,
}

impl RealBridgeBackend {
    pub fn new(manager: Arc<EgressManager>, data_dir: &std::path::Path) -> Self {
        Self {
            manager,
            profile_dir: webview_profile_dir(data_dir),
            inner: None,
            last_volume: 1.0,
            restart_attempts: 0,
        }
    }

    fn ensure(&mut self) -> Result<&mut LiveBridge, BackendError> {
        if let Some(live) = self.inner.as_mut() {
            if let Ok(Some(status)) = live.child.try_wait() {
                log::warn!(
                    "bridge child exited pid={} status={status}",
                    live.child.id()
                );
                self.inner = None;
            }
        }
        if self.inner.is_none() {
            let Some(relay_addr) = self.manager.relay_addr() else {
                return Err(BackendError(
                    "播放通道未就绪：本地中继未就绪（未启动）。请先在「设置 · 网络与代理」配置并保存代理，然后重试。".into(),
                ));
            };
            let cfg = BridgeConfig {
                url: Some("https://music.youtube.com/".to_string()),
                fixture: false,
                relay_addr,
                visible: false,
                profile_dir: Some(self.profile_dir.clone()),
            };
            log::info!("bridge spawn requested profile_configured=true relay_configured=true fixture=false");
            let handles = spawn_bridge_process(&cfg).map_err(|e| {
                log::warn!("bridge spawn failed: {e}");
                BackendError(format!(
                    "无法启动隐藏播放桥：{e}。请确认已安装 WebView2 运行时，并在「设置 · 网络与代理」保存有效代理后重试。"
                ))
            })?;
            let BridgeHandles {
                cmd_tx,
                shared,
                timeouts,
                fixture_port: _,
                child,
            } = handles;
            let child = match child.into_inner() {
                Ok(c) => c,
                Err(p) => p.into_inner(),
            };
            let backend = BridgeBackend::from_handles(cmd_tx, shared, timeouts);
            log::info!("bridge spawn ok pid={} profile_configured=true", child.id());
            self.inner = Some(LiveBridge { backend, child });
        }
        Ok(self.inner.as_mut().expect("inner just set"))
    }

    fn kill_child(&mut self) {
        if let Some(mut live) = self.inner.take() {
            let pid = live.child.id();
            let kill_res = live.child.kill();
            let wait_res = live.child.wait();
            log::info!(
                "bridge exit pid={pid} kill_ok={} status={:?}",
                kill_res.is_ok(),
                wait_res.ok().map(|s| s.to_string())
            );
        }
    }

    /// Stop the hidden bridge process (called before opening the login window,
    /// on proxy hot-switch and on drop/app shutdown). The shared WebView
    /// profile is released so the login window can open it cleanly.
    pub fn reset(&mut self) {
        self.kill_child();
        self.restart_attempts = 0;
    }
}

/// Advance the automatic navigation-restart counter for one watchdog tick.
/// Returns `(action, retries_before_or_attempt)`; `GiveUp` resets the counter
/// so a later user retry starts a fresh two-restart budget.
fn watchdog_action_for(elapsed: Duration, attempts: &mut u8) -> (NavWatchdogAction, u8) {
    let before = *attempts;
    match nav_watchdog_action(elapsed, before) {
        NavWatchdogAction::Wait => (NavWatchdogAction::Wait, before),
        NavWatchdogAction::Restart => {
            *attempts = before.saturating_add(1);
            (NavWatchdogAction::Restart, *attempts)
        }
        NavWatchdogAction::GiveUp => {
            *attempts = 0;
            (NavWatchdogAction::GiveUp, before)
        }
    }
}

impl Drop for RealBridgeBackend {
    fn drop(&mut self) {
        self.reset();
    }
}

impl PlayerBackend for RealBridgeBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::Bridge
    }

    fn load(&mut self, track: &TrackRef) -> Result<(), BackendError> {
        self.ensure()?.backend.load(track)
    }

    fn play(&mut self) -> Result<(), BackendError> {
        self.ensure()?.backend.play()
    }

    fn pause(&mut self) -> Result<(), BackendError> {
        self.ensure()?.backend.pause()
    }

    fn seek(&mut self, secs: f64) -> Result<(), BackendError> {
        self.ensure()?.backend.seek(secs)
    }

    fn set_volume(&mut self, volume: f32) -> Result<(), BackendError> {
        self.last_volume = volume.clamp(0.0, 1.0);
        self.ensure()?.backend.set_volume(volume)
    }

    fn set_muted(&mut self, muted: bool) -> Result<(), BackendError> {
        self.ensure()?.backend.set_muted(muted)
    }

    fn position(&self) -> Option<f64> {
        self.inner.as_ref().and_then(|l| l.backend.position())
    }

    fn state(&self) -> QueueState {
        self.inner
            .as_ref()
            .map(|l| l.backend.state())
            .unwrap_or(QueueState::Idle)
    }

    fn stop(&mut self) -> Result<(), BackendError> {
        match self.inner.as_mut() {
            Some(l) => l.backend.stop(),
            None => Ok(()),
        }
    }

    fn poll_events(&mut self) -> Vec<PlayerEvent> {
        let mut events = match self.inner.as_mut() {
            Some(l) => l.backend.poll_events(),
            None => Vec::new(),
        };
        let (expired, vid, elapsed) = match self.inner.as_ref() {
            Some(l) => (
                l.backend.nav_watchdog_expired(),
                l.backend.active_load_video().unwrap_or_default(),
                l.backend.active_load_elapsed().unwrap_or(Duration::ZERO),
            ),
            None => (false, String::new(), Duration::ZERO),
        };
        if expired {
            let (action, retries_or_attempt) =
                watchdog_action_for(elapsed, &mut self.restart_attempts);
            match action {
                NavWatchdogAction::Wait => {}
                NavWatchdogAction::Restart => {
                    let attempt = retries_or_attempt;
                    let line = format!(
                        "nav watchdog fired action=restart_bridge video_id={vid} attempt={attempt} elapsed_ms={}",
                        elapsed.as_millis()
                    );
                    log::warn!("{line}");
                    append_bridge_log(&self.profile_dir, &line);
                    let track = self.inner.as_ref().and_then(|l| l.backend.current_track());
                    self.kill_child();
                    let volume = self.last_volume;
                    match self.ensure() {
                        Ok(live) => {
                            if let Some(track) = track {
                                let _ = live.backend.load(&track);
                                let _ = live.backend.set_volume(volume);
                                let _ = live.backend.play();
                            }
                            let pid = live.child.id();
                            let line2 = format!(
                                "nav watchdog restart ok pid={pid} attempt={attempt} replay=true"
                            );
                            log::info!("{line2}");
                            append_bridge_log(&self.profile_dir, &line2);
                        }
                        Err(e) => {
                            let line2 = format!(
                                "nav watchdog restart failed attempt={attempt} error={}",
                                e.0
                            );
                            log::warn!("{line2}");
                            append_bridge_log(&self.profile_dir, &line2);
                            events.push(PlayerEvent::Error {
                                message: format!(
                                    "播放桥导航失联，重启失败：{}。下一步：检查本地中继/网络后点击重试。",
                                    e.0
                                ),
                            });
                        }
                    }
                }
                NavWatchdogAction::GiveUp => {
                    let line = format!(
                        "nav watchdog fired action=error retries_exhausted={retries_or_attempt} video_id={vid} elapsed_ms={}",
                        elapsed.as_millis()
                    );
                    log::error!("{line}");
                    append_bridge_log(&self.profile_dir, &line);
                    self.kill_child();
                    events.push(PlayerEvent::Error {
                        message: "播放桥连续导航超时（已自动重启 2 次仍无新页面）。下一步：检查本地中继/网络后点击重试。".into(),
                    });
                }
            }
        }
        if events
            .iter()
            .any(|e| matches!(e, PlayerEvent::Playing | PlayerEvent::Progress { .. }))
        {
            self.restart_attempts = 0;
        }
        events
    }

    fn transient_aborts_ignored(&self) -> u64 {
        self.inner
            .as_ref()
            .map(|l| l.backend.transient_aborts_ignored())
            .unwrap_or(0)
    }

    fn shutdown(&mut self) {
        self.reset();
    }

    fn reset_session(&mut self) {
        // Explicit retry: kill the hidden bridge and respawn with fresh
        // health/pending/watchdog state (keeps the shared WebView2 profile).
        self.reset();
    }
}

#[cfg(test)]
mod p7_f1d_watchdog_tests {
    use super::*;
    use kordwin_engine::bridge_protocol::NAV_WATCHDOG;

    #[test]
    fn watchdog_restart_path_two_restarts_then_give_up_and_reset() {
        let mut attempts = 0u8;
        assert_eq!(
            watchdog_action_for(Duration::from_secs(8), &mut attempts),
            (NavWatchdogAction::Wait, 0)
        );
        assert_eq!(
            watchdog_action_for(NAV_WATCHDOG, &mut attempts),
            (NavWatchdogAction::Restart, 1)
        );
        assert_eq!(attempts, 1);
        // A tick below threshold keeps the attempt count.
        assert_eq!(
            watchdog_action_for(Duration::from_secs(8), &mut attempts),
            (NavWatchdogAction::Wait, 1)
        );
        assert_eq!(
            watchdog_action_for(NAV_WATCHDOG, &mut attempts),
            (NavWatchdogAction::Restart, 2)
        );
        assert_eq!(
            watchdog_action_for(NAV_WATCHDOG, &mut attempts),
            (NavWatchdogAction::GiveUp, 2)
        );
        assert_eq!(attempts, 0, "GiveUp resets counter for a later user retry");
        println!(
            "WATCHDOG_RESTART_PATH wait=0 restart=1 restart=2 giveup=retries_exhausted:2 reset=0 PASS"
        );
    }
}
