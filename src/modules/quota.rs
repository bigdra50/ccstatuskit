use crate::probes::Probes;
use crate::theme;
use anstyle::Style;
use chrono::{DateTime, Duration, Utc};

const WEEKDAY_IS_UNAMBIGUOUS_WITHIN: Duration = Duration::days(6);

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
            Severity::Warning => "⚠",
            Severity::Critical => "⛔",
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

pub(super) fn reset_text(
    resets: DateTime<Utc>,
    probes: &dyn Probes,
    latest_plausible: Duration,
) -> Option<String> {
    let delta = resets.signed_duration_since(probes.now_utc());
    if delta < Duration::zero() || delta > latest_plausible {
        return None;
    }
    let format = if delta < Duration::hours(24) {
        "%H:%M"
    } else if delta < WEEKDAY_IS_UNAMBIGUOUS_WITHIN {
        "%a %H:%M"
    } else {
        "%b %-d %H:%M"
    };
    Some(probes.to_local(resets).format(format).to_string())
}
