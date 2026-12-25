# Contributing to Saowei

[简体中文](#参与贡献)

Thank you for helping. Issues and pull requests are welcome in English or Chinese. By taking part, you agree to follow the [Code of Conduct](CODE_OF_CONDUCT.md).

Saowei deletes people's files, so being careful matters more than freeing more space.

## Set up

You need macOS 14.5 or later, Rust 1.92 or later, and Apple's command-line tools (`xcode-select --install`).

```bash
cargo build --workspace
```

```bash
cargo test --workspace
```

The tests work in temporary folders and don't touch your real files.

The code is in three crates:

- `crates/core`: rules, scanning, cleaning and the holding area. The rules are in `crates/core/rules/rules.toml`.
- `crates/cli`: the `saowei` command.
- `crates/app`: the Mac app. Its interface is in `crates/app/ui`.

## Try it on demo data

Don't test cleaning on your own files. Create demo data in a folder that doesn't exist yet:

```bash
scripts/demo-data.sh /tmp/saowei-demo
```

Then point Saowei at it. `SAOWEI_ROOT` moves every path into that folder, and `SAOWEI_DAYS` moves the clock forward so the new files count as old:

```bash
SAOWEI_ROOT=/tmp/saowei-demo SAOWEI_DAYS=40 cargo run -p saowei-cli -- scan --all
```

Check that `SAOWEI_ROOT` is set each time before you add `--yes`.

## Add a cleaning rule

### 1. Choose the level

A new rule should be **Listed only** (`keep`) or **Review** (`confirm`).

Use **Safe** (`safe`) only if you can show that the content is rebuilt automatically or is no longer used. Safe items are selected by default, and daily cleaning removes them without asking.

If you aren't sure, choose the more careful level. A rule can be relaxed later, but a deleted file can't be brought back.

### 2. Collect the evidence

Explain these in the pull request:

- what creates the files, and when
- how you know they can go, such as documentation, source code, or what you saw after moving them away and using the app
- what stops working afterwards, and whether it comes back by itself
- which version of the agent you checked

### 3. Write the rule

Edit `crates/core/rules/rules.toml`:

```toml
[[rule]]
id = "example-log"
agent = "example"
name = "运行日志"
name_en = "Logs"
base = "{home}/Library/Logs/Example"
paths = ["*"]
level = "confirm"
idle_hours = 720
why = "应用自己的日志。"
why_en = "The app's own logs."
effect = "查不到一个月以前的日志。"
effect_en = "Logs older than a month can't be looked up."
```

- `name`, `why` and `effect` are Chinese. `name_en`, `why_en` and `effect_en` are English. All six are required. If you only know one language, ask for help in the pull request.
- `base` starts with `{home}` or `{tmp}/`. Make it as specific as you can.
- `paths` are matched one folder level at a time. Only `*` and `[0-9]` work as wildcards.
- A rule that cleans needs `idle_hours` (hours without changes), `quit` (apps that must be closed), or both.
- Set `rescue = true` if the folder might hold reports, videos or documents.
- For old program versions, use `keep_link` or `keep_newest` so the version in use is kept.

The comments at the top of the file describe every field. A new agent also needs an `[[agent]]` entry.

### 4. Update the cleaning list

`docs/清理清单.md` is generated, and a test fails if it is out of date. It must be generated in Chinese:

```bash
SAOWEI_LANG=zh cargo run -q -p saowei-cli -- rules --md > docs/清理清单.md
```

This is the same as `saowei rules --md > docs/清理清单.md` with the language set to Chinese.

Then update the English version, `docs/rules.md`. It links to the Chinese one at the top:

```bash
SAOWEI_LANG=en cargo run -q -p saowei-cli -- rules --md > docs/rules.md
```

## Changing the interface

Read [DESIGN.md](DESIGN.md) first. Colors, text sizes, corners and shadows are set in its tables, and the app reads them when it is built. `style.css` only uses their names: a test fails if it contains a color or text size of its own.

## Versions and releases

Versions are dates: year, month and day, and the release of that day. `26.1225.1` is the first release on December 25, 2026, and January 3, 2027 starts with `27.103.1` (no leading zeros).

To release: change `version` in `Cargo.toml`, run `cargo build` so `Cargo.lock` follows, add a section to `CHANGELOG.md`, and open a pull request with only these changes. After it is merged, build the installer on your own Mac from `main` and publish it:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
UNIVERSAL=1 DMG=1 bash scripts/package.sh
gh release create v26.1225.1 dist/Saowei-26.1225.1.dmg dist/Saowei-26.1225.1.dmg.sha256 --target main --title "扫尾 Saowei 26.1225.1" --notes-file .github/RELEASE_NOTES.md
```

## Before you open a pull request

- `cargo fmt --all` leaves no changes.
- `cargo clippy --workspace --all-targets -- -D warnings` passes.
- `cargo test --workspace` passes.
- Text that people see is written in both languages, with `tr!("中文", "English")` in Rust and `L('中文', 'English')` in the interface.
- Changes to safety checks, cleaning or the holding area come with a test in `crates/core/tests/flow.rs`.
- Changes that users will notice are added to [CHANGELOG.md](CHANGELOG.md).
- Screenshots, logs and examples don't show your user name, project names or conversations.

Keep each pull request to one topic. For a large change, open an issue first.

Report security problems privately, as described in [SECURITY.md](SECURITY.md).

---

# 参与贡献

谢谢你愿意帮忙。Issue 和 PR 用中文或英文都可以。参与时请遵守[行为准则](CODE_OF_CONDUCT.md)。

扫尾会删除别人的文件，所以谨慎比多腾出空间更重要。

## 搭环境

需要 macOS 14.5 以上、Rust 1.92 以上，以及 Xcode 命令行工具（`xcode-select --install`）。

```bash
cargo build --workspace
```

```bash
cargo test --workspace
```

测试只在临时目录里进行，不会碰你的真实文件。

代码分三部分：

- `crates/core`：规则、扫描、清理和暂存区。规则在 `crates/core/rules/rules.toml`。
- `crates/cli`：命令行 `saowei`。
- `crates/app`：Mac 应用，界面在 `crates/app/ui`。

## 用演示数据试

不要拿自己的文件试清理。先在一个还不存在的目录里造演示数据：

```bash
scripts/demo-data.sh /tmp/saowei-demo
```

再让扫尾指向它。`SAOWEI_ROOT` 把全部路径换到这个目录下，`SAOWEI_DAYS` 把时间拨快，让刚建的文件算成旧文件：

```bash
SAOWEI_ROOT=/tmp/saowei-demo SAOWEI_DAYS=40 cargo run -p saowei-cli -- scan --all
```

每次加 `--yes` 之前，先确认设了 `SAOWEI_ROOT`。

## 加一条清理规则

### 1. 选分级

新规则默认应该是**只提示**（`keep`）或**要你看**（`confirm`）。

只有能说明内容会自动重新生成，或确实不再使用，才用**放心清**（`safe`）。“放心清”会默认勾选，每天自动清理也会直接清掉它，不再询问。

拿不准就选更谨慎的一级。规则以后可以放宽，删掉的文件找不回来。

### 2. 准备依据

请在 PR 里说明：

- 这些文件是谁、在什么时候生成的
- 怎么知道可以清，例如官方文档、源代码，或者把它们挪走后继续使用应用的结果
- 清掉以后什么会受影响，会不会自己恢复
- 你核对的是哪个版本的 Agent

### 3. 写规则

改 `crates/core/rules/rules.toml`，写法见上面英文部分的例子。

- `name`、`why`、`effect` 写中文，`name_en`、`why_en`、`effect_en` 写英文，六个都要有。只会一种语言时，可以在 PR 里请人帮忙。
- `base` 以 `{home}` 或 `{tmp}/` 开头，尽量写得具体。
- `paths` 按目录一级一级匹配，通配符只支持 `*` 和 `[0-9]`。
- 会清理的规则，必须写 `idle_hours`（多少小时没有改动）或 `quit`（要先退出哪些应用），也可以都写。
- 目录里可能有报告、视频、文档时，写上 `rescue = true`。
- 清旧版本程序时，用 `keep_link` 或 `keep_newest` 保住正在用的版本。

每个字段的说明在文件开头的注释里。新增 Agent 时，还要加一段 `[[agent]]`。

### 4. 更新清理清单

`docs/清理清单.md` 是生成出来的，没更新时测试会失败。必须用中文生成：

```bash
SAOWEI_LANG=zh cargo run -q -p saowei-cli -- rules --md > docs/清理清单.md
```

语言已经是中文时，和 `saowei rules --md > docs/清理清单.md` 一样。

再更新英文版 `docs/rules.md`，它的第一行是指向中文版的链接：

```bash
SAOWEI_LANG=en cargo run -q -p saowei-cli -- rules --md > docs/rules.md
```

## 改界面

先看 [DESIGN.md](DESIGN.md)。颜色、字号、圆角和阴影都写在它的表格里，软件编译时从那里读。`style.css` 只用它们的名字，直接写颜色或字号的话，测试不通过。

## 版本号和发布

版本号是日期：年、月日、当天第几版。`26.1225.1` 是 2026 年 12 月 25 日的第一版；2027 年 1 月 3 日从 `27.103.1` 开始（前面不补 0）。

发布时：改 `Cargo.toml` 里的 `version`，跑一次 `cargo build` 让 `Cargo.lock` 跟上，在 `CHANGELOG.md` 加一节，单独提一个 PR。合并后，在自己的 Mac 上切到 `main`，打好安装包再发布：

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
UNIVERSAL=1 DMG=1 bash scripts/package.sh
gh release create v26.1225.1 dist/Saowei-26.1225.1.dmg dist/Saowei-26.1225.1.dmg.sha256 --target main --title "扫尾 Saowei 26.1225.1" --notes-file .github/RELEASE_NOTES.md
```

## 提交 PR 之前

- 运行 `cargo fmt --all` 后没有新的改动。
- `cargo clippy --workspace --all-targets -- -D warnings` 通过，没有警告。
- `cargo test --workspace` 全部通过。
- 用户能看到的文字都写了中英文：Rust 用 `tr!("中文", "English")`，界面用 `L('中文', 'English')`。
- 改了安全检查、清理或暂存区，要在 `crates/core/tests/flow.rs` 里加测试。
- 用户能感觉到的变化，写进 [CHANGELOG.md](CHANGELOG.md)。
- 截图、日志和例子里没有你的用户名、项目名和对话内容。

一个 PR 只做一件事。改动比较大时，请先开 Issue 讨论。

安全问题请按 [SECURITY.md](SECURITY.md) 私下报告。
