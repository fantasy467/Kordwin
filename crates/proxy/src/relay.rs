//! P1-E local loopback authentication relay.
//!
//! Listens on 127.0.0.1:<ephemeral> with a no-auth SOCKS5 entry and forwards
//! connections to an upstream SOCKS5 (with username/password) or HTTP(S) CONNECT
//! proxy (with Proxy-Authorization: Basic). WebView2 can later use
//! `--proxy-server=socks5://127.0.0.1:<port>` without ever seeing credentials.

use crate::config::{ProxyConfig, ProxyMode, DEFAULT_CRED_TARGET};
use crate::system_proxy::SystemProxySnapshot;
use anyhow::{anyhow, Context, Result};
use base64::Engine;
use kordwin_core::cred::CredStore;
use std::net::SocketAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Handle;
use tokio::sync::oneshot;

#[derive(Clone, Debug)]
pub struct UpstreamProxy {
    pub scheme: String,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
}

impl UpstreamProxy {
    /// Resolve the upstream endpoint from a proxy config, reading secrets from CredStore.
    pub fn resolve(
        config: &ProxyConfig,
        creds: &dyn CredStore,
        system: &SystemProxySnapshot,
    ) -> Result<Option<Self>> {
        let raw = match config.mode {
            ProxyMode::Direct => return Ok(None),
            ProxyMode::Manual => match &config.url {
                Some(u) if !u.trim().is_empty() => u.clone(),
                _ => return Err(anyhow!("manual mode needs a proxy url")),
            },
            ProxyMode::System => match system.proxy_for("music.youtube.com", true) {
                Some(u) => u.to_string(),
                None => return Ok(None),
            },
        };
        let parsed = url::Url::parse(&raw).map_err(|_| anyhow!("invalid proxy url"))?;
        let scheme = parsed.scheme().to_ascii_lowercase();
        if !matches!(scheme.as_str(), "http" | "https" | "socks5" | "socks5h") {
            return Err(anyhow!("unsupported proxy scheme: {scheme}"));
        }
        let host = parsed
            .host_str()
            .filter(|h| !h.is_empty())
            .ok_or_else(|| anyhow!("proxy url missing host"))?
            .to_string();
        let port = parsed.port_or_known_default().unwrap_or(8080);
        let mut username = parsed.username().to_string();
        let mut password = parsed.password().map(|s| s.to_string()).unwrap_or_default();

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
                            username = u.to_string();
                        }
                        if let Some(p) = v.get("password").and_then(|x| x.as_str()) {
                            password = p.to_string();
                        }
                    }
                }
            }
        }
        let has_creds = !username.is_empty() || !password.is_empty();
        Ok(Some(Self {
            scheme,
            host,
            port,
            username: has_creds.then_some(username),
            password: has_creds.then_some(password),
        }))
    }

    pub fn is_socks(&self) -> bool {
        self.scheme.starts_with("socks")
    }
}

