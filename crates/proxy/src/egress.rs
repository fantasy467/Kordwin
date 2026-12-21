use crate::config::{match_rule, RuleAction, DEFAULT_CRED_TARGET};
use crate::relay::{Relay, UpstreamProxy};
use crate::system_proxy::SystemProxySnapshot;
use anyhow::{anyhow, Context, Result};
use kordwin_core::cred::CredStore;
use kordwin_core::redact::redact_url_userinfo;
use kordwin_core::state::{NetworkState, NetworkStatus, StatusReason};
use log::{info, warn};
use reqwest::{Client, Proxy, Response};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

/// Single egress controller: every outbound HTTP(S) request goes through `Egress::get`
/// or `Egress::client_for(host)`; no other crate builds a bare reqwest client for traffic.
#[derive(Clone)]
pub struct Egress {
    config: crate::config::ProxyConfig,
    system: SystemProxySnapshot,
    generation: u64,
    direct: Client,
    proxy: Option<Client>,
}

impl Egress {
    pub fn build(
        config: crate::config::ProxyConfig,
        creds: &dyn CredStore,
        system: SystemProxySnapshot,
        generation: u64,
    ) -> Result<Self> {
        config.validate().map_err(|e| anyhow!(e.to_string()))?;
        let timeout = Duration::from_millis(config.timeout_ms);
        let direct = Client::builder()
            .no_proxy()
            .timeout(timeout)
            .connect_timeout(timeout.min(Duration::from_secs(8)))
            .build()
            .context("build direct client")?;

        let proxy_url: Option<String> = match config.mode {
            crate::config::ProxyMode::Direct => None,
            crate::config::ProxyMode::System => system
                .proxy_for("music.youtube.com", true)
                .map(|s| s.to_string()),
            crate::config::ProxyMode::Manual => config.url.clone(),
        };

        let proxy = if let Some(raw_url) = proxy_url {
            let safe_for_log = redact_url_userinfo(&raw_url);
            let proxy = build_proxy(&raw_url, &config, creds)
                .with_context(|| format!("build proxy client for {}", safe_for_log))?;
            let builder = Client::builder()
                .no_proxy()
                .timeout(timeout)
                .connect_timeout(timeout.min(Duration::from_secs(8)))
                .proxy(proxy);
            let client = builder.build().context("build proxy http client")?;
            info!(
                "egress built: generation={} mode={:?} proxy={}",
                generation, config.mode, safe_for_log
            );
            Some(client)
        } else {
            info!(
                "egress built: generation={} mode={:?} (direct)",
                generation, config.mode
            );
            None
        };

        Ok(Self {
            config,
            system,
            generation,
            direct,
            proxy,
        })
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn config(&self) -> &crate::config::ProxyConfig {
        &self.config
    }

    /// True when traffic for `host` should bypass the proxy (direct mode, direct rule,
    /// or system NO_PROXY). Default for manual mode is proxy.
    pub fn host_is_direct(&self, host: &str) -> bool {
        match self.config.mode {
            crate::config::ProxyMode::Direct => true,
            crate::config::ProxyMode::System => self.system.proxy_for(host, true).is_none(),
            crate::config::ProxyMode::Manual => {
                matches!(
                    match_rule(host, &self.config.rules),
                    Some(RuleAction::Direct)
                )
            }
        }
    }

    /// True when traffic for `host` will actually traverse the configured proxy.
    pub fn uses_proxy(&self, host: &str) -> bool {
        !self.host_is_direct(host) && self.proxy.is_some()
    }

    /// Only entry point for choosing a transport client for a host.
    pub fn client_for(&self, host: &str) -> &Client {
        if self.host_is_direct(host) || self.proxy.is_none() {
            &self.direct
        } else {
            self.proxy.as_ref().unwrap_or(&self.direct)
        }
    }

    /// Single outbound request entry point. Applies host rules; retries direct only when
    /// `allow_direct_fallback` is explicitly enabled (default false: never silent direct).
    pub async fn get(&self, url: &str) -> Result<Response> {
        let parsed = url::Url::parse(url)
            .with_context(|| format!("invalid url {}", redact_url_userinfo(url)))?;
        let host = parsed.host_str().unwrap_or("").to_string();
        let is_direct = self.host_is_direct(&host) || self.proxy.is_none();
        let client = if is_direct {
            &self.direct
        } else {
            self.proxy.as_ref().unwrap()
        };
        let resp = client.get(parsed.clone()).send().await;
        match resp {
            Ok(r) => Ok(r),
            Err(e) => {
                if !is_direct && self.config.allow_direct_fallback {
                    warn!(
                        "proxy request failed for {} ({}); allow_direct_fallback=true, retrying direct",
                        host,
                        redact_url_userinfo(&format!("{}", e))
                    );
                    self.direct.get(parsed).send().await.map_err(Into::into)
                } else {
                    Err(anyhow!("egress request failed for {host}: {e}"))
                }
            }
        }
    }
}

fn build_proxy(
    raw_url: &str,
    config: &crate::config::ProxyConfig,
    creds: &dyn CredStore,
) -> Result<Proxy> {
    let mut parsed = url::Url::parse(raw_url).map_err(|_| anyhow!("invalid proxy url"))?;
    let mut user = parsed.username().to_string();
    let mut pass = parsed.password().map(|s| s.to_string()).unwrap_or_default();
    let _ = parsed.set_username("");
    let _ = parsed.set_password(None);

    // Credentials referenced by config.auth live only in CredStore.
    if let Some(auth) = &config.auth {
        if auth.kind == "credstore" {
            let target = if auth.target.is_empty() {
                DEFAULT_CRED_TARGET
            } else {
                &auth.target
            };
            if let Some(secret) = creds.get(target)? {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&secret) {
                    if let Some(u) = v.get("username").and_then(|x| x.as_str()) {
                        user = u.to_string();
                    }
                    if let Some(p) = v.get("password").and_then(|x| x.as_str()) {
                        pass = p.to_string();
                    }
                }
            }
        }
    }

