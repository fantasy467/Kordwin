use crate::config::ProxyConfig;
use crate::egress::Egress;
use kordwin_core::redact::redact_url_userinfo;
use kordwin_core::state::{NetworkState, NetworkStatus, StatusReason};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct ProbeTarget {
    pub name: &'static str,
    pub url: String,
    /// Treat a non-auth 4xx (e.g. 400/403 on an API endpoint without a key) as stage completion.
    pub accept_4xx: bool,
}

impl ProbeTarget {
    pub fn new(name: &'static str, url: impl Into<String>, accept_4xx: bool) -> Self {
        Self {
            name,
            url: url.into(),
            accept_4xx,
        }
    }
}

pub fn default_probe_targets() -> Vec<ProbeTarget> {
    vec![
        ProbeTarget::new("music.youtube.com", "https://music.youtube.com/", false),
        ProbeTarget::new("i.ytimg.com", "https://i.ytimg.com/generate_204", false),
        ProbeTarget::new(
            "API · youtubei",
            "https://music.youtube.com/youtubei/v1/browse?prettyPrint=false",
            true,
        ),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    Timeout,
    AuthFailed,
    TlsError,
    HttpRejected,
    DnsError,
}

impl FailureKind {
    pub fn code(self) -> &'static str {
        match self {
            FailureKind::Timeout => "timeout",
            FailureKind::AuthFailed => "auth_failed",
            FailureKind::TlsError => "tls_error",
            FailureKind::HttpRejected => "http_rejected",
            FailureKind::DnsError => "dns_error",
        }
    }
}

#[derive(Clone, Debug)]
pub struct TargetResult {
    pub name: &'static str,
    pub host: String,
    pub via_proxy: bool,
    pub dns_ms: Option<u128>,
    pub tcp_ms: Option<u128>,
    pub tls_ms: Option<u128>,
    pub http_status: Option<u16>,
    pub total_ms: u128,
    pub ok: bool,
    pub failure: Option<FailureKind>,
    pub detail: String,
    pub reason_zh: String,
    pub suggestion_zh: String,
}

#[derive(Clone, Debug)]
pub struct DiagnosisReport {
    pub targets: Vec<TargetResult>,
    pub timeout_ms: u64,
}

impl DiagnosisReport {
    pub fn all_ok(&self) -> bool {
        !self.targets.is_empty() && self.targets.iter().all(|t| t.ok)
    }

    pub fn none_ok(&self) -> bool {
        self.targets.iter().all(|t| !t.ok)
    }

    /// D23-3④: all probes failing is NOT the neutral "本地" state — it is a
    /// degraded (offline) state so the status capsule stops claiming "本地"
    /// while every probe failed. Partial success is Degraded as well.
    pub fn status(&self) -> NetworkStatus {
        if self.all_ok() {
            NetworkStatus::Online
        } else {
            NetworkStatus::Degraded
        }
    }

    pub fn to_network_state(&self, prev_ip: Option<String>) -> NetworkState {
        if self.all_ok() {
            NetworkState {
                status: NetworkStatus::Online,
                reason: StatusReason::Connected,
                egress_ip: prev_ip,
            }
        } else if self.none_ok() {
            NetworkState::degraded(StatusReason::AllProbesFailed)
        } else {
            NetworkState {
                status: NetworkStatus::Degraded,
                reason: StatusReason::PartialFailure,
                egress_ip: prev_ip,
            }
        }
    }

