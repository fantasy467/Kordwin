//! Offline YouTube n-param solver using the bundled yt-dlp/ejs JavaScript solver
//! (Unlicense AND MIT AND ISC) on an embedded QuickJS runtime (rquickjs, MIT).
//!
//! Player JavaScript is fetched through the existing Egress/relay boundary and cached
//! locally. No WebView2, no external JS runtime, no cookies required. URLs/queries and
//! challenge strings are never logged.

use anyhow::{anyhow, Context, Result};
use kordwin_proxy::Egress;
use rquickjs::{Context as JsContext, Runtime as JsRuntime};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const SOLVER_LIB: &str = include_str!("../assets/yt_solver_lib.min.js");
const SOLVER_CORE: &str = include_str!("../assets/yt_solver_core.min.js");

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlayerJsMeta {
    pub player_id: String,
    pub bytes: usize,
    pub fetched_at: u64,
    pub source: String,
}

pub struct PlayerJsSolver {
    cache_dir: PathBuf,
    code: Option<String>,
    meta: Option<PlayerJsMeta>,
}

impl PlayerJsSolver {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            code: None,
            meta: None,
        }
    }

    pub fn meta(&self) -> Option<&PlayerJsMeta> {
        self.meta.as_ref()
    }

    fn latest_js(&self) -> PathBuf {
        self.cache_dir.join("player_js_latest.js")
    }

    fn latest_meta(&self) -> PathBuf {
        self.cache_dir.join("player_js_latest.meta.json")
    }

    /// Ensure player JS is available. `refresh` ignores the cache (used after a 403).
    pub async fn ensure_loaded(
        &mut self,
        egress: &Egress,
        video_id: &str,
        refresh: bool,
    ) -> Result<PlayerJsMeta> {
        if !refresh {
            if let (Ok(code), Ok(meta_raw)) = (
                std::fs::read_to_string(self.latest_js()),
                std::fs::read_to_string(self.latest_meta()),
            ) {
                if code.len() >= 50_000 {
                    if let Ok(meta) = serde_json::from_str::<PlayerJsMeta>(&meta_raw) {
                        if meta.bytes == code.len() {
                            self.code = Some(code);
                            self.meta = Some(meta.clone());
                            log::info!(
                                "player_js cache=hit source=disk player_id={} bytes={} refresh=false",
                                meta.player_id,
                                meta.bytes
                            );
                            return Ok(meta);
                        }
                    }
                }
            }
        }

        let fetched = fetch_player_js(egress, video_id).await?;
        let bytes = fetched.code.len();
        if bytes < 50_000 {
            return Err(anyhow!("player_js_too_small bytes={bytes}"));
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let meta = PlayerJsMeta {
            player_id: fetched.player_id.clone(),
            bytes,
            fetched_at: now,
            source: fetched.source.to_string(),
        };
        let _ = std::fs::create_dir_all(&self.cache_dir);
        let mut wrote_cache = false;
        if std::fs::write(self.latest_js(), &fetched.code).is_ok() {
            if let Ok(meta_json) = serde_json::to_string(&meta) {
                wrote_cache = std::fs::write(self.latest_meta(), meta_json).is_ok();
            }
        }
        log::info!(
            "player_js cache=miss source={} player_id={} bytes={} refresh={} cached_to_disk={}",
            fetched.source,
            meta.player_id,
            bytes,
            refresh,
            wrote_cache
        );
        self.code = Some(fetched.code);
        self.meta = Some(meta.clone());
        Ok(meta)
    }

    /// Solve one n challenge using the loaded player JS. Values are never logged.
    pub fn solve_n(&mut self, raw_n: &str) -> Result<String> {
        let Some(code) = self.code.as_deref() else {
            return Err(anyhow!("player_js_not_loaded"));
        };
        if raw_n.is_empty() {
            return Err(anyhow!("n_challenge_empty"));
        }
        let input = json!({
            "type": "player",
            "player": code,
            "requests": [{"type": "n", "challenges": [raw_n]}],
            "output_preprocessed": false,
        });
        let input_json = serde_json::to_string(&input)?;
        let script = format!(
            "{SOLVER_LIB}\n\
function require(name) {{\n  const result = (lib?.lib ?? lib)[name];\n  if (!result) {{\n    throw `Missing library: ${{name}}`;\n  }}\n  return result;\n}}\n\
if (typeof globalThis.structuredClone !== \"function\") {{\n  globalThis.structuredClone = function(x) {{ return JSON.parse(JSON.stringify(x)); }};\n}}\n\
{SOLVER_CORE}\n\
JSON.stringify((() => {{\n  try {{ return {{ ok: true, data: jsc.default({input_json}) }}; }}\n  catch (e) {{ return {{ ok: false, error: String(e), stack: e && e.stack ? String(e.stack) : \"\" }}; }}\n}})())"
        );

        let rt = JsRuntime::new().context("init QuickJS runtime")?;
        rt.set_memory_limit(512 * 1024 * 1024);
        rt.set_max_stack_size(8 * 1024 * 1024);
        let ctx = JsContext::full(&rt).context("init QuickJS context")?;
        let output: String = ctx
            .with(|ctx| ctx.eval(script))
            .map_err(|e| anyhow!("quickjs_eval: {}", summarize_js_error(&format!("{e}"))))?;
        let wrapped: Value =
            serde_json::from_str(&output).map_err(|e| anyhow!("solver_json: {e}"))?;
        if wrapped.get("ok").and_then(|x| x.as_bool()) != Some(true) {
            let err = wrapped
                .get("error")
                .and_then(|x| x.as_str())
                .unwrap_or("solver_threw");
            let stack = wrapped
                .get("stack")
                .and_then(|x| x.as_str())
                .unwrap_or("");
            let combined = if stack.is_empty() {
                err.to_string()
            } else {
                format!("{err} @ {}", stack.replace('\n', " | "))
            };
            return Err(anyhow!("solver_threw: {}", summarize_js_error(&combined)));
        }
        let value = wrapped
            .get("data")
            .cloned()
            .ok_or_else(|| anyhow!("solver_missing_data"))?;
        if value.get("type").and_then(|x| x.as_str()) == Some("error") {
            let err = value
                .get("error")
                .and_then(|x| x.as_str())
                .map(summarize_js_error)
                .unwrap_or_else(|| "unknown_error".into());
            return Err(anyhow!("solver_error: {err}"));
        }
        let response = value
            .get("responses")
            .and_then(|x| x.as_array())
            .and_then(|a| a.first())
            .ok_or_else(|| anyhow!("solver_missing_response"))?;
        if response.get("type").and_then(|x| x.as_str()) != Some("result") {
            let err = response
                .get("error")
                .and_then(|x| x.as_str())
                .map(summarize_js_error)
                .unwrap_or_else(|| "solver_response_error".into());
            return Err(anyhow!("solver_error: {err}"));
        }
        let solved = response
            .get("data")
            .and_then(|d| d.get(raw_n))
            .and_then(|x| x.as_str())
            .ok_or_else(|| anyhow!("solver_missing_result"))?;
        if solved.is_empty() {
            return Err(anyhow!("solver_empty_result"));
        }
        if solved.starts_with("enhanced_except_") || solved.ends_with(raw_n) {
            return Err(anyhow!("solver_rejected_result"));
        }
        log::info!(
            "n_param solved=true input_len={} output_len={}",
            raw_n.len(),
            solved.len()
        );
        Ok(solved.to_string())
    }
}

