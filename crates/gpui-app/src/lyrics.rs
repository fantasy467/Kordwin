//! Lyrics parsing, multi-language merging and active-line timing (P9-R3 / P9-R21).
//!
//! Supports standard LRC (`[mm:ss.xx]`), NetEase YRC (`[start,duration](word...)`),
//! `[offset:]` metadata, plain-text fallback and separate translation / romanization
//! tracks merged onto the original lines. JSON credit rows emitted by some providers
//! are ignored (never shown as lyric lines).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq)]
pub struct LyricLine {
    pub time_secs: f64,
    pub end_secs: Option<f64>,
    pub timed: bool,
    pub text: String,
    /// P9-R19/R21 Cirrus-style secondary lyric layers; omitted when absent.
    pub romanization: Option<String>,
    pub translation: Option<String>,
}

/// Fetch result cached by `Services` (memory + disk). `status` is one of
/// `ok`, `empty`, `instrumental`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LyricsDoc {
    pub source: String,
    pub status: String,
    pub original: String,
    #[serde(default)]
    pub translation: Option<String>,
    #[serde(default)]
    pub romanization: Option<String>,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub instrumental: bool,
    #[serde(default)]
    pub detail: String,
}

impl LyricsDoc {
    pub fn is_empty(&self) -> bool {
        self.original.trim().is_empty()
            && self
                .translation
                .as_deref()
                .map(str::trim)
                .unwrap_or("")
                .is_empty()
            && self
                .romanization
                .as_deref()
                .map(str::trim)
                .unwrap_or("")
                .is_empty()
    }
}

#[derive(Clone, Debug, Default)]
struct ParsedTrack {
    lines: Vec<(f64, Option<f64>, String)>,
    offset_ms: i64,
    word_timed: bool,
    malformed: usize,
    instrumental: bool,
}

fn parse_timestamp(inner: &str) -> Option<f64> {
    let mut parts = inner.split(':');
    let mm: f64 = parts.next()?.trim().parse().ok()?;
    let sec: f64 = parts.next()?.trim().parse().ok()?;
    if parts.next().is_some() || !sec.is_finite() || sec < 0.0 || mm < 0.0 {
        return None;
    }
    Some(mm * 60.0 + sec)
}

fn parse_bracket_ts(inner: &str) -> Option<f64> {
    // `mm:ss`, `mm:ss.xx`, `mm:ss:xx` (some LRC files use ':' for fraction).
    if let Some(v) = parse_timestamp(inner) {
        return Some(v);
    }
    let mut parts = inner.split(':');
    let mm: f64 = parts.next()?.trim().parse().ok()?;
    let ss: f64 = parts.next()?.trim().parse().ok()?;
    let frac = parts.next();
    if parts.next().is_some() || frac.is_none() {
        return None;
    }
    let f = frac?.trim();
    if f.is_empty() || !f.chars().all(|c| c.is_ascii_digit()) || ss < 0.0 || mm < 0.0 {
        return None;
    }
    let frac_val = f.parse::<f64>().ok()? / 10f64.powi(f.len() as i32);
    Some(mm * 60.0 + ss + frac_val)
}

