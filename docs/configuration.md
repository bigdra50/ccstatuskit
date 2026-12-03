# Configuration

English | [日本語](configuration.ja.md) | [简体中文](configuration.zh-CN.md)

ccstatuskit reads `$XDG_CONFIG_HOME/ccstatuskit/config.toml`
(`~/.config/ccstatuskit/config.toml` by default).
Set the `CCSTATUSKIT_CONFIG` environment variable to use another path.

A missing config falls back to built-in defaults. A *broken* config also
falls back to defaults — the statusline never goes blank over a
configuration mistake, but the layout resets until the TOML parses again
(a warning goes to stderr).

## Layout: the `format` template

```toml
format = """
$model $directory $git
$ctx $usage
"""
```

- `$name` and `${name}` reference builtin modules; `${custom.x}` references
  a `[custom.x]` entry (the dot requires braces).
- Every template line is a statusline row. Rows are declared, not
  positioned — there are no line numbers.
- A hidden module collapses out of its row; a row whose modules all hid
  (and whose literals are whitespace) disappears entirely.
- `\$` produces a literal dollar, `\\` a literal backslash. Unknown module
  names hide silently, so a config written for a newer version degrades
  gracefully.
- Default when unset:
  `$model $directory $memory $ctx $time $git\n$project $usage`

## Builtin modules

| Module | Segment | Notes |
| --- | --- | --- |
| `model` | Model name with family color | Hidden when stdin has no model info |
| `directory` | Project-relative path | Falls back to the cwd basename |
| `git` | Branch, dirty/staged/untracked, merge/rebase, ahead/behind | Runs `git` with `GIT_OPTIONAL_LOCKS=0`; hidden outside a repository |
| `memory` | System RAM used/total in GB | Colored at >60% / >80% |
| `ctx` | Context-window usage percent | Colored at ≥40% / ≥60%; hidden until Claude Code reports it |
| `time` | Clock plus session duration | Duration from `cost.total_duration_ms` |
| `project` | Project type icon + version | Unity, Node/React/Vue/Next, Rust, Go, Python, .NET, Ruby, Java, Kotlin, PHP, Swift |
| `usage` | Claude quota windows | See below |
| `cursor` | Cursor plan usage per pool | See below |

Every builtin accepts two common options:

```toml
[git]
disabled = true              # remove the module entirely

[model]
style = "bold fg:#FF79C6"    # override the default color
```

## Styles and the palette

Style strings follow starship's format: whitespace-separated tokens.

- Attributes: `bold`, `dimmed`, `italic`, `underline`, `inverted`
- Colors: `fg:` / `bg:` with `#rrggbb`, a 0-255 ANSI index, or a named
  ANSI color (`black`, `red`, `green`, `yellow`, `blue`, `purple`,
  `cyan`, `white`, plus `bright-` variants; `magenta` is an alias of `purple`)

Named colors come from the `[palette]` table:

```toml
[palette]
hot = "#FF5555"

[ctx]
style = "bold fg:hot"
```

## Usage quotas

```toml
[usage]
scoped = true            # also fetch per-model quotas (unofficial API, opt-in)
only = ["fable"]         # filter which windows to show
show_reset = true        # append each window's reset time
show_pace = true         # weekly usage against an even 7-day burn
cache_ttl = 120          # scoped cache freshness in seconds
```

Without `scoped`, the module renders the official `rate_limits` data
Claude Code pipes in (5-hour and 7-day windows, Pro/Max plans) and never
touches the network.

With `scoped = true`, per-model weekly quotas (e.g. Fable) come from the
same unofficial endpoint Claude Code itself uses. A detached
`ccstatuskit --refresh-usage` process refreshes a stale-while-revalidate
disk cache; renders only ever read the disk. A failed refresh is retried
once per `cache_ttl`. The 5h and weekly windows
still come from stdin when it has them; the cache fills only the windows
stdin lacks. **The scoped source is unofficial and may break without
notice.**

`only` entries: `"five_hour"` (aliases `"5h"`, `"session"`),
`"seven_day"` (aliases `"wk"`, `"weekly"`), or a case-insensitive
model-name substring such as `"fable"`. An empty list shows everything.

`show_reset = true` appends when each window resets, in local time:
`→16:00` when the reset lands within the next 24 hours, `→Fri 16:00`
up to 6 days out, `→Feb 7 16:00` beyond that. Reset times already in
the past or implausibly far ahead (stale or drifted data) are dropped.
It works with both sources; windows that report no reset time render
unchanged. Adjacent windows with the same displayed reset time share one
suffix: `wk 48% Fable 76% →Fri 01:00`.

`show_pace = true` compares each weekly window with the pace that would
use exactly 100% by the reset:

| Output | Meaning |
| --- | --- |
| `wk 50%▾13` | pace is 63%; 13 points of headroom |
| `wk 70%▴7` | pace is 63%; 7 points over, segment turns orange |

