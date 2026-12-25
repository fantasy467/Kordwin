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
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const SOLVER_LIB: &str = include_str!("../assets/yt_solver_lib.min.js");
const SOLVER_CORE: &str = include_str!("../assets/yt_solver_core.min.js");

struct SendJs<T>(Box<T>);
// rquickjs without its `parallel` feature marks Context !Send; every access here is
// serialized by WARM_JS's mutex, so moving the boxed context as part of that state is sound.
unsafe impl<T> Send for SendJs<T> {}
impl<T> std::ops::Deref for SendJs<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

struct WarmJs {
    _rt: SendJs<JsRuntime>,
    ctx: SendJs<JsContext>,
    pre: String,
}

static WARM_JS: Mutex<Option<WarmJs>> = Mutex::new(None);

fn bootstrap_script() -> String {
    format!(
        "{SOLVER_LIB}\n\
function require(name) {{\n  const result = (lib?.lib ?? lib)[name];\n  if (!result) {{\n    throw `Missing library: ${{name}}`;\n  }}\n  return result;\n}}\n\
if (typeof globalThis.structuredClone !== \"function\") {{\n  globalThis.structuredClone = function(x) {{ return JSON.parse(JSON.stringify(x)); }};\n}}\n\
{SOLVER_CORE}\n\
globalThis.__kwPrepare = function() {{\n  globalThis.__kwFns = {{ n: null, sig: null }};\n  Function(\"_result\", globalThis.__kwPre)(globalThis.__kwFns);\n}};\n\
globalThis.__kwSolvePre = function(kind, raw) {{\n  try {{\n    const fn = globalThis.__kwFns && globalThis.__kwFns[kind];\n    if (!fn) throw new Error(\"Failed to extract \" + kind + \" function\");\n    const data = {{}}; data[raw] = fn(raw);\n    return JSON.stringify({{ ok: true, data: {{ type: \"result\", responses: [{{ type: \"result\", data: data }}] }} }});\n  }} catch (e) {{ return JSON.stringify({{ ok: false, error: String(e), stack: e && e.stack ? String(e.stack) : \"\" }}); }}\n}};"
    )
}

/// Keep one preprocessed QuickJS context alive process-wide so click-time sig/n
/// solves do not rebuild the runtime or re-parse the player bundle every time.
fn install_warm_pre(pre: &str) -> Result<()> {
    let mut guard = WARM_JS.lock().unwrap_or_else(|e| e.into_inner());
    if guard.as_ref().is_some_and(|w| w.pre == pre) {
        return Ok(());
    }
    if guard.is_none() {
        let rt = Box::new(JsRuntime::new().context("init warm QuickJS runtime")?);
        rt.set_memory_limit(512 * 1024 * 1024);
        rt.set_max_stack_size(8 * 1024 * 1024);
        let ctx = Box::new(JsContext::full(&rt).context("init warm QuickJS context")?);
        ctx.with(|ctx| ctx.eval::<(), _>(bootstrap_script()))
            .map_err(|e| {
                anyhow!(
                    "warm_quickjs_bootstrap: {}",
                    summarize_js_error(&format!("{e}"))
                )
            })?;
        *guard = Some(WarmJs {
            _rt: SendJs(rt),
            ctx: SendJs(ctx),
            pre: String::new(),
        });
    }
    let warm = guard.as_mut().expect("warm js");
    let quoted = serde_json::to_string(pre)?;
    warm.ctx
        .with(|ctx| {
            ctx.eval::<(), _>(format!(
                "globalThis.__kwPre = {quoted}; globalThis.__kwPrepare();"
            ))
        })
        .map_err(|e| anyhow!("warm_quickjs_pre: {}", summarize_js_error(&format!("{e}"))))?;
    warm.pre = pre.to_string();
    Ok(())
}

