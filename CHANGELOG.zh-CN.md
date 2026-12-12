# 更新日志

[English](CHANGELOG.md) · **简体中文** · [返回首页](README.zh-CN.md)

## [0.1.0](https://github.com/wjqburning/signoff-board/releases/tag/v0.1.0) · 2026-12-12

首个公开版本。桌面应用和 Codex 侧栏共用本机的 SQLite 看板，也可以单独使用桌面应用。

### 计划和跟踪任务

- 在工作台查看今日计划、临近截止的任务和待验收事项。计划执行日期和截止日期可以分别设置。
- 在卡片、紧凑列表和月历之间切换。用项目、标签、优先级、子任务和前置关系组织工作。
- 复用任务模板，设置重复任务，重启后恢复未提交的草稿。

### 验收 Agent 工作和管理缺陷

- Agent 可以通过 MCP 领取任务、上报进度，按验收条件逐条提交证据。你可以对比多轮验收结果，填写反馈后退回任务。
- 记录需求的修改历史，保留每次提交时的验收条件快照。
- 分拣自己或 Agent 上报的缺陷，附上截图和日志。确认后转为关联任务，修复后再验证并关闭。

### 安装和升级

- [下载安装包](https://github.com/wjqburning/signoff-board/releases/tag/v0.1.0)。macOS 提供 Apple Silicon 和 Intel 两种 DMG，Windows 提供 x64 安装程序，Linux 提供 x64 的 DEB、RPM 和 AppImage。每个包都包含 MCP 服务。
- [核对 SHA-256 并阅读首次启动说明](README.zh-CN.md#快速开始)。Mac 应用使用临时签名，未经 Apple 公证。Windows 和 Linux 安装包未签名。系统通知和仓库快捷入口仅支持 macOS。
- 支持自动备份和从备份恢复。如果使用过开发版，请在启动新版应用或 MCP 服务前[备份看板](docs/data.zh-CN.md#升级已有看板)。