fn summarize_js_error(raw: &str) -> String {
    // Keep errors single-line, bounded, and free of long script snippets.
    let first = raw.lines().next().unwrap_or("error").trim();
    let cleaned: String = first
        .chars()
        .filter(|c| !c.is_control())
        .take(180)
        .collect();
    if cleaned.is_empty() {
        "error".into()
    } else {
        cleaned
    }
}

struct FetchedPlayerJs {
    player_id: String,
    code: String,
    source: &'static str,
}

async fn fetch_player_js(egress: &Egress, video_id: &str) -> Result<FetchedPlayerJs> {
    let mut errors: Vec<String> = Vec::new();

    // 1) /iframe_api is static, small, and gives the current player hash.
    match egress.get_text("https://www.youtube.com/iframe_api").await {
        Ok((status, body)) if (200..300).contains(&status) => {
            if let Some(id) = extract_player_id_from_iframe(&body) {
                let path = format!("/s/player/{id}/player_ias.vflset/en_US/base.js");
                let url = format!("https://www.youtube.com{path}");
                match download_player_js(egress, &url).await {
                    Ok(code) => {
                        return Ok(FetchedPlayerJs {
                            player_id: id,
                            code,
                            source: "iframe_api",
                        });
                    }
                    Err(e) => errors.push(format!("iframe_api_player_download={e}")),
                }
            } else {
                errors.push("iframe_api_no_player_id".into());
            }
        }
        Ok((status, _)) => errors.push(format!("iframe_api_http={status}")),
        Err(e) => errors.push(format!("iframe_api_transport={}", sanitize_net(&format!("{e:#}")))),
    }

    // 2) Watch page ytcfg jsUrl / PLAYER_JS_URL.
    let watch = format!(
        "https://www.youtube.com/watch?v={video_id}&bpctr=9999999999&has_verified=1"
    );
    match egress.get_text(&watch).await {
        Ok((status, html)) if (200..300).contains(&status) => {
            if let Some(raw_url) = extract_js_url_from_html(&html) {
                if let Some((player_id, url)) = normalize_player_js_url(&raw_url) {
                    match download_player_js(egress, &url).await {
                        Ok(code) => {
                            return Ok(FetchedPlayerJs {
                                player_id,
                                code,
                                source: "watch_jsUrl",
                            });
                        }
                        Err(e) => errors.push(format!("watch_js_download={e}")),
                    }
                } else {
                    errors.push("watch_js_url_rejected".into());
                }
            } else {
                errors.push("watch_no_js_url".into());
            }
        }
        Ok((status, _)) => errors.push(format!("watch_http={status}")),
        Err(e) => errors.push(format!("watch_transport={}", sanitize_net(&format!("{e:#}")))),
    }

    Err(anyhow!(
        "player_js_fetch_failed attempts=[{}]",
        errors.join(";")
    ))
}