/// Running relay handle. Dropping it stops accepting new connections; existing
/// connection tasks finish on their own and never panic.
pub struct Relay {
    addr: SocketAddr,
    stop: Option<oneshot::Sender<()>>,
    /// Total accepted client connections (bridge-traffic self-evidence, P3-B).
    served: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl Relay {
    pub fn start(upstream: UpstreamProxy, handle: &Handle) -> Result<Self> {
        let std_listener = std::net::TcpListener::bind(("127.0.0.1", 0))
            .context("bind relay loopback listener")?;
        std_listener.set_nonblocking(true)?;
        let addr = std_listener.local_addr()?;
        let listener = {
            let _guard = handle.enter();
            TcpListener::from_std(std_listener).context("adopt relay listener")?
        };
        let (tx, mut rx) = oneshot::channel::<()>();
        let upstream_shared = std::sync::Arc::new(upstream);
        let served = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let served_in_loop = served.clone();
        handle.spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut rx => break,
                    res = listener.accept() => {
                        match res {
                            Ok((stream, _peer)) => {
                                served_in_loop
                                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                let up = upstream_shared.clone();
                                tokio::spawn(async move {
                                    if let Err(e) = handle_client(stream, up).await {
                                        log::debug!("relay connection ended: {e}");
                                    }
                                });
                            }
                            Err(_) => break,
                        }
                    }
                }
            }
        });
        Ok(Self {
            addr,
            stop: Some(tx),
            served,
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Number of client connections accepted so far. Used by P3-B to prove the
    /// bridge's page traffic actually went through this relay (no direct egress).
    pub fn served(&self) -> usize {
        self.served.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn stop(mut self) {
        if let Some(tx) = self.stop.take() {
            let _ = tx.send(());
        }
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        if let Some(tx) = self.stop.take() {
            let _ = tx.send(());
        }
    }
}

async fn handle_client(
    mut client: TcpStream,
    upstream: std::sync::Arc<UpstreamProxy>,
) -> Result<()> {
    // ---- local SOCKS5 no-auth handshake ----
    let mut head = [0u8; 2];
    client.read_exact(&mut head).await?;
    if head[0] != 5 {
        return Err(anyhow!("not socks5"));
    }
    let mut methods = vec![0u8; head[1] as usize];
    client.read_exact(&mut methods).await?;
    client.write_all(&[5, 0]).await?; // NO AUTH

    let mut req = [0u8; 4];
    client.read_exact(&mut req).await?;
    if req[0] != 5 || req[1] != 1 {
        let _ = client.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]).await;
        return Err(anyhow!("unsupported command"));
    }
    let (target_host, target_port) = read_socks_addr(&mut client, req[3]).await?;

    match connect_upstream(&upstream, &target_host, target_port).await {
        Ok(mut up) => {
            client.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
            let _ = tokio::io::copy_bidirectional(&mut client, &mut up).await;
            Ok(())
        }
        Err(e) => {
            let _ = client.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).await;
            Err(e)
        }
    }
}

async fn read_socks_addr(stream: &mut TcpStream, atyp: u8) -> Result<(String, u16)> {
    let host = match atyp {
        1 => {
            let mut b = [0u8; 4];
            stream.read_exact(&mut b).await?;
            std::net::Ipv4Addr::from(b).to_string()
        }
        3 => {
            let mut l = [0u8; 1];
            stream.read_exact(&mut l).await?;
            let mut b = vec![0u8; l[0] as usize];
            stream.read_exact(&mut b).await?;
            String::from_utf8_lossy(&b).to_string()
        }
        4 => {
            let mut b = [0u8; 16];
            stream.read_exact(&mut b).await?;
            std::net::Ipv6Addr::from(b).to_string()
        }
        _ => return Err(anyhow!("bad atyp")),
    };
    let mut p = [0u8; 2];
    stream.read_exact(&mut p).await?;
    Ok((host, u16::from_be_bytes(p)))
}

async fn connect_upstream(upstream: &UpstreamProxy, host: &str, port: u16) -> Result<TcpStream> {
    let mut stream = TcpStream::connect((upstream.host.as_str(), upstream.port))
        .await
        .with_context(|| format!("connect upstream {}:{}", upstream.host, upstream.port))?;
    if upstream.is_socks() {
        socks5_connect(&mut stream, upstream, host, port).await?;
    } else {
        http_connect(&mut stream, upstream, host, port).await?;
    }
    Ok(stream)
}

