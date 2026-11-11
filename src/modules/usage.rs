//! Claude usage quotas.
//!
//! Default source: the official `rate_limits` object on stdin (5-hour and
//! 7-day windows). With `scoped = true`, per-model quotas (e.g. Fable) are
//! read from a stale-while-revalidate cache maintained by the
//! `--refresh-usage` background process, which talks to an unofficial
//! endpoint — data is served from disk here, never fetched inline.

use crate::config::{Config, UsageConfig, default_cache_dir};
use crate::context::Context;
use crate::probes::Probes;
use crate::segment::Segment;
use crate::theme;
use chrono::{DateTime, Duration as ChronoDuration, TimeZone, Utc};
use std::process::Stdio;
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Severity {
    Normal,
    Warning,
    Critical,
}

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
            (true, Some(at)) => reset_text(at, probes),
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
    let style = match color {
        Severity::Critical => theme::RED,
        Severity::Warning => theme::ORANGE,
        Severity::Normal => theme::GRAY,
    };
    Some(Segment::styled(text, style))
}

/// `wk 50%▾13⚠`: label, percent, the signed distance to `pace` when known,
/// then the threshold mark.
fn window_text(window: &Window, pace: Option<u32>) -> String {
    let mark = match window.severity {
        Severity::Normal => "",
        Severity::Warning => "\u{26a0}",  // ⚠
        Severity::Critical => "\u{26d4}", // ⛔
    };
    let delta = match pace {
        Some(p) if window.percent <= p => format!("\u{25be}{}", p - window.percent), // ▾
        Some(p) => format!("\u{25b4}{}", window.percent - p),                        // ▴
        None => String::new(),
    };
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

/// Local reset time, formatted for its horizon: `16:00` within 24 hours,
/// `Fri 16:00` under 6 days, `Feb 7 16:00` beyond that (a same-weekday reset
/// ~7 days out would read as already past). `None` when the instant is
/// already past or more than 8 days out: stale caches and unit drift
/// (e.g. epoch milliseconds) land there, and the longest real window is
/// 7 days, so rendering those would present garbage as a plausible time.
fn reset_text(resets: DateTime<Utc>, probes: &dyn Probes) -> Option<String> {
    let delta = resets.signed_duration_since(probes.now_utc());
    if delta < ChronoDuration::zero() || delta > ChronoDuration::days(8) {
        return None;
    }
    let format = if delta < ChronoDuration::hours(24) {
        "%H:%M"
    } else if delta < ChronoDuration::days(6) {
        "%a %H:%M"
    } else {
        "%b %-d %H:%M"
    };
    Some(probes.to_local(resets).format(format).to_string())
}

fn severity_from_percent(percent: f64) -> Severity {
    if percent >= 95.0 {
        Severity::Critical
    } else if percent >= 80.0 {
        Severity::Warning
    } else {
        Severity::Normal
    }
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
                    severity: severity_from_percent(percent),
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

/// Reads the scoped-quota cache; spawns a background refresh when stale.
/// Returns `None` (→ stdin fallback) when the cache is missing or unusable.
fn scoped_windows(cfg: &UsageConfig, cc_version: Option<&str>) -> Option<Vec<Window>> {
    let dir = cfg.cache_dir.clone().or_else(default_cache_dir)?;
    let path = dir.join("usage.json");

    let ttl = Duration::from_secs(cfg.cache_ttl.unwrap_or(120));
    let fresh = std::fs::metadata(&path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age < ttl);
    if !fresh && cfg.auto_refresh {
        spawn_refresh(cc_version);
    }

    // Stale-while-revalidate: serve whatever is on disk right now.
    let body = std::fs::read_to_string(&path).ok()?;
    let doc: serde_json::Value = serde_json::from_str(&body).ok()?;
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

fn spawn_refresh(cc_version: Option<&str>) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--refresh-usage")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(version) = cc_version {
        cmd.env("CCSTATUSKIT_CC_VERSION", version);
    }
    let _ = cmd.spawn();
}
