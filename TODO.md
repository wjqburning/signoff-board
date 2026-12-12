# Signoff Board feature checklist

**English** · [简体中文](TODO.zh-CN.md)

[Back to home](README.md) · [User guide](docs/guide.md)

Signoff Board is a personal task manager. You can delegate tasks to Codex or another MCP agent, review the evidence for each acceptance criterion, then approve the work or return it for changes. The Tauri desktop app and Codex sidebar share one React interface.

## Core features

- [x] Five board lanes cover Planning, Ready, In Progress, Human Review and Done. New tasks can include a description and acceptance criteria.
- [x] Agents can read and claim work through MCP, report progress and submit a pass or fail with evidence for each criterion. Only one concurrent claim succeeds. Retrying the same write can reuse the request ID.
- [x] Passing all checks sends the task to human review. A reviewer can approve it or return it with feedback. Another agent can claim it with the history and evidence intact.
- [x] Task descriptions, progress and verification results support Markdown lists, code blocks and links.
- [x] Both clients use the same local SQLite database. In development, use Refresh in either client after Vite rebuilds the UI.

## First batch — reviewing results

- [x] Show the result and evidence next to each criterion so failed checks are easy to identify.
- [x] Show the agent and submission time on review cards to help identify the longest waits.
- [x] Show the latest return reason and let reviewers compare evidence by criterion across verification rounds.
- [x] Collect report, screenshot and pull request links in the evidence section while preserving inline links.

## Second batch — everyday task management

- [x] Link tasks to a project or local repository, with optional branch, pull request and Codex conversation links.
- [x] Search titles and filter by project, status or agent. Keep task histories when switching projects.
- [x] Edit unarchived tasks and defects in any status repeatedly. Show each field's previous and new values in a timeline.
- [x] Capture the title, description and criteria for each verification. Changing criteria during Human Review returns a task to Ready. Completed tasks stay Done.
- [x] Notify the agent through MCP when requirements change during a claim and reject verification against outdated requirements.
- [x] Release an interrupted or mistaken claim with a reason. Allow a new claim and reject further writes under the old one.
- [x] Refresh progress and status automatically in the Codex sidebar. Preserve the open task, pagination and unsent review notes.
- [x] Archive completed tasks and view their history and evidence outside the daily board.

## Sources and Codex conversations

- [x] Create tasks from Codex conversations, GitHub issues or pull requests and retain the original links.
- [x] Start a Codex conversation from a Ready task and link the conversation back to the task.
- [x] Continue the original conversation after a return, read the feedback and keep evidence from each round.
- [x] Offer Simplified Chinese, English and system language settings.

## Personal task management

- [x] Start new tasks in Planning with only a title. Add criteria to make them Ready.
- [x] Support high, normal and low priorities and sort the Ready lane by priority.
- [x] Start tasks in Planning or Ready yourself and mark personal work complete. Record both events.
- [x] Create subtasks from a parent and navigate back to it. Show blocking prerequisites and unlock work when they are all done.
- [x] Set optional deadlines and show overdue and due-today tasks separately in Today.
- [x] Group unfinished tasks due this week by date, Monday through Sunday.
- [x] Show daily counts in a monthly calendar with month navigation and selectable dates.
- [x] Accept defect reports from people and agents. A person can convert a report to a Planning task with a link to the original defect.

## Improvements

### Development progress

Items 01–20 are implemented. Checkmarks indicate development completion. See the test notes below for actual coverage.

Items are grouped by feature. Numbers in parentheses indicate the original development order.

- **01–05** Make large collections easier to browse and process, reduce repeated actions and preserve drafts.
- **06–10** Add task organization and defect review before expanding agent reporting.
- **11–15** Make it easier to start work, delegate and review from a project.
- **16–20** Support long-running projects and recurring work.

### Eight completed desktop improvements

On 2026-12-12 the macOS Apple Silicon build passed the main desktop workflow checks. The checks below cover the desktop app. Live Codex sidebar testing was deferred.

- An isolated database covered claiming, submitting, returning, resubmitting and approving work. Both rounds of evidence and the return notes were checked.
- macOS accepted notification requests for tasks due today, submissions awaiting review and new defects. Banner visibility was not confirmed.
- Backup export, import, restore and rollback via the safety copy were verified against the records and attachment contents. Automated tests cover the backup interval and retention policy.

1. Defect triage, severity, fix verification and closure.
2. Project overview and filters within projects.
3. Screenshots and attachments.
4. Daily plans with separate planned dates and deadlines.
5. Personal dashboard.
6. Global search and quick actions on cards.
7. Agent status and macOS notifications.
8. Automatic backups and restore.

### Task management

- [x] (High) **Today's plan** — Add or remove tasks without setting or changing deadlines.
- [x] (Medium · 10) **Drag and drop** — Reorder cards and change status while respecting prerequisites, claims and reviews.
- [x] (Medium · 06) **Tags** — Add, reuse and remove custom tags on tasks and subtasks. Filter by tag in Board, Today, This week, Calendar, Archive and project details.
- [x] (High) **Quick actions** — Edit priority or deadline, or start work from a card.
- [x] (Medium · 15) **Templates** — Reuse descriptions and acceptance criteria.
- [x] (High · 03) **Bulk actions** — Select individual or all loaded tasks in either layout. Archive completed tasks, assign or remove projects and change priority in bulk.
- [x] (Low · 20) **Recurring tasks** — Generate tasks on daily, weekly or monthly schedules.

