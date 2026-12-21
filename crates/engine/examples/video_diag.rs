//! D20-3 bridge real-page video diagnostics (temporary tool, feature `bridge`).
//! Loads a real watch page through the bridge stack and dumps `<video>`
//! readiness / error / play() promise results every second, to distinguish
//! sandbox limitations from bridge implementation defects.
//!
//! Usage: video_diag <video_id>

use anyhow::{Context, Result};
use std::io::Write;
use std::sync::{mpsc, Arc, Mutex};
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    window::WindowBuilder,
};
use wry::{WebContext, WebViewBuilder};

fn main() -> Result<()> {
    let video_id = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "l6a5D6yxqEU".into());
    if gtk::init().is_err() {
        return Err(anyhow::anyhow!("gtk::init failed"));
    }
    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("Kordwin video diag")
        .with_visible(true)
        .with_inner_size(tao::dpi::LogicalSize::new(960.0, 540.0))
        .build(&event_loop)?;
    #[cfg(target_os = "linux")]
    {
        use tao::platform::unix::WindowExtUnix;
        let _ = window.set_skip_taskbar(true);
    }
    let user_data = std::env::temp_dir().join("kordwin-video-diag");
    let _ = std::fs::create_dir_all(&user_data);
    let mut web_context = WebContext::new(Some(user_data));

    let diag_js = r#"(function(){
  function dump(tag){
    var v = window.__kordwinVideo ? window.__kordwinVideo() : null;
    var out = {
      type:'video_diag', tag:tag,
      hasVideo: !!v,
      videoCount: document.querySelectorAll('video').length,
      readyState: v ? v.readyState : null,
      paused: v ? v.paused : null,
      errCode: (v && v.error) ? v.error.code : null,
      errMessage: (v && v.error) ? String(v.error.message||'') : null,
      currentSrc: v ? String(v.currentSrc||'').slice(0,100) : null,
      networkState: v ? v.networkState : null,
      currentTime: v ? v.currentTime : null,
      duration: v ? v.duration : null,
      muted: v ? v.muted : null,
      title: String(document.title||'').slice(0,60),
      loginWall: document.body.innerText.indexOf('Sign in') >= 0,
      bodySnippet: String(document.body.innerText||'').replace(/\s+/g,' ').slice(0,100)
    };
    window.ipc.postMessage(JSON.stringify(out));
  }
  setInterval(function(){ dump('tick'); }, 1000);
  setTimeout(function(){
    var v = window.__kordwinVideo ? window.__kordwinVideo() : null;
    if (!v) { window.ipc.postMessage(JSON.stringify({type:'play_promise', result:'no video element (deep)'})); return; }
    try {
      var p = v.play();
      if (p && p.then) {
        p.then(function(){ window.ipc.postMessage(JSON.stringify({type:'play_promise', result:'resolved'})); })
         .catch(function(e){ window.ipc.postMessage(JSON.stringify({type:'play_promise', result:'rejected: '+String(e.name||'')+': '+String(e.message||'')})); });
      } else {
        window.ipc.postMessage(JSON.stringify({type:'play_promise', result:'no promise returned'}));
      }
    } catch(e) {
      window.ipc.postMessage(JSON.stringify({type:'play_promise', result:'throw: '+String(e)}));
    }
  }, 12000);
})();"#
        .to_string();

    let (tx, rx) = mpsc::channel::<String>();
    let tx_ipc = tx.clone();
    // Relay must outlive the webview (Drop stops accepting) — keep BOTH the
    // tokio runtime (drives the relay accept tasks) and the relay here.
    let (_rt_keep, _relay_keep) =
        if std::env::var("KORDWIN_DIAG_MODE").ok().as_deref() == Some("socks5") {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .unwrap();
            let handle = rt.handle().clone();
            let up = kordwin_proxy::relay::UpstreamProxy {
                scheme: "http".into(),
                host: "127.0.0.1".into(),
                port: 47375,
                username: None,
                password: None,
            };
            let relay = kordwin_proxy::relay::Relay::start(up, &handle).unwrap();
            eprintln!("diag relay at {}", relay.local_addr());
            (Some(rt), Some(relay))
        } else {
            (None, None)
        };
    let relay_addr = _relay_keep
        .as_ref()
        .map(|r| r.local_addr().to_string())
        .unwrap_or_default();
    if let Some(r) = &_relay_keep {
        eprintln!("diag relay at {}", r.local_addr());
    }
    let builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_visible(true)
        .with_initialization_script(&diag_js)
        .with_ipc_handler(move |req: wry::http::Request<String>| {
            let _ = tx_ipc.send(req.body().clone());
        })
        // Page must reach YouTube through the local proxy (direct egress is
        // blocked by the sandbox interception layer → blank page).
        // KORDWIN_DIAG_MODE=socks5 → real bridge config (Relay → egress-proxy);
        // default → Http straight to egress-proxy.
        .with_proxy_config(
            if std::env::var("KORDWIN_DIAG_MODE").ok().as_deref() == Some("socks5") {
                let addr = relay_addr.rsplit_once(':').expect("relay addr host:port");
                wry::ProxyConfig::Socks5(wry::ProxyEndpoint {
                    host: addr.0.to_string(),
                    port: addr.1.to_string(),
                })
            } else {
                wry::ProxyConfig::Http(wry::ProxyEndpoint {
                    host: "127.0.0.1".to_string(),
                    port: "47375".to_string(),
                })
            },
        )
        .with_url(format!(
            "https://music.youtube.com/watch?v={video_id}&autoplay=1"
        ));

    let webview = builder.build(&window).context("build diag webview")?;
    let _keep = (webview, web_context);

    // stdout writer thread (parent side of IPC).
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let out_w = out.clone();
    std::thread::Builder::new()
        .name("diag-writer".into())
        .spawn(move || {
            while let Ok(line) = rx.recv() {
                if let Ok(mut o) = out_w.lock() {
                    let _ = writeln!(o, "{line}");
                    let _ = o.flush();
                }
            }
        })?;

    let started = std::time::Instant::now();
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Poll;
        while gtk::events_pending() {
            gtk::main_iteration_do(false);
        }
        if started.elapsed() > std::time::Duration::from_secs(40) {
            *control_flow = ControlFlow::Exit;
        }
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *control_flow = ControlFlow::Exit;
        }
    })
}