fn warm_solve(kind: &str, raw: &str, pre: &str) -> Result<(String, Option<String>)> {
    install_warm_pre(pre)?;
    let guard = WARM_JS.lock().unwrap_or_else(|e| e.into_inner());
    let warm = guard.as_ref().ok_or_else(|| anyhow!("warm_js_missing"))?;
    let script = format!(
        "__kwSolvePre({}, {})",
        serde_json::to_string(kind)?,
        serde_json::to_string(raw)?
    );
    let output: String = warm
        .ctx
        .with(|ctx| ctx.eval(script))
        .map_err(|e| anyhow!("quickjs_eval: {}", summarize_js_error(&format!("{e}"))))?;
    drop(guard);
    parse_solve_output(&output, raw)
}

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
    preprocessed: Option<String>,
    meta: Option<PlayerJsMeta>,
    sts: Option<u64>,
}

impl PlayerJsSolver {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            code: None,
            preprocessed: None,
            meta: None,
            sts: None,
        }
    }

    pub fn sts(&self) -> Option<u64> {
        self.sts
    }

    pub fn preprocessed_len(&self) -> usize {
        self.preprocessed.as_ref().map(|p| p.len()).unwrap_or(0)
    }

    fn latest_js(&self) -> PathBuf {
        self.cache_dir.join("player_js_latest.js")
    }

    fn latest_preprocessed(&self) -> PathBuf {
        self.cache_dir.join("player_js_latest.preprocessed.js")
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
        js_url_hint: Option<&str>,
    ) -> Result<PlayerJsMeta> {
        if !refresh {
            if let (Some(code), Some(meta)) = (self.code.as_ref(), self.meta.as_ref()) {
                if code.len() >= 50_000 {
                    log::info!(
                        "player_js cache=hit source=memory player_id={} bytes={} sts={} refresh=false",
                        meta.player_id,
                        meta.bytes,
                        self.sts.map(|v| v.to_string()).unwrap_or_else(|| "none".into())
                    );
                    return Ok(meta.clone());
                }
            }
            if let (Ok(code), Ok(meta_raw)) = (
                std::fs::read_to_string(self.latest_js()),
                std::fs::read_to_string(self.latest_meta()),
            ) {
                if code.len() >= 50_000 {
                    if let Ok(meta) = serde_json::from_str::<PlayerJsMeta>(&meta_raw) {
                        if meta.bytes == code.len() {
                            self.sts = extract_sts_from_player_js(&code);
                            self.preprocessed = std::fs::read_to_string(self.latest_preprocessed())
                                .ok()
                                .filter(|p| p.len() > 1_000);
                            self.code = Some(code);
                            self.meta = Some(meta.clone());
                            log::info!(
                                "player_js cache=hit source=disk player_id={} bytes={} sts={} preprocessed_cache={} refresh=false",
                                meta.player_id,
                                meta.bytes,
                                self.sts.map(|v| v.to_string()).unwrap_or_else(|| "none".into()),
                                self.preprocessed.as_ref().map(|p| p.len().to_string()).unwrap_or_else(|| "none".into())
                            );
                            return Ok(meta);
                        }
                    }
                }
            }
        }

        let fetched = fetch_player_js(egress, video_id, js_url_hint).await?;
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
        let _ = std::fs::remove_file(self.latest_preprocessed());
        self.preprocessed = None;
        self.sts = extract_sts_from_player_js(&fetched.code);
        let mut wrote_cache = false;
        if std::fs::write(self.latest_js(), &fetched.code).is_ok() {
            if let Ok(meta_json) = serde_json::to_string(&meta) {
                wrote_cache = std::fs::write(self.latest_meta(), meta_json).is_ok();
            }
        }
        log::info!(
            "player_js cache=miss source={} player_id={} bytes={} sts={} refresh={} cached_to_disk={}",
            fetched.source,
            meta.player_id,
            bytes,
            self.sts.map(|v| v.to_string()).unwrap_or_else(|| "none".into()),
            refresh,
            wrote_cache
        );
        self.code = Some(fetched.code);
        self.meta = Some(meta.clone());
        Ok(meta)
    }

    /// Generate/load the EJS-preprocessed player bundle once and persist it. This
    /// is the expensive step (~seconds on cold QuickJS); background prewarm keeps
    /// the first click on the preprocessed fast path.
    pub fn preprocess(&mut self) -> Result<()> {
        if self.preprocessed.is_some() {
            return Ok(());
        }
        let Some(code) = self.code.as_deref() else {
            return Err(anyhow!("player_js_not_loaded"));
        };
        let input = json!({
            "type": "player",
            "player": code,
            "requests": [],
            "output_preprocessed": true,
        });
        let wrapped = self.eval_payload(&input)?;
        let pre = wrapped
            .get("preprocessed_player")
            .and_then(|x| x.as_str())
            .ok_or_else(|| anyhow!("preprocess_missing_output"))?;
        if pre.len() < 1_000 {
            return Err(anyhow!("preprocess_too_small"));
        }
        let _ = std::fs::create_dir_all(&self.cache_dir);
        let _ = std::fs::write(self.latest_preprocessed(), pre);
        self.preprocessed = Some(pre.to_string());
        install_warm_pre(pre)?;
        Ok(())
    }

    fn eval_payload(&self, input: &Value) -> Result<Value> {
        let input_json = serde_json::to_string(input)?;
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
            let stack = wrapped.get("stack").and_then(|x| x.as_str()).unwrap_or("");
            let combined = if stack.is_empty() {
                err.to_string()
            } else {
                format!("{err} @ {}", stack.replace('\n', " | "))
            };
            return Err(anyhow!("solver_threw: {}", summarize_js_error(&combined)));
        }
        wrapped
            .get("data")
            .cloned()
            .ok_or_else(|| anyhow!("solver_missing_data"))
    }

    /// Solve one n challenge using the loaded player JS (raw or cached preprocessed).
    pub fn solve_n(&mut self, raw_n: &str) -> Result<String> {
        if raw_n.is_empty() {
            return Err(anyhow!("n_challenge_empty"));
        }
        let (solved, used_pre) = self.solve_challenge(raw_n, "n")?;
        if solved.is_empty() {
            return Err(anyhow!("solver_empty_result"));
        }
        if solved.starts_with("enhanced_except_") || solved.ends_with(raw_n) {
            return Err(anyhow!("solver_rejected_result"));
        }
        log::info!(
            "n_param solved=true input_len={} output_len={} preprocessed_cache={}",
            raw_n.len(),
            solved.len(),
            if used_pre { "hit" } else { "miss" }
        );
        Ok(solved)
    }

    /// Decipher a signatureCipher `s` challenge using the same loaded player JS.
    pub fn solve_sig(&mut self, raw_s: &str) -> Result<String> {
        if raw_s.is_empty() {
            return Err(anyhow!("sig_challenge_empty"));
        }
        let (solved, used_pre) = self.solve_challenge(raw_s, "sig")?;
        if solved.is_empty() {
            return Err(anyhow!("sig_solver_empty_result"));
        }
        log::info!(
            "sig_param solved=true input_len={} output_len={} preprocessed_cache={}",
            raw_s.len(),
            solved.len(),
            if used_pre { "hit" } else { "miss" }
        );
        Ok(solved)
    }

    fn solve_challenge(&mut self, raw: &str, kind: &str) -> Result<(String, bool)> {
        if self.code.is_none() {
            return Err(anyhow!("player_js_not_loaded"));
        }
        let cached_pre = self.preprocessed.clone();
        let used_pre = cached_pre.is_some();
        let (solved, new_pre) = match self.solve_once(raw, kind, cached_pre.as_deref()) {
            Ok(v) => v,
            Err(e) if cached_pre.is_some() => {
                log::warn!(
                    "player_js preprocessed_failed type={} error={} retry=raw",
                    kind,
                    summarize_js_error(&e.to_string())
                );
                let _ = std::fs::remove_file(self.latest_preprocessed());
                self.preprocessed = None;
                let (solved, new_pre) = self.solve_once(raw, kind, None)?;
                (solved, new_pre)
            }
            Err(e) => return Err(e),
        };
        if let Some(pre) = new_pre {
            if pre.len() > 1_000 {
                let _ = std::fs::write(self.latest_preprocessed(), &pre);
                self.preprocessed = Some(pre);
            }
        }
        Ok((solved, used_pre))
    }

    fn solve_once(
        &self,
        raw: &str,
        kind: &str,
        preprocessed: Option<&str>,
    ) -> Result<(String, Option<String>)> {
        let Some(code) = self.code.as_deref() else {
            return Err(anyhow!("player_js_not_loaded"));
        };
        if let Some(pre) = preprocessed {
            return warm_solve(kind, raw, pre);
        }
        let input = json!({
            "type": "player",
            "player": code,
            "requests": [{"type": kind, "challenges": [raw]}],
            "output_preprocessed": true,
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
        parse_solve_output(&output, raw)
    }
}

fn parse_solve_output(output: &str, raw: &str) -> Result<(String, Option<String>)> {
    let wrapped: Value = serde_json::from_str(output).map_err(|e| anyhow!("solver_json: {e}"))?;
    if wrapped.get("ok").and_then(|x| x.as_bool()) != Some(true) {
        let err = wrapped
            .get("error")
            .and_then(|x| x.as_str())
            .unwrap_or("solver_threw");
        let stack = wrapped.get("stack").and_then(|x| x.as_str()).unwrap_or("");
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
        .and_then(|d| d.get(raw))
        .and_then(|x| x.as_str())
        .ok_or_else(|| anyhow!("solver_missing_result"))?
        .to_string();
    let preprocessed = value
        .get("preprocessed_player")
        .and_then(|x| x.as_str())
        .map(str::to_string);
    Ok((solved, preprocessed))
}

/// Extract the player JS `signatureTimestamp` (STS) so the player request matches the JS version.
pub fn extract_sts_from_player_js(code: &str) -> Option<u64> {
    for needle in ["signatureTimestamp", "sts"] {
        let mut rest = code;
        while let Some(pos) = rest.find(needle) {
            let after = &rest[pos + needle.len()..];
            let bytes = after.as_bytes();
            let mut i = 0;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b':' {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                let start = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() && i - start < 8 {
                    i += 1;
                }
                let digits = &after[start..i];
                if (5..=8).contains(&digits.len()) {
                    if let Ok(v) = digits.parse::<u64>() {
                        return Some(v);
                    }
                }
            }
            rest = after;
        }
    }
    None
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

async fn fetch_player_js(
    egress: &Egress,
    video_id: &str,
    js_url_hint: Option<&str>,
) -> Result<FetchedPlayerJs> {
    let mut errors: Vec<String> = Vec::new();

    // 0) Current player response may expose the JS player URL directly.
    if let Some(raw_url) = js_url_hint {
        if let Some((player_id, url)) = normalize_player_js_url(raw_url) {
            match download_player_js(egress, &url).await {
                Ok(code) => {
                    return Ok(FetchedPlayerJs {
                        player_id,
                        code,
                        source: "player_response_jsUrl",
                    });
                }
                Err(e) => errors.push(format!("player_response_js_download={e}")),
            }
        } else {
            errors.push("player_response_js_url_rejected".into());
        }
    }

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
        Err(e) => errors.push(format!(
            "iframe_api_transport={}",
            sanitize_net(&format!("{e:#}"))
        )),
    }

    // 2) Watch page ytcfg jsUrl / PLAYER_JS_URL.
    let watch =
        format!("https://www.youtube.com/watch?v={video_id}&bpctr=9999999999&has_verified=1");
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
        Err(e) => errors.push(format!(
            "watch_transport={}",
            sanitize_net(&format!("{e:#}"))
        )),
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
    for key in [
        "\"jsUrl\":\"",
        "\"PLAYER_JS_URL\":\"",
        "jsUrl:\"",
        "PLAYER_JS_URL:\"",
    ] {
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

/// Find a player JS URL in a player JSON response without logging it.
pub fn extract_js_url_from_player_json(v: &Value) -> Option<String> {
    fn walk(v: &Value, depth: usize) -> Option<String> {
        if depth > 14 {
            return None;
        }
        match v {
            Value::Object(map) => {
                for (k, val) in map {
                    if let Some(s) = val.as_str() {
                        let looks_like_js = s.contains("base.js") || s.contains("/s/player/");
                        if looks_like_js
                            && matches!(
                                k.as_str(),
                                "jsUrl" | "PLAYER_JS_URL" | "js" | "playerJsUrl"
                            )
                        {
                            return Some(s.to_string());
                        }
                    }
                }
                for val in map.values() {
                    if let Some(found) = walk(val, depth + 1) {
                        return Some(found);
                    }
                }
                None
            }
            Value::Array(arr) => arr.iter().find_map(|x| walk(x, depth + 1)),
            _ => None,
        }
    }
    walk(v, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Raw synthetic player fixture lives in tests/fixtures/n_solver_player_fixture.js
    // (501-entry pool with set/alr/yes + Box.prototype get/set/transform; EJS pattern).
    const N_SOLVER_FIXTURE: &str = include_str!("../tests/fixtures/n_solver_player_fixture.js");

    #[test]
    fn extracts_and_solves_n_with_bundled_ejs_quickjs() {
        let mut solver = PlayerJsSolver::new(std::env::temp_dir().join("kordwin-js-solver-test"));
        solver.code = Some(N_SOLVER_FIXTURE.to_string());
        let solved = solver.solve_n("abc123").expect("solve n");
        assert_eq!(solved, "solved_6_SIGVAL");
        assert!(solver
            .preprocessed
            .as_ref()
            .map(|p| p.len() > 1000)
            .unwrap_or(false));
        // Second solve reuses the preprocessed player cache path.
        let solved2 = solver.solve_n("xy").expect("solve n cached");
        assert_eq!(solved2, "solved_2_SIGVAL");
        let debug = format!("{solved:?}");
        assert!(!debug.contains("abc123"));
    }

    #[test]
    fn test_helpers_for_errors_and_urls() {
        assert_eq!(summarize_js_error("boom\nstack"), "boom");
        assert_eq!(
            sanitize_net("error https://x.test/?secret=1 timeout"),
            "error timeout"
        );
        let iframe = r#"var a="/s/player/abcd1234/player_ias.vflset/en_US/base.js";"#;
        assert_eq!(
            extract_player_id_from_iframe(iframe).as_deref(),
            Some("abcd1234")
        );
        let escaped = r#"x = "player\/deadbeef\/player_ias";"#;
        assert_eq!(
            extract_player_id_from_iframe(escaped).as_deref(),
            Some("deadbeef")
        );
        let html = r#"ytcfg.set({"PLAYER_JS_URL":"\/s\/player\/0123abcd\/player_ias.vflset\/en_US\/base.js"});"#;
        let raw = extract_js_url_from_html(html).unwrap();
        assert_eq!(raw, "/s/player/0123abcd/player_ias.vflset/en_US/base.js");
        let (pid, norm) = normalize_player_js_url(&raw).unwrap();
        assert_eq!(pid, "0123abcd");
        assert!(norm.starts_with("https://www.youtube.com/s/player/0123abcd/"));
        assert!(normalize_player_js_url("https://evil.test/s/player/abcd1234/base.js").is_none());
        assert!(normalize_player_js_url("javascript:alert(1)").is_none());
        let player_json = serde_json::json!({
            "streamingData": {"adaptiveFormats": []},
            "assets": {"js": "/s/player/cafebabe/player_ias.vflset/en_US/base.js"}
        });
        assert_eq!(
            extract_js_url_from_player_json(&player_json).as_deref(),
            Some("/s/player/cafebabe/player_ias.vflset/en_US/base.js")
        );
        assert_eq!(
            extract_sts_from_player_js("x={signatureTimestamp: 20518};"),
            Some(20518)
        );
        assert_eq!(
            extract_sts_from_player_js("a=b;sts: 20391, c=1"),
            Some(20391)
        );
        assert_eq!(
            extract_sts_from_player_js("sts: notanumber; status: 12345"),
            None
        );
    }
}
