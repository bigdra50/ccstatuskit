//! Quota display rules shared by the quota modules: severity thresholds,
//! their marks and colors, and the local reset-time text.

use crate::probes::Probes;
use crate::theme;
use anstyle::Style;
use chrono::{DateTime, Duration, Utc};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Severity {
    Normal,
    Warning,
    Critical,
}

impl Severity {
    pub(super) fn from_percent(percent: f64) -> Severity {
        if percent >= 95.0 {
            Severity::Critical
        } else if percent >= 80.0 {
            Severity::Warning
        } else {
            Severity::Normal
        }
    }

    pub(super) fn mark(self) -> &'static str {
        match self {
            Severity::Normal => "",
            Severity::Warning => "\u{26a0}",  // ⚠
            Severity::Critical => "\u{26d4}", // ⛔
        }
    }

    pub(super) fn style(self) -> Style {
        match self {
            Severity::Critical => theme::RED,
            Severity::Warning => theme::ORANGE,
            Severity::Normal => theme::GRAY,
        }
    }
}

/// Local reset time, formatted for its horizon: `16:00` within 24 hours,
/// `Fri 16:00` under 6 days, `Feb 7 16:00` beyond that (a same-weekday reset
/// ~7 days out would read as already past). `None` when the instant is
/// already past or beyond `horizon`, the longest real window of the source:
/// stale caches and unit drift (e.g. epoch milliseconds) land there, and
/// rendering those would present garbage as a plausible time.
pub(super) fn reset_text(
    resets: DateTime<Utc>,
    probes: &dyn Probes,
    horizon: Duration,
) -> Option<String> {
    let delta = resets.signed_duration_since(probes.now_utc());
    if delta < Duration::zero() || delta > horizon {
        return None;
    }
    let format = if delta < Duration::hours(24) {
        "%H:%M"
    } else if delta < Duration::days(6) {
        "%a %H:%M"
    } else {
        "%b %-d %H:%M"
    };
    Some(probes.to_local(resets).format(format).to_string())
}