async fn download_player_js(egress: &Egress, url: &str) -> Result<String> {
    let Ok(parsed) = url::Url::parse(url) else {
        return Err(anyhow!("bad_url"));
    };
    let host = parsed.host_str().unwrap_or("").to_string();
    if !matches!(host.as_str(), "www.youtube.com" | "music.youtube.com") {
        return Err(anyhow!("unexpected_host"));
    }
    if !egress.uses_proxy(&host) {
        return Err(anyhow!("host_not_relayed"));
    }
    let (status, body) = egress
        .get_text(url)
        .await
        .map_err(|e| anyhow!("transport={}", sanitize_net(&format!("{e:#}"))))?;
    if !(200..300).contains(&status) {
        return Err(anyhow!("http={status}"));
    }
    if body.len() < 50_000 {
        return Err(anyhow!("body_bytes={}", body.len()));
    }
    Ok(body)
}

fn sanitize_net(msg: &str) -> String {
    // Strip URLs/queries from transport errors before logging.
    let mut out = Vec::new();
    for tok in msg.split_whitespace() {
        if tok.contains("http://") || tok.contains("https://") || tok.contains('?') {
            continue;
        }
        out.push(tok);
    }
    let joined = out.join(" ");
    joined.chars().take(120).collect()
}

fn extract_player_id_from_iframe(body: &str) -> Option<String> {
    let bytes = body.as_bytes();
    let mut i = 0usize;
    while i + 8 < bytes.len() {
        if body[i..].starts_with("player") {
            let mut j = i + 6;
            if bytes.get(j) == Some(&b'\\') {
                j += 1;
            }
            if bytes.get(j) == Some(&b'/') {
                j += 1;
                if bytes.get(j) == Some(&b'\\') {
                    j += 1;
                }
                let start = j;
                while j < bytes.len()
                    && bytes[j] != b'/'
                    && bytes[j] != b'\\'
                    && bytes[j] != b'"'
                    && bytes[j] != b'\''
                    && j - start < 32
                {
                    j += 1;
                }
                let token = &body[start..j];
                if token.len() >= 8 && token[..8].chars().all(|c| c.is_ascii_hexdigit()) {
                    return Some(token[..8].to_string());
                }
            }
        }
        i += 1;
    }
    None
}

