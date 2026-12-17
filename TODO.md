# Signoff Board roadmap

**English** · [简体中文](TODO.zh-CN.md) · [Home](README.md) · [User guide](docs/guide.md) · [Changelog](CHANGELOG.md)

**[Markdown first](docs/design.md#markdown-first)** applies to every item on this roadmap. People decide scope, risk and acceptance. Agents maintain working notes and evidence through MCP. The board checks state transitions and keeps the history. Manual workflows remain available. Detailed code review stays in an external IDE.

## Conversation cards

- [x] 83 **Keep saved cards usable across upgrades**　The current card and board addresses are fixed as V1. Routine UI updates stay on V1. Introduce V2 when the shell or startup protocol next changes. Cards that had already stopped working are out of scope. [Design and acceptance](docs/design.md#card-addresses-and-caching)

V1 passed two simulated UI upgrades. Live checks in Codex and Antigravity are listed under [Checks for future upgrades](#checks-for-future-upgrades).

## 74–82 · Simpler collaboration

Reviewed items 74–82 and built the macOS arm64 desktop app and MCP server. All 142 Rust tests (including the separately run performance test), 28 frontend suites, type checks, formatting checks and Clippy passed. Tests with temporary databases covered desktop startup and refresh, MCP over stdio, cards in a simulated Chrome host and FreeHand reads. See the [December 17 results](#2026-12-17--collaboration-and-conversation-cards) for subsequent live checks.

### P0 · Reduce routine reads and repeated instructions

- [x] 74 **On-demand reports**　Reuse daily and weekly prompts. Keep period totals, sources and manual Markdown export. Read facts on demand and avoid recomputing totals across pages.
- [x] 75 **Send evidence once**　Reference events already on the timeline by ID. Preserve paging, snapshots, reminders and return feedback.
- [x] 76 **Load visible data**　Select dashboard details by view and retain shared counts and filters. Compute contributions on expansion and recheck archive eligibility.
- [x] 77 **Shared agent instructions**　Share claim, recheck, paging, submission and authorization guidance. Keep session steps client-specific and working methods in prompts.

### P1 · Simplify actions

- [x] 78 **Tool selection**　Recommend paths for initial reads, resume and change checks. Use one contract for related MCP operations and update callers together.
- [x] 79 **Watchlist**　Prioritize links, status, changes and decisions. Preserve evidence freshness checks.
- [x] 80 **Delivery**　Reuse Git and PR links. Show a short summary with environment and rollback evidence on demand.
- [x] 81 **Planning**　Use Markdown checklists for shared steps. Create tasks for independent claims or reviews. Share proposal validation and preserve dependency checks and human decisions.

### P2 · Evaluate with evidence

- [x] 82 Evaluate duplicate suggestions, dependency graphs and advanced statistics against existing samples. Keep deterministic rules and let [agents analyze on demand](docs/guide.md#on-demand-analysis) without continuous collection.

| Sample | Observation | Decision |
| --- | --- | --- |
| [Duplicate suggestions](tests/workflow/defects.rs) | Editing removed the original description match. The same `Session.fetch` trace matched both the description and the function name. | Keep match reasons and human confirmation. Signals can share a source. The sample cannot establish real-world false positive rates or justify changing weights. |
| [Dependencies](tests/workflow/graph.rs) | Three tasks were blocked in a diamond and one remained blocked after the root finished. The 82-node chain showed 80 nodes with the boundary task still blocked. | Keep blocking checks, distinct impact counts and truncation warnings. Let agents suggest an order based on business goals. |
| [Review metrics](src/reports/tests.rs) | A passed 1/3 rounds with two returns on one task. B passed 1/1. The next day had only a failed retest and no new review sample. | Keep attribution to the submitter, denominators and separate retest counts. These samples are too small to rank agents. |
| [Personal contributions](scripts/smoke_projects.py) | Of nine items marked done locally, three counted as personal completions using the latest snapshots. Archiving preserved all three. Reopening an authored issue reduced the total to two. | Keep counts based on participation and upstream outcomes. Let agents explain context on demand. |

These results use repository fixtures. Rust tests covered term extraction, dependency impact counts and report aggregation. MCP smoke tests covered personal contribution counts after archiving and reopening items.

## 67–73 · Agent experience

The macOS build, Rust and frontend tests, MCP end-to-end checks and FreeHand 0.1.5 replay passed. An isolated v42 backup was restored and upgraded to v43. All 28 tables retained their data. Both Codex and Antigravity opened the full board after restarting.

- [x] 67 **P0 · Check changes before submission**　Include new comments, requirement edits and assignment changes in compact rechecks. Preserve paging and expiry errors. Check for later comments in the write transaction when a cursor is supplied.
- [x] 68 **P0 · Review comments**　Show comments added after the current submission on the review card. Keep the decision with the reviewer.
- [x] 69 **P1 · Compact receipts**　Offer concise claim and verification results with identifiers, state and next steps. Preserve full responses and retry checks.
- [x] 70 **P1 · Initial change cursor**　Start tracking changes from the first task read without another context request.
- [x] 71 **P1 · Return feedback**　Identify unanswered items on submission. Leave sign-off to people.
- [x] 72 **P2 · Evidence readability**　Encourage shared evidence and indicate when more content is below the visible area.
- [x] 73 **P2 · Smaller tool catalog**　Keep the sidebar icon on `open_board` and omit the duplicate on `show_card` in the standard catalog. App-only tools remain hidden from ordinary connections.

### 2026-12-17 · macOS reinstall and client checks

- Backed up the app and database before reinstalling. The signature check passed and both installed executables matched the local build. The live database stayed at v43 with unchanged project and task records.
- Both clients connected to the updated MCP server. Codex loaded the review card for task #7 and the full board in the conversation. Both clients opened the dashboard from the sidebar on the first try without a manual refresh. The custom sidebar icon appeared gray in Codex and green in Antigravity.
- Reproduced unsigned requests from a cached page on an isolated board. Versioning each resource by its contents avoided the stale cache on first load. At the time, direct reads of saved addresses succeeded and the server rejected unsigned review requests. Antigravity also checks resource registration before opening saved cards. See item 83.

## Review of items 37–66 · 2026-12-16

- [x] Reuse comments and rendered text for handoffs. Share Markdown checklist rules.
- [x] Use Markdown previews for watch notes and defect repair requests. Store source only. Retain structured fields for filters, relationships, concurrency and sign-off. This review requires no additional migration.
- [x] Align MCP tool discovery and invocation. Check missing credentials, forged arguments, cross-connection replay, declined confirmation and successful sign-off on isolated boards.
- [x] Check compact lists, responsive filters and keyboard focus. Verify the local macOS arm64 DMG, desktop startup and refresh, and bundled MCP against isolated databases.
- [x] In Chrome with a simulated host, restart the bundled MCP while a card stays open. Verify manual refresh and signed requests without custom request metadata. Reject missing result metadata and a different database path. Verify recovery on the original board.
- [x] Verify project, queue and completed review cards after restarting Antigravity. All three rendered and signed calls succeeded. Sign-off writes were tested only on isolated boards.
- [x] After reconnecting Codex, verify app capabilities and signed requests. The project, queue and review queries succeeded. The user confirmed that task #7’s review card rendered correctly and that refresh, details and back navigation worked.

## Implemented · 58–66 · Simpler agent collaboration

The [design proposal](docs/design.md#simpler-agent-collaboration) borrows FreeHand’s approach to loading information on demand. The development version preserves multiline criteria across edits, templates and drafts. Default workflow responses and approval rules remain in force.

### P0 · Reduce default instructions and repeated reads

- [x] 58 **Shorter startup and handoff instructions** — Remove repeated guidance from MCP initialization and handoffs. Keep task identity, authorization limits and required revision and claim checks. Omit multi-environment delivery guidance from ordinary tasks.
- [x] 59 **On-demand tool discovery** — Distinguish client-loaded schemas from instructions sent by the board. Let clients that support discovery request details as needed. Verify full tool listing, existing calls and app-only permissions.
- [x] 60 **Context on demand** — Reuse incremental reads from items 29 and 30. Test unchanged tasks, revised requirements, paged comments and expired cursors. Avoid repeating history and keep the original evidence accessible.
- [x] 61 **Manage work in Markdown** — Agents maintain steps, results and evidence. Follow the [Markdown implementation plan](#markdown-implementation-plan) for checklists and reading improvements. State shared evidence once, retain criterion mapping and keep sign-off separate.

### P1 · Let agents choose how to work

- [x] 62 **Goal-oriented templates** — Describe goals, constraints, criteria and human decisions. Let agents choose lists, tables and sections. Avoid deriving business state from prescribed headings. Preserve user edits and version history.
- [x] 63 **Markdown handoff summaries** — Let agents summarize confirmed facts, evidence sources and open questions. The board identifies the author and task revision. Flag changed requirements for review. Preserve original records and keep claim credentials out of summaries.
- [x] 64 **Reduce manual upkeep** — Review claims, reports, rework and transfers. Record state from actions, let agents maintain the narrative and ask users only for key decisions. Propose a subtask when a step needs independent ownership, dependencies or review. Test concurrent claims, stale writes, duplicate submissions and human approvals.

### P2 · Measure results and check client support

- [x] 65 **Call and context costs** — Compare MCP calls, bytes transferred and token usage reported by the client on the same tasks before and after changes. Check review outcomes and evidence completeness alongside cost.
- [x] 66 **General client compatibility** — Test discovery, reads, claims, reporting and session recovery with FreeHand on an isolated board. Document text, interactive cards and human confirmation separately. Verify that users can finish decisions on the board when the client lacks confirmation support.

**2026-12-16 · Items 65–66**　The [FreeHand replay](scripts/check_freehand.py) checked reads, claims, unchanged resumes, revised requirements, restart recovery, return and resubmission, and both rounds of evidence on isolated boards. Requests plus results for 15 workflow calls fell from 41,715 to 32,214 bytes. FreeHand 0.1.5 supplied text. It did not provide card rendering, confirmation forms or model token counts. The board handled confirmation. After the access review, ordinary clients receive only the 64 model tools. See [measurement details](docs/design.md#how-to-evaluate-the-change).

**Earlier isolated measurements.** Serialized MCP results in a scratch database, excluding transport framing. Ten progress updates on a task with an 8,000-character description used 169,966 bytes in full and 2,776 in compact mode. A separate review read went from 8,510 bytes and 11 queries to 2,218 bytes and 5 queries. Separately, `tools/list` used 146,237 bytes, the tool name index used 1,420 and reading the `get_task` definition used 773. These are different requests. A client may still preload all definitions.

### Markdown implementation plan

Item 61 was implemented in nine steps in the development branch. Items 61.1–61.6 reuse `pulldown-cmark` without new dependencies. Item 61.7 adds Mermaid for diagram rendering. See [Markdown implementation choices](docs/design.md#markdown-implementation-choices) for acceptance checks.

1. **61.1 Done · Interactive checklists** — Support keyboard and pointer input in editable drafts. Change only the selected marker. Test permissions, revision conflicts and duplicate saves. Leave submitted progress, comments and review snapshots read-only.
2. **61.2 Done · Nested lists and progress** — Count steps and filter unfinished items in the latest progress for the current claim. Exclude history, quotations and code examples.
3. **61.3 Done · GitHub alerts** — Distinguish notes, tips, important information, warnings and cautions.
4. **61.4 Done · Outline and folding** — Navigate and collapse sections in long reports without editing the source.
5. **61.5 Done · Footnotes** — Follow evidence references and return within the same record.
6. **61.6 Done · Record and attachment references** — Support tasks, defects and attachments. Check how inaccessible targets appear.
7. **61.7 Done · Mermaid diagrams** — Render flowcharts, sequence diagrams and state diagrams offline in the desktop app and MCP conversation cards. Let readers view and copy the source. Explain syntax errors and preserve the original text. See the [flowchart example](docs/guide.md#mermaid-example).
8. **61.8 Done · Interactive tables** — Sort columns, filter rows and reset each table independently while preserving the source.
9. **61.9 Done · Markdown comparisons** — Compare task and defect edits, task snapshots and prompt versions line by line. See the [usage guide](docs/guide.md#tables-and-source-comparisons).

Keep source editing and preview. A WYSIWYG editor remains deferred.

## Implemented · 50–57 · Workspace and navigation

Items 50–57 are in the development version. The [design notes](docs/design.md) cover navigation, shared data and a handoff example. Source tests cover Dashboard and both conversation cards refreshing together. Verification in the installed app and a live client awaits a build. See the [changelog](CHANGELOG.md) for release status.

### P0 · Make decisions easier to find

- [x] 50 **Application layout and navigation** — The collapsible sidebar lists ten main destinations, pinned views and active favorite projects. Search and quick creation stay in the top bar. In narrow windows, open the menu by keyboard and press Esc to return focus to the menu button.
- [x] 51 **Unified Tasks entry** — Bring board, list, Today, This week, Calendar, custom views and archived tasks under Tasks. Preserve filters across layout changes and restore page, scroll and focus on return. Keep archived watch items in Watchlist.
- [x] 52 **Dashboard and review queue** — Highlight decisions, work in progress, exceptions and recent activity. Provide direct access to the queue. Verify that a decision for one round updates Dashboard, queue and conversation cards, with no duplicate decision on retry.

### P1 · Connect agent handoff and review

- [x] 53 **Dedicated agent status** — Open progress, blockers, input requests and interruptions directly from the sidebar. Show the last report time and handoff summary. Require confirmation before transfer.
- [x] 54 **Use prompts in context** — Select a template, supply missing values and preview within a project, task or defect. Discard stale previews when switching records. Copying or prefilling never sends, claims or bypasses confirmation.
- [x] 55 **Detail views and reports** — Share panel and full-page layouts for projects, tasks and defects. Prioritize summaries, evidence and next actions while retaining manual editing. Give reports a dedicated destination with persistent date and project filters.

### P2 · Align interfaces and navigation state

- [x] 56 **Shared components and responsive layout** — Align cards, lists, focus, empty states and errors. Check wide and narrow desktop windows, the full MCP board and conversation cards. Keep cards focused on the current interaction.
- [x] 57 **Navigation and page state** — Centralize destinations, return paths and page state. Retire duplicate branches. Check shortcuts, draft recovery, nested detail navigation, refresh and stale responses. Navigation must not write business records.

## Implemented · 45–49 · Prompt library

- [x] 45 **Library** — Manage global and project Markdown templates with categories, tags, search, preview, duplication, favorites, archiving and restoration.
- [x] 46 **Variables and use** — Fill project, task and defect context, supply custom values and review before copying or opening an unsent agent draft.
- [x] 47 **History** — Attribute edits, inspect and restore versions, reject stale writes and include prompts in backups.
- [x] 48 **MCP management** — Let agents find, read, render and maintain prompts on request. Audit writes.
- [x] 49 **Starter templates** — Provide editable prompts for planning, development, quality, delivery, watchlists, reports and operations. Execution and authorization stay with the agent and the user.

## Implemented · 37–42 · Cross-repository watchlist

The board stores personal follow-up records. Authorized agents interact with GitHub, Codeup and other services through their MCP servers or CLIs, then report results through Signoff MCP. The board needs no provider tokens, plugin loader or background polling of those services. Watching an item creates no task or remote subscription. Comments, pushes, merges and deployments require separate authorization under project rules.

### P0 · Watch and link

- [x] 37 **Watchlist** — Start with GitHub issues and PRs. Add and deduplicate links, edit titles, personal stages, priority, relationship and notes, favorite and archive items. Search and filter across repositories in cards or a compact list.
- [x] 38 **Batch registration and incremental updates** — Let agents page through records and report remote snapshots, Markdown summaries and check times idempotently via Signoff MCP. Keep change history and preserve personal fields.
- [x] 39 **Two-way links** — Create a task when needed or link existing tasks and defects. Show both ends and preserve the source.

### P1 · Changes and decisions

- [x] 40 **Agent checks for remote changes** — Incorporate 08.7 and 14. Agents check issue status, maintainer replies, PR or MR reviews, conflicts, CI, merge state and merge commits. Preserve human decisions and identify unknowns.
- [x] 41 **Change summaries and reminders** — Show Markdown updates and route human decisions to the queue and conversation cards without duplicate alerts.
- [x] 42 **Personal contribution history and archives** — Distinguish items I opened, participated in, follow or depend on. Count only my own completed items and allow archiving others when closed.

## Implemented · 29–36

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

For changes to record content, check the same example on the desktop and through MCP. Preserve the Markdown source across reads. Test a short note, reordered sections and a checklist inside a code sample. Confirm that text alone cannot change business state or grant permission. Any new required field must have a documented purpose that prose alone cannot serve.

Before upgrading, stop the old desktop and MCP processes, back up the database and replace both clients together. See [Upgrade an existing board](docs/data.md#upgrade-an-existing-board) for the schema version and upgrade steps. Use an isolated database to check migrations, restore, month-end recurrence, drag restrictions and pagination. Check repository shortcuts, delegation to a real Codex conversation and macOS inactivity reminders.

Verify each feature in both the desktop app and Codex sidebar. Use a test database for a full claim, review and return cycle, then check its history and evidence.

### Checks for future upgrades

- [ ] **V1 card cache** — Keep the same conversation and cache in each of Codex and Antigravity. After each of the next two UI upgrades, reopen those conversations. Verify the UI and data on saved cards, new cards and the standalone board. Test refresh, opening details and returning.
- [ ] **Repository shortcuts** — At the next upgrade, confirm that a running Antigravity instance switches to the target directory. Check that Cursor opens it once Cursor is installed.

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

### 2026-12-17 · Collaboration and conversation cards

Follow-up checks for items 74–83 ran on Apple Silicon macOS. Live clients kept the installed build for items 74–82. Comparison tests also used the debug binaries from `7fa85c7`. All business data writes used isolated boards. This round did not rerun the full three-platform CI suite.

- **Targeted regression tests** — 94 distinct Rust tests, five frontend suites and the MCP stdio smoke test passed. Coverage included migration rollback, backup and restore, month-end recurrence, drag restrictions, pagination and handoffs. The installed app passed signature checks. Both desktop builds launched and refreshed automatically.
- **Concurrency and handoff** — Two MCP processes raced on edits and claims for 12 rounds each. Exactly one request succeeded per round. After a simulated transfer, the recipient used valid credentials to read prior progress. The old claim could no longer write or submit. A new comment invalidated a stale submission. Resubmitting after a fresh read succeeded, retries produced only one verification record and the task remained pending human review. Database integrity and foreign key checks passed.
- **V1 cache** — MCP stdio tests verified V1 addresses, resource reads and permission checks. A simulated Chrome host kept the cached shells and conversation results while switching from the installed MCP server to the debug build. Saved project, queue and review cards and the full board loaded after two successive UI updates.
- **Clients** — Antigravity refreshed the dashboard and all three V1 cards, navigated to the queue and back, and returned from project and task #7 review details. The Codex sidebar opened the queue and returned to the dashboard. Retry appeared briefly and could not be reproduced consistently. This round did not cover the toolbar refresh button.
- **System integration** — After 61 simulated minutes without progress, macOS displayed the agent progress alert and the app recorded the notification. Finder, Terminal and VS Code opened the target directory. Codex and Antigravity accepted the requests, but the directory switch remains unconfirmed. Cursor was absent and the shortcut reported the missing app.

### 2026-12-17 · v0.3.0 upgrade and live handoff

- [x] **Cross-client handoff** — Live Codex and Antigravity desktop sessions used temporary stdio tools to connect to the same isolated database. Codex claimed the task and recorded progress. The test client transferred it through the signed UI API. Antigravity read a marker and two numbers from prior progress, claimed the task and saved the correct marker and sum. The instructions omitted the marker and numbers. The old claim could neither resume nor write progress. The task and all six events stayed unchanged. The handoff test never accessed production data or submitted a human review.
- [x] **Codex sidebar refresh** — Clicking the toolbar refresh button on the dashboard and queue in the foreground showed the expected data. Retry did not reappear. The project, queue and task #7 review cards refreshed. Both detail views returned to their cards.
- **Antigravity and V1 caching** — The full board refreshed and navigation to the queue and back worked. The original conversation showed only query summaries. The logged `Unknown resource` errors referred to the excluded unversioned address. Saved V1 card interactions still need verification. The shells and UI content were unchanged, so both live UI upgrades remain to be tested.
- **Repository shortcuts** — A running Codex instance opened an existing project. The trust prompt showed the correct new directory and was canceled. Antigravity came to the foreground but kept the original project selected. Cursor was not installed.
