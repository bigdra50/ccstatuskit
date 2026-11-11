mod common;

use anstyle::{Color, RgbColor, Style};
use ccstatuskit::config::{Config, UsageConfig};
use ccstatuskit::context::Context;
use ccstatuskit::modules::BuiltinModule;
use common::FakeProbes;

fn rgb(r: u8, g: u8, b: u8) -> Style {
    Style::new().fg_color(Some(Color::Rgb(RgbColor(r, g, b))))
}

const GRAY: (u8, u8, u8) = (0x75, 0x71, 0x5E);
const ORANGE: (u8, u8, u8) = (0xFD, 0x97, 0x1F);
const RED: (u8, u8, u8) = (0xF9, 0x26, 0x72);

fn ctx(json: &str) -> Context {
    Context::from_stdin_json(json.to_string())
}

fn full_ctx() -> Context {
    ctx(&std::fs::read_to_string(format!(
        "{}/tests/fixtures/full.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap())
}

fn render(context: &Context, usage: UsageConfig) -> Option<ccstatuskit::segment::Segment> {
    let config = Config {
        usage,
        ..Default::default()
    };
    BuiltinModule::Usage.render_with(context, &config, &FakeProbes::default())
}

fn no_refresh() -> UsageConfig {
    UsageConfig {
        auto_refresh: false,
        ..Default::default()
    }
}

// --- stdin rate_limits (official source) ---

#[test]
fn renders_stdin_rate_limits() {
    let seg = render(&full_ctx(), no_refresh()).unwrap();
    assert_eq!(seg.text, "5h 24% \u{b7} wk 41%");
    assert_eq!(seg.style, rgb(GRAY.0, GRAY.1, GRAY.2));
}

#[test]
fn warning_threshold_adds_mark_and_orange() {
    let context = ctx(r#"{"rate_limits":{"five_hour":{"used_percentage":85}}}"#);
    let seg = render(&context, no_refresh()).unwrap();
    assert_eq!(seg.text, "5h 85%\u{26a0}");
    assert_eq!(seg.style, rgb(ORANGE.0, ORANGE.1, ORANGE.2));
}

#[test]
fn critical_threshold_adds_mark_and_red() {
    let context = ctx(
        r#"{"rate_limits":{"five_hour":{"used_percentage":20},"seven_day":{"used_percentage":96}}}"#,
    );
    let seg = render(&context, no_refresh()).unwrap();
    assert_eq!(seg.text, "5h 20% \u{b7} wk 96%\u{26d4}");
    assert_eq!(seg.style, rgb(RED.0, RED.1, RED.2));
}

#[test]
fn only_filters_windows() {
    let usage = UsageConfig {
        only: vec!["seven_day".to_string()],
        ..no_refresh()
    };
    let seg = render(&full_ctx(), usage).unwrap();
    assert_eq!(seg.text, "wk 41%");
}

#[test]
fn hides_without_any_rate_limit_data() {
    let seg = render(&Context::default(), no_refresh());
    assert_eq!(seg, None);
}

// --- show_reset: reset times in local time, from the fake clock
//     (2025-02-01 12:00 UTC, displayed at +09:00) ---

fn show_reset() -> UsageConfig {
    UsageConfig {
        show_reset: true,
        ..no_refresh()
    }
}

fn render_with(
    context: &Context,
    usage: UsageConfig,
    probes: &FakeProbes,
) -> Option<ccstatuskit::segment::Segment> {
    let config = Config {
        usage,
        ..Default::default()
    };
    BuiltinModule::Usage.render_with(context, &config, probes)
}

#[test]
fn show_reset_appends_local_reset_times_to_stdin_windows() {
    // full.json: five_hour resets +4h (01:00 JST), seven_day +5d4h (Fri 01:00 JST).
    let seg = render(&full_ctx(), show_reset()).unwrap();
    assert_eq!(
        seg.text,
        "5h 24% \u{2192}01:00 \u{b7} wk 41% \u{2192}Fri 01:00"
    );
}

#[test]
fn show_reset_uses_short_form_just_under_24h() {
    // now + 23h59m → 2025-02-02 20:59 JST: still the short HH:MM form.
    let context =
        ctx(r#"{"rate_limits":{"five_hour":{"used_percentage":50,"resets_at":1738497540}}}"#);
    let seg = render(&context, show_reset()).unwrap();
    assert_eq!(seg.text, "5h 50% \u{2192}20:59");
}

#[test]
fn show_reset_adds_weekday_at_24h_and_beyond() {
    // now + exactly 24h → 2025-02-02 21:00 JST, a Sunday.
    let context =
        ctx(r#"{"rate_limits":{"five_hour":{"used_percentage":50,"resets_at":1738497600}}}"#);
    let seg = render(&context, show_reset()).unwrap();
    assert_eq!(seg.text, "5h 50% \u{2192}Sun 21:00");
}

#[test]
fn show_reset_skips_windows_without_resets_at() {
    let context = ctx(r#"{"rate_limits":{"five_hour":{"used_percentage":10}}}"#);
    let seg = render(&context, show_reset()).unwrap();
    assert_eq!(seg.text, "5h 10%");
}

#[test]
fn show_reset_keeps_severity_mark_before_the_arrow() {
    let context =
        ctx(r#"{"rate_limits":{"five_hour":{"used_percentage":85,"resets_at":1738425600}}}"#);
    let seg = render(&context, show_reset()).unwrap();
    assert_eq!(seg.text, "5h 85%\u{26a0} \u{2192}01:00");
}

#[test]
fn show_reset_switches_to_date_form_at_6_days() {
    // now + exactly 6d → 2025-02-07 21:00 JST.
    let context =
        ctx(r#"{"rate_limits":{"five_hour":{"used_percentage":50,"resets_at":1738929600}}}"#);
    let seg = render(&context, show_reset()).unwrap();
    assert_eq!(seg.text, "5h 50% \u{2192}Feb 7 21:00");
}

#[test]
fn show_reset_date_form_disambiguates_same_weekday_next_week() {
    // now + 6d23h lands on Saturday again — a weekday form would read as past.
    let context =
        ctx(r#"{"rate_limits":{"five_hour":{"used_percentage":50,"resets_at":1739012400}}}"#);
    let seg = render(&context, show_reset()).unwrap();
    assert_eq!(seg.text, "5h 50% \u{2192}Feb 8 20:00");
}

#[test]
fn show_reset_drops_past_reset_times() {
    // resets_at 3 days ago (stale cache / missed refresh): showing it would
    // read as an upcoming time tonight.
    let context =
        ctx(r#"{"rate_limits":{"five_hour":{"used_percentage":87,"resets_at":1738152000}}}"#);
    let seg = render(&context, show_reset()).unwrap();
    assert_eq!(seg.text, "5h 87%\u{26a0}");
}

#[test]
fn show_reset_keeps_a_reset_up_to_8_days_out() {
    // now + exactly 8d, the plausibility bound → 2025-02-09 21:00 JST.
    let context =
        ctx(r#"{"rate_limits":{"five_hour":{"used_percentage":50,"resets_at":1739102400}}}"#);
    let seg = render(&context, show_reset()).unwrap();
    assert_eq!(seg.text, "5h 50% \u{2192}Feb 9 21:00");
}

#[test]
fn show_reset_drops_implausibly_far_reset_times() {
    // Epoch milliseconds mistaken for seconds land ~55,000 years out.
    let context =
        ctx(r#"{"rate_limits":{"five_hour":{"used_percentage":50,"resets_at":1738411200000}}}"#);
    let seg = render(&context, show_reset()).unwrap();
    assert_eq!(seg.text, "5h 50%");
}

#[test]
fn show_reset_converts_via_the_probe_zone_mapping_not_nows_offset() {
    // The displayed time must come from to_local (per-instant zone mapping,
    // DST-safe in the real probe), exercised here with a -05:00 display
    // offset: 16:00 UTC → 11:00.
    let probes = FakeProbes {
        offset: chrono::FixedOffset::west_opt(5 * 3600).unwrap(),
        ..Default::default()
    };
    let context =
        ctx(r#"{"rate_limits":{"five_hour":{"used_percentage":24,"resets_at":1738425600}}}"#);
    let seg = render_with(&context, show_reset(), &probes).unwrap();
    assert_eq!(seg.text, "5h 24% \u{2192}11:00");
}

#[test]
fn reset_times_stay_hidden_by_default() {
    let seg = render(&full_ctx(), no_refresh()).unwrap();
    assert_eq!(seg.text, "5h 24% \u{b7} wk 41%");
}

// --- scoped quotas from the SWR cache (unofficial API, opt-in) ---

const CACHE_BODY: &str = r#"{"limits":[
  {"kind":"session","percent":12.0,"severity":"normal"},
  {"kind":"weekly_all","percent":48.2,"severity":"normal"},
  {"kind":"weekly_scoped","group":"weekly","percent":76.0,"severity":"warning",
   "scope":{"model":{"display_name":"Fable"}}}
]}"#;

fn scoped_config(dir: &std::path::Path) -> UsageConfig {
    UsageConfig {
        scoped: true,
        auto_refresh: false,
        cache_dir: Some(dir.to_path_buf()),
        ..Default::default()
    }
}

#[test]
fn scoped_takes_session_and_weekly_from_stdin() {
    // stdin is rewritten on every render; the cache can be hours old when
    // its refresh keeps failing, so it must not hide the live numbers.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("usage.json"), CACHE_BODY).unwrap();
    let seg = render(&full_ctx(), scoped_config(dir.path())).unwrap();
    assert_eq!(seg.text, "5h 24% \u{b7} wk 41% \u{b7} Fable 76%\u{26a0}");
    assert_eq!(seg.style, rgb(ORANGE.0, ORANGE.1, ORANGE.2));
}

#[test]
fn scoped_renders_all_windows_from_cache_without_stdin_limits() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("usage.json"), CACHE_BODY).unwrap();
    let seg = render(&Context::default(), scoped_config(dir.path())).unwrap();
    assert_eq!(seg.text, "5h 12% \u{b7} wk 48% \u{b7} Fable 76%\u{26a0}");
    assert_eq!(seg.style, rgb(ORANGE.0, ORANGE.1, ORANGE.2));
}

#[test]
fn scoped_fills_only_the_windows_missing_from_stdin() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("usage.json"), CACHE_BODY).unwrap();
    let context = ctx(r#"{"rate_limits":{"five_hour":{"used_percentage":30}}}"#);
    let seg = render(&context, scoped_config(dir.path())).unwrap();
    assert_eq!(seg.text, "5h 30% \u{b7} wk 48% \u{b7} Fable 76%\u{26a0}");
}

#[test]
fn scoped_keeps_stdin_windows_missing_from_cache() {
    // The live cache can lack the session window entirely (five_hour: null
    // from the endpoint); the stdin 5h must still show, ahead of the rest.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("usage.json"),
        r#"{"limits":[{"kind":"weekly_scoped","group":"weekly","percent":10.0,
            "severity":"normal","scope":{"model":{"display_name":"Fable"}}}]}"#,
    )
    .unwrap();
    let seg = render(&full_ctx(), scoped_config(dir.path())).unwrap();
    assert_eq!(seg.text, "5h 24% \u{b7} wk 41% \u{b7} Fable 10%");
}

#[test]
fn scoped_stdin_windows_carry_their_own_reset_and_pace() {
    // Cache: weekly only, no session. stdin: 5h +4h and wk +5d4h (pace 26).
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("usage.json"),
        r#"{"limits":[
          {"kind":"weekly_all","percent":48.2,"severity":"normal",
           "resets_at":"2025-02-06T16:00:00.712283+00:00"},
          {"kind":"weekly_scoped","group":"weekly","percent":20.0,"severity":"normal",
           "scope":{"model":{"display_name":"Fable"}},
           "resets_at":"2025-02-06T16:00:00.712679+00:00"}
        ]}"#,
    )
    .unwrap();
    let usage = UsageConfig {
        show_reset: true,
        show_pace: true,
        ..scoped_config(dir.path())
    };
    let seg = render(&full_ctx(), usage).unwrap();
    assert_eq!(
        seg.text,
        "5h 24% \u{2192}01:00 \u{b7} wk 41%\u{25b4}15 Fable 20%\u{25be}6 \u{2192}Fri 01:00"
    );
}

#[test]
fn scoped_only_fable_shows_a_single_window() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("usage.json"), CACHE_BODY).unwrap();
    let usage = UsageConfig {
        only: vec!["fable".to_string()],
        ..scoped_config(dir.path())
    };
    let seg = render(&full_ctx(), usage).unwrap();
    assert_eq!(seg.text, "Fable 76%\u{26a0}");
}

