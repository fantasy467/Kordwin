//! Hand-rolled CLI args (keeps the spike binary free of clap/derive bloat).
use anyhow::{anyhow, Result};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct Args {
    pub data_dir: Option<PathBuf>,
    pub video_ids: Vec<String>,
    pub url_file: Option<PathBuf>,
    pub duration_secs: f64,
    pub memory: bool,
    pub smoke: bool,
    pub commands: Vec<String>,
    pub script_file: Option<PathBuf>,
    pub client: String,
    pub decode_only: bool,
    pub max_buffer_mb: u64,
    pub idle_ms: u64,
    pub idle_only: bool,
    pub verbose: bool,
    pub help: bool,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            data_dir: None,
            video_ids: Vec::new(),
            url_file: None,
            duration_secs: 0.0,
            memory: false,
            smoke: false,
            commands: Vec::new(),
            script_file: None,
            client: "auto".into(),
            decode_only: false,
            max_buffer_mb: 12,
            idle_ms: 150,
            idle_only: false,
            verbose: false,
            help: false,
        }
    }
}

pub const HELP: &str = "\
kordwin-audio-spike — native audio extraction/playback feasibility spike

USAGE:
  kordwin-audio-spike --data-dir <dir> --video-id <id> [options]
  kordwin-audio-spike --url-file <ids.txt> --duration 10 --memory
  kordwin-audio-spike --smoke --video-id <public-id> --duration 5 --memory

OPTIONS:
  --data-dir <dir>        Kordwin data dir (kordwin.db proxy.config, auth cookies, credentials)
  --video-id <id>         Video id (repeatable, comma separated)
  --url-file <path>       File with video ids or watch URLs (one per line, # comments)
  --duration <secs>       Play for N wall seconds then print stats and exit
  --commands <cmds>       Scripted semicolon list: play|pause|seek <s>|next|quit|sleep <ms>
  --script <path>         Read commands from file (same syntax)
  --client <name>         auto|web_remix|web|android|ios (default auto)
  --decode-only           Never open audio hardware (decode/buffer only)
  --max-buffer-mb <n>     Cap streamed bytes (default 12)
  --idle-ms <n>           Idle wait before closing (default 150)
  --idle-only             Print startup/idle memory after --idle-ms then exit 0 (no network)
  --memory                Print own WorkingSet/Private (Windows GetProcessMemoryInfo; /proc on Linux)
  --smoke                 Short anonymous-friendly smoke preset (duration 5, memory)
  --verbose               Debug logs
  --help
";

pub fn parse_args<I>(iter: I) -> Result<Args>
where
    I: IntoIterator<Item = String>,
{
    let mut a = Args::default();
    let mut it = iter.into_iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--help" | "-h" => a.help = true,
            "--data-dir" => a.data_dir = Some(PathBuf::from(next(&mut it, "--data-dir")?)),
            "--video-id" => {
                for part in next(&mut it, "--video-id")?.split(',') {
                    let v = part.trim();
                    if !v.is_empty() {
                        a.video_ids.push(v.to_string());
                    }
                }
            }
            "--url-file" => a.url_file = Some(PathBuf::from(next(&mut it, "--url-file")?)),
            "--duration" => {
                a.duration_secs = next(&mut it, "--duration")?
                    .parse()
                    .map_err(|_| anyhow!("invalid --duration"))?;
            }
            "--commands" => {
                for c in next(&mut it, "--commands")?.split(';') {
                    let c = c.trim();
                    if !c.is_empty() {
                        a.commands.push(c.to_string());
                    }
                }
            }
            "--script" => a.script_file = Some(PathBuf::from(next(&mut it, "--script")?)),
            "--client" => {
                let c = next(&mut it, "--client")?.to_ascii_lowercase();
                if !matches!(c.as_str(), "auto" | "web_remix" | "web" | "android" | "ios") {
                    return Err(anyhow!("invalid --client {c}"));
                }
                a.client = c;
            }
            "--decode-only" => a.decode_only = true,
            "--max-buffer-mb" => {
                a.max_buffer_mb = next(&mut it, "--max-buffer-mb")?
                    .parse()
                    .map_err(|_| anyhow!("invalid --max-buffer-mb"))?
            }
            "--idle-ms" => {
                a.idle_ms = next(&mut it, "--idle-ms")?
                    .parse()
                    .map_err(|_| anyhow!("invalid --idle-ms"))?
            }
            "--idle-only" => a.idle_only = true,
            "--memory" => a.memory = true,
            "--smoke" => a.smoke = true,
            "--verbose" => a.verbose = true,
            other => return Err(anyhow!("unknown argument {other}; try --help")),
        }
    }
    if a.smoke {
        if a.duration_secs <= 0.0 {
            a.duration_secs = 5.0;
        }
        a.memory = true;
        if a.video_ids.is_empty() && a.url_file.is_none() {
            a.video_ids.push("dQw4w9WgXcQ".to_string());
        }
    }
    Ok(a)
}

