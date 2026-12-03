use super::quota::{Severity, reset_text};
use crate::config::{Config, default_cache_dir};
use crate::probes::Probes;
use crate::refresh::CURSOR_USAGE;
use crate::segment::Segment;
use chrono::{DateTime, Duration as ChronoDuration, TimeZone, Utc};
use serde_json::Value;
use std::time::Duration;

const STALE_AFTER_TTLS: u32 = 12;
const BILLING_CYCLE_HORIZON: ChronoDuration = ChronoDuration::days(32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pool {
    Api,
    Auto,
    Included,
}

impl Pool {
    const ORDER: [Pool; 3] = [Pool::Api, Pool::Auto, Pool::Included];

    fn label(self) -> &'static str {
        match self {
            Pool::Api => "api",
            Pool::Auto => "auto",
            Pool::Included => "incl",
        }
    }

    fn named_by(self, entry: &str) -> bool {
        let entry = entry.to_lowercase();
        match self {
            Pool::Api => entry == "api",
            Pool::Auto => entry == "auto",
            Pool::Included => matches!(entry.as_str(), "incl" | "included" | "total"),
        }
    }
}

struct CursorUsage {
    percent_used: [(Pool, f64); 3],
    cycle_end: Option<DateTime<Utc>>,
}

pub fn render(config: &Config, probes: &dyn Probes) -> Option<Segment> {
    let cfg = &config.cursor;
    let dir = cfg.cache_dir.clone().or_else(default_cache_dir)?;
    let ttl = Duration::from_secs(cfg.cache_ttl.unwrap_or(300));
    let cached = CURSOR_USAGE.read(&dir, ttl, cfg.auto_refresh, &[])?;
    let recent = cached
        .age
        .is_some_and(|age| age <= ttl.saturating_mul(STALE_AFTER_TTLS));
    if !recent {
        return None;
    }
    let usage = parse(&cached.body)?;
    if usage.cycle_end.is_some_and(|end| end <= probes.now_utc()) {
        return None;
    }

    let shown: Vec<(Pool, f64)> = usage
        .percent_used
        .into_iter()
        .filter(|(pool, _)| cfg.only.is_empty() || cfg.only.iter().any(|e| pool.named_by(e)))
        .collect();
    if shown.is_empty() {
        return None;
    }
    let mut text = String::from("cursor");
    let mut color = Severity::Normal;
    for (pool, percent) in shown {
        let severity = Severity::from_percent(percent);
        color = color.max(severity);
        let percent = percent.round() as u32;
        text.push_str(&format!(" {} {percent}%{}", pool.label(), severity.mark()));
    }
    let reset = match (cfg.show_reset, usage.cycle_end) {
        (true, Some(end)) => reset_text(end, probes, BILLING_CYCLE_HORIZON),
        _ => None,
    };
    if let Some(reset) = reset {
        text.push_str(&format!(" \u{2192}{reset}"));
    }
    Some(Segment::styled(text, color.style()))
}

#[cfg_attr(not(feature = "cursor-usage"), allow(dead_code))]
pub(crate) fn is_usable(body: &str) -> bool {
    parse(body).is_some()
}

/// Parses `GetCurrentPeriodUsage` Connect JSON. proto3 omits zero-valued
/// fields, so a missing percent is 0. `None` without `planUsage`, which
/// spend-based enterprise plans lack.
fn parse(body: &str) -> Option<CursorUsage> {
    let doc: Value = serde_json::from_str(body).ok()?;
    let plan = doc.get("planUsage")?.as_object()?;
    let field = |name: &str| plan.get(name).and_then(number);
    // Same fallback as the Cursor CLI's `/usage`.
    let included = field("totalPercentUsed").unwrap_or_else(|| {
        match (field("includedSpend"), field("limit")) {
            (Some(spent), Some(limit)) if limit > 0.0 => spent / limit * 100.0,
            _ => 0.0,
        }
    });
    let percent_used = Pool::ORDER.map(|pool| {
        let percent = match pool {
            Pool::Api => field("apiPercentUsed").unwrap_or(0.0),
            Pool::Auto => field("autoPercentUsed").unwrap_or(0.0),
            Pool::Included => included,
        };
        (pool, percent)
    });
    let cycle_end = doc
        .get("billingCycleEnd")
        .and_then(number)
        .filter(|ms| *ms > 0.0)
        .and_then(|ms| Utc.timestamp_millis_opt(ms as i64).single());
    Some(CursorUsage {
        percent_used,
        cycle_end,
    })
}

/// A finite JSON number, or a string holding one: proto3 JSON sends int64
/// values as strings, and NaN and Infinity as "NaN" and "Infinity".
fn number(value: &Value) -> Option<f64> {
    let n = match value {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => s.parse().ok()?,
        _ => return None,
    };
    n.is_finite().then_some(n)
}
