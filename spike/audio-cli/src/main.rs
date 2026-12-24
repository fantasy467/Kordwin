//! kordwin-audio-spike: native audio feasibility CLI (player → relay → Range
//! stream → symphonia AAC decode → cpal/WASAPI or decode-only pacing).
//! No WebView2, no direct egress, no secrets logged.

mod args;
mod audio;
mod buffer;
mod config;
mod js_solver;
mod logging;
mod memory;
mod player;
mod relay;
mod stream;

use anyhow::{anyhow, Result};
use args::{parse_command_list, Args};
use audio::{spawn_decoder, PlaybackCtl};
use buffer::{download_stream, DownloadError, SharedStream, StreamReader};
use config::SessionInfo;
use kordwin_core::cred::CredStore;
use kordwin_proxy::config::{ProxyConfig, ProxyMode};
use kordwin_proxy::system_proxy::SystemProxySnapshot;
use kordwin_proxy::Egress;
use player::StreamResolver;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use stream::{bytes_for_secs, sanitize_reason};

struct NoCreds;
impl CredStore for NoCreds {
    fn set(&self, _t: &str, _s: &str) -> Result<()> {
        Err(anyhow!("noop cred store"))
    }
    fn get(&self, _t: &str) -> Result<Option<String>> {
        Ok(None)
    }
    fn delete(&self, _t: &str) -> Result<()> {
        Err(anyhow!("noop cred store"))
    }
}

enum Cmd {
    Play,
    Pause,
    Seek(f64),
    Next,
    Quit,
}

#[derive(Default)]
struct Totals {
    tracks_ok: u32,
    tracks_failed: u32,
    decoded_frames: u64,
    bytes_downloaded: u64,
    underruns: u64,
    seeks: u64,
    seek_errors: u64,
    resigns: u32,
    peak_buffer_bytes: u64,
    output: String,
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let args = match args::parse_args(raw) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(2);
        }
    };
    if args.help {
        print!("{}", args::HELP);
        return;
    }
    logging::init(args.verbose);
    if args.memory {
        memory::log_phase("startup");
    }
    if let Err(e) = run(args).await {
        let clean = sanitize_reason(&format!("{e:#}"));
        eprintln!("AUDIO_SPIKE_RESULT ok=false error={clean}");
        log::error!("fatal: {clean}");
        std::process::exit(1);
    }
}

fn resolve_ids(args: &Args) -> Result<Vec<String>> {
    let mut ids = args.video_ids.clone();
    if let Some(file) = &args.url_file {
        ids.extend(args::load_ids_from_file(file)?);
    }
    let mut out = Vec::new();
    for raw in ids {
        let id = args::extract_video_id(&raw).ok_or_else(|| anyhow!("invalid video id"))?;
        if !out.contains(&id) {
            out.push(id);
        }
    }
    if out.is_empty() {
        return Err(anyhow!("no --video-id or --url-file given (try --help)"));
    }
    Ok(out)
}

