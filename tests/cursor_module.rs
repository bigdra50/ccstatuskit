mod common;

use anstyle::{Color, RgbColor, Style};
use ccstatuskit::config::{Config, CursorConfig};
use ccstatuskit::context::Context;
use ccstatuskit::modules::BuiltinModule;
use ccstatuskit::segment::Segment;
use common::FakeProbes;
use std::path::Path;
use std::time::{Duration, SystemTime};

// The fake clock is 2025-02-01 12:00 UTC, displayed at +09:00. The fixture's
// billing cycle ends 14 days later, 2025-02-15 12:00 UTC.

fn rgb(c: (u8, u8, u8)) -> Style {
    Style::new().fg_color(Some(Color::Rgb(RgbColor(c.0, c.1, c.2))))
}

const GRAY: (u8, u8, u8) = (0x75, 0x71, 0x5E);
const ORANGE: (u8, u8, u8) = (0xFD, 0x97, 0x1F);
const RED: (u8, u8, u8) = (0xF9, 0x26, 0x72);

const CACHE_FILE: &str = "cursor.json";

fn fixture() -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/cursor-usage.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn cursor_config(dir: &Path) -> CursorConfig {
    CursorConfig {
        auto_refresh: false,
        cache_dir: Some(dir.to_path_buf()),
        ..Default::default()
    }
}

fn render_config(cursor: CursorConfig) -> Option<Segment> {
    let config = Config {
        cursor,
        ..Default::default()
    };
    BuiltinModule::Cursor.render_with(&Context::default(), &config, &FakeProbes::default())
}

/// Renders `body` as a freshly refreshed cache.
fn render_body(body: &str, cursor: impl FnOnce(&Path) -> CursorConfig) -> Option<Segment> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(CACHE_FILE), body).unwrap();
    render_config(cursor(dir.path()))
}

fn render(body: &str) -> Option<Segment> {
    render_body(body, cursor_config)
}