// Same instants as the stdin fixtures, in the RFC 3339 shape (with fractional
// seconds) the OAuth usage endpoint actually returns.
const CACHE_BODY_WITH_RESETS: &str = r#"{"limits":[
  {"kind":"session","percent":12.0,"severity":"normal",
   "resets_at":"2025-02-01T16:00:00.712254+00:00"},
  {"kind":"weekly_all","percent":48.2,"severity":"normal",
   "resets_at":"2025-02-06T16:00:00.712283+00:00"},
  {"kind":"weekly_scoped","group":"weekly","percent":76.0,"severity":"warning",
   "scope":{"model":{"display_name":"Fable"}},
   "resets_at":"2025-02-06T16:00:00.712679+00:00"}
]}"#;

#[test]
fn scoped_show_reset_shares_one_reset_time_across_windows_that_reset_together() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("usage.json"), CACHE_BODY_WITH_RESETS).unwrap();
    let usage = UsageConfig {
        show_reset: true,
        ..scoped_config(dir.path())
    };
    let seg = render(&Context::default(), usage).unwrap();
    assert_eq!(
        seg.text,
        "5h 12% \u{2192}01:00 \u{b7} wk 48% Fable 76%\u{26a0} \u{2192}Fri 01:00"
    );
}

#[test]
fn scoped_show_reset_drops_malformed_resets_at() {
    let dir = tempfile::tempdir().unwrap();
    let body = r#"{"limits":[{"kind":"session","percent":12.0,"severity":"normal",
      "resets_at":"not-a-date"}]}"#;
    std::fs::write(dir.path().join("usage.json"), body).unwrap();
    let usage = UsageConfig {
        show_reset: true,
        ..scoped_config(dir.path())
    };
    let seg = render(&Context::default(), usage).unwrap();
    assert_eq!(seg.text, "5h 12%");
}

