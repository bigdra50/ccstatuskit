# 設定リファレンス

[English](configuration.md) | 日本語 | [简体中文](configuration.zh-CN.md)

ccstatuskit は `$XDG_CONFIG_HOME/ccstatuskit/config.toml`
（既定では `~/.config/ccstatuskit/config.toml`）を読む。
環境変数 `CCSTATUSKIT_CONFIG` で別のパスを指定できる。

設定ファイルがなければ組み込みのデフォルトで動く。
設定が*壊れている*場合もデフォルトにフォールバックする。
設定ミスで statusline が消えることはないが、TOML が直るまでレイアウトはデフォルトに戻る（stderr に警告が出る）。

## レイアウト: `format` テンプレート

```toml
format = """
$model $directory $git
$ctx $usage
"""
```

- `$name` と `${name}` は builtin モジュールを、`${custom.x}` は
  `[custom.x]` エントリを参照する（ドットには波括弧が必要）。
- テンプレートの各行が statusline の行になる。行は宣言するものであり、
  位置指定するものではない。行番号は存在しない。
- 非表示のモジュールは行から詰めて消える。全モジュールが隠れた行
  （リテラルが空白のみの行）は行ごと消える。
- `\$` はリテラルのドル記号、`\\` はリテラルのバックスラッシュになる。
  未知のモジュール名は黙って非表示になるため、新しいバージョン向けの
  設定でも古いバイナリで安全に動く。
- 未設定時のデフォルト:
  `$model $directory $memory $ctx $time $git\n$project $usage`

## builtin モジュール

| モジュール | セグメント | 補足 |
| --- | --- | --- |
| `model` | モデル名（系統別の色付き） | stdin にモデル情報がなければ非表示 |
| `directory` | プロジェクト相対パス | なければ cwd の basename |
| `git` | ブランチ、変更状態、merge/rebase、ahead/behind | `GIT_OPTIONAL_LOCKS=0` で `git` を実行。repo 外では非表示 |
| `memory` | システムメモリ使用量（GB） | >60% / >80% で色が変わる |
| `ctx` | コンテキストウィンドウ使用率 | ≥40% / ≥60% で色が変わる。Claude Code が報告するまで非表示 |
| `time` | 現在時刻とセッション経過時間 | 経過時間は `cost.total_duration_ms` から |
| `project` | プロジェクト種別アイコンとバージョン | Unity、Node/React/Vue/Next、Rust、Go、Python、.NET、Ruby、Java、Kotlin、PHP、Swift |
| `usage` | Claude 利用枠 | 後述 |
| `cursor` | Cursor プランの枠ごとの使用率 | 後述 |

どの builtin も共通オプションを2つ受け付ける。

```toml
[git]
disabled = true              # モジュールを外す

[model]
style = "bold fg:#FF79C6"    # デフォルトの色を上書き
```

## style と palette

style 文字列は starship と同じ形式で、空白区切りのトークンを並べる。

- 属性: `bold`、`dimmed`、`italic`、`underline`、`inverted`
- 色: `fg:` / `bg:` に `#rrggbb`、0〜255 の ANSI 番号、または色名
  （`black`、`red`、`green`、`yellow`、`blue`、`purple`、`cyan`、`white` と
  `bright-` 系。`magenta` は `purple` の別名）

名前付きの色は `[palette]` テーブルで定義する。

```toml
[palette]
hot = "#FF5555"

[ctx]
style = "bold fg:hot"
```

## 利用枠の表示

```toml
[usage]
scoped = true            # モデル別枠も取得（非公式API、opt-in）
only = ["fable"]         # 表示する枠を絞る
show_reset = true        # 各枠のリセット時刻を末尾に追加
show_pace = true         # 週の枠を 7 日で均等に使うペースと比べる
cache_ttl = 120          # scoped キャッシュの鮮度（秒）
```