    let base = parsed.to_string();
    let mut proxy = Proxy::all(&base).map_err(|e| {
        anyhow!(
            "proxy url rejected: {}",
            redact_url_userinfo(&e.to_string())
        )
    })?;
    if !user.is_empty() || !pass.is_empty() {
        proxy = proxy.basic_auth(&user, &pass);
    }
    Ok(proxy)
}

impl Egress {
    /// POST JSON through the single egress controller (ytm-api uses this for InnerTube).
    pub async fn post_json(
        &self,
        url: &str,
        body: &serde_json::Value,
        headers: &[(&str, &str)],
    ) -> anyhow::Result<(u16, String)> {
        let parsed = url::Url::parse(url)
            .with_context(|| format!("invalid url {}", redact_url_userinfo(url)))?;
        let host = parsed.host_str().unwrap_or("").to_string();
        let is_direct = self.host_is_direct(&host) || self.proxy.is_none();
        let client = if is_direct {
            &self.direct
        } else {
            self.proxy.as_ref().unwrap()
        };
        let mut req = client
            .post(parsed.clone())
            .header("Content-Type", "application/json");
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let req = req.json(body);
        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                if !is_direct && self.config.allow_direct_fallback {
                    let mut req = self
                        .direct
                        .post(parsed.clone())
                        .header("Content-Type", "application/json");
                    for (k, v) in headers {
                        req = req.header(*k, *v);
                    }
                    return match req.json(body).send().await {
                        Ok(r) => {
                            let status = r.status().as_u16();
                            let text = r.text().await.unwrap_or_default();
                            Ok((status, text))
                        }
                        Err(e) => Err(anyhow!("egress post failed for {host}: {e}")),
                    };
                }
                return Err(anyhow!("egress post failed for {host}: {e}"));
            }
        };
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        Ok((status, text))
    }

    /// GET a text body through the single egress controller (bootstrap HTML, diagnostics).
    pub async fn get_text(&self, url: &str) -> anyhow::Result<(u16, String)> {
        let resp = self.get(url).await?;
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        Ok((status, text))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExitIpOutcome {
    pub ip: String,
    pub changed: bool,
    pub cache_generation: u64,
}

/// Owns the current `Egress`, applies hot switches and tracks egress-IP consistency.
pub struct EgressManager {
    inner: RwLock<Arc<Egress>>,
    generation: AtomicU64,
    cache_generation: AtomicU64,
    last_exit_ip: Mutex<Option<String>>,
    state: Mutex<NetworkState>,
    system: SystemProxySnapshot,
    relay: Mutex<Option<Relay>>,
}

impl EgressManager {
    pub fn new(initial: Egress, system: SystemProxySnapshot) -> Self {
        let gen = initial.generation();
        Self {
            inner: RwLock::new(Arc::new(initial)),
            generation: AtomicU64::new(gen),
            cache_generation: AtomicU64::new(0),
            last_exit_ip: Mutex::new(None),
            state: Mutex::new(NetworkState::default()),
            system,
            relay: Mutex::new(None),
        }
    }

    /// Build the new Egress first, then swap atomically. Returns the new generation.
    pub fn apply(&self, config: crate::config::ProxyConfig, creds: &dyn CredStore) -> Result<u64> {
        let next_gen = self.generation.load(Ordering::SeqCst) + 1;
        let egress = Egress::build(config.clone(), creds, self.system.clone(), next_gen)?;
        // Start the new loopback relay (if a proxy is configured) BEFORE swapping so a
        // failed bind leaves the previous state intact.
        let new_relay = match UpstreamProxy::resolve(&config, creds, &self.system)? {
            Some(up) => match tokio::runtime::Handle::try_current() {
                Ok(handle) => {
                    let relay = Relay::start(up, &handle)?;
                    info!("relay listening on {}", relay.local_addr());
                    Some(relay)
                }
                Err(_) => {
                    warn!("no tokio runtime context; relay not started for this apply");
                    None
                }
            },
            None => None,
        };
        *self.inner.write().unwrap() = Arc::new(egress);
        self.generation.store(next_gen, Ordering::SeqCst);
        // Swap relay: dropping the old Relay closes its listener; in-flight connections
        // are owned by their own tasks and finish independently.
        *self.relay.lock().unwrap() = new_relay;
        // Resolution cache is invalidated implicitly by the new egress generation.
        self.cache_generation.fetch_add(1, Ordering::SeqCst);
        self.set_state(NetworkState::probing());
        info!("egress hot-switched generation={next_gen}");
        Ok(next_gen)
    }

    pub fn snapshot(&self) -> Arc<Egress> {
        self.inner.read().unwrap().clone()
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    pub fn cache_generation(&self) -> u64 {
        self.cache_generation.load(Ordering::SeqCst)
    }

    pub fn state(&self) -> NetworkState {
        self.state.lock().unwrap().clone()
    }

    pub fn set_state(&self, s: NetworkState) {
        *self.state.lock().unwrap() = s;
    }

    /// Loopback SOCKS5 relay address for the current egress, when one is running.
    pub fn relay_addr(&self) -> Option<SocketAddr> {
        self.relay.lock().unwrap().as_ref().map(|r| r.local_addr())
    }

    /// Run the P1-F diagnostic probes on a background-safe async path, transitioning
    /// Local / Probing / Online / Degraded around the run.
    pub async fn run_diagnostics_with(
        &self,
        targets: &[crate::diagnose::ProbeTarget],
        timeout_ms: u64,
    ) -> crate::diagnose::DiagnosisReport {
        self.set_state(NetworkState::probing());
        let egress = self.snapshot();
        let report = crate::diagnose::diagnose(&egress, timeout_ms, targets).await;
        let prev_ip = self.state().egress_ip;
        self.set_state(report.to_network_state(prev_ip));
        report
    }

    pub async fn run_diagnostics(&self, timeout_ms: u64) -> crate::diagnose::DiagnosisReport {
        self.run_diagnostics_with(&crate::diagnose::default_probe_targets(), timeout_ms)
            .await
    }

    /// Probe the configured egress-IP URL through the current Egress. When the IP changes,
    /// bump the cache generation and set status Probing (P3 uses this to clear stream caches).
    pub async fn check_exit_ip(&self, ip_url: &str) -> Result<ExitIpOutcome> {
        let egress = self.snapshot();
        let resp = egress.get(ip_url).await?;
        let text = resp.text().await.unwrap_or_default();
        let ip = text.trim().lines().next().unwrap_or("").trim().to_string();
        if ip.is_empty() {
            return Err(anyhow!("exit ip probe returned empty body"));
        }
        let mut last = self.last_exit_ip.lock().unwrap();
        let changed = match last.as_deref() {
            Some(prev) => prev != ip,
            None => false,
        };
        *last = Some(ip.clone());
        drop(last);
        if changed {
            let cg = self.cache_generation.fetch_add(1, Ordering::SeqCst) + 1;
            *self.state.lock().unwrap() = NetworkState {
                status: NetworkStatus::Probing,
                reason: StatusReason::EgressChanged,
                egress_ip: Some(ip.clone()),
            };
            Ok(ExitIpOutcome {
                ip,
                changed: true,
                cache_generation: cg,
            })
        } else {
            let mut st = self.state.lock().unwrap();
            st.egress_ip = Some(ip.clone());
            Ok(ExitIpOutcome {
                ip,
                changed: false,
                cache_generation: self.cache_generation(),
            })
        }
    }
}
