# 配置参考

[English](configuration.md) | [日本語](configuration.ja.md) | 简体中文

ccstatuskit 读取 `$XDG_CONFIG_HOME/ccstatuskit/config.toml`
（默认为 `~/.config/ccstatuskit/config.toml`）。
可通过环境变量 `CCSTATUSKIT_CONFIG` 指定其他路径。

没有配置文件时使用内置默认值。
配置文件*损坏*时同样回退到默认值。
配置错误绝不会让 statusline 消失，但在 TOML 修好之前布局会退回默认状态（stderr 会输出警告）。

## 布局：`format` 模板

```toml
format = """
$model $directory $git
$ctx $usage
"""
```

- `$name` 与 `${name}` 引用内置模块；`${custom.x}` 引用
  `[custom.x]` 条目（带点的名字必须用花括号）。
- 模板的每一行就是 statusline 的一行。行是声明出来的，不是定位出来的，
  不存在行号。
- 隐藏的模块会从行内收拢消失；整行模块都隐藏（且字面文本只有空白）时，
  该行整体消失。
- `\$` 表示字面美元符号，`\\` 表示字面反斜杠。未知模块名会静默隐藏，
  因此为新版本编写的配置在旧二进制上也能安全运行。
- 未设置时的默认值：
  `$model $directory $memory $ctx $time $git\n$project $usage`

## 内置模块

| 模块 | Segment | 备注 |
| --- | --- | --- |
| `model` | 模型名称（按系列着色） | stdin 无模型信息时隐藏 |
| `directory` | 相对于项目的路径 | 否则回退到 cwd 的 basename |
| `git` | 分支、工作区状态、merge/rebase、ahead/behind | 以 `GIT_OPTIONAL_LOCKS=0` 运行 `git`；仓库外隐藏 |
| `memory` | 系统内存用量（GB） | >60% / >80% 时变色 |
| `ctx` | 上下文窗口使用率 | ≥40% / ≥60% 时变色；Claude Code 上报之前隐藏 |
| `time` | 当前时间与会话时长 | 时长来自 `cost.total_duration_ms` |
| `project` | 项目类型图标与版本 | Unity、Node/React/Vue/Next、Rust、Go、Python、.NET、Ruby、Java、Kotlin、PHP、Swift |
| `usage` | Claude 配额窗口 | 见下文 |
| `cursor` | Cursor 订阅各配额池的使用率 | 见下文 |

每个内置模块都支持两个通用选项：

```toml
[git]
disabled = true              # 移除该模块

[model]
style = "bold fg:#FF79C6"    # 覆盖默认颜色
```

## 样式与调色板

样式字符串沿用 starship 的格式：以空白分隔的 token。

- 属性：`bold`、`dimmed`、`italic`、`underline`、`inverted`
- 颜色：`fg:` / `bg:` 后接 `#rrggbb`、0-255 的 ANSI 索引，或颜色名
  （`black`、`red`、`green`、`yellow`、`blue`、`purple`、`cyan`、`white`
  及 `bright-` 系列；`magenta` 是 `purple` 的别名）

命名颜色在 `[palette]` 表中定义：

```toml
[palette]
hot = "#FF5555"

[ctx]
style = "bold fg:hot"
```

## 配额显示

```toml
[usage]
scoped = true            # 同时获取按模型配额（非官方 API，需显式开启）
only = ["fable"]         # 筛选要显示的窗口
show_reset = true        # 追加显示每个窗口的重置时间
show_pace = true         # 将周配额与 7 天均匀消耗的进度比较
cache_ttl = 120          # scoped 缓存的新鲜度（秒）
```

不开启 `scoped` 时，模块只显示 Claude Code 通过 stdin 传入的官方
`rate_limits` 数据（5 小时与 7 天窗口，Pro/Max 订阅），完全不碰网络。

开启 `scoped = true` 后，按模型的每周配额（如 Fable）来自
Claude Code 自身使用的同一非官方端点。
独立的 `ccstatuskit --refresh-usage` 进程负责刷新
stale-while-revalidate 磁盘缓存，渲染只读磁盘。
刷新失败后，每个 `cache_ttl` 只重试一次。
5 小时与 7 天窗口在 stdin 提供时以 stdin 为准，缓存只补充 stdin 缺少的窗口。
**该数据源属于非官方接口，可能随时失效。**

`only` 可填：`"five_hour"`（别名 `"5h"`、`"session"`）、
`"seven_day"`（别名 `"wk"`、`"weekly"`），或如 `"fable"` 的
模型名子串（不区分大小写）。空列表显示全部。

`show_reset = true` 会在每个窗口末尾以本地时间追加重置时间：
24 小时内为 `→16:00`，6 天内为 `→Fri 16:00`，更远则为 `→Feb 7 16:00`。
已经过去或远得不合理的重置时间（过期或漂移的数据）不会显示。
两种数据源均适用；未提供重置时间的窗口显示不变。
相邻窗口的重置时间显示相同时，只在末尾追加一次（`wk 48% Fable 76% →Fri 01:00`）。

`show_pace = true` 会将每个周窗口与"到重置时恰好用完 100%"的进度比较：

| 输出 | 含义 |
| --- | --- |
| `wk 50%▾13` | 进度为 63%，还有 13 个百分点余量 |
| `wk 70%▴7` | 进度为 63%，超出 7 个百分点，段变为橙色 |