### Defect management

- [x] (High) **Triage** — Ignore, mark as false positive, link a duplicate to its original or defer a report.
- [x] (High) **Severity** — Support Critical, Major, Normal and Minor.
- [x] (High) **Fix tracking** — Track the repair task after human confirmation. When work finishes, request verification. Close a verified fix or return it for more work.
- [x] (Medium · 08) **Duplicate detection** — Show possible duplicates for human review when agents submit reports.
- [x] (High) **Screenshots and attachments** — Paste screenshots and attach logs or files as evidence on defects and tasks.
- [x] (Medium · 07) **Reopen defects** — Reopen the original record if an issue recurs, preserving its history.

### Project management

- [x] (High) **Overview** — Count unfinished tasks, pending reports and overdue work on each project card.
- [x] (High) **Project filters** — Search tasks and defects by title or number, filter by status and narrow tasks by priority.
- [x] (Low · 18) **Progress** — Show the percentage of completed tasks and a progress bar.
- [x] (Low · 17) **Favorites** — Pin frequently used projects.
- [x] (Low · 16) **Archive** — Hide finished projects while keeping tasks, defects and history.
- [x] (Medium · 11) **Repository shortcuts** — Open the repository in Finder, Terminal, an editor or Codex.

### Codex and agent collaboration

- [x] (High) **Agent status** — Group in-progress, submitted and interrupted work.
- [x] (Medium · 13) **Inactivity reminders** — Prompt a person to check on work if the agent stops reporting progress.
- [x] (Medium · 12) **Delegation** — Start a Codex conversation from an eligible card using the existing session linking flow.
- [x] (Low · 19) **Subtask proposals** — Let the agent suggest subtasks and prerequisites for human approval before creation.
- [x] (Medium · 14) **Change summary** — Show changed files, commits and test results during review.
- [x] (Medium · 09) **Batch reports** — Submit multiple defects at once. Each awaits separate human confirmation before conversion.

### Interface and usability

- [x] (High) **Global search** — Use `⌘ K` to find tasks, projects and defects and open details.
- [x] (High · 04) **Keyboard shortcuts** — Use `⌘ N` for a new task and `⌘ F` to focus search or open global search if the page has no search field.
- [x] (High · 05) **Pending counts** — Show review and defect counts across all projects, independent of filters and pagination.
- [x] (High · 01) **Compact list** — Switch between cards and lists, preserve filters and pagination and remember the layout locally.
- [x] (High · 02) **Drafts** — Save unfinished task, subtask, defect and project forms locally, including attachments, screenshots and logs. Resume after restarting and recover review notes, release reasons and defect verification feedback.
- [x] (Medium) **macOS notifications** — Notify users of deadlines, agent submissions and new defects.
- [x] (High) **Backup and restore** — Support automatic SQLite backups, import, export and restore.

### Personal dashboard

- [x] **Home view** — Count today's plan, overdue work, pending reviews and unconfirmed defects. Show today's tasks, active agent work, reviews, new defects and frequent projects together.

## Verification requirements

Before upgrading, stop the old desktop and MCP processes, back up the database and replace both clients together. The first launch upgrades the schema to v17. Use an isolated database to check migrations, restore, month-end recurrence, drag restrictions and pagination. Check repository shortcuts, delegation to a real Codex conversation and macOS inactivity reminders.

Verify each feature in both the desktop app and Codex sidebar. Use a test database for a full claim, review and return cycle, then check its history and evidence.

### 2026-12-12 · Combined checks for 01–20

- The standalone Apple Silicon test bundle passed local signature verification. The functional checks used an isolated database.
- A v15 copy migrated to v17 and reopened with existing row counts and values intact. Database integrity and foreign keys passed. The migrated copy's automatic backup passed checksum and integrity checks.
- Desktop checks covered card and list layouts, select all, ⌘K search, ⌘N creation, draft recovery after restart, drag ordering and lane changes, Esc navigation, project progress, opening a repository in Finder, defect conversion through verification and closure, and manual backup and restore. Restore created a readable safety copy first.
- Automated regression tests covered monthly recurrence, pagination, drag restrictions, claiming and returning work, templates, subtask approval, batch reporting, duplicate detection, reopening defects and verification evidence. Changing projects, changing the repository, deleting a project or restoring a backup should invalidate unlinked delegation drafts.
- With the last agent activity set to 61 minutes earlier in the test database, macOS accepted a reminder request. Banner visibility was not confirmed. Only Finder was tested for repository shortcuts. Live Codex delegation and sidebar interaction were not tested in this round.

### 2026-12-12 · Post-upgrade checks

- The Apple Silicon build passed signature verification and the MCP smoke test. Database integrity and foreign keys were checked after the upgrade. After Codex restarted, the new MCP server and the desktop app were confirmed to be reading the same database.
- Remaining manual checks include full Codex sidebar interaction, delegation to an actual conversation, visible macOS notification banners and repository shortcuts beyond Finder.