#[test]
fn scoped_show_reset_skips_entries_without_resets_at() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("usage.json"), CACHE_BODY).unwrap();
    let usage = UsageConfig {
        show_reset: true,
        ..scoped_config(dir.path())
    };
    let seg = render(&Context::default(), usage).unwrap();
    assert_eq!(seg.text, "5h 12% \u{b7} wk 48% \u{b7} Fable 76%\u{26a0}");
}

#[test]
fn scoped_falls_back_to_stdin_when_cache_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let seg = render(&full_ctx(), scoped_config(dir.path())).unwrap();
    assert_eq!(seg.text, "5h 24% \u{b7} wk 41%");
}

#[test]
fn scoped_ignores_broken_cache_and_falls_back() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("usage.json"), "not json").unwrap();
    let seg = render(&full_ctx(), scoped_config(dir.path())).unwrap();
    assert_eq!(seg.text, "5h 24% \u{b7} wk 41%");
}

// --- show_pace: weekly usage against an even 7-day burn rate ---
//
// pace = round(100 × elapsed / 7d), elapsed = 7d − (resets_at − now),
// defined only while 0 < resets_at − now ≤ 7d. The fake clock is
// 2025-02-01 12:00 UTC; full.json's seven_day resets +5d4h → pace 26.

const NOW: i64 = 1_738_411_200;
const WEEK: i64 = 7 * 86_400;