fn parse_yrc_line(row: &str) -> Option<(f64, Option<f64>, String, bool)> {
    // NetEase YRC: `[lineStartMs,lineDurationMs](wordStart,wordDur,0)word...`
    let rest = row.strip_prefix('[')?;
    let end = rest.find(']')?;
    let header = &rest[..end];
    let mut it = header.split(',');
    let start: f64 = it.next()?.trim().parse().ok()?;
    let dur: f64 = it.next()?.trim().parse().ok()?;
    if it.next().is_some() || !start.is_finite() || start < 0.0 || dur <= 0.0 {
        return None;
    }
    let body = &rest[end + 1..];
    if body.is_empty() {
        return Some((
            start / 1000.0,
            Some((start + dur) / 1000.0),
            String::new(),
            true,
        ));
    }
    let mut out = String::new();
    let mut at = 0usize;
    while let Some(open_rel) = body[at..].find('(') {
        let open = at + open_rel;
        let close_rel = body[open..].find(')')?;
        let close = open + close_rel;
        if open > at {
            out.push_str(&body[at..open]);
        }
        let next = body[close + 1..]
            .find('(')
            .map(|r| close + 1 + r)
            .unwrap_or(body.len());
        out.push_str(&body[close + 1..next]);
        at = next;
    }
    if at < body.len() {
        out.push_str(&body[at..]);
    }
    Some((
        start / 1000.0,
        Some((start + dur) / 1000.0),
        out.trim().to_string(),
        true,
    ))
}

fn strip_credit_json(row: &str) -> Option<String> {
    // Some NetEase responses include JSON credit rows like
    // {"t":-1000,"c":[{"tx":"作词: "},{"tx":"..."}]} — not lyric lines.
    if !row.starts_with('{') {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(row).ok()?;
    if let Some(arr) = v.get("c").and_then(|c| c.as_array()) {
        if arr.len() > 128 {
            return Some(String::new());
        }
        let mut s = String::new();
        for part in arr {
            if let Some(t) = part.get("tx").and_then(|x| x.as_str()) {
                s.push_str(t);
            }
        }
        return Some(s);
    }
    Some(String::new())
}

fn parse_track(text: &str) -> ParsedTrack {
    let mut out = ParsedTrack::default();
    if text.trim().is_empty() {
        return out;
    }
    let mut rows: Vec<String> = text.lines().map(|l| l.trim().to_string()).collect();
    if rows.len() > 10000 {
        rows.truncate(10000);
        out.malformed += 1;
    }
    for row in rows {
        if row.is_empty() {
            continue;
        }
        if row.starts_with('{') {
            // Credit JSON rows are metadata: ignore for display, but count as parsed.
            let _ = strip_credit_json(&row);
            continue;
        }
        // `[offset:+/-ms]`
        let lower = row.to_ascii_lowercase();
        if lower.starts_with("[offset:") && row.ends_with(']') {
            let inner = &row[8..row.len() - 1];
            if let Ok(v) = inner.trim().parse::<i64>() {
                out.offset_ms = v.clamp(-604_800_000, 604_800_000);
            } else {
                out.malformed += 1;
            }
            continue;
        }
        // Other metadata tags `[ti:] [ar:] [al:] [by:] [re:] [ve:] [length:]`.
        if row.starts_with('[') && row.ends_with(']') && !row.contains(':') {
            // Could be a plain bracketed line; fall through.
        } else if row.starts_with('[') {
            if let Some(end) = row.find(']') {
                let key = row[1..end]
                    .split(':')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if matches!(
                    key.as_str(),
                    "ti" | "ar" | "al" | "by" | "re" | "ve" | "length" | "tool"
                ) {
                    continue;
                }
            }
        }
        // YRC word-timed line.
        if let Some((s, e, txt, word)) = parse_yrc_line(&row) {
            out.lines.push((s, e, txt));
            out.word_timed = true;
            continue;
        }
        // Standard LRC: one or more `[mm:ss.xx]` stamps then text.
        let mut stamps: Vec<f64> = Vec::new();
        let mut rest = row.as_str();
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else { break };
            let inner = &rest[1..end];
            if let Some(t) = parse_bracket_ts(inner) {
                if stamps.len() >= 128 || t > 604_800.0 {
                    stamps.clear();
                    out.malformed += 1;
                    break;
                }
                stamps.push(t);
                rest = &rest[end + 1..];
            } else {
                break;
            }
        }
        if !stamps.is_empty() {
            let text = rest.trim().to_string();
            if text.is_empty() {
                // Keep empty timed lines? They are gaps; skip to avoid blank rows.
                continue;
            }
            for t in stamps {
                out.lines.push((t, None, text.clone()));
            }
        } else if row.starts_with('[') && row.contains(':') {
            // Malformed timestamp/metadata: ignore line.
            out.malformed += 1;
        } else {
            let text = row.trim().to_string();
            if !text.is_empty() {
                if text == "纯音乐，请欣赏" || text.eq_ignore_ascii_case("instrumental") {
                    out.instrumental = true;
                }
                out.lines.push((0.0, None, text));
            }
        }
    }
    let any_timed = out.lines.iter().any(|(t, _, _)| *t > 0.0 || out.word_timed);
    if any_timed {
        out.lines
            .sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        // Infer end from next distinct start; preserve same-time duet rows.
        let mut next: Option<f64> = None;
        let mut current: Option<f64> = None;
        for item in out.lines.iter_mut().rev() {
            let t = item.0;
            if current.map(|c| (c - t).abs() > 1e-6).unwrap_or(true) {
                next = current;
                current = Some(t);
            }
            if item.1.is_none() {
                item.1 = next;
            }
        }
    }
    out
}