fn plan(plan_usage: &str) -> String {
    format!(r#"{{"billingCycleEnd":"1739620800000","planUsage":{plan_usage}}}"#)
}

#[test]
fn renders_api_auto_and_included_in_order() {
    let seg = render(&fixture()).unwrap();
    assert_eq!(seg.text, "cursor api 42% auto 3% incl 18%");
    assert_eq!(seg.style, rgb(GRAY));
}

#[test]
fn only_picks_pools_by_name_or_alias_ignoring_case() {
    let only = |entries: &[&str]| {
        let entries: Vec<String> = entries.iter().map(|e| e.to_string()).collect();
        move |dir: &Path| CursorConfig {
            only: entries,
            ..cursor_config(dir)
        }
    };
    let text = |entries: &[&str]| render_body(&fixture(), only(entries)).map(|seg| seg.text);
    assert_eq!(text(&["incl"]).as_deref(), Some("cursor incl 18%"));
    assert_eq!(text(&["included"]).as_deref(), Some("cursor incl 18%"));
    assert_eq!(
        text(&["Total", "API"]).as_deref(),
        Some("cursor api 42% incl 18%")
    );
    assert_eq!(text(&["auto"]).as_deref(), Some("cursor auto 3%"));
}

#[test]
fn only_naming_no_pool_hides() {
    let seg = render_body(&fixture(), |dir| CursorConfig {
        only: vec!["fable".to_string()],
        ..cursor_config(dir)
    });
    assert_eq!(seg, None);
}

#[test]
fn warning_threshold_adds_mark_and_orange() {
    let seg = render(&plan(
        r#"{"apiPercentUsed":85,"autoPercentUsed":3,"totalPercentUsed":18}"#,
    ))
    .unwrap();
    assert_eq!(seg.text, "cursor api 85%\u{26a0} auto 3% incl 18%");
    assert_eq!(seg.style, rgb(ORANGE));
}

#[test]
fn critical_threshold_adds_mark_and_red_wins_across_pools() {
    let seg = render(&plan(
        r#"{"apiPercentUsed":85,"autoPercentUsed":3,"totalPercentUsed":96}"#,
    ))
    .unwrap();
    assert_eq!(seg.text, "cursor api 85%\u{26a0} auto 3% incl 96%\u{26d4}");
    assert_eq!(seg.style, rgb(RED));
}

#[test]
fn color_follows_only_the_shown_pools() {
    let seg = render_body(
        &plan(r#"{"apiPercentUsed":97,"totalPercentUsed":18}"#),
        |dir| CursorConfig {
            only: vec!["incl".to_string()],
            ..cursor_config(dir)
        },
    )
    .unwrap();
    assert_eq!(seg.text, "cursor incl 18%");
    assert_eq!(seg.style, rgb(GRAY));
}

#[test]
fn omitted_api_and_auto_percents_are_zero() {
    // proto3 JSON omits zero-valued fields.
    let seg = render(&plan(r#"{"totalPercentUsed":18.2}"#)).unwrap();
    assert_eq!(seg.text, "cursor api 0% auto 0% incl 18%");
}

#[test]
fn an_empty_plan_usage_is_all_zero() {
    let seg = render(&plan("{}")).unwrap();
    assert_eq!(seg.text, "cursor api 0% auto 0% incl 0%");
}

#[test]
fn hides_without_plan_usage() {
    // Spend-based enterprise plans report no plan pools.
    let body = r#"{"billingCycleEnd":"1739620800000","spendLimitUsage":{"pooledLimit":"100000"}}"#;
    assert_eq!(render(body), None);
}

#[test]
fn included_falls_back_to_included_spend_over_limit() {
    let seg = render(&plan(r#"{"includedSpend":1500,"limit":2000}"#)).unwrap();
    assert_eq!(seg.text, "cursor api 0% auto 0% incl 75%");
    // int64 fields arrive as strings in Connect JSON.
    let seg = render(&plan(r#"{"includedSpend":"1500","limit":"2000"}"#)).unwrap();
    assert_eq!(seg.text, "cursor api 0% auto 0% incl 75%");
}

#[test]
fn included_is_zero_without_a_limit() {
    let seg = render(&plan(r#"{"includedSpend":1500}"#)).unwrap();
    assert_eq!(seg.text, "cursor api 0% auto 0% incl 0%");
}

#[test]
fn non_numeric_and_non_finite_percents_count_as_missing() {
    let seg = render(&plan(
        r#"{"apiPercentUsed":"NaN","autoPercentUsed":"abc","totalPercentUsed":"Infinity",
            "includedSpend":500,"limit":1000}"#,
    ))
    .unwrap();
    assert_eq!(seg.text, "cursor api 0% auto 0% incl 50%");
}

#[test]
fn show_reset_appends_the_cycle_end_two_weeks_out() {
    // 14 days out: past usage's 8-day cap, inside the 32-day monthly cap.
    let seg = render_body(&fixture(), |dir| CursorConfig {
        show_reset: true,
        ..cursor_config(dir)
    })
    .unwrap();
    assert_eq!(
        seg.text,
        "cursor api 42% auto 3% incl 18% \u{2192}Feb 15 21:00"
    );
}

#[test]
fn show_reset_accepts_a_numeric_cycle_end() {
    let body = r#"{"billingCycleEnd":1739620800000,"planUsage":{"totalPercentUsed":18}}"#;
    let seg = render_body(body, |dir| CursorConfig {
        show_reset: true,
        ..cursor_config(dir)
    })
    .unwrap();
    assert_eq!(
        seg.text,
        "cursor api 0% auto 0% incl 18% \u{2192}Feb 15 21:00"
    );
}

#[test]
fn show_reset_skips_a_missing_or_zero_cycle_end() {
    for body in [
        r#"{"planUsage":{"totalPercentUsed":18}}"#,
        r#"{"billingCycleEnd":"0","planUsage":{"totalPercentUsed":18}}"#,
    ] {
        let seg = render_body(body, |dir| CursorConfig {
            show_reset: true,
            ..cursor_config(dir)
        })
        .unwrap();
        assert_eq!(seg.text, "cursor api 0% auto 0% incl 18%", "{body}");
    }
}

#[test]
fn reset_time_stays_hidden_by_default() {
    let seg = render(&fixture()).unwrap();
    assert!(!seg.text.contains('\u{2192}'), "got: {}", seg.text);
}

#[test]
fn hides_once_the_billing_cycle_has_ended() {
    // Ending exactly now, and an hour ago.
    for end in ["1738411200000", "1738407600000"] {
        let body =
            format!(r#"{{"billingCycleEnd":"{end}","planUsage":{{"totalPercentUsed":18}}}}"#);
        assert_eq!(render(&body), None, "cycle end {end}");
    }
}

fn render_aged(age: Duration) -> Option<Segment> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(CACHE_FILE);
    std::fs::write(&path, fixture()).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(SystemTime::now() - age)
        .unwrap();
    render_config(CursorConfig {
        cache_ttl: Some(300),
        ..cursor_config(dir.path())
    })
}

#[test]
fn a_stale_cache_still_shows_within_twelve_ttls() {
    let seg = render_aged(Duration::from_secs(11 * 300)).unwrap();
    assert_eq!(seg.text, "cursor api 42% auto 3% incl 18%");
}

#[test]
fn hides_a_cache_older_than_twelve_ttls() {
    // A refresh that keeps failing would otherwise show frozen numbers.
    assert_eq!(render_aged(Duration::from_secs(13 * 300)), None);
}

#[test]
fn hides_without_a_cache() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(render_config(cursor_config(dir.path())), None);
}

#[test]
fn hides_on_a_broken_cache() {
    assert_eq!(render("not json"), None);
    assert_eq!(render(r#"{"planUsage":"oops"}"#), None);
}