fn show_pace() -> UsageConfig {
    UsageConfig {
        show_pace: true,
        ..no_refresh()
    }
}

fn weekly_ctx(percent: f64, resets_at: i64) -> Context {
    ctx(&format!(
        r#"{{"rate_limits":{{"seven_day":{{"used_percentage":{percent},"resets_at":{resets_at}}}}}}}"#
    ))
}

#[test]
fn show_pace_marks_weekly_usage_over_pace_and_turns_orange() {
    let seg = render(&full_ctx(), show_pace()).unwrap();
    assert_eq!(seg.text, "5h 24% \u{b7} wk 41%\u{25b4}15");
    assert_eq!(seg.style, rgb(ORANGE.0, ORANGE.1, ORANGE.2));
}

#[test]
fn show_pace_marks_headroom_under_pace_and_stays_gray() {
    let seg = render(&weekly_ctx(20.0, NOW + 124 * 3600), show_pace()).unwrap();
    assert_eq!(seg.text, "wk 20%\u{25be}6");
    assert_eq!(seg.style, rgb(GRAY.0, GRAY.1, GRAY.2));
}

#[test]
fn show_pace_at_exactly_pace_is_zero_headroom() {
    let seg = render(&weekly_ctx(26.0, NOW + 124 * 3600), show_pace()).unwrap();
    assert_eq!(seg.text, "wk 26%\u{25be}0");
    assert_eq!(seg.style, rgb(GRAY.0, GRAY.1, GRAY.2));
}