fn pick_secondary(
    orig: &[(f64, Option<f64>, String)],
    orig_timed: bool,
    sec: &[(f64, Option<f64>, String)],
) -> Vec<Option<String>> {
    let mut out = vec![None; orig.len()];
    if sec.is_empty() || orig.is_empty() {
        return out;
    }
    let sec_timed = sec.iter().any(|(t, _, _)| *t > 0.0);
    if orig_timed && sec_timed {
        for (i, (ot, _, _)) in orig.iter().enumerate() {
            // Exact/near timestamp match (within 250ms); multiple rows at the
            // same timestamp are concatenated (e.g. split translation lines).
            let mut best: Option<(f64, Vec<String>)> = None;
            for (st, _, txt) in sec {
                let d = (st - ot).abs();
                if d <= 0.25 {
                    match &mut best {
                        Some((bd, v)) if d <= *bd + 1e-6 => {
                            if d < *bd - 1e-6 {
                                v.clear();
                            }
                            if !txt.trim().is_empty() {
                                v.push(txt.trim().to_string());
                            }
                            *bd = d.min(*bd);
                        }
                        None => best = Some((d, vec![txt.trim().to_string()])),
                        _ => {}
                    }
                }
            }
            if let Some((_, v)) = best {
                let joined = v
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" / ");
                if !joined.is_empty() {
                    out[i] = Some(joined);
                }
            }
        }
    } else {
        // Plain secondary track: align non-empty rows by ordinal index.
        let mut si = 0usize;
        for (i, (_, _, txt)) in orig.iter().enumerate() {
            if txt.trim().is_empty() {
                continue;
            }
            while si < sec.len() && sec[si].2.trim().is_empty() {
                si += 1;
            }
            if si < sec.len() {
                let s = sec[si].2.trim().to_string();
                if !s.is_empty() {
                    out[i] = Some(s);
                }
                si += 1;
            }
        }
    }
    out
}

