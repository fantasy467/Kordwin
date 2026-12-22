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
    spawn_bridge_process, webview_profile_dir, BridgeConfig, BridgeHandles,
};
use kordwin_engine::bridge_protocol::BridgeBackend;
use kordwin_engine::queue::{PlayerEvent, QueueState, TrackRef};
use kordwin_proxy::EgressManager;
use std::path::PathBuf;
use std::sync::Arc;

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
}

impl RealBridgeBackend {
    pub fn new(manager: Arc<EgressManager>, data_dir: &std::path::Path) -> Self {
        Self {
            manager,
            profile_dir: webview_profile_dir(data_dir),
            inner: None,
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

    /// Stop the hidden bridge process (called before opening the login window,
    /// on proxy hot-switch and on drop/app shutdown). The shared WebView
    /// profile is released so the login window can open it cleanly.
    pub fn reset(&mut self) {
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
        match self.inner.as_mut() {
            Some(l) => l.backend.poll_events(),
            None => Vec::new(),
        }
    }

    fn shutdown(&mut self) {
        self.reset();
    }

    fn reset_session(&mut self) {
        // Explicit retry: kill the hidden bridge and respawn with fresh
        // health/pending state (keeps the shared WebView2 profile).
        self.reset();
    }
}