`scoped` なしでは、Claude Code が stdin に渡す公式の `rate_limits`
（5時間枠と7日枠、Pro/Max プラン）を表示し、ネットワークには一切触れない。

`scoped = true` にすると、モデル別の週次枠（Fable など）を
Claude Code 自身が使うのと同じ非公式エンドポイントから取得する。
切り離された `ccstatuskit --refresh-usage` プロセスが
stale-while-revalidate 方式のディスクキャッシュを更新し、
描画はディスクを読むだけである。
失敗した更新は `cache_ttl` ごとに 1 回だけ再試行する。
5時間枠と7日枠は、stdin にあればそちらを使い、stdin に無い枠だけをキャッシュで補う。
**scoped の取得元は非公式であり、予告なく壊れることがある。**

`only` に指定できるのは、`"five_hour"`（別名 `"5h"`、`"session"`）、
`"seven_day"`（別名 `"wk"`、`"weekly"`）、または `"fable"` のような
モデル名の部分一致（大文字小文字を区別しない）。空リストは全表示。

`show_reset = true` にすると、各枠のリセット時刻をローカル時刻で末尾に追加する。
24時間以内は `→16:00`、6日先までは `→Fri 16:00`、それより先は `→Feb 7 16:00` の形式。
過去の時刻やあり得ないほど先の時刻（stale・壊れたデータ）は表示しない。
どちらの取得元でも機能し、リセット時刻を持たない枠の表示は変わらない。
隣り合う枠のリセット時刻が同じ表示になるときは、末尾に 1 回だけ付ける（`wk 48% Fable 76% →Fri 01:00`）。

`show_pace = true` にすると、週の枠を、リセットまでにちょうど 100% を使い切るペースと比べる。

| 表示 | 意味 |
| --- | --- |
| `wk 50%▾13` | 目安は 63%。13 ポイントの余裕がある |
| `wk 70%▴7` | 目安は 63%。7 ポイント超えていて、橙で表示する |

目安 = round(100 × (7d − (resets_at − now)) / 7d)。
リセットが 7 日以内にあるときだけ表示する。
5h の枠には付けない。

高度な設定: `auto_refresh = false` でバックグラウンド更新の起動を止め、
`cache_dir` でキャッシュの場所を変えられる
（既定は `$XDG_CACHE_HOME/ccstatuskit`）。

## Cursor の利用枠

```toml
format = "$model $directory $git\n$ctx $usage $cursor"

[cursor]
only = ["api", "incl"]   # 表示する枠を絞る
show_reset = true        # 請求サイクルの終了時刻を末尾に追加
cache_ttl = 300          # キャッシュの鮮度（秒）
```

`$cursor` は現在の請求サイクルで Cursor プランの各枠をどれだけ使ったかを表示する（例: `cursor api 42% auto 3% incl 18%`）。
Cursor の `agent` CLI でモデル（Gemini、GPT など）を指定して使うと API 枠を消費するので、表示では API 枠を先頭に置く。
このモジュールは opt-in で、`format` に `$cursor` があるときだけ描画する。

| ラベル | 枠 |
| --- | --- |
| `api` | API 枠。モデルを指定して使うとここを消費する |
| `auto` | Auto 枠 |
| `incl` | プランに含まれる利用分の全体 |

各枠には usage モジュールと同じ閾値を使う。80% 以上で ⚠ と橙、95% 以上で ⛔ と赤になる。
セグメントの色は表示している枠のうち使用率が最も高い枠に従う。

`only` に指定できるのは `"api"`、`"auto"`、`"incl"`（別名 `"included"`、`"total"`）で、大文字小文字を区別しない。
空リストならすべての枠を表示する。どの枠にも当たらないリストではモジュールが非表示になる。

`show_reset = true` にすると、請求サイクルの終了時刻をローカル時刻で末尾に追加する（例: `→Feb 15 21:00`）。
形式は `[usage] show_reset` と同じ。

