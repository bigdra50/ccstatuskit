//! Claude usage quotas.
//!
//! Default source: the official `rate_limits` object on stdin (5-hour and
//! 7-day windows). With `scoped = true`, per-model quotas (e.g. Fable) are
//! read from a stale-while-revalidate cache maintained by the
//! `--refresh-usage` background process, which talks to an unofficial
//! endpoint — data is served from disk here, never fetched inline.

use super::quota::{Severity, reset_text};
use crate::config::{Config, UsageConfig, default_cache_dir};
use crate::context::Context;
use crate::probes::Probes;
use crate::refresh::CLAUDE_USAGE;
use crate::segment::Segment;
use chrono::{DateTime, Duration as ChronoDuration, TimeZone, Utc};
use std::time::Duration;

/// Which quota window a reading belongs to. Only weekly windows have a
/// pace: the request is about burning the 7-day quota evenly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Period {
    FiveHour,
    Weekly,
}

struct Window {
    period: Period,
    label: String,
    percent: u32,
    severity: Severity,
    resets_at: Option<DateTime<Utc>>,
}

pub fn render(context: &Context, config: &Config, probes: &dyn Probes) -> Option<Segment> {
    let cfg = &config.usage;
    let live = stdin_windows(context);
    let windows = if cfg.scoped {
        match scoped_windows(cfg, context.version.as_deref()) {
            Some(cached) => prefer_live(cached, live),
            None => live,
        }
    } else {
        live
    };
    let windows: Vec<Window> = windows
        .into_iter()
        .filter(|w| matches_only(&w.label, &cfg.only))
        .collect();
    if windows.is_empty() {
        return None;
    }

    let now = probes.now_utc();
    let mut groups: Vec<(Vec<String>, Option<String>)> = Vec::new();
    let mut color = Severity::Normal;
    for w in &windows {
        let pace = match (cfg.show_pace, w.period, w.resets_at) {
            (true, Period::Weekly, Some(at)) => weekly_pace(at, now),
            _ => None,
        };
        let reset = match (cfg.show_reset, w.resets_at) {
            // The longest Claude window is 7 days.
            (true, Some(at)) => reset_text(at, probes, ChronoDuration::days(8)),
            _ => None,
        };
        let over_pace = pace.is_some_and(|p| w.percent > p);
        color = color.max(if over_pace {
            w.severity.max(Severity::Warning)
        } else {
            w.severity
        });
        let text = window_text(w, pace);
        match groups.last_mut() {
            Some((members, last)) if reset.is_some() && *last == reset => members.push(text),
            _ => groups.push((vec![text], reset)),
        }
    }
    let text = groups
        .into_iter()
        .map(|(members, reset)| {
            let mut text = members.join(" ");
            if let Some(reset) = reset {
                text.push_str(&format!(" \u{2192}{reset}"));
            }
            text
        })
        .collect::<Vec<_>>()
        .join(" \u{b7} ");
    Some(Segment::styled(text, color.style()))
}

/// `wk 50%▾13⚠`: label, percent, the signed distance to `pace` when known,
/// then the threshold mark.
fn window_text(window: &Window, pace: Option<u32>) -> String {
    let delta = match pace {
        Some(p) if window.percent <= p => format!("\u{25be}{}", p - window.percent), // ▾
        Some(p) => format!("\u{25b4}{}", window.percent - p),                        // ▴
        None => String::new(),
    };
    let mark = window.severity.mark();
    format!("{} {}%{}{}", window.label, window.percent, delta, mark)
}

/// Share of the 7-day window already elapsed, in whole percent rounded half
/// up: the usage at which an even burn would land right now. `None` unless
/// 0 < resets_at − now ≤ 7d, the only span in which the window's start
/// (resets_at − 7d) is not in the future or already rolled over.
fn weekly_pace(resets: DateTime<Utc>, now: DateTime<Utc>) -> Option<u32> {
    let week = ChronoDuration::days(7).num_seconds();
    let remaining = resets.signed_duration_since(now).num_seconds();
    if remaining <= 0 || remaining > week {
        return None;
    }
    let elapsed = week - remaining;
    Some(((elapsed * 200 + week) / (2 * week)) as u32)
}