fn next(it: &mut impl Iterator<Item = String>, flag: &str) -> Result<String> {
    it.next()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("{flag} needs a value"))
}

pub fn parse_command_list(text: &str) -> Vec<String> {
    text.lines()
        .flat_map(|l| l.split(';'))
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
        .map(|s| s.to_string())
        .collect()
}

/// Extract a YouTube video id from a bare id or watch/short URL (no query logging).
pub fn extract_video_id(input: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty() || s.starts_with('#') {
        return None;
    }
    let candidate = if let Ok(u) = url::Url::parse(s) {
        if let Some(v) = u
            .query_pairs()
            .find(|(k, _)| k == "v")
            .map(|(_, v)| v.to_string())
        {
            v
        } else if let Some(rest) = u.path().strip_prefix("/shorts/") {
            rest.split('/').next().unwrap_or("").to_string()
        } else if let Some(rest) = u.path().strip_prefix("/live/") {
            rest.split('/').next().unwrap_or("").to_string()
        } else {
            return None;
        }
    } else {
        s.to_string()
    };
    let ok = (6..=20).contains(&candidate.len())
        && candidate
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    ok.then_some(candidate)
}

pub fn load_ids_from_file(path: &std::path::Path) -> Result<Vec<String>> {
    let text = std::fs::read_to_string(path)?;
    let mut out = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let id = extract_video_id(line)
            .ok_or_else(|| anyhow!("invalid video id/url in {}", path.display()))?;
        out.push(id);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(v: &[&str]) -> Args {
        parse_args(v.iter().map(|s| s.to_string())).unwrap()
    }

    #[test]
    fn parses_core_flags_and_smoke_defaults() {
        let a = p(&["--data-dir", "D", "--video-id", "abcDEF12345,xyz_987654", "--duration", "10", "--memory"]);
        assert_eq!(a.data_dir.unwrap().to_str(), Some("D"));
        assert_eq!(a.video_ids, vec!["abcDEF12345", "xyz_987654"]);
        assert_eq!(a.duration_secs, 10.0);
        assert!(a.memory);
        let s = p(&["--smoke"]);
        assert_eq!(s.duration_secs, 5.0);
        assert!(s.memory);
        assert_eq!(s.video_ids, vec!["dQw4w9WgXcQ"]);
    }

    #[test]
    fn parses_commands_and_rejects_bad_args() {
        let a = p(&["--commands", "play; seek 12 ;pause;sleep 200;next;quit"]);
        assert_eq!(a.commands, vec!["play", "seek 12", "pause", "sleep 200", "next", "quit"]);
        assert!(parse_args(["--duration".to_string()]).is_err());
        assert!(parse_args(["--client".to_string(), "bad".to_string()]).is_err());
        assert!(parse_args(["--nope".to_string()]).is_err());
    }

    #[test]
    fn extracts_ids_from_urls_and_bare_ids() {
        assert_eq!(extract_video_id("dQw4w9WgXcQ").as_deref(), Some("dQw4w9WgXcQ"));
        assert_eq!(
            extract_video_id("https://music.youtube.com/watch?v=dQw4w9WgXcQ&list=secret").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            extract_video_id("https://www.youtube.com/shorts/abcDEF12345?x=1").as_deref(),
            Some("abcDEF12345")
        );
        assert_eq!(extract_video_id("# comment"), None);
        assert_eq!(extract_video_id("https://example.com/watch?v=x"), None);
        assert_eq!(extract_video_id("short"), None);
    }
}