fn extract_js_url_from_html(html: &str) -> Option<String> {
    for key in ["\"jsUrl\":\"", "\"PLAYER_JS_URL\":\"", "jsUrl:\"", "PLAYER_JS_URL:\""] {
        if let Some(pos) = html.find(key) {
            let rest = &html[pos + key.len()..];
            let end = rest.find('"')?;
            let raw = &rest[..end];
            if raw.contains("base.js") || raw.contains("player") {
                let cleaned = raw.replace("\\/", "/").replace("\\u0026", "&");
                return Some(cleaned);
            }
        }
    }
    None
}

fn normalize_player_js_url(raw: &str) -> Option<(String, String)> {
    let joined = if raw.starts_with("//") {
        format!("https:{raw}")
    } else if raw.starts_with('/') {
        format!("https://www.youtube.com{raw}")
    } else if raw.starts_with("https://") {
        raw.to_string()
    } else {
        return None;
    };
    let parsed = url::Url::parse(&joined).ok()?;
    let host = parsed.host_str()?;
    if !matches!(host, "www.youtube.com" | "music.youtube.com") {
        return None;
    }
    let pid = extract_player_id_from_path(parsed.path())?;
    Some((pid, joined))
}

fn extract_player_id_from_path(path: &str) -> Option<String> {
    let marker = "/s/player/";
    let rest = path.strip_prefix(marker)?;
    let id = rest.split('/').next()?.trim();
    if id.len() >= 8 && id.chars().take(8).all(|c| c.is_ascii_hexdigit()) {
        Some(id[..8].to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Raw synthetic player matching the EJS extractor's structural patterns:
    // 2 top-level statements, IIFE block, string pool with set/alr/yes, and a solver
    // function containing a `("alr","yes")` call.
    fn fixture_player() -> String {
        let mut pool = vec!["x".to_string(); 501];
        pool[0] = "set".into();
        pool[3] = "alr".into();
        pool[4] = "yes".into();
        let pool_json = serde_json::to_string(&pool).unwrap();
        format!(
            r#""use strict";
(function(){{
  var pool = {pool_json};
  var helper = {{ check: function() {{}}, register: function() {{}} }};
  function Box(p) {{ this._p = p; }}
  Box.prototype.get = function(k) {{ return this._p[k] || ""; }};
  Box.prototype.set = function(k, v) {{ this._p[k] = v; }};
  Box.prototype.transform = function() {{
    var v = this.get("n");
    this.set("n", "solved_" + v.length + "_" + this.get("s").toUpperCase());
  }};
  var solver = function(url, sp, sig) {{
    helper.check("alr", "yes");
    return new Box({{ s: "sigval" }});
  }};
  helper.register(solver);
}})();"#
        )
    }

    #[test]
    fn extracts_and_solves_n_with_bundled_ejs_quickjs() {
        let mut solver = PlayerJsSolver::new(std::env::temp_dir().join("kordwin-js-solver-test"));
        solver.code = Some(fixture_player());
        let solved = solver.solve_n("abc123").expect("solve n");
        assert_eq!(solved, "solved_6_SIGVAL");
        let debug = format!("{solved:?}");
        assert!(!debug.contains("abc123"));
    }

    #[test]
    fn test_helpers_for_errors_and_urls() {
        assert_eq!(summarize_js_error("boom\nstack"), "boom");
        assert_eq!(sanitize_net("error https://x.test/?secret=1 timeout"), "error timeout");
        let iframe = r#"var a="/s/player/abcd1234/player_ias.vflset/en_US/base.js";"#;
        assert_eq!(extract_player_id_from_iframe(iframe).as_deref(), Some("abcd1234"));
        let escaped = r#"x = "player\/deadbeef\/player_ias";"#;
        assert_eq!(extract_player_id_from_iframe(escaped).as_deref(), Some("deadbeef"));
        let html = r#"ytcfg.set({"PLAYER_JS_URL":"\/s\/player\/0123abcd\/player_ias.vflset\/en_US\/base.js"});"#;
        let raw = extract_js_url_from_html(html).unwrap();
        assert_eq!(raw, "/s/player/0123abcd/player_ias.vflset/en_US/base.js");
        let (pid, norm) = normalize_player_js_url(&raw).unwrap();
        assert_eq!(pid, "0123abcd");
        assert!(norm.starts_with("https://www.youtube.com/s/player/0123abcd/"));
        assert!(normalize_player_js_url("https://evil.test/s/player/abcd1234/base.js").is_none());
        assert!(normalize_player_js_url("javascript:alert(1)").is_none());
    }
}