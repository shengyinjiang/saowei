<!-- Write in English or Chinese. 中文或英文都可以。 -->

## What changed / 改了什么

## Why / 为什么

<!-- Link the issue if there is one. 有相关 Issue 就写上编号。 -->

## Checks / 检查

- [ ] `cargo fmt --all` leaves no changes / 运行后没有新的改动
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes / 通过，没有警告
- [ ] `cargo test --workspace` passes / 全部通过
- [ ] Text people see is in both Chinese and English / 用户能看到的文字都有中英文
- [ ] No user names, project names or conversations in code, logs or screenshots / 代码、日志、截图里没有用户名、项目名和对话内容

## If this changes what gets cleaned / 如果改动了清理范围

<!-- Delete this section if it doesn't apply. 不涉及就删掉这一节。 -->

- [ ] New rules are Listed only (`keep`) or Review (`confirm`), or I explain below why Safe is right / 新规则是“只提示”或“要你看”；用“放心清”的，下面写了理由
- [ ] I updated `docs/清理清单.md` and `docs/rules.md` / 已更新中英文清理清单
- [ ] I tried it on demo data or in a test, not only on my own files / 用演示数据或测试试过，不只是在自己的文件上试

**What creates these files / 这些文件是谁生成的：**

**How you know they can go / 为什么可以清：**

**What happens after cleaning / 清掉以后会怎样：**

**Agent version checked / 核对的 Agent 版本：**
