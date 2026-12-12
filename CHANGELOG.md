# Changelog

**English** · [简体中文](CHANGELOG.zh-CN.md) · [Home](README.md)

## [0.1.0](https://github.com/wjqburning/signoff-board/releases/tag/v0.1.0) · 2026-12-12

First public release. The desktop app and Codex sidebar share the same local SQLite board. You can use the desktop app on its own.

### Plan and track work

- See today's plan, approaching deadlines and pending reviews on the dashboard. Schedule work separately from its due date.
- Switch between cards, compact lists and calendar views. Organize work with projects, tags, priorities, subtasks and dependencies.
- Reuse templates, schedule recurring tasks and recover unfinished drafts after restarting.

### Review agent work and defects

- Let an MCP agent claim a task, report progress and submit evidence against each acceptance criterion. Compare review rounds and return work with feedback.
- Track changes to requirements and preserve the criteria used for each submission.
- Triage reports from people or agents. Attach screenshots and logs, convert confirmed defects into linked tasks and verify fixes before closing.

### Install and upgrade

- [Download](https://github.com/wjqburning/signoff-board/releases/tag/v0.1.0) a DMG for Apple Silicon or Intel, a Windows x64 installer, or a Linux x64 DEB, RPM or AppImage. Each includes the MCP server.
- [Check SHA-256 and read the first-launch instructions](README.md#quick-start). The Mac apps use ad hoc signatures without Apple notarization. Windows and Linux installers are unsigned. System notifications and repository shortcuts are macOS-only.
- Enable automatic backups and restore from a saved copy. If you used a development build, [back up the board](docs/data.md#upgrade-an-existing-board) before starting either the app or MCP server.
