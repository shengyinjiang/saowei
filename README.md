# 扫尾

清理 AI Agent 留在 Mac 上的垃圾数据。支持 Claude（命令行和桌面端）、Codex、Antigravity（agy）、WorkBuddy、豆包、Cursor、通义灵码、ego lite，以及它们共用的开发缓存。

用 Rust 写成，只支持 macOS 14 以上。不联网，不收集任何数据。界面有简体中文和英文，跟随系统语言。

*Saowei cleans up what AI agents leave behind on a Mac. The app and the command-line tool are available in Simplified Chinese and English and follow the system language.*

## 使用

双击 `dist/扫尾.app` 打开界面。也可以用命令行：

```bash
saowei scan                      # 扫描，只看不删
saowei clean                     # 预览会清掉什么
saowei clean --yes               # 清掉"放心清"的内容，先暂存 3 天
saowei clean --rule codex-image  # 预览某一条规则
saowei stash                     # 查看暂存区
saowei log                       # 清理记录：哪天动了什么
saowei growth                    # 和一天前比，谁多用了多少
```

命令行程序在应用里面：`dist/扫尾.app/Contents/MacOS/saowei`。

## 自己编译

需要 Rust 和苹果命令行工具（`xcode-select --install`），不需要 Xcode。

```bash
cargo test
scripts/package.sh
```

## 文档

- [设计](docs/设计.md)：分级、安全规则、代码结构、界面和图标
- [规划](docs/规划.md)：已经做了什么，后面做什么
- [清理清单](docs/清理清单.md)：每个 Agent 清什么、不清什么（由规则文件生成）
