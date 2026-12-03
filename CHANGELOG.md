# Changelog

All notable changes to this project are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- `$cursor`: Cursor plan usage for the current billing cycle, such as
  `cursor api 42% auto 3% incl 18%`. Named models run through Cursor's
  `agent` CLI draw on the API pool. The numbers come from an unofficial
  Cursor dashboard endpoint through the same background-refreshed cache as
  scoped usage, using the token the Cursor agent CLI stores (macOS
  keychain or its `auth.json`). Opt in by adding `$cursor` to `format`.
  `[cursor]` takes `only`, `show_reset`, `cache_ttl`, `auto_refresh` and
  `cache_dir`. `ccstatuskit doctor` reports its credential and cache state
- `[usage] show_reset = true` appends each quota window's reset time in
  local time: `→16:00` when the reset lands within the next 24 hours,
  `→Fri 16:00` up to 6 days out, `→Feb 7 16:00` beyond that. Stale or
  implausible reset times are dropped. Works with both the official
  stdin `rate_limits` data and the scoped cache. Adjacent windows that
  reset at the same displayed time share one suffix:
  `wk 48% Fable 76% →Fri 01:00`
- `[usage] show_pace = true` appends how far each weekly window is from an
  even burn over 7 days: `wk 50%▾13` (13 points of headroom) or `wk 70%▴7`
  (7 points over pace). Over pace turns the segment orange
- Schema-drift hardening for `rate_limits`: a malformed window costs only
  that window, and a drifted `resets_at` (float or RFC 3339 string) only
  the reset suffix, instead of hiding the whole usage segment

### Fixed

- With `scoped = true`, the 5h and weekly windows come from stdin when
  Claude Code provides them, and the cache fills only the windows stdin
  lacks. Previously a failing refresh froze them, and a cache without a
  session entry hid the 5h window
- A failing scoped-usage refresh is retried once per `cache_ttl` instead of
  on every render. A failed fetch never updates the cache, so every render
  used to spawn another refresh process while the endpoint was down

## [0.2.0] - 2026-07-18

### Added

- `ccstatuskit doctor`: diagnoses what the fail-soft render hides — config
  resolution, TOML and format-template errors, invalid styles and palette
  entries, unknown module names, custom references without tables, shell
  resolution, and scoped-usage credential/cache state. Errors exit 1
- `ccstatuskit test-module '<cmd>'`: exercises a command against the module
  contract with full- and empty-context scenarios, reporting the resulting
  segment (or why it hid), timing against the render budget, and stderr
- `--version` / `--help`; an interactive invocation prints help instead of
  waiting on stdin
- Japanese and Simplified Chinese documentation with CI-enforced structural
  sync, a README screenshot, and `mise run install` / `mise run test` tasks

### Fixed

- The Vue project icon uses the Nerd Fonts v3 codepoint; the old v2-range
  glyph rendered as an Arabic ligature or a replacement box on current fonts
- The release workflow creates the GitHub Release before uploading binaries

## [0.1.0] - 2026-07-16

### Added

- `format` TOML template with `$module` placeholders; template lines are
  statusline rows, and rows collapse automatically when all their modules hide
- Eight builtin modules: `model`, `directory`, `git`, `memory`, `ctx`,
  `time`, `project`, `usage`
- `usage` module: official stdin `rate_limits` (5-hour / 7-day) by default,
  opt-in per-model quotas (`scoped = true`) via a stale-while-revalidate
  disk cache refreshed by a detached `--refresh-usage` process
- External module contract v1 (`[custom.x]`): raw stdin JSON passthrough,
  `CCSK_*` env vars, first-stdout-line segments, empty output hides
- starship-style `style` strings with a named `[palette]`; `NO_COLOR` support
- Parallel module execution with a global deadline and fail-soft semantics:
  the binary always renders and always exits 0
- Windows support, including process-tree kill on custom-module timeout and
  non-inheritable std handles so children can never hold the statusline pipe
- Release binaries for Linux (gnu/musl), macOS (x64/arm64), and Windows (msvc)

[Unreleased]: https://github.com/bigdra50/ccstatuskit/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/bigdra50/ccstatuskit/releases/tag/v0.2.0
[0.1.0]: https://github.com/bigdra50/ccstatuskit/releases/tag/v0.1.0