pub fn parse_lyrics_doc(doc: &LyricsDoc, duration_secs: f64) -> Vec<LyricLine> {
    let duration = if duration_secs.is_finite() && duration_secs > 0.0 {
        duration_secs
    } else {
        0.0
    };
    let orig = parse_track(&doc.original);
    let trans = doc
        .translation
        .as_deref()
        .map(parse_track)
        .unwrap_or_default();
    let roma = doc
        .romanization
        .as_deref()
        .map(parse_track)
        .unwrap_or_default();
    let orig_timed = orig.word_timed || orig.lines.iter().any(|(t, _, _)| *t > 0.0);
    let shift = orig.offset_ms as f64 / 1000.0;
    let trans_vec = pick_secondary(&orig.lines, orig_timed, &trans.lines);
    let roma_vec = pick_secondary(&orig.lines, orig_timed, &roma.lines);
    let total = orig.lines.len();
    let mut out: Vec<LyricLine> = orig
        .lines
        .into_iter()
        .enumerate()
        .map(|(ix, (raw_t, end, text))| {
            let (time_secs, timed, end_secs) = if orig_timed {
                // Positive LRC `[offset:]` advances the lyric (display earlier).
                let t = (raw_t - shift).max(0.0);
                let e = end.map(|x| (x - shift).max(0.0));
                (t, true, e)
            } else {
                let t = if total > 0 {
                    duration * ix as f64 / total as f64
                } else {
                    0.0
                };
                (t, false, None)
            };
            LyricLine {
                time_secs,
                end_secs,
                timed,
                text,
                romanization: roma_vec[ix].clone(),
                translation: trans_vec[ix].clone(),
            }
        })
        .collect();
    if orig_timed {
        out.sort_by(|a, b| {
            a.time_secs
                .partial_cmp(&b.time_secs)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }
    out
}

pub fn parse_lyrics(text: &str, duration_secs: f64) -> Vec<LyricLine> {
    parse_lyrics_doc(
        &LyricsDoc {
            source: "inline".into(),
            status: "ok".into(),
            original: text.to_string(),
            ..Default::default()
        },
        duration_secs,
    )
}

pub fn active_line_index(lines: &[LyricLine], pos_secs: f64, duration_secs: f64) -> usize {
    if lines.is_empty() {
        return 0;
    }
    let pos = if pos_secs.is_finite() && pos_secs > 0.0 {
        pos_secs
    } else {
        0.0
    };
    if lines.iter().any(|l| l.timed) {
        let mut idx = 0usize;
        for (ix, line) in lines.iter().enumerate() {
            if !line.timed {
                continue;
            }
            if line.time_secs <= pos + 0.12 {
                idx = ix;
            } else {
                break;
            }
        }
        idx.min(lines.len() - 1)
    } else if duration_secs.is_finite() && duration_secs > 0.0 {
        ((pos / duration_secs).clamp(0.0, 0.999_999) * lines.len() as f64) as usize
    } else {
        0
    }
}

/// Lightweight metadata probe used by providers before choosing a track.
/// Returns `(display_line_count, has_timing)`.
pub fn parse_track_meta(text: &str) -> (usize, bool) {
    let t = parse_track(text);
    let n = t
        .lines
        .iter()
        .filter(|(_, _, s)| !s.trim().is_empty())
        .count();
    let timed = t.word_timed || t.lines.iter().any(|(ts, _, _)| *ts > 0.0);
    (n, timed)
}

pub fn timed_count(lines: &[LyricLine]) -> usize {
    lines.iter().filter(|l| l.timed).count()
}

pub fn romanization_count(lines: &[LyricLine]) -> usize {
    lines
        .iter()
        .filter(|l| {
            l.romanization
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
        })
        .count()
}

pub fn translation_count(lines: &[LyricLine]) -> usize {
    lines
        .iter()
        .filter(|l| {
            l.translation
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamped_lrc_uses_exact_times_and_sorts() {
        let text = "[00:10.50] 第二行\n[00:02.00] 第一行\n[00:20.00] 第三行";
        let lines = parse_lyrics(text, 180.0);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].text, "第一行");
        assert!(lines[0].timed);
        assert_eq!(lines[0].end_secs, Some(10.5));
        assert_eq!(active_line_index(&lines, 0.0, 180.0), 0);
        assert_eq!(active_line_index(&lines, 3.0, 180.0), 0);
        assert_eq!(active_line_index(&lines, 11.0, 180.0), 1);
        assert_eq!(active_line_index(&lines, 25.0, 180.0), 2);
    }

    #[test]
    fn untimed_lines_advance_smoothly_by_duration() {
        let text = "第一行\n第二行\n第三行\n第四行";
        let lines = parse_lyrics(text, 120.0);
        assert!(!lines.iter().any(|l| l.timed));
        assert_eq!(lines[1].time_secs, 30.0);
        assert_eq!(active_line_index(&lines, 0.0, 120.0), 0);
        assert_eq!(active_line_index(&lines, 31.0, 120.0), 1);
        assert_eq!(active_line_index(&lines, 95.0, 120.0), 3);
        assert_eq!(active_line_index(&lines, 999.0, 120.0), 3);
    }

    #[test]
    fn empty_text_and_unknown_duration_are_safe() {
        assert!(parse_lyrics("  \n\n", 120.0).is_empty());
        let lines = parse_lyrics("一\n二", 0.0);
        assert_eq!(lines.len(), 2);
        assert_eq!(active_line_index(&lines, 10.0, 0.0), 0);
        assert_eq!(active_line_index(&[], 1.0, 1.0), 0);
    }

    #[test]
    fn mixed_untimed_lines_do_not_panic_and_timed_lines_sort() {
        let text = "[00:05.00] A\nB\n[00:15.00] C";
        let lines = parse_lyrics(text, 60.0);
        assert_eq!(lines.len(), 3);
        let a = lines.iter().find(|l| l.text == "A").unwrap();
        let c = lines.iter().find(|l| l.text == "C").unwrap();
        assert_eq!(a.time_secs, 5.0);
        assert_eq!(c.time_secs, 15.0);
        assert!(lines.iter().any(|l| l.text == "B"));
    }

    #[test]
    fn multi_language_merge_supports_translation_and_romanization() {
        let doc = LyricsDoc {
            source: "test".into(),
            status: "ok".into(),
            original: "[00:05.00] 君の名は\n[00:10.00] 忘れない".into(),
            translation: Some("[00:05.00] 你的名字\n[00:10.00] 不会忘记".into()),
            romanization: Some("[00:05.00] kimi no na wa\n[00:10.00] wasurenai".into()),
            ..Default::default()
        };
        let lines = parse_lyrics_doc(&doc, 60.0);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "君の名は");
        assert_eq!(lines[0].translation.as_deref(), Some("你的名字"));
        assert_eq!(lines[0].romanization.as_deref(), Some("kimi no na wa"));
        assert_eq!(lines[1].translation.as_deref(), Some("不会忘记"));
        assert_eq!(romanization_count(&lines), 2);
        assert_eq!(translation_count(&lines), 2);
    }

    #[test]
    fn legacy_timestamp_with_colon_fraction_and_offset() {
        let doc = LyricsDoc {
            source: "test".into(),
            original: "[offset:500]\n[00:01:50] hello\n[00:03:000] world".into(),
            ..Default::default()
        };
        let lines = parse_lyrics_doc(&doc, 30.0);
        assert_eq!(lines.len(), 2);
        // positive offset advances by 0.5s
        assert!((lines[0].time_secs - 1.0).abs() < 1e-6);
        assert!((lines[1].time_secs - 2.5).abs() < 1e-6);
    }

    #[test]
    fn yrc_word_timing_is_parsed_and_json_credits_ignored() {
        let text = "{\"t\":-1000,\"c\":[{\"tx\":\"作词: \"},{\"tx\":\"某人\"}]}\n[12000,3000](0,500,0)你(500,500,0)好";
        let lines = parse_lyrics(text, 30.0);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "你好");
        assert_eq!(lines[0].time_secs, 12.0);
        assert_eq!(lines[0].end_secs, Some(15.0));
    }

    #[test]
    fn plain_secondary_track_aligns_by_index() {
        let doc = LyricsDoc {
            source: "test".into(),
            original: "one\ntwo\nthree".into(),
            translation: Some("一\n二\n三".into()),
            ..Default::default()
        };
        let lines = parse_lyrics_doc(&doc, 30.0);
        assert_eq!(lines[1].translation.as_deref(), Some("二"));
    }
}
