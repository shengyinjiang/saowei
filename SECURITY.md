# Security policy

[简体中文](#安全政策)

## Reporting a vulnerability

Please don't open a public issue for a security problem. Report it through GitHub's [private vulnerability reporting](https://github.com/shengyinjiang/saowei/security/advisories/new): on the repository page, open the **Security** tab and choose **Report a vulnerability**. Only you and the maintainer can see the report.

Please include:

- the version or commit
- your macOS version
- steps to reproduce, ideally with the demo data from `scripts/demo-data.sh`
- what happened, and what could be lost or exposed

This is a small project maintained in spare time, so there is no guaranteed response time. Please allow time for a fix before you publish details.

## What counts

Saowei moves and deletes files, so these matter most:

- deleting or moving something outside the folders a rule names
- getting past the protected list, or following a symbolic link to another place
- cleaning files that are in use or changed after the scan
- making the app load outside content or run commands it shouldn't
- any network connection other than Check for Updates, Update and Automatic Updates when it is turned on, or any data leaving the Mac

If a rule is simply too aggressive and cleans something useful from a folder it names, that is a bug. Use the bug report form, unless making it public would put people's data at risk.

## Supported versions

Only the latest code on `main` gets fixes. There are no releases yet.

---

# 安全政策

## 报告漏洞

安全问题请不要开公开的 Issue。请用 GitHub 的[私密漏洞报告](https://github.com/shengyinjiang/saowei/security/advisories/new)提交：在仓库页面打开 **Security** 标签，选 **Report a vulnerability**。只有你和维护者能看到。

请写上：

- 版本号或提交编号
- macOS 版本
- 怎么重现，最好用 `scripts/demo-data.sh` 造的演示数据
- 发生了什么，可能丢失或泄露什么

这是业余时间维护的小项目，不保证多久回复。公开细节之前，请留出修复的时间。

## 哪些算安全问题

扫尾会移动和删除文件，所以最要紧的是这些：

- 删除或移动了规则写明的目录以外的东西
- 绕过保护名单，或顺着符号链接动到了别的地方
- 清掉了正在用的，或扫描之后又改动过的文件
- 让应用加载外部内容，或运行不该运行的命令
- “检查更新”“更新”和已打开的“自动更新”以外的任何联网行为，或数据离开这台 Mac

如果只是规则太激进，在它写明的目录里清掉了有用的东西，那是普通问题，请用 Issue 里的问题报告表单；公开后会让别人的数据有风险的除外。

## 支持的版本

只修复 `main` 上的最新代码。目前还没有发布过版本。