pace = round(100 × (7d − (resets_at − now)) / 7d). It is shown only when
the reset is within the next 7 days. The 5h window has no pace.

Advanced: `auto_refresh = false` disables the background refresh spawn,
and `cache_dir` overrides the cache location (defaults to
`$XDG_CACHE_HOME/ccstatuskit`).

## Cursor quotas

```toml
format = "$model $directory $git\n$ctx $usage $cursor"

[cursor]
only = ["api", "incl"]   # filter which pools to show
show_reset = true        # append the end of the billing cycle
cache_ttl = 300          # cache freshness in seconds
```

`$cursor` shows how much of each Cursor plan pool the current billing
cycle has used, for example `cursor api 42% auto 3% incl 18%`. Named
models that you run through Cursor's `agent` CLI, such as Gemini or GPT,
draw on the API pool, so it comes first. The module is opt-in. It renders
only when `format` contains `$cursor`.

| Label | Pool |
| --- | --- |
| `api` | The API pool. Named models draw on it. |
| `auto` | The Auto pool. |
| `incl` | All included usage of the plan. |

Each pool uses the thresholds of the usage module: ⚠ and orange from 80%,
⛔ and red from 95%. The segment color follows the highest pool that is
shown.

`only` entries: `"api"`, `"auto"`, or `"incl"` (aliases `"included"` and
`"total"`), case-insensitive. An empty list shows every pool. A list that
names no pool hides the module.

`show_reset = true` appends the end of the billing cycle in local time,
for example `→Feb 15 21:00`. The format is the same as for
`[usage] show_reset`.

A detached `ccstatuskit --refresh-cursor` process fetches the numbers
from the dashboard endpoint that the `/usage` command of the Cursor agent
CLI uses. It writes them to `cursor.json` in the cache directory.
Renders only read the disk. A failed refresh is retried once per
`cache_ttl` (default 300). **The endpoint is unofficial and may break
without notice.**

The refresh uses the token that the Cursor agent CLI stores when you sign
in:

1. On macOS, the `cursor-access-token` keychain item.
2. On every OS, `accessToken` in the `auth.json` of the agent CLI:
   `~/.cursor/auth.json` on macOS, `%APPDATA%\Cursor\auth.json` on
   Windows, and `$XDG_CONFIG_HOME/cursor/auth.json` (default
   `~/.config/cursor/auth.json`) on other systems.

On Linux and Windows, ccstatuskit does not read a token that the agent
CLI keeps in the OS secret store, so the module stays hidden. The token
never appears in output, logs, or the cache.

No live source can correct the cache, so the module hides instead of
showing old numbers:

- when the cache is older than 12 × `cache_ttl` (one hour at the
  default), which happens when every refresh fails
- when the billing cycle in the cache has ended
- when the payload has no plan usage, as on spend-based enterprise plans

`disabled`, `style`, `auto_refresh`, and `cache_dir` work as in
`[usage]`.

## Custom modules

Any executable becomes a module through the
[module contract](module-contract.md):

```toml
format = "$model ${custom.pr}"

[custom.pr]
command = "jq -r '.pr.number // empty' | sed 's/^/#/'"
style = "fg:cyan"
when_dir = [".git"]      # run only when one of these exists in the project dir
# shell = ["bash", "-c"] # default: ["sh", "-c"] (unix) / ["cmd", "/C"] (windows)
# disabled = true
```

The child receives the raw stdin JSON plus `CCSK_*` env vars; its first
stdout line becomes the segment, and empty output hides it. A module
whose only job is a side effect (write a marker file, ping a socket) is
legal: print nothing and it never appears.

## Global options

```toml
command_timeout = 250    # wall-clock budget in ms shared by all modules
```

Set the `NO_COLOR` environment variable to strip all styling.

## Diagnosing problems

The render path hides mistakes by design. When something doesn't show
up, ask the doctor:

```sh
ccstatuskit doctor
```

It reports the resolved config path, TOML and format-template errors,
invalid styles and palette entries, unknown module names, custom
references without tables, the scoped-usage credential and cache state,
and the Cursor credential and cache state when `format` uses `$cursor`.
Errors exit 1; warnings (things that merely hide) exit 0.

## Behavior on errors

| Event | Result |
| --- | --- |
| Module panics, errors, or times out | Its segment is omitted; the row survives |
| Malformed stdin JSON | Modules render what they can; exit code stays 0 |
| Broken config TOML | Defaults are used; warning on stderr |
| Unknown module name in `format` | Hidden silently |

## Full example

```toml
# Row 1: session state / Row 2: Claude info / Row 3: dev environment.
# Row 3 disappears automatically outside recognized projects.
format = """
$directory $memory $time $git
$model $ctx $usage
$project ${custom.unilyze}
"""

[usage]
scoped = true

[custom.unilyze]
command = "unilyze statusline"
when_dir = ["Assets"]
```

Changes take effect on the next render — every render is a fresh
process, so there is nothing to restart.
