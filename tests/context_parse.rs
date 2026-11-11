use ccstatuskit::context::Context;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

#[test]
fn minimal_fixture_extracts_model_display_name() {
    let ctx = Context::from_stdin_json(fixture("minimal"));
    assert_eq!(ctx.model.unwrap().display_name.as_deref(), Some("Opus"));
    assert_eq!(ctx.cwd.as_deref(), Some("/workspace/project"));
}

#[test]
fn full_fixture_parses_all_key_fields() {
    let ctx = Context::from_stdin_json(fixture("full"));
    let ws = ctx.workspace.unwrap();
    assert_eq!(ws.project_dir.as_deref(), Some("/workspace/project"));
    assert_eq!(ws.repo.unwrap().name.as_deref(), Some("ccstatuskit"));
    let cw = ctx.context_window.unwrap();
    assert_eq!(cw.used_percentage, Some(8.25));
    let rl = ctx.rate_limits.unwrap();
    assert_eq!(rl.five_hour.unwrap().used_percentage, Some(23.5));
    assert_eq!(rl.seven_day.unwrap().resets_at, Some(1738857600));
    assert_eq!(ctx.cost.unwrap().total_duration_ms, Some(45000));
    assert_eq!(ctx.vim.unwrap().mode.as_deref(), Some("NORMAL"));
}

#[test]
fn unknown_fields_are_ignored() {
    let ctx = Context::from_stdin_json(fixture("extra_fields"));
    assert_eq!(ctx.model.unwrap().display_name.as_deref(), Some("Opus"));
    assert_eq!(ctx.context_window.unwrap().total_input_tokens, Some(100));
}

#[test]
fn drifted_field_types_do_not_poison_the_rest() {
    let ctx = Context::from_stdin_json(fixture("partial"));
    // Drifted fields degrade to None...
    assert!(ctx.context_window.is_none());
    assert!(ctx.cost.is_none());
    // ...while intact fields still parse.
    assert_eq!(ctx.cwd.as_deref(), Some("/workspace/project"));
    assert_eq!(
        ctx.rate_limits.unwrap().five_hour.unwrap().used_percentage,
        Some(23.5)
    );
}

#[test]
fn malformed_json_yields_default_context_with_raw_preserved() {
    let ctx = Context::from_stdin_json("not json at all {".to_string());
    assert!(ctx.cwd.is_none());
    assert!(ctx.model.is_none());
    assert_eq!(ctx.raw, "not json at all {");
}

#[test]
fn raw_input_is_preserved_verbatim_for_passthrough() {
    let raw = fixture("full");
    let ctx = Context::from_stdin_json(raw.clone());
    assert_eq!(ctx.raw, raw);
}

#[test]
fn rate_window_resets_at_accepts_float_and_rfc3339_epochs() {
    let ctx = Context::from_stdin_json(
        r#"{"rate_limits":{
            "five_hour":{"used_percentage":23.5,"resets_at":1738425600.9},
            "seven_day":{"used_percentage":41.2,"resets_at":"2025-02-06T16:00:00+00:00"}}}"#
            .to_string(),
    );
    let rl = ctx.rate_limits.unwrap();
    assert_eq!(rl.five_hour.unwrap().resets_at, Some(1738425600));
    assert_eq!(rl.seven_day.unwrap().resets_at, Some(1738857600));
}

#[test]
fn unparseable_resets_at_costs_only_the_reset_field() {
    let ctx = Context::from_stdin_json(
        r#"{"rate_limits":{"five_hour":{"used_percentage":23.5,"resets_at":"soon"}}}"#.to_string(),
    );
    let fh = ctx.rate_limits.unwrap().five_hour.unwrap();
    assert_eq!(fh.used_percentage, Some(23.5));
    assert_eq!(fh.resets_at, None);
}

#[test]
fn a_drifted_window_shape_costs_only_that_window() {
    let ctx = Context::from_stdin_json(
        r#"{"rate_limits":{
            "five_hour":"broken",
            "seven_day":{"used_percentage":41.2,"resets_at":1738857600}}}"#
            .to_string(),
    );
    let rl = ctx.rate_limits.unwrap();
    assert!(rl.five_hour.is_none());
    assert_eq!(rl.seven_day.unwrap().used_percentage, Some(41.2));
}