    /// Plain-text diagnostic snippet for the "复制" button (<= 20 lines, never contains
    /// passwords, subscription URLs or URL userinfo).
    pub fn copy_text(&self, config: &ProxyConfig) -> String {
        let status_zh = match self.status() {
            NetworkStatus::Online => "在线",
            NetworkStatus::Degraded => {
                if self.none_ok() {
                    "离线（全部探测失败）"
                } else {
                    "部分可用（离线）"
                }
            }
            NetworkStatus::Local => "本地（未探测）",
            NetworkStatus::Probing => "探测中",
        };
        let mut lines = Vec::new();
        lines.push(format!(
            "Kordwin 网络诊断 {}",
            kordwin_core::logging::format_utc(now_secs())
        ));
        lines.push(format!("状态: {} ({:?})", status_zh, self.status()));
        lines.push(format!("出口配置: {}", config.redacted_summary()));
        for (i, t) in self.targets.iter().enumerate() {
            let stage = if t.via_proxy {
                "dns/tcp/tls=由代理接管".to_string()
            } else {
                format!(
                    "dns={}ms tcp={}ms tls={}ms",
                    opt(t.dns_ms),
                    opt(t.tcp_ms),
                    opt(t.tls_ms)
                )
            };
            let outcome = if t.ok {
                format!("正常 · HTTP {}", opt_u16(t.http_status))
            } else {
                format!(
                    "失败 · {} · HTTP {}",
                    t.failure.map(|f| f.code()).unwrap_or("unknown"),
                    opt_u16(t.http_status)
                )
            };
            lines.push(format!(
                "{}. {}: {} · {} · total={}ms",
                i + 1,
                t.name,
                outcome,
                stage,
                t.total_ms
            ));
            lines.push(format!(
                "   原因：{} 建议：{}",
                t.reason_zh, t.suggestion_zh
            ));
            if lines.len() >= 19 {
                break;
            }
        }
        lines.truncate(20);
        lines.join("\n")
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn opt(v: Option<u128>) -> String {
    v.map(|x| x.to_string()).unwrap_or_else(|| "-".to_string())
}

fn opt_u16(v: Option<u16>) -> String {
    v.map(|x| x.to_string()).unwrap_or_else(|| "-".to_string())
}

fn zh_text(kind: Option<FailureKind>, status: Option<u16>, detail: &str) -> (String, String) {
    match kind {
        None => ("连接正常。".to_string(), "无。".to_string()),
        Some(FailureKind::Timeout) => (
            format!(
                "连接超时或连接失败{}：目标或代理在限定时间内没有响应。",
                detail_suffix(detail)
            ),
            "检查代理是否在运行、地址与端口是否一致；也可以先切换到「跟随系统」或直连再试。"
                .to_string(),
        ),
        Some(FailureKind::AuthFailed) => (
            format!(
                "代理认证失败（HTTP {}）：用户名或密码不被接受。",
                status.unwrap_or(407)
            ),
            "到「设置·网络与代理」重新填写账号密码并保存；确认代理账户仍然有效。".to_string(),
        ),
        Some(FailureKind::TlsError) => (
            format!(
                "TLS 握手失败{}：证书或加密连接异常。",
                detail_suffix(detail)
            ),
            "检查系统日期时间；若经代理，确认代理支持 HTTPS 隧道（CONNECT）或换用 SOCKS5。"
                .to_string(),
        ),
        Some(FailureKind::HttpRejected) => (
            format!(
                "服务返回 HTTP {}：连接已建立但被拒绝。",
                status.unwrap_or(0)
            ),
            "稍后重试；若只在当前网络出现，尝试切换连接方式或代理节点。".to_string(),
        ),
        Some(FailureKind::DnsError) => (
            format!("域名解析失败{}：无法解析目标主机。", detail_suffix(detail)),
            "检查 DNS 设置，或改用「跟随系统」/手动代理后再试。".to_string(),
        ),
    }
}

fn detail_suffix(detail: &str) -> String {
    if detail.trim().is_empty() {
        String::new()
    } else {
        format!("（{}）", detail.chars().take(60).collect::<String>())
    }
}

fn classify_reqwest_error(e: &reqwest::Error) -> FailureKind {
    if e.is_timeout() {
        return FailureKind::Timeout;
    }
    classify_error_text(&format!("{e:#}"))
}

fn classify_egress_error(e: &anyhow::Error) -> FailureKind {
    if let Some(re) = e.downcast_ref::<reqwest::Error>() {
        return classify_reqwest_error(re);
    }
    let s = format!("{e:#}");
    if s.to_lowercase().contains("timed out") || s.to_lowercase().contains("timeout") {
        return FailureKind::Timeout;
    }
    classify_error_text(&s)
}

fn classify_error_text(s: &str) -> FailureKind {
    let s = s.to_lowercase();
    if s.contains("certificate")
        || s.contains("tls")
        || s.contains("handshake")
        || s.contains("unknownissuer")
    {
        FailureKind::TlsError
    } else if s.contains("dns") || s.contains("lookup") || s.contains("resolve") {
        FailureKind::DnsError
    } else {
        FailureKind::Timeout
    }
}

fn sanitize_err(e: &anyhow::Error) -> String {
    let s = format!("{e:#}");
    let s = redact_url_userinfo(&s).replace('\n', " ");
    s.chars().take(100).collect()
}

/// Run all probe targets in parallel. Each target is bounded by `min(timeout_ms, 8000)`.
pub async fn diagnose(
    egress: &Egress,
    timeout_ms: u64,
    targets: &[ProbeTarget],
) -> DiagnosisReport {
    let mut handles = Vec::new();
    for t in targets {
        let eg = egress.clone();
        let target = t.clone();
        handles.push(tokio::spawn(async move {
            probe_one(&eg, &target, timeout_ms).await
        }));
    }
    let mut results = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(r) = h.await {
            results.push(r);
        }
    }
    DiagnosisReport {
        targets: results,
        timeout_ms,
    }
}

pub async fn probe_one(egress: &Egress, target: &ProbeTarget, timeout_ms: u64) -> TargetResult {
    let budget = Duration::from_millis(timeout_ms.clamp(100, 8000));
    let start = Instant::now();
    let parsed = url::Url::parse(&target.url);
    let host = parsed
        .as_ref()
        .ok()
        .and_then(|u| u.host_str())
        .unwrap_or("(invalid)")
        .to_string();
    let https = parsed
        .as_ref()
        .map(|u| u.scheme() == "https")
        .unwrap_or(true);
    let port = parsed
        .as_ref()
        .ok()
        .and_then(|u| u.port_or_known_default())
        .unwrap_or(if https { 443 } else { 80 });
    let via_proxy = egress.uses_proxy(&host);

    let mut dns_ms = None;
    let mut tcp_ms = None;
    let mut tls_ms = None;
    let mut http_status = None;
    let mut failure = None;
    let mut detail = String::new();

    let probe_fut = async {
        if !via_proxy {
            // Stage 1: DNS
            let t = Instant::now();
            let lookup =
                tokio::time::timeout(budget, tokio::net::lookup_host((host.as_str(), port))).await;
            let addrs: Vec<std::net::SocketAddr> = match lookup {
                Ok(Ok(it)) => it.collect(),
                Ok(Err(e)) => {
                    dns_ms = Some(t.elapsed().as_millis());
                    failure = Some(FailureKind::DnsError);
                    detail = e.to_string();
                    return;
                }
                Err(_) => {
                    dns_ms = Some(t.elapsed().as_millis());
                    failure = Some(FailureKind::Timeout);
                    detail = "DNS 解析超时".into();
                    return;
                }
            };
            dns_ms = Some(t.elapsed().as_millis());
            let Some(addr) = addrs.first().copied() else {
                failure = Some(FailureKind::DnsError);
                detail = "无解析结果".into();
                return;
            };
            // Stage 2: TCP
            let t = Instant::now();
            let remain = budget
                .saturating_sub(start.elapsed())
                .max(Duration::from_millis(50));
            let tcp = tokio::time::timeout(remain, tokio::net::TcpStream::connect(addr)).await;
            let stream = match tcp {
                Ok(Ok(s)) => s,
                Ok(Err(e)) => {
                    tcp_ms = Some(t.elapsed().as_millis());
                    failure = Some(FailureKind::Timeout);
                    detail = format!("TCP 连接失败: {e}");
                    return;
                }
                Err(_) => {
                    tcp_ms = Some(t.elapsed().as_millis());
                    failure = Some(FailureKind::Timeout);
                    detail = "TCP 连接超时".into();
                    return;
                }
            };
            tcp_ms = Some(t.elapsed().as_millis());
            // Stage 3: TLS (https only)
            if https {
                let t = Instant::now();
                let remain = budget
                    .saturating_sub(start.elapsed())
                    .max(Duration::from_millis(50));
                match tls_handshake(host.clone(), stream, remain).await {
                    Ok(()) => tls_ms = Some(t.elapsed().as_millis()),
                    Err((kind, d)) => {
                        tls_ms = Some(t.elapsed().as_millis());
                        failure = Some(kind);
                        detail = d;
                        return;
                    }
                }
            }
        }
        // Stage 4: HTTP through Egress (single egress controller)
        match egress.get(&target.url).await {
            Ok(resp) => {
                let status = resp.status().as_u16();
                http_status = Some(status);
                if status == 401 || status == 407 {
                    failure = Some(FailureKind::AuthFailed);
                } else if status >= 400 {
                    if target.accept_4xx && status != 401 && status != 407 {
                        failure = None; // stage completed; API without key may 4xx
                    } else {
                        failure = Some(FailureKind::HttpRejected);
                    }
                }
            }
            Err(e) => {
                failure = Some(classify_egress_error(&e));
                detail = sanitize_err(&e);
            }
        }
    };

    let timed_out = tokio::time::timeout(budget, probe_fut).await.is_err();
    if timed_out && failure.is_none() {
        failure = Some(FailureKind::Timeout);
        detail = format!("探测超过 {} ms", budget.as_millis());
    }
    let total_ms = start.elapsed().as_millis();
    let ok = failure.is_none();
    let (reason_zh, suggestion_zh) = zh_text(failure, http_status, &detail);
    TargetResult {
        name: target.name,
        host,
        via_proxy,
        dns_ms,
        tcp_ms,
        tls_ms,
        http_status,
        total_ms,
        ok,
        failure,
        detail,
        reason_zh,
        suggestion_zh,
    }
}

#[allow(deprecated)] // rustls 0.23.49 deprecates ring::default_provider in favor of a PQ provider we do not ship
async fn tls_handshake(
    host: String,
    stream: tokio::net::TcpStream,
    timeout: Duration,
) -> Result<(), (FailureKind, String)> {
    let mut roots = rustls::RootCertStore::empty();
    let loaded = rustls_native_certs::load_native_certs();
    for cert in loaded.certs {
        let _ = roots.add(cert);
    }
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let config = match rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
    {
        Ok(b) => b.with_root_certificates(roots).with_no_client_auth(),
        Err(e) => return Err((FailureKind::TlsError, format!("tls config: {e}"))),
    };
    let connector = tokio_rustls::TlsConnector::from(std::sync::Arc::new(config));
    let server_name = match rustls::pki_types::ServerName::try_from(host.clone()) {
        Ok(n) => n,
        Err(e) => return Err((FailureKind::TlsError, format!("bad server name: {e}"))),
    };
    match tokio::time::timeout(timeout, connector.connect(server_name, stream)).await {
        Ok(Ok(_tls)) => Ok(()),
        Ok(Err(e)) => Err((FailureKind::TlsError, e.to_string())),
        Err(_) => Err((FailureKind::Timeout, "TLS 握手超时".into())),
    }
}
