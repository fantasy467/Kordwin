//! Loopback SOCKS5 relay boundary. All CLI HTTP traffic targets 127.0.0.1:<port>;
//! with a configured upstream proxy we reuse `kordwin_proxy::relay::Relay`,
//! otherwise a tiny loopback-only direct-dial relay keeps the same boundary.

use anyhow::{anyhow, Context, Result};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub enum LocalRelay {
    Upstream {
        relay: kordwin_proxy::relay::Relay,
    },
    Direct {
        addr: SocketAddr,
        served: Arc<AtomicUsize>,
    },
}

impl LocalRelay {
    pub fn addr(&self) -> SocketAddr {
        match self {
            LocalRelay::Upstream { relay } => relay.local_addr(),
            LocalRelay::Direct { addr, .. } => *addr,
        }
    }
    pub fn mode(&self) -> &'static str {
        match self {
            LocalRelay::Upstream { .. } => "upstream_proxy",
            LocalRelay::Direct { .. } => "direct_loopback",
        }
    }
    pub fn served(&self) -> usize {
        match self {
            LocalRelay::Upstream { relay } => relay.served(),
            LocalRelay::Direct { served, .. } => served.load(Ordering::Relaxed),
        }
    }
}

/// Start the loopback relay for the resolved upstream (if any).
pub async fn start(upstream: Option<kordwin_proxy::relay::UpstreamProxy>) -> Result<LocalRelay> {
    match upstream {
        Some(up) => {
            let handle = tokio::runtime::Handle::current();
            let relay = kordwin_proxy::relay::Relay::start(up, &handle)
                .context("start kordwin-proxy upstream relay")?;
            Ok(LocalRelay::Upstream { relay })
        }
        None => {
            let listener = TcpListener::bind(("127.0.0.1", 0))
                .await
                .context("bind direct loopback relay")?;
            let addr = listener.local_addr()?;
            let served = Arc::new(AtomicUsize::new(0));
            let served_loop = served.clone();
            tokio::spawn(async move {
                while let Ok((client, _)) = listener.accept().await {
                    served_loop.fetch_add(1, Ordering::Relaxed);
                    tokio::spawn(async move {
                        if let Err(e) = handle_socks5(client).await {
                            log::debug!("direct relay connection ended: {e}");
                        }
                    });
                }
            });
            Ok(LocalRelay::Direct { addr, served })
        }
    }
}

async fn handle_socks5(mut client: TcpStream) -> Result<()> {
    let mut head = [0u8; 2];
    client.read_exact(&mut head).await?;
    if head[0] != 5 {
        return Err(anyhow!("not socks5"));
    }
    let mut methods = vec![0u8; head[1] as usize];
    client.read_exact(&mut methods).await?;
    if !methods.contains(&0) {
        client.write_all(&[5, 0xff]).await?;
        return Err(anyhow!("no no-auth method"));
    }
    client.write_all(&[5, 0]).await?;

    let mut req = [0u8; 4];
    client.read_exact(&mut req).await?;
    if req[0] != 5 || req[1] != 1 {
        client.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
        return Err(anyhow!("only CONNECT supported"));
    }
    let host = match req[3] {
        1 => {
            let mut ip = [0u8; 4];
            client.read_exact(&mut ip).await?;
            std::net::Ipv4Addr::from(ip).to_string()
        }
        3 => {
            let mut len = [0u8; 1];
            client.read_exact(&mut len).await?;
            let mut name = vec![0u8; len[0] as usize];
            client.read_exact(&mut name).await?;
            String::from_utf8(name)?
        }
        4 => {
            let mut ip = [0u8; 16];
            client.read_exact(&mut ip).await?;
            std::net::Ipv6Addr::from(ip).to_string()
        }
        _ => {
            client.write_all(&[5, 8, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
            return Err(anyhow!("bad atyp"));
        }
    };
    let mut port_b = [0u8; 2];
    client.read_exact(&mut port_b).await?;
    let port = u16::from_be_bytes(port_b);

    let upstream = match tokio::time::timeout(
        Duration::from_secs(12),
        TcpStream::connect((host.as_str(), port)),
    )
    .await
    {
        Ok(Ok(s)) => s,
        _ => {
            client.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
            return Err(anyhow!("upstream connect failed"));
        }
    };
    client.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
    let (mut cr, mut cw) = client.into_split();
    let (mut ur, mut uw) = upstream.into_split();
    let a = tokio::io::copy(&mut cr, &mut uw);
    let b = tokio::io::copy(&mut ur, &mut cw);
    let _ = tokio::try_join!(a, b);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn direct_relay_tunnels_socks5_connect() {
        // Local echo target (no internet needed).
        let echo = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let echo_addr = echo.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = echo.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0u8; 32];
                    if let Ok(n) = s.read(&mut buf).await {
                        let _ = s.write_all(&buf[..n]).await;
                    }
                });
            }
        });
        let relay = start(None).await.unwrap();
        let addr = relay.addr();
        let mut c = TcpStream::connect(addr).await.unwrap();
        c.write_all(&[5, 1, 0]).await.unwrap();
        let mut rep = [0u8; 2];
        c.read_exact(&mut rep).await.unwrap();
        assert_eq!(rep, [5, 0]);
        let port = echo_addr.port().to_be_bytes();
        c.write_all(&[5, 1, 0, 1, 127, 0, 0, 1, port[0], port[1]])
            .await
            .unwrap();
        let mut reply = [0u8; 10];
        c.read_exact(&mut reply).await.unwrap();
        assert_eq!(reply[1], 0);
        c.write_all(b"ping").await.unwrap();
        let mut buf = [0u8; 4];
        c.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"ping");
        assert_eq!(relay.served(), 1);
        assert_eq!(relay.mode(), "direct_loopback");
    }
}
