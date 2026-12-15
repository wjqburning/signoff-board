# Signoff Board roadmap

**English** · [简体中文](TODO.zh-CN.md) · [Home](README.md) · [User guide](docs/guide.md) · [Changelog](CHANGELOG.md)

People decide scope, risk and acceptance. Within that scope, agents use MCP to update the original records, perform checks and summarize evidence. Manual workflows stay available. Detailed code review stays in an external IDE.

## Next cycle

### P0 · Keep agents up to date

- [x] 29 **Agent change notifications** — Check for comments, requirement edits, review feedback and assignment changes via `check_task_changes` or `since` on `update_progress`. Indicate when to reply, recheck or stop.
- [x] 30 **Incremental agent context** — Pass the previous `resume_cursor` as `since` to `get_resume_context` for changed fields and paginated new comments. Prompt for a full read when the cursor is invalid.
- [x] 31 **MCP audit trail** — Inspect agent writes and failures in task details or with `list_mcp_audit`. Track time, source, target, changed fields and outcome by task. Exclude content and claim and handoff credentials.

### P1 · Handoffs and coordination

- [x] 32 **Agent takeover after a session failure** — Review progress, blockers, outstanding checks and Git references from Agent status or task details. Only a confirmed transfer invalidates the previous claim.
- [x] 33 **Automatic Git commit linking** — Sync a linked branch in task details or through `task_git`. Link verified commits automatically and let people confirm or exclude uncertain matches.
- [x] 34 **Batch task planning** — Review stages and dependencies in a card or the review queue. One approval creates all Ready tasks and prerequisites atomically. Cycles and duplicate requests cannot create extra tasks.

### P2 · Data health and performance

- [x] 35 **Data health checks** — `check_board_health` checks SQLite, claims, reviews, dependencies, defects, attachments and Git links. A separate confirmed scan checks local Git metadata for one project. Read-only reports include record IDs, reasons and remedies.
- [x] 36 **MCP performance** — Trim instructions, descriptions and resume fields. Reuse task events and skip unchanged streams. See the measurements below.

## Previous cycle

All features in the previous P0–P3 plan are implemented in source. Items keep their original IDs. See the changelog for releases and the test notes below for coverage.

### P0 · From confirmation to submission

**First acceptance scenario.** An agent reports a defect with reproduction evidence. A person checks the proposed scope and criteria and either delegates the repair or keeps it in Planning. Delegation uses one repair task without asking the person to retype technical fields. The reviewer sees the outcome, risks and evidence for the current submission and approves or returns it. The defect still awaits verification if the target environment has yet to be checked.