/// Replaces cached windows with the stdin window of the same label, and puts
/// stdin windows the cache lacks in front (5h/wk lead, as in stdin-only
/// output). stdin is rewritten on every render, while the cache only moves
/// when a refresh succeeds; a failing refresh would otherwise freeze 5h/wk
/// indefinitely.
fn prefer_live(cached: Vec<Window>, live: Vec<Window>) -> Vec<Window> {
    let (overrides, mut merged): (Vec<Window>, Vec<Window>) = live
        .into_iter()
        .partition(|l| cached.iter().any(|c| c.label == l.label));
    let mut overrides: Vec<Option<Window>> = overrides.into_iter().map(Some).collect();
    merged.extend(cached.into_iter().map(|window| {
        overrides
            .iter_mut()
            .find(|l| l.as_ref().is_some_and(|l| l.label == window.label))
            .and_then(Option::take)
            .unwrap_or(window)
    }));
    merged
}

fn stdin_windows(context: &Context) -> Vec<Window> {
    let Some(limits) = context.rate_limits.as_ref() else {
        return Vec::new();
    };
    let mut windows = Vec::new();
    let mut push = |period: Period, label: &str, window: &Option<crate::context::RateWindow>| {
        if let Some(w) = window.as_ref() {
            if let Some(percent) = w.used_percentage {
                windows.push(Window {
                    period,
                    label: label.to_string(),
                    percent: percent.round() as u32,
                    severity: Severity::from_percent(percent),
                    resets_at: w
                        .resets_at
                        .and_then(|epoch| Utc.timestamp_opt(epoch, 0).single()),
                });
            }
        }
    };
    push(Period::FiveHour, "5h", &limits.five_hour);
    push(Period::Weekly, "wk", &limits.seven_day);
    windows
}

/// Reads the scoped-quota cache (stale-while-revalidate).
/// Returns `None` (→ stdin fallback) when the cache is missing or unusable.
fn scoped_windows(cfg: &UsageConfig, cc_version: Option<&str>) -> Option<Vec<Window>> {
    let dir = cfg.cache_dir.clone().or_else(default_cache_dir)?;
    let ttl = Duration::from_secs(cfg.cache_ttl.unwrap_or(120));
    let envs = cc_version.map(|version| ("CCSTATUSKIT_CC_VERSION", version));
    let cached = CLAUDE_USAGE.read(&dir, ttl, cfg.auto_refresh, envs.as_slice())?;
    let doc: serde_json::Value = serde_json::from_str(&cached.body).ok()?;
    let limits = doc.get("limits")?.as_array()?;

    let mut windows = Vec::new();
    for limit in limits {
        let percent = limit.get("percent").and_then(|p| p.as_f64()).unwrap_or(0.0);
        let severity = match limit.get("severity").and_then(|s| s.as_str()) {
            Some("critical") => Severity::Critical,
            Some("warning") => Severity::Warning,
            _ => Severity::Normal,
        };
        let kind = limit.get("kind").and_then(|k| k.as_str()).unwrap_or("");
        let label = match kind {
            "session" => "5h".to_string(),
            "weekly_all" => "wk".to_string(),
            _ => {
                let is_scoped_weekly = limit.get("group").and_then(|g| g.as_str())
                    == Some("weekly")
                    && limit.get("scope").is_some_and(|s| !s.is_null());
                if !is_scoped_weekly {
                    continue;
                }
                limit
                    .pointer("/scope/model/display_name")
                    .and_then(|n| n.as_str())
                    .unwrap_or("?")
                    .to_string()
            }
        };
        windows.push(Window {
            period: if kind == "session" {
                Period::FiveHour
            } else {
                Period::Weekly
            },
            label,
            percent: percent.round() as u32,
            severity,
            resets_at: limit
                .get("resets_at")
                .and_then(|r| r.as_str())
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|dt| dt.to_utc()),
        });
    }
    if windows.is_empty() {
        None
    } else {
        Some(windows)
    }
}

fn matches_only(label: &str, only: &[String]) -> bool {
    if only.is_empty() {
        return true;
    }
    let label_lower = label.to_lowercase();
    only.iter().any(|entry| {
        let entry = entry.to_lowercase();
        match entry.as_str() {
            "five_hour" | "5h" | "session" => label_lower == "5h",
            "seven_day" | "wk" | "weekly" => label_lower == "wk",
            _ => label_lower.contains(&entry),
        }
    })
}
