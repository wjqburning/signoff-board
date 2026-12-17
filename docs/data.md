# Local data and upgrades

**English** · [简体中文](data.zh-CN.md)

[Back to setup](../README.md#quick-start) · [User guide](guide.md)

## Database location

The desktop app and local MCP server use the same local SQLite file. Set `SIGNOFF_BOARD_DB` to the same
absolute path for both processes to use a separate data file.

| Platform | Default database |
| --- | --- |
| macOS | `~/Library/Application Support/Signoff Board/board.sqlite3` |
| Windows | `%LOCALAPPDATA%\Signoff Board\board.sqlite3` |
| Linux | `$XDG_DATA_HOME/signoff-board/board.sqlite3` (defaults to `~/.local/share/signoff-board/board.sqlite3`) |

## Upgrade an existing board

**v0.1.0 uses schema 17. v0.2.0 uses schema 31. The development version uses schema 44.** Either the desktop app or MCP server can migrate a board on open. To try a development build, set `SIGNOFF_BOARD_DB` for both processes to the same separate absolute path. Use a new path for an empty board. For a migration rehearsal, use a working copy of a backup and keep the original untouched.

1. Pause agent writes. Submit or copy important drafts and close other views. Each client upgrades its own local drafts on first open. Older clients may be unable to read the new drafts.
2. Export current data from **Settings → Backup and restore** in the old app. Verify the backup, quit the app and stop every MCP server using that file. Alternatively use SQLite's backup facility after stopping both processes. Keep the previous binaries and pre-upgrade snapshot.
3. Replace the app and helper together. Check the registered helper path. Start just one process. All pending migrations run in one transaction and completed versions are skipped. A failure rolls back the transaction. Resolve the cause before retrying.
4. [Check the migration](#verify-an-upgrade), start the remaining clients, compare the same project, task and latest review, then make a new backup.

Restart each connected agent client so it launches the updated MCP server. Check the executable path and `SIGNOFF_BOARD_DB` if you see different records. A test board can contain the same task IDs as your regular board. Verify the project name and latest evidence before reviewing a submission.

**Older backups and rollback.** Import checks both schema and version. To recover an older export, restore it to an isolated board using the matching binaries, then upgrade as above. To roll back, preserve any new work separately, stop both processes and restore the pre-upgrade copy with the old binaries.

## Markdown and records

[Markdown first](design.md#markdown-first) applies to the contents of a record. The same syntax can appear in different places with different effects.

| Where it appears | Meaning of `- [x]` |
| --- | --- |
| Description or progress update | The author marked a step as done. Task state, dependencies and review outcomes stay unchanged. |
| Comment or evidence from a previous round | The mark belongs to that record. Report corrections in a new comment or submission. |
| Top-level entry in a Markdown import file | A task to preview. After confirmation, newly imported tasks start in Planning regardless of the mark. |

A review preserves its own evidence and criteria snapshot. Use the saved record to check a previous round, even if the current description has changed. The format below applies only to files submitted through [task import](guide.md#task-import-and-export). The same field names in ordinary notes cannot create tasks or change priority.

## Task file formats

[Task import and export](guide.md#task-import-and-export) reuses task content. Only `title` is required. Optional fields are `description`, `criteria`, `tags`, `priority` (`low`, `normal`, `high`), `planned_date`, `due_date` (`YYYY-MM-DD`) and `project` (name). Exports also contain `status`, `archived` and `in_inbox` for reference. Import assigns new IDs.

- Markdown accepts `- [ ]`, `- [x]` and plain bullet lists. Indent fields by two spaces and continuation lines by four. Repeat `criterion` for each acceptance check.
- JSON expects an array of objects with string arrays for `criteria` and `tags`.
- CSV requires English field names in the header. List columns accept JSON arrays, or comma-separated tags and newline-separated criteria. Quote cells containing commas, quotes or line breaks and double any embedded quotes. Export escapes spreadsheet formula prefixes with a leading apostrophe and import reverses this convention.

The same task in all three formats follows.

```markdown
- [ ] Review logs
  - priority: high
  - tags: api, logs
  - criterion: Check errors
```

```json
[{"title":"Review logs","priority":"high","tags":["api","logs"],"criteria":["Check errors"]}]
```

```csv
title,priority,tags,criteria
Review logs,high,"api,logs",Check errors
```

Task files omit project configuration, defects, relationships, branch and session links, attachments, comments, claim credentials and review history. Use a SQLite backup below for a full migration.

## Backup and restore

Open **Settings → Backup and restore** in either the desktop app or the Codex
sidebar. Automatic backups are enabled by default. On startup and once an hour
while either process is running, the board checks whether 24 hours have elapsed
since the last automatic snapshot. Both processes share the same setting and
lock. The directory `<database>.backups` keeps the seven latest automatic copies.
Manual backups, imports and pre-restore safety copies stay there until you
remove them. Allow enough space for a full copy including attachments.

**Back up now** saves a local snapshot. **Export current data** or **Export**
on an existing copy writes a standalone, unencrypted SQLite file to Downloads.
Keep a copy on another disk for protection against disk failure. Files contain
project details, task comments, task and defect history, Agent claims, execution snapshots and attachments. Theme,
language and notification settings are separate. Keep the filename intact so
the board can verify the SHA-256 checksum on import.

**Import backup** adds a trusted standalone snapshot to the list without changing
the live board. Use the same schema version. A running board's main database
file may be missing changes still in its WAL, so export through Settings.
Pause Agents, submit any drafts you want to keep and close other board windows. Choose **Preview
restore**, check the counts and select **Confirm restore** within ten minutes.
If the board changed, preview again. The board saves a safety copy before
replacing records in a single transaction. To undo, restore the **Before
restore** copy. The restoring client clears its drafts for this board.

**After restoring**, the board advances task and defect edit revisions and invalidates launch tokens for sessions that were never linked. Refresh other clients and have agents reread task details, claim status and revisions. Generate fresh handoff drafts for unlinked sessions.

### What the backup covers

| Location | Contents |
| --- | --- |
| SQLite snapshot | Submitted projects, tasks, defects, reviews, Markdown comments, attachments, templates, recurrence rules, Git link paths and delivery records. |
| Local to the client | Drafts, custom views, theme, language, layout and default agent preferences. Notification settings and cursors live separately in `<database>.notifications.json`. |
| Local MCP diagnostics | `<database>.mcp-sessions` holds the client name and version, server version, process ID and timestamps. No tool arguments or results are recorded here. A clean exit removes the entry. The next diagnostics check removes entries left by crashed helpers. |
| Outside the board | Git repositories, worktree contents, external chat transcripts, MR or PR pages, remote test reports and client MCP configuration. Only links, paths or excerpts saved on the board appear in the snapshot. |

Connect only trusted clients. Project and task reads can expose repository paths, notes, comments and delivery details to an agent. Remove credentials and sensitive information before submitting logs or screenshots.

Each approved `read_project_document` call sends the selected document from local Git HEAD, its repository-relative path and the commit ID to the client. The board does not save the response. Text later saved in project notes is visible to agents reading the project or its tasks and is included in backups. Check for secrets before sharing a document.

## Local drafts

The desktop app saves unfinished task, quick entry, subtask, defect and project forms locally,
including pasted screenshots, files and logs. It also saves task comments with their quotes and files, review notes,
claim release reasons and defect verification feedback. Wait for **Draft saved
locally** before quitting. After relaunch, open the same form to resume. For a
subtask, open **New subtask** on its parent. Forms opened from a project have
their own draft separate from the toolbar's general creation form.

Back, Esc and Cancel keep the draft. Submitting successfully clears it. To start
over, choose **Discard draft** and confirm. If the original record changed, copy
any text you want to keep before discarding the outdated draft.

Drafts live in the local webview's IndexedDB, scoped by database path. They
are separate from submitted board records, aren't synced to other clients,
and aren't included in exported backups. Restoring a backup clears this
client's drafts for that board.

## Migration notes

[Migration order](../src/migrations.rs) follows SQLite `user_version`. Check only the versions crossed by your upgrade. Compare against a consistent pre-upgrade snapshot before adding records. The conditions for new fields apply immediately after migration.

| Schema | Expected change and checks |
| --- | --- |
| 1–11 | Early versions add task context, claim release, archiving, sources, sessions, projects, planning, relationships, deadlines and defects. Existing cards stay active when archiving is added. Planning preserves status, claims and history and assigns normal priority. Relationships start empty and deadlines unset. |
| 12 | Existing defects start without severity. Those linked to completed tasks, including archived ones, await verification. Other linked reports are converted. Unlinked ones need review. |
| 13 | The attachment table starts empty. Existing Markdown and links are unchanged. |
| 14 | Planned dates start unset. Existing due dates are preserved. |
| 15 | Edits and verification snapshots start here. Older submissions retain their original criteria. Historical titles and descriptions remain unknown. |
| 16 | The tag table and index start empty. |
| 17 | Adds project favorites and archive flags, manual positions, templates, recurrence and subtask proposals. Existing projects start active and unpinned. Card order stays unchanged until dragged. |
| 18 | `tasks.codex_url` and `tasks.codex_launch_id` become `session_url` and `session_launch_id`. Compare task counts and non-null counts for each old and new column. Edit history changes field names while preserving user-entered values. |
| 19 | `task_comments` starts empty. Existing `attachments.comment_id` values are null. Check task and file counts. |
| 20 | Rebuilds tasks and events for cancellation and reopening. Check IDs, sequences, totals by status, event counts, comment references and attachment ownership. Existing `canceled_defect_id` values are null. |
| 21 | Indexes existing defect titles and descriptions in `defect_terms`. Check report counts, edit revisions and duplicate links. Short reports can have no terms. |
| 22 | `projects.target_environments` starts as `[]`. `task_git_links` starts empty. Compare project and task counts, repositories, branches and notes. |
| 23 | `task_events.delivery_reviews_json` starts null. Later MR or PR links stay separate from the submitted report. Compare event counts and `data_json` by ID. |
| 24 | `task_events.delivery_environments_json` starts null. Check event counts and both `data_json` and `delivery_reviews_json` by ID. No historical environment state is inferred. |
| 25 | `projects.environment_branches` starts as `{}`. Check project counts, ordered target environments, default release branches and historical delivery records. |
| 26 | Add `task_events.delivery_reports_json` and an index on reported rounds. Existing rows start null. No inferred rollbacks or dependency results. Compare event counts, original reports, review links and environment states by ID. |
| 27 | Add `task_events.environment_observations_json` for incremental updates on verification events only. Existing rows start null. No evidence is inferred. Compare event counts, environment states and rollback reports by ID. |
| 28 | Add pending handoffs and a current agent activity view. Pending handoffs start empty and are cleared on restore. Existing progress events keep null `data_json` for normal running updates. Check event counts and claims. Old launch tokens create no waiting entries. |
| 29 | Add `pending_agent_launches.is_transfer` and `task_comments.previous_session_url`. Verify unchanged pending and comment counts. Existing flags are 0 and previous links are null. Restore preserves handoff notes and previous session links but clears pending launches. Issue new instructions before claiming. |
| 30 | Add `task_inbox`. Verify that it starts empty and existing task counts, statuses and projects are unchanged. Check inbox task IDs after same-version restore. |
| 31 | Add `task_unblocks` and a reverse dependency index. Verify the table starts empty and existing dependencies remain intact. Completing or removing the final prerequisite creates one signal. Reblocking or starting clears it. A same-version restore reinstates the saved signals. |
| 32 | Add `mcp_audit` and its task index. Verify an empty audit table and unchanged tasks and verification records. No historical attribution is inferred. On an isolated copy, check that an agent write appears under its task and that an identical retry does not duplicate the change. A schema 32 restore replaces audit records with the saved history. |
| 33 | Add `task_git_links.commits_json` and a repository/branch index. Check that the link count and baselines are unchanged and all snapshots start as NULL. No Git history is read during migration. On an isolated copy, sync a branch, confirm a commit and verify that a schema 33 backup restores the saved HEAD and decisions. |
| 34 | Add `task_batch_proposals`, an index for pending proposals and a trigger that rejects pending batches when their project is deleted. Check that the table starts empty and existing tasks and subtask proposals are unchanged. On a test copy, restore pending and approved batches from a matching-schema backup. Check that an approved proposal retains its task IDs and cannot be approved again. |
| 35 | Add the single-row `board_generation` table. Check that it contains one row. A successful restore rotates its token and invalidates previous agent cursors and project edits. A failed restore must leave the token unchanged. |
| 36 | Add an empty `watch_items` table and ordering index. Existing task sources stay unchanged. Verify the watchlist count after restore and that edits opened before restore are rejected. |
| 37 | Create an empty `watch_snapshots` table with an index on item and snapshot ID. Check that existing items keep their personal fields and have no inferred checks. Same-version restore replaces snapshots and watch items together. |
| 38 | Create an empty `watch_links` table and indexes. No links are inferred from existing source URLs. Check that original sources and defect remediation tasks are unchanged. Same-version restore reinstates links after both endpoints. |
| 39 | Separate watch items by provider, repository path and number. Existing records were GitHub-only. Keep their IDs, personal fields, snapshots and links, and leave `checks` empty on historical snapshots. Compare row counts for all three tables, foreign keys and source URLs before and after migration. |
| 40 | Add an empty `watch_decisions` table for questions and handling times. Existing snapshots have a NULL `decision_id`. Verify unchanged snapshot counts and zero watch reminders. Backup restores include questions, handling times and snapshot links. |
| 41 | Add `prompts` and `prompt_history`. Immediately after migration expect 19 global templates in 7 categories and no history. Seeds run once, leaving projects, tasks and defects untouched. Restore checks variables, tags and version continuity, preserves history and rotates edit tokens. Upgrade desktop and MCP together. Use the pre-upgrade backup to roll back. |
| 42 | Add indexed `task_comments.handoff_revision`. Historical comments keep their text with a null revision. Only active, untouched global starters gain a new version. Preserve version history, favorites and custom prompts. A fresh board has 19 version-two prompts and 19 history rows. Back up first, then upgrade desktop and MCP together. The versioned transaction runs once and rolls back on failure. To downgrade, restore the pre-upgrade backup with matching binaries. |
| 43 | Record the last comment ID in new verification snapshots. Only the snapshot trigger changes. Existing snapshots retain their contents and have no known comment boundary. Back up first and upgrade desktop and MCP together. The versioned transaction runs once and rolls back on error. Verify unchanged event counts and a new review with comments on both sides of submission. Restore the old backup and matching binaries to downgrade. |
| 44 | Add the global **Agent 使用效率分析** prompt under reports. Keep matching global prompts, including archived ones, and all project prompts intact. Back up first, then upgrade desktop and MCP together. The migration runs once in a transaction and rolls back on failure. Verify one global match and unchanged prior versions and history. To revert, use the previous binaries and pre-upgrade backup. |

For integrations crossing schema 18, read and write `context.session_url` and `changes.session_url`. Read `session_linked` on task summaries. The Codex-specific callback still uses `link_codex_session`.

### Verify an upgrade

Run these read-only checks on the upgraded copy using a SQLite client. A development board should report `44`, then `ok`. For v0.2.0 the version is `31`. The last two queries should return no rows. The final query requires schema 21 or later.

```sql
PRAGMA user_version;
PRAGMA integrity_check;
PRAGMA foreign_key_check;
SELECT defect_id FROM defect_terms GROUP BY defect_id HAVING count(*) > 96;
```

If any result is unexpected, keep other clients stopped and preserve both copies for investigation. Do not edit `user_version` to force an import or downgrade.