See [current responsibilities](docs/guide.md#current-responsibilities) for what works today.

- [x] **Prepare existing tasks** (01, 07, 15) — Use `prepare_task` on a pending defect or an existing Planning card, including converted defects, accepted subtasks and recurring work. Confirm scope, criteria and dependencies together. Move authorized work with complete criteria to Ready. Check for cycles and block claims until prerequisites finish. Retries must never duplicate a task or a claim.
- [x] **Protect agreed requirements** (04, 09) — Bind consent to the record, revision and proposed change. Snapshot requirements before execution. Show a diff and ask again before removing criteria, weakening standards or changing scope. Reject declined or stale decisions and invalid claims. Routine progress and additional evidence can proceed.
- [x] **Read authorized evidence** (03, 09) — Let an agent read necessary attachments by ID on the task, linked defect and quoted comments. Check ownership, type, size and permissions. Protect sensitive content, reject arbitrary paths and explain unavailable evidence.
- [x] **Link and inspect Git through MCP** (08.1, 08.2, 08.5) — Discover existing worktrees, check baselines and compare changes and environments within authorized repositories. Record a unique, verified match. Ask when ambiguous. Skip Git for unrelated work.
- [x] 10 **Project setup and acceptance standards** — Let agents read authorized project documents and summarize tests, builds, conventions and completion rules in Markdown. Preview initial setup and changes affecting existing work for confirmation. Validate repositories, branches and environment mappings. Preserve omitted values and advanced manual edits. Project text cannot grant permissions.
- [x] 09 **One report with reusable evidence** — Start with a Markdown outcome, evidence and gaps. Let several criteria cite one artifact. Distinguish failed, unrun and blocked checks. Return gaps to the agent and send only fully evidenced passes to human review. Check commits, CI and changes since submission per round. Flag unverifiable claims, preserve the report and references, and open a new round for later verification.

### P1 · Delivery checks and human decisions

- [x] 15 **Review queue and conversation cards** — Inspect pending decisions and agent activity, preview a new task and verify a fix in chat. The queue prioritizes risks and blockers, keeps one entry per decision per round and shares confirmation flows with the board.
- [x] 11 **Live agent status** — Track handoffs, claims and MCP progress. Surface questions, blockers and failed attempts on the dashboard and in chat. An hour of silence while running changes the display to unknown and preserves the claim.
- [x] 12 **Agent handoff** — Support authorized launch, resume and takeover where the host permits. Preserve sessions, progress, context and evidence. Resolve the previous claim before handing over to prevent concurrent writers.

### P2 · Personal planning and reflection

- [x] 18 **Task inbox** — Capture ideas through Quick task, chat cards or MCP. Search titles and filter by tag. Assign a project or date or move an item to Planning manually, keeping the original task ID and history.
- [x] 20 **Personal development statistics** (includes 16) — Summarize completions, late work, review returns and defect fixes by day and week. Derive execution spans, time waiting for human input and review, and return counts from events. Keep waits separate. Execution spans do not measure hours worked. No estimates or remaining effort required.
- [x] 21 **Daily and weekly reports** — Let agents generate Markdown reports from tasks, commits and reviews with links to the source records.
- [x] 22 **Calendar scheduling** — Show planned dates and deadlines together. Drag either date to reschedule it independently.
- [x] 23 **Task dependency graph** — Map parent and child tasks, chains of blockers and critical prerequisites.

### P3 · Automation and development tools

- [x] 24 **Worktree links and status** — Show directories, branches, linked tasks and agents in project and task details. Flag shared active checkouts, missing paths, branch changes, uncommitted changes and worktrees retained after completion. Agents create and clean up worktrees externally with authorization and use MCP to record and check links.
- [x] 25 **Task transitions and agent follow-up** — Move linked defects to verification on completion and back to triage on cancellation. Get macOS alerts for overdue, unblocked, returned and released work. Use `list_follow_ups` for project-scoped context before claiming. People retain acceptance decisions.
- [x] 27 **Agent performance** — Compare completed tasks, mean delivery time, review pass rates and rework in daily and weekly reports by project. Distinguish review returns from defect retest returns in the dashboard, MCP and Markdown.
- [x] 28 **Task import and export** — Exchange Markdown, JSON and CSV files. Export by project in batches. Preview project matches and duplicates before creating Planning tasks.

## Deferred · Direct Codeup and GitHub integration

Authorized agents check remote status, perform operations and report results and evidence through MCP. Pushes, merges and deployments still require separate project authorization. Revisit these two items only if the board needs to refresh remote status automatically while agents are offline.

- [ ] 08 **Git delivery and change tracking** — Items 08.1–08.6 and partial environment updates are implemented. Only 08.7 remains deferred.
  - [ ] 08.7 **Optional read-only Codeup and GitHub sync** — Retrieve reviews, merge status and merge SHAs for linked Codeup MRs and GitHub PRs. Preserve manual records and explain conflicts.
- [ ] 14 **GitHub status sync** — Reuse PR and merge data from 08.7 and add issue status and CI results to linked tasks.

## Features implemented in the previous cycle

- [x] 13 **Compare submissions** — Task details and review cards show replies to returned items, evidence changes, outdated material and open questions. A reviewer can approve and close a defect when a passing check explicitly covers its current revision.
- [x] 01 **Unified review queue** — Bring together tasks awaiting approval, defects awaiting triage or fix verification, interrupted agent work and pending subtask proposals across projects. After a successful decision, open the next matching item.
- [x] 02 **Custom views** — Save a combination of filters as a named view, mark it as a favorite or pin it to the navigation bar.
- [x] 03 **Task comments** — Let people and agents add Markdown comments, attach files and reference earlier activity.
- [x] 04 **Task activity timeline** — Show status changes, requirement edits, agent progress, reviews and comments in chronological order with their authors.
- [x] 05 **Quick task creation** — Capture tasks with a system-wide shortcut. Extract the project, tags, priority and dates from natural language and allow corrections before saving.
- [x] 06 **Cancel and reopen tasks** — Record a reason when canceling unfinished work. Reopen completed ordinary tasks with their history intact.
- [x] 07 **Better duplicate detection** — Compare defect titles, descriptions, file paths and stack traces. Let a person review and merge suggested duplicates.
- [x] 08.1 **Link tasks to Git branches** — Link the project repository, existing worktree, feature branch and base SHA at branch creation. Support multiple branches per task and configure the release branch and a target branch per environment. Prefill new deliveries without changing past records.
- [x] 08.2 **Git change summaries and external IDE integration**
  - For each linked branch and worktree, summarize commits, files changed and lines added or deleted between the base and result SHAs. Flag uncommitted worktree changes separately to keep them out of the review snapshot.
  - On macOS, open the selected branch’s worktree in OpenIDEA, VS Code or Cursor, or reveal it in Finder. If the worktree is gone or the checked-out branch has changed, prompt the user to check the link.
  - Let users copy a `git diff` command for the same commit range and open a linked Codeup MR or GitHub PR. Inline diffs, code syntax highlighting and a built-in review editor are out of scope.
- [x] 08.3 **Report delivery through MCP** — Let agents record the source branch, suggested target, base and result SHAs, feature commits, push status, dependencies, verification results and outstanding issues for each review round. Allow linking an MR or PR after code delivery.
- [x] 08.4 **Track delivery by environment** — Record the feature or environment-specific integration branch, target base SHA, MR or PR and merge commit for each environment. Track pushes, merges and deployments separately. Verification order alone does not establish the merge path.
- [x] 08.5 **Compare local environment branches** — Compare a feature branch or the latest verification result against each target. Show original commits, equivalent patches and path differences without changing delivery records.
- [x] 08.6 **Rollback and dependency reports** — Agents act externally under project authorization and append Markdown through MCP by round, branch and environment. Preserve the reporter, time, baseline and optional revert SHA. Flag changed targets and earlier reports for review. The board never runs rollbacks or infers deployment.
- [x] **Partial updates across environments** (extends 08.4) — Accept several observations together. Check each revision and report each outcome. Preserve omitted fields and manual corrections. Mark missing baselines as unknown. Retain source, time, round and evidence. Retry only unsuccessful items.

The [user guide](docs/guide.md) covers earlier planning, templates, tags, bulk changes, personal workflows, defect triage, project overviews and local drafts. Earlier test notes retain their original numbering.

## Verification requirements

Before upgrading, stop the old desktop and MCP processes, back up the database and replace both clients together. See [Upgrade an existing board](docs/data.md#upgrade-an-existing-board) for the schema version and upgrade steps. Use an isolated database to check migrations, restore, month-end recurrence, drag restrictions and pagination. Check repository shortcuts, delegation to a real Codex conversation and macOS inactivity reminders.

Verify each feature in both the desktop app and Codex sidebar. Use a test database for a full claim, review and return cycle, then check its history and evidence.

Use the dated results below to distinguish completed checks from outstanding ones. Before release, verify the full Codex sidebar, client handoffs, macOS notification banners and repository shortcuts beyond Finder. Repeat the review workflow with an expired claim, a stale submission and a concurrent edit on an isolated board.

### 2026-12-12 · Combined checks for the previous 01–20

- The standalone Apple Silicon test bundle passed local signature verification. The functional checks used an isolated database.
- A v15 copy migrated to v17 and reopened with existing row counts and values intact. Database integrity and foreign keys passed. The migrated copy's automatic backup passed checksum and integrity checks.
- Desktop checks covered card and list layouts, select all, ⌘K search, ⌘N creation, draft recovery after restart, drag ordering and lane changes, Esc navigation, project progress, opening a repository in Finder, defect conversion through verification and closure, and manual backup and restore. Restore created a readable safety copy first.
- Automated regression tests covered monthly recurrence, pagination, drag restrictions, claiming and returning work, templates, subtask approval, batch reporting, duplicate detection, reopening defects and verification evidence. Changing projects, changing the repository, deleting a project or restoring a backup should invalidate unlinked delegation drafts.
- With the last agent activity set to 61 minutes earlier in the test database, macOS accepted a reminder request. Banner visibility was not confirmed. Only Finder was tested for repository shortcuts. Live Codex delegation and sidebar interaction were not tested in this round.
- Additional isolated checks covered claims, submission, return, resubmission, approval and both rounds of evidence. Export, import, restore and rollback preserved records and attachments. Automated tests covered backup timing and retention. macOS accepted due, review and new-defect notification requests. Banner visibility remains unverified.

### 2026-12-12 · Post-upgrade checks

- The Apple Silicon build passed signature verification and the MCP smoke test. Database integrity and foreign keys were checked after the upgrade. After Codex restarted, the new MCP server and the desktop app were confirmed to be reading the same database.
- Remaining manual checks include full Codex sidebar interaction, delegation to an actual conversation, visible macOS notification banners and repository shortcuts beyond Finder.

### 2026-12-13 · Conversation card checks

- Codex and Antigravity both displayed a project card inline. Antigravity checks covered refreshing, returning from project details and reopening the conversation.
- Codex checks covered refreshing a task card, opening details and returning to the card. After a person approved a submission on a review card, reading back the task and project confirmed the Done status and updated progress.
- These checks covered inline cards. The full sidebar still needs separate testing.

### 2026-12-14 · macOS desktop and conversation cards

- The Apple Silicon build passed ad hoc signature verification. Both executables in the read-only mounted DMG matched the tested app byte for byte. The first checks used an isolated board.
- Separate copies of schema 17 and 18 backups upgraded to 31, reopened and passed same-version backup and restore checks. Field comparisons covered the 12 original business tables, including the session field migration and revision changes on restore. Integrity and foreign keys passed.
- The bundled MCP server claimed and submitted a test task. After a Markdown comment and a return on the desktop, MCP read back both. The desktop showed the second submission, the response to feedback, both rounds of evidence and the timeline. Daily and weekly reports each counted one return.
- Desktop checks covered quick capture, separate planned and due dates, calendar selection and focus, global search, Esc navigation, manual backup and restore preview.
- All 119 Rust tests, 10 frontend scripts and packaged desktop and MCP smoke tests passed. A simulated Chrome host exercised 10 card types against the packaged MCP server, including stale review protection, agent transfers, defect verification and closure, inbox and review queue.
- After desktop approval of the second test submission, MCP reported Done and the pending count fell from two to one, leaving only the defect. Project progress was 1/1 and excluded the unassigned scheduling task. The approval rate was 50% (1/2). Replaying either review failed without adding events.
- A separate Codex conversation called the review queue, agent status and review cards through a temporary MCP server. Before approval, the tools returned two pending items and the second review summary, consistent with the desktop.
- Reopening the conversation after removing its temporary connection left the text visible but prevented the card from loading. Restoring the connection restored the card. With the app-only `ui_review_task` enabled on the test server, the user approved the second submission. MCP confirmed completion and one remaining defect in the queue. The temporary server and isolated board were removed after testing.
- Backed up the installed app and board, upgraded the local macOS board from schema 18 to 31 and checked all original fields in 12 business tables. Integrity and foreign key checks passed. Codex and Antigravity both launched the installed MCP executable against the desktop database. Codex also read back project and task data.
- Verified the Chinese calendar legend on macOS and at viewport widths of 390 and 1250 pixels in Chrome. Date dragging, cancellation and editing passed.
- Manual refresh, detail navigation and returning to the card still need confirmation on this build in Codex and Antigravity. The earlier results cover the previous build.

### 2026-12-15 · Repository refactor and isolated macOS checks

- The local Apple Silicon app passed ad hoc signature and DMG checks. Desktop launch and refresh, bundled MCP stdio tests, 131 Rust tests including the performance case, 16 frontend suites and simulated Chrome card checks passed. The live Codex host was not retested.
- The previous app’s MCP created a temporary schema 31 board. The new MCP upgraded it to 35 and reopened it. Project and task data and event counts matched. Integrity and foreign key checks passed. The regular board was untouched.
- Stale views could not overwrite or delete an updated project or rearchive a restored task. Restoring a backup invalidated agent cursors and project versions. An interrupted restore preserved the original cursor identity.
- MCP exposes 112 tools, including 59 restricted to the app. The performance comparison below predates the new revision checks.

### 2026-12-15 · MCP read performance

Run `cargo test --locked --lib mcp_performance -- --ignored --nocapture` to repeat the check. The temporary macOS database held 20 Ready tasks plus one claimed task with 12 progress updates, then a verification. Figures show before → after. Bytes include both text and structured MCP results. Timings are medians of 51 reads with serialization in the test profile, excluding process transport. SQL counts come from a separate trace of SELECT and WITH statements. Small timing differences may be local noise.

| Operation | Bytes | SQL reads | Median µs |
| --- | ---: | ---: | ---: |
| `list_tasks` · Ready | 8,832 → 8,832 | 1 → 1 | 1,528 → 1,468 |
| `get_task` · in progress | 6,878 → 6,878 | 13 → 11 | 1,766 → 1,667 |
| `get_resume_context` · full | 2,846 → 2,644 | 12 → 9 | 1,602 → 1,477 |
| `get_resume_context` · unchanged | 342 → 342 | 12 → 9 | 1,604 → 1,339 |
| `check_task_changes` · unchanged | 524 → 524 | 5 → 1 | 949 → 837 |
| `get_task` · in review | 8,510 → 8,510 | 14 → 11 | 1,818 → 1,802 |
| `check_task_changes` · after submission | 520 → 520 | 5 → 2 | 921 → 913 |

A separate stdio check covered all 112 tools. Instructions fell from 6,751 to 3,770 bytes, descriptions from 18,706 to 14,704 bytes, and the full `tools/list` response from 127,609 to 123,607 bytes.