async fn socks5_connect(
    stream: &mut TcpStream,
    up: &UpstreamProxy,
    host: &str,
    port: u16,
) -> Result<()> {
    let has_auth = up.username.is_some();
    let greeting: Vec<u8> = if has_auth {
        vec![5, 1, 2]
    } else {
        vec![5, 1, 0]
    };
    stream.write_all(&greeting).await?;
    let mut rep = [0u8; 2];
    stream.read_exact(&mut rep).await?;
    if rep[0] != 5 {
        return Err(anyhow!("upstream socks5 bad version"));
    }
    match rep[1] {
        0 => {}
        2 => {
            let user = up.username.clone().unwrap_or_default();
            let pass = up.password.clone().unwrap_or_default();
            let mut msg = vec![1u8, user.len() as u8];
            msg.extend_from_slice(user.as_bytes());
            msg.push(pass.len() as u8);
            msg.extend_from_slice(pass.as_bytes());
            stream.write_all(&msg).await?;
            let mut a = [0u8; 2];
            stream.read_exact(&mut a).await?;
            if a[1] != 0 {
                return Err(anyhow!("upstream socks5 auth rejected"));
            }
        }
        _ => return Err(anyhow!("upstream socks5 rejected auth method")),
    }
    let mut req = vec![5u8, 1, 0];
    if let Ok(v4) = host.parse::<std::net::Ipv4Addr>() {
        req.push(1);
        req.extend_from_slice(&v4.octets());
    } else if let Ok(v6) = host.parse::<std::net::Ipv6Addr>() {
        req.push(4);
        req.extend_from_slice(&v6.octets());
    } else {
        req.push(3);
        req.push(host.len() as u8);
        req.extend_from_slice(host.as_bytes());
    }
    req.extend_from_slice(&port.to_be_bytes());
    stream.write_all(&req).await?;
    let mut hdr = [0u8; 4];
    stream.read_exact(&mut hdr).await?;
    if hdr[1] != 0 {
        return Err(anyhow!("upstream socks5 connect failed code {}", hdr[1]));
    }
    // consume bound addr + port
    match hdr[3] {
        1 => {
            let mut b = [0u8; 6];
            stream.read_exact(&mut b).await?;
        }
        3 => {
            let mut l = [0u8; 1];
            stream.read_exact(&mut l).await?;
            let mut b = vec![0u8; l[0] as usize + 2];
            stream.read_exact(&mut b).await?;
        }
        4 => {
            let mut b = [0u8; 18];
            stream.read_exact(&mut b).await?;
        }
        _ => return Err(anyhow!("upstream socks5 bad atyp")),
    }
    Ok(())
}

async fn http_connect(
    stream: &mut TcpStream,
    up: &UpstreamProxy,
    host: &str,
    port: u16,
) -> Result<()> {
    let mut req = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n");
    if let Some(user) = &up.username {
        let pass = up.password.clone().unwrap_or_default();
        let token = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
        req.push_str(&format!("Proxy-Authorization: Basic {token}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).await?;
    let mut buf = Vec::new();
    let mut tmp = [0u8; 512];
    loop {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 8192 {
            break;
        }
    }
    let head = String::from_utf8_lossy(&buf);
    let ok = head
        .lines()
        .next()
        .map(|l| l.contains(" 200"))
        .unwrap_or(false);
    if !ok {
        return Err(anyhow!("upstream http proxy rejected CONNECT"));
    }
    Ok(())
}

#[cfg(test)]
mod credential_tests {
    use super::*;
    use crate::config::{AuthRef, ProxyConfig, ProxyMode};

    struct MapCreds;
    impl CredStore for MapCreds {
        fn set(&self, _target: &str, _secret: &str) -> Result<()> {
            Ok(())
        }
        fn get(&self, target: &str) -> Result<Option<String>> {
            if target == "Kordwin/proxy" {
                Ok(Some(
                    serde_json::json!({"username":"creduser","password":"credpass"}).to_string(),
                ))
            } else {
                Ok(None)
            }
        }
        fn delete(&self, _target: &str) -> Result<()> {
            Ok(())
        }
    }

    #[test]
    fn manual_proxy_loads_credentials_from_credstore_without_url_userinfo() {
        let cfg = ProxyConfig {
            mode: ProxyMode::Manual,
            url: Some("http://127.0.0.1:18080".into()),
            auth: Some(AuthRef {
                kind: "credstore".into(),
                target: "Kordwin/proxy".into(),
            }),
            ..Default::default()
        };
        let up = UpstreamProxy::resolve(&cfg, &MapCreds, &SystemProxySnapshot::default())
            .unwrap()
            .expect("manual upstream");
        assert_eq!(up.scheme, "http");
        assert_eq!(up.host, "127.0.0.1");
        assert_eq!(up.port, 18080);
        assert_eq!(up.username.as_deref(), Some("creduser"));
        assert_eq!(up.password.as_deref(), Some("credpass"));
    }
}
