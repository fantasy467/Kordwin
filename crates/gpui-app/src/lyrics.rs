//! Lyrics line parsing and active-line timing (P9-R3).
//! Supports timestamped LRC lines (`[mm:ss.xx]`) when the response provides
//! them; otherwise lines advance smoothly and evenly over the track duration.

#[derive(Clone, Debug, PartialEq)]
pub struct LyricLine {
    pub time_secs: f64,
    pub timed: bool,
    pub text: String,
}

fn parse_timestamp(prefix: &str) -> Option<f64> {
    let inner = prefix.strip_prefix('[')?.strip_suffix(']')?;
    let mut parts = inner.split(':');
    let mm: f64 = parts.next()?.trim().parse().ok()?;
    let sec: f64 = parts.next()?.trim().parse().ok()?;
    if parts.next().is_some() || !sec.is_finite() || sec < 0.0 || mm < 0.0 {
        return None;
    }
    Some(mm * 60.0 + sec)
}

pub fn parse_lyrics(text: &str, duration_secs: f64) -> Vec<LyricLine> {
    let duration = if duration_secs.is_finite() && duration_secs > 0.0 {
        duration_secs
    } else {
        0.0
    };
    let mut raw: Vec<(Option<f64>, String)> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(end) = trimmed.strip_prefix('[').and_then(|s| s.find(']')) {
            let prefix = &trimmed[..=end + 1];
            if let Some(t) = parse_timestamp(prefix) {
                let rest = trimmed[end + 2..].trim();
                if !rest.is_empty() {
                    raw.push((Some(t), rest.to_string()));
                }
                continue;
            }
        }
        raw.push((None, trimmed.to_string()));
    }
    let any_timed = raw.iter().any(|(t, _)| t.is_some());
    let total = raw.len();
    let mut out: Vec<LyricLine> = raw
        .into_iter()
        .enumerate()
        .map(|(ix, (time, text))| {
            if any_timed {
                let t = time.unwrap_or_else(|| {
                    if total > 1 {
                        duration * ix as f64 / total as f64
                    } else {
                        0.0
                    }
                });
                LyricLine {
                    time_secs: t,
                    timed: time.is_some(),
                    text,
                }
            } else {
                LyricLine {
                    time_secs: if total > 0 {
                        duration * ix as f64 / total as f64
                    } else {
                        0.0
                    },
                    timed: false,
                    text,
                }
            }
        })
        .collect();
    if any_timed {
        out.sort_by(|a, b| {
            a.time_secs
                .partial_cmp(&b.time_secs)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }
    out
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
    fn mixed_untimed_lines_keep_place_with_even_times() {
        let text = "[00:05.00] A\nB\n[00:15.00] C";
        let lines = parse_lyrics(text, 60.0);
        assert_eq!(lines[0].text, "A");
        assert_eq!(lines[1].text, "C");
        assert_eq!(lines[2].text, "B");
        assert!(lines[2].time_secs > 0.0 && lines[2].time_secs < 60.0);
    }
}