进度 = round(100 × (7d − (resets_at − now)) / 7d)。仅当重置在 7 天内时显示。5h 窗口不显示进度。

高级选项：`auto_refresh = false` 关闭后台刷新，
`cache_dir` 覆盖缓存位置（默认 `$XDG_CACHE_HOME/ccstatuskit`）。

## Cursor 配额

```toml
format = "$model $directory $git\n$ctx $usage $cursor"

[cursor]
only = ["api", "incl"]   # 筛选要显示的配额池
show_reset = true        # 追加显示计费周期的结束时间
cache_ttl = 300          # 缓存的新鲜度（秒）
```

`$cursor` 显示当前计费周期内 Cursor 订阅各配额池的使用比例，例如 `cursor api 42% auto 3% incl 18%`。
通过 Cursor 的 `agent` CLI 运行的指定模型（如 Gemini、GPT）消耗 API 配额池，因此 API 排在最前。
该模块需显式开启：只有 `format` 中包含 `$cursor` 时才会渲染。

| 标签 | 配额池 |
| --- | --- |
| `api` | API 配额池。指定模型消耗的就是它 |
| `auto` | Auto 配额池 |
| `incl` | 订阅所含用量的整体 |

每个配额池使用与 usage 模块相同的阈值：80% 起显示 ⚠ 并变为橙色，95% 起显示 ⛔ 并变为红色。
段的颜色取所显示配额池中最高的一级。

`only` 可填 `"api"`、`"auto"` 或 `"incl"`（别名 `"included"`、`"total"`），不区分大小写。
空列表显示全部。不匹配任何配额池的列表会隐藏模块。

`show_reset = true` 会以本地时间追加计费周期的结束时间，例如 `→Feb 15 21:00`。
格式与 `[usage] show_reset` 相同。

独立的 `ccstatuskit --refresh-cursor` 进程从 Cursor agent CLI 的 `/usage` 命令所用的同一仪表盘端点获取数值，
并写入缓存目录中的 `cursor.json`。
渲染只读磁盘。
刷新失败后，每个 `cache_ttl`（默认 300）只重试一次。
**该端点属于非官方接口，可能随时失效。**

刷新使用 Cursor agent CLI 登录时保存的 token：

1. macOS 上为钥匙串项 `cursor-access-token`。
2. 所有系统上为 agent CLI 的 `auth.json` 中的 `accessToken`：
   macOS 为 `~/.cursor/auth.json`，Windows 为 `%APPDATA%\Cursor\auth.json`，
   其他系统为 `$XDG_CONFIG_HOME/cursor/auth.json`（默认 `~/.config/cursor/auth.json`）。

在 Linux 与 Windows 上，ccstatuskit 不读取 agent CLI 保存在系统密钥库中的 token，此时模块保持隐藏。
token 不会出现在任何输出、日志或缓存中。

由于没有实时数据源能纠正缓存，以下情况下模块会隐藏，而不是显示旧数值：

- 缓存比 `cache_ttl` 的 12 倍（默认 1 小时）更旧时，即刷新持续失败时
- 缓存中的计费周期已经结束时
- 载荷中没有订阅用量时，例如按支出计费的企业订阅

`disabled`、`style`、`auto_refresh` 与 `cache_dir` 的作用与 `[usage]` 中相同。

## 自定义模块

依照[模块契约](module-contract.zh-CN.md)，任何可执行文件都能成为模块：

```toml
format = "$model ${custom.pr}"

[custom.pr]
command = "jq -r '.pr.number // empty' | sed 's/^/#/'"
style = "fg:cyan"
when_dir = [".git"]      # 仅当项目目录中存在该路径时运行
# shell = ["bash", "-c"] # 默认: ["sh", "-c"] (unix) / ["cmd", "/C"] (windows)
# disabled = true
```

子进程通过 stdin 收到原始 JSON，并获得 `CCSK_*` 环境变量；
stdout 的第一行成为 segment，空输出表示隐藏。
只为副作用而存在的模块（写标记文件、通知 socket 等）也是正当用法：
什么都不输出，它就永远不会出现在屏幕上。

## 全局选项

```toml
command_timeout = 250    # 所有模块共享的实时间预算（毫秒）
```

设置环境变量 `NO_COLOR` 可去掉全部样式。

## 诊断问题

渲染路径按设计隐藏错误。
当某些内容不显示时，去问 doctor：

```sh
ccstatuskit doctor
```

它报告解析出的配置路径、TOML 与 format 模板错误、非法的 style 与 palette 条目、
未知模块名、缺少表的 custom 引用、scoped usage 的凭据与缓存状态，
以及 `format` 使用 `$cursor` 时 Cursor 的凭据与缓存状态。
错误以 exit 1 退出；警告（只是被隐藏的内容）以 exit 0 退出。

## 出错时的行为

| 事件 | 结果 |
| --- | --- |
| 模块 panic、报错或超时 | 只省略它的 segment，整行保留 |
| stdin JSON 损坏 | 能解析多少渲染多少，退出码保持 0 |
| 配置 TOML 损坏 | 使用默认值运行，stderr 输出警告 |
| `format` 中出现未知模块名 | 静默隐藏 |

## 完整示例

```toml
# 第 1 行：会话状态 / 第 2 行：Claude 信息 / 第 3 行：开发环境。
# 在无法识别的项目之外，第 3 行会自动消失。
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

修改在下一次渲染时生效。
每次渲染都是全新进程，因此无需重启任何东西。
