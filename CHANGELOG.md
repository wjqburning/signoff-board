# Changelog

**English** · [简体中文](CHANGELOG.zh-CN.md) · [Home](README.md)

## [0.3.0](https://github.com/wjqburning/signoff-board/releases/tag/v0.3.0) · 2026-12-17

Open pending decisions from the sidebar, hand off tasks with Markdown templates and track GitHub issues, pull requests and Codeup merge requests.

**Before upgrading, [back up your board and update the desktop app and MCP server together](docs/data.md#upgrade-an-existing-board).** v0.3.0 uses schema 44. Either the desktop app or the MCP server can start migration when it opens an existing board.

### Dashboard and prompts

- Move board navigation to a collapsible sidebar with favorite projects and pinned views. Narrow windows use a keyboard-accessible menu. Filters adapt to the space available beside the sidebar.
- See pending decisions, running work, agent issues, input requests and the five latest task events on Dashboard. Open Review queue, Agent status and Statistics & reports directly from the sidebar. Find task views and archived tasks under Tasks.
- Open a project, task or defect beside its compact list in wide windows. Select a prompt from the record, fill in missing values and preview before copying or opening an unsent draft.
- Add a prompt library with 20 editable Markdown templates. Scope prompts to projects, favorite, archive or restore a version. Fill task or defect details and review before copying or opening an unsent Codex draft. Agents can manage templates through MCP.
- Use the **Agent 使用效率分析** prompt to request a Markdown report on demand. The [schema 44 upgrade](docs/data.md#migration-notes) preserves existing global prompts with the same name.
- Switch between cards and compact rows in the prompt library. Keep watch titles readable, scroll wide Markdown inside notes and size review filters to the card.

### Markdown and evidence

- Sort and filter Markdown tables without editing the source. Compare task and defect edits, task snapshots and prompt versions [line by line](docs/guide.md#tables-and-source-comparisons).
- Navigate and fold Markdown sections, follow footnotes and look up task, defect and attachment labels. Render three types of Mermaid diagrams offline.
- Toggle checkboxes in Markdown draft previews by click or Space. Quotes, history and review snapshots stay read-only.
- Filter unfinished steps from the latest update for the current claim in task details, task cards and handoff summaries. Markdown now displays all five GitHub alert types.
- Preview watch notes and defect repair requests as Markdown. Reuse loaded handoff comments in task details.
- Preserve multiline Markdown criteria and numbering when editing dates, restoring drafts or applying templates. Shorten agent handoffs and offer compact responses for project lists, progress reports and task details.

### Watchlist

- Track GitHub issues and pull requests in a local watchlist. Search across repositories, record your next step and favorite or archive items.
- Track Codeup merge requests alongside GitHub issues and PRs. Agents can report maintainer replies, reviews, conflicts, CI and commits. Checks reset when the source commit changes.
- Link GitHub watch items to tasks and defects in either direction. Convert a watch item to a Planning task with its original URL.
- Agents can register or refresh watched GitHub items in batches. Expand **Watch history** for Markdown evidence. Repeat checks preserve personal edits and do not duplicate snapshots.
- Review Markdown watch updates and agent questions in the queue and conversation cards. Repeat checks and new evidence keep the same reminder. Marking it as handled affects only the local board.
- See watchlist totals by relationship and count your own closed issues and merged PRs or MRs. Archive a page of finished items opened by others with no pending decisions. Agents can read the totals with `get_watch_contributions`.

### Agent collaboration

- Resume a known task with the read-only `get_resume_context` tool after a restart or handoff. Check the original claim and review progress, blockers and feedback.
- Pass the previous `resume_cursor` as `since` to `get_resume_context` to read changed fields and new comments without repeating unchanged requirements and review details.
- Agents can check new comments, requirement changes, review outcomes and assignment changes with `check_task_changes` or by passing `since` to `update_progress`.
- Track changes from the first task read, check comments during compact rechecks and pass the cursor at submission to catch later comments. Request concise claim and verification receipts. Flag unanswered feedback. Keep the sidebar icon in the standard tool catalog and omit the duplicate card icon.
- Review a handoff from Agent status on the dashboard or in chat. Check the last progress update, blockers, verification results and Git references before confirming a transfer.
- Update built-in prompts around goals and decisions. Current claimants can append Markdown handoffs. Flag stale summaries after edits.
- Review an agent’s task batch in chat or the review queue. See the order of work and approve all tasks and dependencies together.
- Sync local commits in task details or with the `sync_commits` action of `task_git`. Review uncertain matches and see linked commits during handoff.
- Inspect agent writes and failures in task details or with `list_mcp_audit`.
- Ask an agent to run `check_board_health` for a read-only report of errors, warnings, affected records and suggested actions. Checking a project’s local Git metadata requires separate confirmation.
- Stale views can no longer overwrite or delete an updated project or rearchive a restored task. After a backup restore, agents must fetch the full task context again.

### Conversation cards and MCP

- Conversation cards and the full board retain their current addresses as V1. Refresh saved cards in place after routine UI updates. Request a fresh card for entries that had already stopped working.
- Refresh a conversation card after an MCP restart to reconnect to the same board. Block reuse of an open card when the database path changes.
- Visible review queue and agent status cards check for changes after a review in clients that allow cross-card messages. Returning to either card also triggers a check.
- Show comments added since submission and expand long evidence in review cards.
- Restore the return path from a defect card through its linked task back to the original defect.
- Read individual MCP tool definitions by name. Ordinary clients receive only model tools. Interactive cards [sign private requests](docs/guide.md) so hosts can omit custom request metadata. The app still needs private result metadata and Web Crypto.
- Check active MCP connections, client and server versions and recent activity in desktop Settings. The MCP handshake now identifies Signoff MCP and its version.
- MCP guidance distinguishes initial reads, resume and change checks. Watch items preview remote summaries. Delivery evidence expands on demand, with reusable review links and safe reloads of stale records. Subtask and batch proposals share request checks. Only dependent batches show execution stages.
- Daily and weekly requests use library prompts. `get_work_report` returns facts by default. Set `include_markdown: true` to export a draft. Task details and cited tasks return shared evidence once. Use [`event_order`](docs/guide.md#agent-workflow) to reconstruct the timeline when present. The dashboard defaults to the overview. Contribution totals load on expansion. MCP and handoffs share claim and verification guidance.
- Reduced MCP instructions and tool descriptions. Task details reuse events, change polling skips unchanged streams, and full resume responses omit absent optional sections. Deltas still clear removed values explicitly.

## [0.2.0](https://github.com/wjqburning/signoff-board/releases/tag/v0.2.0) · 2026-12-15

Review agent submissions in chat, track deliveries by environment and plan work from the inbox. **Before opening an existing board**, [back up your database and update the desktop app and MCP server together](docs/data.md#upgrade-an-existing-board).

### Working with agents

- Find available work with `list_follow_ups`, including return feedback, release reasons and the last cleared prerequisite. macOS can alert you about overdue, unblocked, returned and released tasks.
- Inspect local worktrees from project and task details. See linked tasks and agents, shared paths, switched branches, missing directories, local changes and worktrees retained after completion. Authorized agents can use the `worktree_status` action of `task_git`.
- Expand the task dependency graph in task details to see parent links, blocking chains and the impact of each critical prerequisite. Agents can read the same graph with `get_task_graph`.
- Calendar shows planned dates and deadlines together. Drag either marker independently or edit the date on a task to move it across months.
- Calendar legend labels stay on one line in Chinese, including in narrow windows. The instructions can wrap independently.
- See daily or weekly statistics by project in Dashboard. Copy the Markdown draft or give an agent the report request to summarize commits, reviews and verified fixes with source links using `get_work_report`.
- Exchange task content in Markdown, JSON and CSV from Settings. Review project matches and duplicates before creating Planning tasks.
- Compare delivery times, review pass rates and rework by submitting agent in daily and weekly reports. Failed defect retests add rework and preserve the original review outcome.
- Save ideas directly to the inbox from Quick task or a chat card. Use `list_inbox` to find unsorted work. Assigning a project or date moves a task to Planning with the same ID and history.
- Resume a linked session or confirm a transfer to another agent in task details. The task keeps the handoff note, previous chat link and evidence. A transfer revokes the old claim and requires the latest instructions to claim the task.
- Agents can report execution state and Markdown notes with `update_progress`. Dashboard and chat cards show progress. Questions, blockers and failed attempts enter the review queue. After an hour without running updates, status becomes unknown and the claim stays active.
- Open the review queue, inspect agent status, preview a task or verify a defect in chat. Risks and blocked checks appear first. Retrying the same creation card keeps one task. Stale verification cards cannot close a defect.
- Review replies to returned items, expand previous evidence and spot new material and unresolved issues. After checking an explicit retest of the current defect, choose **Approve and close defect**.
- Use `patch_delivery_environments` to submit changes and Markdown evidence for several environments at once. Each revision is checked separately. Retries skip successful entries. Task details and review cards show unknown baselines and each observation’s state.
- Agents can append rollback and dependency reports through `record_delivery_report`. Task details and review cards show Markdown evidence, historical baselines and recheck reminders. Reports leave merge, deployment and review states unchanged.
- Agents can share Markdown evidence across criteria and distinguish failures, unrun checks and blockers. Each retest keeps its own report. Compare a round with local commits, later changes and agent-reported CI results.
- Agents can request one committed project document at a time through `read_project_document` and propose Markdown project conventions and acceptance standards. Review the proposed settings on creation and see before-and-after values when changes affect existing tasks. Task criteria stay intact.
- Authorize `task_git` for a claimed task to discover existing worktrees, link a verified feature branch, read committed change statistics and compare local environment refs. Ambiguous selections and manual baselines need separate confirmation.
- During an active claim, an agent can request one screenshot or a text excerpt by attachment ID with `read_evidence`. Confirm each read in the MCP client. Evidence can come from the task, its linked defect or a specific comment on the task.
- Review the before and after values when an agent changes the title, description or criteria through MCP. Each new claim or manual start records the original requirements in the timeline.
- Use `prepare_task` to confirm an agent’s plan, additional criteria and prerequisites together. Keep an existing Planning card or convert a pending defect into a single Ready task. Claims remain blocked until all prerequisites are complete.
- Preview MCP setup on desktop. Choose a prefilled Codex draft or copy handoff instructions for another client. MCP Apps hosts can display task, review, project, defect, ready queue and daily plan cards in conversations.
- Manage projects, tasks and defects through MCP, query schedules, attach files and post comments. Defect conversion, verification closure and permanent deletion require a human decision. Task approval applies to a specific submission.
- Write Markdown in project notes, progress, discussions and verification evidence. Use tables for test results. Follow activity, edits, reviews and quoted records on the task timeline.
- Work through pending decisions in the review queue. Save custom views, capture tasks with a shortcut, cancel tasks, reopen completed ordinary tasks and compare duplicate reports before merging them.

### Git delivery and upgrades

- Link existing worktrees and branches, inspect a local summary and review code in an external IDE. Report deliveries by review round, add MR or PR links later and track pushes, merges and deployments separately for each environment.
- Map environments to branches per project. Compare local commits, equivalent patches and file changes without overwriting reported delivery states.
- SQLite moves from schema 17 in v0.1.0 to 31. [Back up and upgrade both clients together](docs/data.md#upgrade-an-existing-board). External integrations should [check the session field and task summary changes](docs/data.md#migration-notes) introduced in schema 18.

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