切り離された `ccstatuskit --refresh-cursor` プロセスが、Cursor agent CLI の `/usage` コマンドと同じダッシュボード用エンドポイントから数値を取得し、
キャッシュディレクトリの `cursor.json` に書き込む。
描画はディスクを読むだけである。
失敗した更新は `cache_ttl`（既定 300）ごとに 1 回だけ再試行する。
**このエンドポイントは非公式であり、予告なく壊れることがある。**

更新には Cursor agent CLI がサインイン時に保存したトークンを使う。

1. macOS ではキーチェーン項目 `cursor-access-token`。
2. どの OS でも agent CLI の `auth.json` にある `accessToken`。
   macOS は `~/.cursor/auth.json`、Windows は `%APPDATA%\Cursor\auth.json`、
   それ以外は `$XDG_CONFIG_HOME/cursor/auth.json`（既定は `~/.config/cursor/auth.json`）。

Linux と Windows では、agent CLI が OS のシークレットストアに保存したトークンを ccstatuskit は読まない。その場合モジュールは非表示のままになる。
トークンが出力、ログ、キャッシュに現れることはない。

キャッシュを最新の値で直せる取得元がないため、次の場合は古い数値を出さずに非表示にする。

- キャッシュが `cache_ttl` の 12 倍（既定で 1 時間）より古いとき。更新が失敗し続けるとこうなる
- キャッシュ内の請求サイクルが終わっているとき
- 支出ベースの enterprise プランのように、ペイロードにプランの利用状況がないとき

`disabled`、`style`、`auto_refresh`、`cache_dir` は `[usage]` と同じように働く。

## カスタムモジュール

[モジュール契約](module-contract.ja.md)に従えば、任意の実行ファイルがモジュールになる。

```toml
format = "$model ${custom.pr}"

[custom.pr]
command = "jq -r '.pr.number // empty' | sed 's/^/#/'"
style = "fg:cyan"
when_dir = [".git"]      # このパスが project dir にあるときだけ実行
# shell = ["bash", "-c"] # 既定: ["sh", "-c"] (unix) / ["cmd", "/C"] (windows)
# disabled = true
```

子プロセスは stdin の JSON と `CCSK_*` 環境変数を受け取り、
stdout の1行目がセグメントになる。空出力は非表示を意味する。
副作用だけが目的のモジュール（マーカーファイルの書き込みなど)も正当な使い方で、
何も出力しなければ画面には一切現れない。

## グローバルオプション

```toml
command_timeout = 250    # 全モジュール共通の実時間予算（ms）
```

環境変数 `NO_COLOR` を設定するとすべての装飾が消える。

## 問題の診断

描画パスは設計として設定ミスを隠す。
何かが表示されないときは doctor に聞く。

```sh
ccstatuskit doctor
```

解決された config パス、TOML と format テンプレートのエラー、不正な style と palette、
未知のモジュール名、テーブルのない custom 参照、scoped usage の認証情報とキャッシュ状態を報告する。
`format` が `$cursor` を使うときは、Cursor の認証情報とキャッシュ状態も報告する。
エラーは exit 1、警告（単に非表示になるだけのもの）は exit 0 になる。

## エラー時の挙動

| 事象 | 結果 |
| --- | --- |
| モジュールの panic、エラー、timeout | そのセグメントだけ省略され、行は生き残る |
| stdin の JSON が不正 | パースできた分だけ描画し、exit 0 を維持 |
| 設定 TOML が壊れている | デフォルトで動作し、stderr に警告 |
| `format` 内の未知のモジュール名 | 黙って非表示 |

## 設定例（全体）

```toml
# 1行目: セッション状態 / 2行目: Claude 情報 / 3行目: 開発環境。
# 認識できるプロジェクトの外では3行目が自動で消える。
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

変更は次の描画から反映される。
描画のたびに新しいプロセスが起動するので、再起動の類いは不要である。