async fn run(args: Args) -> Result<()> {
    let data_dir: PathBuf = args
        .data_dir
        .clone()
        .unwrap_or_else(kordwin_core::paths::data_dir);
    log::info!(
        "audio spike start stage=P8-N1 data_dir_present={} memory_flag={} decode_only={} client={} duration_s={}",
        data_dir.exists(),
        args.memory,
        args.decode_only,
        args.client,
        args.duration_secs
    );

    // 1) Read existing proxy.config + credentials; resolve upstream.
    let doc = config::read_proxy_doc(&data_dir);
    let upstream = config::resolve_upstream(&data_dir, &doc)?;
    let upstream_mode = upstream.is_some();
    let relay = relay::start(upstream).await?;
    log::info!(
        "relay ready mode={} loopback_port={} upstream_configured={}",
        relay.mode(),
        relay.addr().port(),
        upstream_mode
    );

    // 2) Synthesize an Egress that can only reach the loopback relay (zero direct).
    let egress_cfg = ProxyConfig {
        mode: ProxyMode::Manual,
        url: Some(format!("socks5h://127.0.0.1:{}", relay.addr().port())),
        auth: None,
        rules: Vec::new(),
        timeout_ms: 15_000,
        allow_direct_fallback: false,
    };
    let egress = Arc::new(Egress::build(
        egress_cfg,
        &NoCreds,
        SystemProxySnapshot::default(),
        1,
    )?);
    let relay_only = egress.uses_proxy("music.youtube.com")
        && egress.uses_proxy("www.youtube.com")
        && egress.uses_proxy("rr1.googlevideo.com");
    log::info!("egress relay_only={relay_only} direct_fallback=false");
    if !relay_only {
        return Err(anyhow!("egress relay boundary could not be verified"));
    }

    // 3) Existing cookie store + optional PO token (values never logged).
    let session = config::load_session(&data_dir);
    let po_token = config::load_po_token(&data_dir);
    let mut resolver = StreamResolver::new(
        egress.clone(),
        SessionInfo {
            cookie_header: session.cookie_header.clone(),
            sapisid: session.sapisid.clone(),
            cookie_count: session.cookie_count,
            source: session.source,
        },
        po_token,
        &args.client,
        data_dir.join("spike-cache"),
    );
    log::info!("session {}", resolver.session_summary());
    if args.memory {
        memory::log_phase("idle");
    }
    if args.idle_ms > 0 {
        tokio::time::sleep(Duration::from_millis(args.idle_ms)).await;
    }
    if args.idle_only {
        eprintln!("AUDIO_IDLE_OK idle_ms={} relay_mode={} zero_webview2=true", args.idle_ms, relay.mode());
        return Ok(());
    }

    let ids = resolve_ids(&args)?;
    log::info!("playlist count={} first_video_id={}", ids.len(), ids[0]);

    // 4) Command source (scripted commands, script file, or stdin).
    let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel::<Cmd>();
    spawn_command_source(&args, cmd_tx);

    let mut totals = Totals {
        output: if args.decode_only { "null_decode_only".to_string() } else { "auto".to_string() },
        ..Default::default()
    };
    let mut quit = false;
    // Playback duration budget starts once a stream is resolved/selected, so
    // JS player fetching/solving time does not consume the decode window.
    let mut deadline: Option<Instant> = None;
    let mut idx = 0usize;
    while idx < ids.len() && !quit {
        let video_id = &ids[idx];
        let mut attempt = 0u32;
        let mut next_track = false;
        let mut track_ok = false;
        let mut track_err: Option<String> = None;
        let mut last_shared: Option<Arc<SharedStream>> = None;
        let mut last_ctl: Option<Arc<PlaybackCtl>> = None;
        let mut last_client = String::new();
        let mut last_client_key: Option<&'static str> = None;
        let mut last_itag = 0u64;

        'track: loop {
            let stream = match resolver.resolve(video_id, attempt).await {
                Ok(s) => s,
                Err(e) => {
                    track_err = Some(sanitize_reason(&format!("{e:#}")));
                    break 'track;
                }
            };
            last_client = stream.client.to_string();
            last_client_key = Some(stream.client);
            last_itag = stream.format.itag;
            log::info!(
                "stream selected video_id={} client={} itag={} bitrate={} content_length={} duration_s={:.1} expires_in_s={} host={} has_n={} n_solved={} has_sig={} resign_attempt={}",
                video_id,
                stream.client,
                stream.format.itag,
                stream.format.bitrate,
                stream.format.content_length.unwrap_or(0),
                stream.format.duration_secs().unwrap_or(0.0),
                stream.expires_secs.unwrap_or(0),
                stream.host,
                stream.flags.has_n,
                stream.n_solved,
                stream.flags.has_sig,
                attempt
            );
            let bps = stream.format.audio_bytes_per_sec();
            let content_length = stream.format.content_length;
            let max_cap = args.max_buffer_mb.saturating_mul(1024 * 1024).max(64 * 1024);
            let need_for_duration = if args.duration_secs > 0.0 {
                bytes_for_secs(stream.format.bitrate, args.duration_secs + 8.0).saturating_add(256 * 1024)
            } else {
                max_cap
            };
            // If the whole audio file fits in the buffer budget, allow downloading it:
            // YouTube's itag 140 MP4 may place its moov index at the tail, and the
            // decoder's SeekFrom::End must see the real file length to parse it.
            let cap = if let Some(cl) = content_length.filter(|cl| *cl <= max_cap) {
                cl
            } else {
                max_cap.min(need_for_duration)
            };
            let shared = SharedStream::new(cap, content_length.map(|cl| cl.min(cap)));
            last_shared = Some(shared.clone());

            // Double check the download client is the relayed Egress client.
            if !egress.uses_proxy(&stream.host) {
                track_err = Some("stream_host_not_relayed".into());
                break 'track;
            }
            let client = egress.client_for(&stream.host).clone();
            let stop_dl = Arc::new(AtomicBool::new(false));
            let dl_url = stream.url.clone();
            let dl_host = stream.host.clone();
            let dl_shared = shared.clone();
            let dl_stop = stop_dl.clone();
            let dl_ua = stream.download_user_agent.to_string();
            let dl_task = tokio::spawn(async move {
                match download_stream(
                    client,
                    dl_url,
                    dl_host,
                    content_length,
                    cap,
                    dl_ua,
                    dl_shared.clone(),
                    dl_stop,
                )
                .await
                {
                    Ok(_) => {}
                    Err(DownloadError::Forbidden(_)) | Err(DownloadError::RangeUnsupported(_)) => {
                        dl_shared.fail("forbidden");
                    }
                    Err(DownloadError::Cancelled) => {}
                    Err(e) => {
                        if dl_shared.error().is_none() {
                            dl_shared.fail(format!("download_error:{e}"));
                        }
                    }
                }
            });

            // Wait for the 3s pre-buffer (or done/error/timeout).
            let high_bytes = (bps * 3.0) as u64;
            let wait_start = Instant::now();
            loop {
                if shared.downloaded() >= high_bytes
                    || shared.is_done()
                    || shared.error().is_some()
                {
                    break;
                }
                if wait_start.elapsed() >= Duration::from_secs(20) {
                    log::warn!(
                        "prebuffer timeout downloaded_bytes={} target_bytes={}",
                        shared.downloaded(),
                        high_bytes
                    );
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let buffered_secs = shared.downloaded() as f64 / bps;
            log::info!(
                "prebuffer status={} downloaded_bytes={} buffered_secs={:.2} target_secs=3.00",
                if shared.error().is_some() {
                    "error"
                } else if shared.is_done() && shared.downloaded() < high_bytes {
                    "eof_short"
                } else {
                    "ready"
                },
                shared.downloaded(),
                buffered_secs
            );
            if let Some(marker) = shared.error() {
                stop_dl.store(true, Ordering::Relaxed);
                if marker == "forbidden" && attempt < 2 {
                    if let Some(key) = last_client_key {
                        resolver.note_forbidden(key);
                    }
                    attempt += 1;
                    totals.resigns += 1;
                    log::warn!("stream 403 resign attempt={} video_id={}", attempt, video_id);
                    shared.cancel();
                    let _ = dl_task.await;
                    continue 'track;
                }
                track_err = Some(if marker == "forbidden" {
                    "stream_http_403_after_resign".into()
                } else {
                    sanitize_reason(&marker)
                });
                let _ = dl_task.await;
                break 'track;
            }
            if shared.downloaded() == 0 && shared.is_done() {
                track_err = Some("empty_stream".into());
                let _ = dl_task.await;
                break 'track;
            }

            // Before the decoder reports started (container probe may wait for the full
            // MP4 tail/moov download), allow a 30s pre-start grace; the requested decode
            // duration clock starts at PlaybackCtl.started so "decode 5s" is full 5s.
            let mut decode_deadline_armed = false;
            if args.duration_secs > 0.0 {
                deadline = Some(Instant::now() + Duration::from_secs_f64(args.duration_secs + 30.0));
            }
            let ctl = Arc::new(PlaybackCtl::default());
            last_ctl = Some(ctl.clone());
            let reader = StreamReader::new(shared.clone(), bps);
            let decode_handle = spawn_decoder(reader, 44100, 2, args.decode_only, ctl.clone(), bps);
            log::info!("playback started video_id={video_id} attempt={attempt}");

            let mut this_track_quit = false;
            loop {
                if args.duration_secs > 0.0 && !decode_deadline_armed {
                    if let Some(started) = *ctl.started.lock().unwrap() {
                        deadline = Some(started + Duration::from_secs_f64(args.duration_secs));
                        decode_deadline_armed = true;
                    }
                }
                if ctl.finished.load(Ordering::SeqCst) {
                    break;
                }
                if let Some(marker) = shared.error() {
                    log::warn!("stream error during playback marker={marker}");
                    ctl.stop.store(true, Ordering::SeqCst);
                    shared.cancel();
                    break;
                }
                if let Some(dl) = deadline {
                    if Instant::now() >= dl {
                        if ctl.decoded_frames.load(Ordering::Relaxed) > 0 {
                            // Duration-limited playback that actually decoded audio is success.
                            track_ok = true;
                        }
                        this_track_quit = true;
                        quit = true;
                        ctl.stop.store(true, Ordering::SeqCst);
                        break;
                    }
                }
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(40)) => {}
                    cmd = cmd_rx.recv() => {
                        match cmd {
                            Some(Cmd::Play) => { ctl.paused.store(false, Ordering::SeqCst); log::info!("cmd play"); }
                            Some(Cmd::Pause) => { ctl.paused.store(true, Ordering::SeqCst); log::info!("cmd pause"); }
                            Some(Cmd::Seek(secs)) => { ctl.request_seek(secs); log::info!("cmd seek target_secs={secs:.2}"); }
                            Some(Cmd::Next) => {
                                log::info!("cmd next");
                                next_track = true;
                                ctl.stop.store(true, Ordering::SeqCst);
                                shared.cancel();
                                break;
                            }
                            Some(Cmd::Quit) => {
                                log::info!("cmd quit");
                                quit = true;
                                ctl.stop.store(true, Ordering::SeqCst);
                                shared.cancel();
                                break;
                            }
                            None => {
                                if deadline.is_none() {
                                    log::info!("command channel closed");
                                    quit = true;
                                    ctl.stop.store(true, Ordering::SeqCst);
                                    shared.cancel();
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            stop_dl.store(true, Ordering::Relaxed);
            shared.cancel();
            let _ = decode_handle.join();
            let _ = dl_task.await;
            if this_track_quit {
                break 'track;
            }
            // If download errored mid-play, surface it (403 may need resign).
            if let Some(marker) = shared.error() {
                if marker == "forbidden" || marker == "download_error:stream http 403 (403/410)" {
                    if attempt < 2 {
                        if let Some(key) = last_client_key {
                            resolver.note_forbidden(key);
                        }
                        attempt += 1;
                        totals.resigns += 1;
                        log::warn!("stream 403 resign during playback attempt={} video_id={}", attempt, video_id);
                        continue 'track;
                    }
                    track_err = Some("stream_http_403_after_resign".into());
                    break 'track;
                }
                track_err = Some(sanitize_reason(&marker));
                break 'track;
            }
            if let Some(err) = ctl.error() {
                track_err = Some(sanitize_reason(&err));
                break 'track;
            }
            track_ok = true;
            break 'track;
        }

        if !track_ok && track_err.is_none() {
            track_err = Some(if quit { "duration_deadline_before_playback".into() } else { "unknown_track_failure".into() });
        }
        let decoded_frames = last_ctl
            .as_ref()
            .map(|c| c.decoded_frames.load(Ordering::Relaxed))
            .unwrap_or(0);
        let decoded_secs = decoded_frames as f64 / 44100.0;
        let (bytes, underruns, peak, seeks, seek_errors) = match &last_shared {
            Some(s) => (
                s.stats.bytes_downloaded.load(Ordering::Relaxed),
                s.stats.underruns.load(Ordering::Relaxed),
                s.stats.peak_buffer_bytes.load(Ordering::Relaxed),
                last_ctl.as_ref().map(|c| c.seeks.load(Ordering::Relaxed)).unwrap_or(0),
                last_ctl.as_ref().map(|c| c.seek_errors.load(Ordering::Relaxed)).unwrap_or(0),
            ),
            None => (0, 0, 0, 0, 0),
        };
        totals.decoded_frames += decoded_frames;
        totals.bytes_downloaded += bytes;
        totals.underruns += underruns;
        totals.seeks += seeks;
        totals.seek_errors += seek_errors;
        totals.peak_buffer_bytes = totals.peak_buffer_bytes.max(peak);
        if track_ok {
            totals.tracks_ok += 1;
        } else {
            totals.tracks_failed += 1;
        }
        log::info!(
            "TRACK_RESULT video_id={video_id} ok={track_ok} client={last_client} itag={last_itag} decoded_frames={decoded_frames} decoded_secs={decoded_secs:.2} bytes_downloaded={bytes} buffer_peak_bytes={peak} underruns={underruns} seeks={seeks} seek_errors={seek_errors} error={}",
            track_err.as_deref().map(sanitize_reason).unwrap_or_else(|| "none".into())
        );
        if track_ok && decoded_frames > 0 {
            eprintln!(
                "AUDIO_REAL_OK client={last_client} itag={last_itag} decode_secs={decoded_secs:.2} decoded_frames={decoded_frames} bytes_downloaded={bytes} underruns={underruns} output={}",
                totals.output
            );
        }
        if next_track {
            idx += 1;
            continue;
        }
        if quit || track_err.is_some() {
            if track_err.is_some() && !quit {
                idx += 1; // try next track after a non-quit failure
                continue;
            }
            break;
        }
        idx += 1;
    }

    let decoded_secs = totals.decoded_frames as f64 / 44100.0;
    if args.memory {
        memory::log_phase("after_playback");
    }
    eprintln!(
        "AUDIO_STATS tracks_ok={} tracks_failed={} decoded_frames={} decoded_secs={:.2} bytes_downloaded={} buffer_peak_bytes={} underruns={} seeks={} seek_errors={} resigns={} relay_mode={} relay_served={} output={} zero_webview2=true",
        totals.tracks_ok,
        totals.tracks_failed,
        totals.decoded_frames,
        decoded_secs,
        totals.bytes_downloaded,
        totals.peak_buffer_bytes,
        totals.underruns,
        totals.seeks,
        totals.seek_errors,
        totals.resigns,
        relay.mode(),
        relay.served(),
        totals.output
    );
    if totals.tracks_ok > 0 {
        eprintln!(
            "AUDIO_SPIKE_RESULT ok=true tracks_ok={} tracks_failed={} decoded_secs={:.2}",
            totals.tracks_ok, totals.tracks_failed, decoded_secs
        );
        Ok(())
    } else {
        eprintln!(
            "AUDIO_SPIKE_RESULT ok=false tracks_ok=0 tracks_failed={}",
            totals.tracks_failed
        );
        Err(anyhow!(
            "no track played successfully (tracks_failed={})",
            totals.tracks_failed
        ))
    }
}

fn spawn_command_source(args: &Args, tx: tokio::sync::mpsc::UnboundedSender<Cmd>) {
    let script_cmds: Vec<String> = if let Some(path) = &args.script_file {
        std::fs::read_to_string(path)
            .map(|s| parse_command_list(&s))
            .unwrap_or_default()
    } else {
        args.commands.clone()
    };
    if !script_cmds.is_empty() {
        std::thread::spawn(move || {
            for c in script_cmds {
                if let Some(ms) = c.strip_prefix("sleep ") {
                    if let Ok(ms) = ms.trim().parse::<u64>() {
                        std::thread::sleep(Duration::from_millis(ms));
                    }
                    continue;
                }
                let cmd = parse_cmd(&c);
                match cmd {
                    Some(Cmd::Quit) => {
                        let _ = tx.send(Cmd::Quit);
                        return;
                    }
                    Some(c) => {
                        let _ = tx.send(c);
                    }
                    None => log::warn!("unknown command ignored: {c}"),
                }
            }
            // Script ends -> quit so automation never hangs.
            let _ = tx.send(Cmd::Quit);
        });
    } else if args.duration_secs <= 0.0 {
        std::thread::spawn(move || {
            use std::io::BufRead;
            let stdin = std::io::stdin();
            for line in stdin.lock().lines().map_while(Result::ok) {
                for part in line.split(';') {
                    let part = part.trim();
                    if part.is_empty() {
                        continue;
                    }
                    match parse_cmd(part) {
                        Some(Cmd::Quit) => {
                            let _ = tx.send(Cmd::Quit);
                            return;
                        }
                        Some(c) => {
                            let _ = tx.send(c);
                        }
                        None => log::warn!("unknown command ignored"),
                    }
                }
            }
            let _ = tx.send(Cmd::Quit);
        });
    }
    let _ = tx;
}

fn parse_cmd(text: &str) -> Option<Cmd> {
    let t = text.trim();
    let low = t.to_ascii_lowercase();
    if low == "play" {
        Some(Cmd::Play)
    } else if low == "pause" {
        Some(Cmd::Pause)
    } else if low == "next" {
        Some(Cmd::Next)
    } else if low == "quit" || low == "q" {
        Some(Cmd::Quit)
    } else if let Some(rest) = low.strip_prefix("seek ") {
        rest.trim().parse::<f64>().ok().map(Cmd::Seek)
    } else if let Some(rest) = low.strip_prefix("seek:") {
        rest.trim().parse::<f64>().ok().map(Cmd::Seek)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_commands_and_ids() {
        assert!(matches!(parse_cmd("play"), Some(Cmd::Play)));
        assert!(matches!(parse_cmd("PAUSE"), Some(Cmd::Pause)));
        assert!(matches!(parse_cmd("seek 12.5"), Some(Cmd::Seek(s)) if (s - 12.5).abs() < 1e-9));
        assert!(matches!(parse_cmd("seek:3"), Some(Cmd::Seek(s)) if (s - 3.0).abs() < 1e-9));
        assert!(matches!(parse_cmd("next"), Some(Cmd::Next)));
        assert!(matches!(parse_cmd("quit"), Some(Cmd::Quit)));
        assert!(parse_cmd("seek nope").is_none());
        assert!(parse_cmd("bogus").is_none());
    }

    #[test]
    fn buffer_state_smoke_with_cli_flow() {
        // Keep a tiny sanity check that high/low thresholds match the CLI prebuffer log.
        let mut b = buffer::BufferState::new(3.0, 0.5);
        b.push(3.0);
        assert_eq!(b.phase, buffer::BufferPhase::Ready);
    }
}