#[test]
fn show_pace_never_applies_to_the_5h_window() {
    let context =
        ctx(r#"{"rate_limits":{"five_hour":{"used_percentage":50,"resets_at":1738414800}}}"#);
    let seg = render(&context, show_pace()).unwrap();
    assert_eq!(seg.text, "5h 50%");
}

#[test]
fn show_pace_needs_a_reset_time() {
    let context = ctx(r#"{"rate_limits":{"seven_day":{"used_percentage":50}}}"#);
    let seg = render(&context, show_pace()).unwrap();
    assert_eq!(seg.text, "wk 50%");
}

#[test]
fn show_pace_skips_resets_outside_the_7_day_window() {
    for resets_at in [NOW, NOW - 3600, NOW + WEEK + 1] {
        let seg = render(&weekly_ctx(50.0, resets_at), show_pace()).unwrap();
        assert_eq!(seg.text, "wk 50%", "resets_at = {resets_at}");
    }
}

#[test]
fn show_pace_keeps_red_for_critical_usage() {
    let seg = render(&weekly_ctx(96.0, NOW + 3600), show_pace()).unwrap();
    assert_eq!(seg.text, "wk 96%\u{25be}3\u{26d4}");
    assert_eq!(seg.style, rgb(RED.0, RED.1, RED.2));
}

#[test]
fn pace_stays_hidden_by_default() {
    let seg = render(&weekly_ctx(90.0, NOW + 124 * 3600), no_refresh()).unwrap();
    assert_eq!(seg.text, "wk 90%\u{26a0}");
}

#[test]
fn scoped_show_pace_and_reset_group_weekly_windows() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("usage.json"), CACHE_BODY_WITH_RESETS).unwrap();
    let usage = UsageConfig {
        show_reset: true,
        show_pace: true,
        ..scoped_config(dir.path())
    };
    let seg = render(&Context::default(), usage).unwrap();
    assert_eq!(
        seg.text,
        "5h 12% \u{2192}01:00 \u{b7} wk 48%\u{25b4}22 Fable 76%\u{25b4}50\u{26a0} \u{2192}Fri 01:00"
    );
    assert_eq!(seg.style, rgb(ORANGE.0, ORANGE.1, ORANGE.2));
}

#[test]
fn show_reset_keeps_windows_apart_when_reset_times_differ() {
    let dir = tempfile::tempdir().unwrap();
    let body = r#"{"limits":[
      {"kind":"weekly_all","percent":10.0,"severity":"normal",
       "resets_at":"2025-02-06T16:00:00+00:00"},
      {"kind":"weekly_scoped","group":"weekly","percent":20.0,"severity":"normal",
       "scope":{"model":{"display_name":"Fable"}},
       "resets_at":"2025-02-06T17:00:00+00:00"}
    ]}"#;
    std::fs::write(dir.path().join("usage.json"), body).unwrap();
    let usage = UsageConfig {
        show_reset: true,
        ..scoped_config(dir.path())
    };
    let seg = render(&Context::default(), usage).unwrap();
    assert_eq!(
        seg.text,
        "wk 10% \u{2192}Fri 01:00 \u{b7} Fable 20% \u{2192}Fri 02:00"
    );
}

