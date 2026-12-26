# 扫尾

[English](README.md) | **简体中文**

清理 AI Agent 留在 Mac 上的垃圾数据，也能把不用的应用连同它留下的文件一起卸载干净。

**[下载最新版](https://github.com/shengyinjiang/saowei/releases/latest)**　macOS 14.5 以上，Apple 芯片和 Intel 都支持

| 还能清多少 | 卸载应用 |
|:---:|:---:|
| <img src="docs/images/zh-overview.png" alt="还能清多少"> | <img src="docs/images/zh-apps.png" alt="卸载应用"> |
| **哪个 Agent 占得多** | **清理前先确认** |
| <img src="docs/images/zh-agent.png" alt="哪个 Agent 占得多"> | <img src="docs/images/zh-clean.png" alt="清理前先确认"> |

<sub>截图里是演示数据。</sub>

## 安装

1. [下载](https://github.com/shengyinjiang/saowei/releases/latest) `Saowei-版本号.dmg`，双击打开，把"扫尾"拖进"应用程序"。
2. 第一次打开会被系统拦下，到"系统设置 → 隐私与安全性"里点"仍要打开"，只需一次。

> 现在还很早期，没有苹果的正式签名，只在作者自己的 Mac 上用过。丢不起的东西请另外备份。

## 支持哪些 Agent

Claude、Codex、Antigravity、WorkBuddy、豆包、Cursor、通义灵码、ego lite，以及它们干过活的项目。

<details>
<summary><b>每个 Agent 能找出什么</b></summary>

| Agent | 能找出什么（举例） |
|---|---|
| Claude（命令行和桌面端） | 会话临时目录、旧版本程序、MCP 日志、缓存、旧会话记录 |
| Codex | 插件安装残留、旧版后台程序、生成的图片、旧会话记录 |
| Antigravity（agy） | 编辑器缓存、更新安装包、升级前的整份备份 |
| WorkBuddy | 更新残留、旧版备份、运行日志 |
| 豆包 | 更新安装包、运行日志、缓存 |
| Cursor | 编辑器缓存、运行日志、旧版命令行程序 |
| 通义灵码 | 旧版本程序、临时文件、代码索引 |
| ego lite | 浏览器缓存 |
| Agent 干过活的项目 | 废弃的 Git 工作树、项目的依赖和打包结果、测试截图、没进 Git 的大目录 |
| 共用的开发缓存 | npm、npx、Bun、pip 下载过的包 |

扫尾读各个 Agent 自己的记录来找项目，不会满硬盘乱找。

全部规则都在 [`rules.toml`](crates/core/rules/rules.toml) 里，整理好的清单见[清理清单](docs/清理清单.md)。

</details>

## 安全

- **清掉的能找回。** 先进暂存区，"放心清"的放 3 天，"要你看"的一直留着。
- **正在用的不碰。** 打开着的、最近改过的、应用没退出的，都不清。
- **卸载的应用能放回。** 一直留在暂存区，直到你自己清空。
- **成果先救出来。** 临时目录里有报告、视频、文档时，不会默认勾选。
- **不收集任何数据。** 只有你点“检查更新”和“更新”时，才会连 GitHub。打开“自动更新”后，每天会看一次，默认是关的。

也有不能找回的情况：移除 Git 工作树（分支还在），以及你自己选了"立刻删除"。

<details>
<summary><b>安全检查的细节</b></summary>

1. **只报真实能腾出的空间。** APFS 的克隆文件看着占地方，删了却不释放。扫尾逐个文件读取独占大小，硬链接也只算一次。
2. **正在用的不碰。** 有程序打开着、最近改动过、应用没退出，都不清。查不出来时当作在用。只有一个例外：项目还在用，但里面的依赖、缓存、打包结果能重新生成，磁盘不够时可以自己勾；默认不勾，自动清理也不碰。
3. **成果先救出来。** 临时目录里有报告、视频、文档、设计稿、压缩包时，不会默认勾选。清之前可以先复制到 `~/扫尾存档`，逐字节核对，没存成就不清。
4. **清掉的都能找回，动过的都有记录。** 清理不直接删除，先移到暂存区。记录写不进去时，什么都不动。

Agent 页列出每个 Agent 一共占多少，以及其中现在能清的。勾上一个就能直接清它“放心清”的内容，点进去看细节。

从暂存区放回时，如果原来的位置已经有了新内容，不会覆盖，可以选个文件夹另存。

每个列表都能按大小或按时间排，再点一次倒过来。

有文件夹没给权限、没扫到时，概览页会写着“几处没扫到”，点一下能看到是哪里、怎么打开。

有项目要一直留着，点它右边的盾牌图标，设成“以后别清”。手动清理和每天自动清理都不会动它，再点一下就取消。

有三种情况不能从暂存区找回：

- **Git 工作树**用 `git worktree remove` 移除，分支还在，可以重新检出。有未提交改动、有独有文件、有提交不在任何分支上的，都会跳过。
- 在应用里选**“立刻删除”**，或在命令行加 `--now`，会跳过 3 天的暂存。
- 暂存到期的，和你自己清空的，就彻底没有了。

每一项在扫描时检查一遍，动手前再检查一遍。密钥、登录信息、Agent 的设置、技能和记忆等位置在固定的保护名单里，规则写错也删不掉。

</details>

<details>
<summary><b>三个分级</b></summary>

| 分级 | 意思 | 默认勾选 | 清理时 |
|---|---|---|---|
| **放心清** | 会自动重新生成，或已确认没用 | 是 | 在暂存区放 3 天，到期删除 |
| **要你看** | 可能还有用，如旧对话、图片 | 否 | 在暂存区一直留着，直到你清空 |
| **只提示** | 删了会坏，或是你的数据 | 不能选 | 不清 |

暂存区里的内容在删除之前仍然占着空间。到期的内容，会在下次用应用扫描时，或每天自动清理运行时删除。

</details>

<details>
<summary><b>隐私</b></summary>

扫尾不收集任何数据。只有你点“检查更新”和“更新”，或者打开了“自动更新”（默认关）时才联网，去 GitHub 看最新的版本号、下载新版。暂存区、清理记录、用量记录和设置都只存在你的 Mac 上，在 `~/Library/Application Support/Saowei`。

为了找到项目、判断哪些内容正在用，它会读取各 Agent 在本机的记录、正在运行的程序和它们打开的文件。这些信息不会离开你的 Mac。

</details>

## 更多用法

<details>
<summary><b>让 Agent 帮你看</b></summary>

不确定该清什么时，点屏幕左上角菜单栏里的“扫尾 → 复制 Skill 安装提示词”，粘贴给 Claude Code 或 Codex。它会装好扫尾的技能，看完告诉你建议清什么、留什么。以后直接说“用扫尾看看有什么能清的”就行。

想自己放技能文件，就选“导出 Skill…”。

- 它只给建议，清理还是你在扫尾里点。拒绝 `--yes` 只能挡住误操作，管不住一个能随意运行命令的 Agent，所以别让它跳过权限确认。
- 扫尾自己不会把数据发出去。但 Agent 会读到文件夹名称，这些会发给它背后的 AI 服务。

</details>

<details>
<summary><b>每天自动清理</b></summary>

默认关闭，手动清过一次之后，才能在设置里打开。每天 12:30 运行：先删除到期的内容，再把“放心清”的移到暂存区，最后发一条通知。“要你看”的不会自动动。一次要清的超过 20G 时不动手，提醒你先看一眼。

</details>

<details>
<summary><b>命令行</b></summary>

不加 `--yes` 就不会清理任何东西。

```bash
saowei scan                      # 扫描，只看不删。--all 逐项列出，--json 输出 JSON
saowei clean                     # 预览会清掉什么
saowei clean --yes               # 清掉“放心清”的内容，先暂存 3 天
saowei clean --agent claude      # 只预览一个 Agent
saowei clean --rule codex-image  # 只预览一条规则。“要你看”的内容必须这样指定
saowei stash                     # 查看暂存区
saowei stash restore <编号>      # 放回原处
saowei stash empty --yes         # 清空暂存区，不能恢复
saowei log                       # 清理记录：哪天动了什么
saowei growth                    # 和大约一天前比，各 Agent 多用了多少
saowei rules                     # 列出全部规则
saowei advise                    # 给 Agent 看的清单，只读
saowei skill                     # 给 Agent 的说明书（技能）
```

`clean` 还有两个选项：

- `--rescue`：先把报告、视频等成果复制到 `~/扫尾存档`。
- `--now`：“放心清”的内容不暂存，立刻删除。

`--yes` 只能由你在终端里运行，Agent 和脚本运行会被拒绝。`saowei auto` 是给每天的定时任务用的，打开了每天自动清理才能运行。

</details>

<details>
<summary><b>语言</b></summary>

默认跟随系统语言。可以在设置里选，也可以用命令行：

```bash
saowei lang         # 查看现在的设置
saowei lang zh      # 简体中文
saowei lang en      # 英文
saowei lang system  # 跟随系统
```

只想临时换一次，可以设环境变量 `SAOWEI_LANG=zh` 或 `en`。

</details>

<a id="编译"></a>

<details>
<summary><b>自己编译</b></summary>

需要：

- Rust 1.92 以上
- Xcode 命令行工具（`xcode-select --install`），不需要完整的 Xcode

```bash
scripts/package.sh
```

运行后得到 `dist/扫尾.app`，在访达里双击打开。

命令行工具在应用里面：`dist/扫尾.app/Contents/MacOS/saowei`。下面的例子假设 `saowei` 已经在 `PATH` 里。

</details>

## 文档

- [设计规范](DESIGN.md)：颜色、字号、文字和弹窗的规矩，改界面先看这个
- [设计](docs/设计.md)：分级、安全检查、代码结构、界面
- [规划](docs/规划.md)：已经做了什么，后面可能做什么
- [清理清单](docs/清理清单.md)：每个 Agent 清什么、不清什么，由规则文件生成
- [更新日志](CHANGELOG.md)（英文）

## 参与贡献

欢迎报告问题、补充规则，请先看 [CONTRIBUTING.md](CONTRIBUTING.md)。安全问题请按 [SECURITY.md](SECURITY.md) 私下报告。

## 许可证

扫尾使用 [MIT 许可证](LICENSE)。界面图标来自 [Phosphor Icons](https://phosphoricons.com)，同样是 MIT 许可，见 [`assets/PHOSPHOR-LICENSE`](assets/PHOSPHOR-LICENSE)。通义灵码的图标归阿里云所有，这里只用来标明是哪个产品。

扫尾是独立项目，和它支持的各个 Agent 的开发商没有关系。