proptest::proptest! {
    /// For any weekly usage p and any reset inside the window, the suffix is
    /// the signed distance to the even-burn pace, and the color is orange
    /// whenever p is over pace (red still wins at 95%).
    #[test]
    fn show_pace_suffix_and_color_follow_the_pace(
        p in 0u32..=100,
        remaining in 1i64..=WEEK,
    ) {
        let seg = render(&weekly_ctx(p as f64, NOW + remaining), show_pace()).unwrap();
        let pace = (100.0 * (WEEK - remaining) as f64 / WEEK as f64).round() as u32;
        let delta = if p <= pace {
            format!("\u{25be}{}", pace - p)
        } else {
            format!("\u{25b4}{}", p - pace)
        };
        let mark = if p >= 95 { "\u{26d4}" } else if p >= 80 { "\u{26a0}" } else { "" };
        proptest::prop_assert_eq!(seg.text, format!("wk {p}%{delta}{mark}"));
        let expected = if p >= 95 {
            RED
        } else if p >= 80 || p > pace {
            ORANGE
        } else {
            GRAY
        };
        proptest::prop_assert_eq!(seg.style, rgb(expected.0, expected.1, expected.2));
    }
}

proptest::proptest! {
    /// With a scoped cache, every window stdin reports wins with its stdin
    /// value; windows only the cache has keep the cached value; stdin-only
    /// windows lead, then the cache order; no label appears twice.
    #[test]
    fn scoped_merge_prefers_stdin_per_window(
        s5 in proptest::option::of(0u32..80),
        swk in proptest::option::of(0u32..80),
        c5 in proptest::option::of(0u32..80),
        cwk in proptest::option::of(0u32..80),
        cf in proptest::option::of(0u32..80),
    ) {
        let mut stdin = Vec::new();
        if let Some(p) = s5 {
            stdin.push(format!(r#""five_hour":{{"used_percentage":{p}}}"#));
        }
        if let Some(p) = swk {
            stdin.push(format!(r#""seven_day":{{"used_percentage":{p}}}"#));
        }
        let context = ctx(&format!(r#"{{"rate_limits":{{{}}}}}"#, stdin.join(",")));

        let mut cache = Vec::new();
        if let Some(p) = c5 {
            cache.push(format!(r#"{{"kind":"session","percent":{p},"severity":"normal"}}"#));
        }
        if let Some(p) = cwk {
            cache.push(format!(r#"{{"kind":"weekly_all","percent":{p},"severity":"normal"}}"#));
        }
        if let Some(p) = cf {
            cache.push(format!(
                r#"{{"kind":"weekly_scoped","group":"weekly","percent":{p},"severity":"normal","scope":{{"model":{{"display_name":"Fable"}}}}}}"#
            ));
        }
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("usage.json"),
            format!(r#"{{"limits":[{}]}}"#, cache.join(",")),
        )
        .unwrap();

        let live = [("5h", s5), ("wk", swk)];
        let cached = [("5h", c5), ("wk", cwk), ("Fable", cf)];
        let mut expected: Vec<String> = Vec::new();
        if cached.iter().any(|(_, p)| p.is_some()) {
            for (label, p) in live {
                if let (Some(p), None) = (p, cached.iter().find(|(l, _)| *l == label).and_then(|(_, c)| *c)) {
                    expected.push(format!("{label} {p}%"));
                }
            }
            for (label, c) in cached {
                if let Some(c) = c {
                    let p = live.iter().find(|(l, _)| *l == label).and_then(|(_, p)| *p).unwrap_or(c);
                    expected.push(format!("{label} {p}%"));
                }
            }
        } else {
            for (label, p) in live {
                if let Some(p) = p {
                    expected.push(format!("{label} {p}%"));
                }
            }
        }

        let seg = render(&context, scoped_config(dir.path()));
        if expected.is_empty() {
            proptest::prop_assert!(seg.is_none());
        } else {
            proptest::prop_assert_eq!(seg.unwrap().text, expected.join(" \u{b7} "));
        }
    }
}
