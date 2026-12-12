# Local data and upgrades

**English** · [简体中文](data.zh-CN.md)

[Back to setup](../README.md#quick-start) · [User guide](guide.md)

## Database location

Both views use the same local SQLite file. Set `SIGNOFF_BOARD_DB` to the same
absolute path for both processes to use a separate data file.

| Platform | Default database |
| --- | --- |
| macOS | `~/Library/Application Support/Signoff Board/board.sqlite3` |
| Windows | `%LOCALAPPDATA%\Signoff Board\board.sqlite3` |
| Linux | `$XDG_DATA_HOME/signoff-board/board.sqlite3` (defaults to `~/.local/share/signoff-board/board.sqlite3`) |

## Upgrade an existing board

1. Stop the desktop app and all MCP processes that use the database.
2. Make a consistent SQLite backup of the database and keep it with the previous binaries.
3. Upgrade the desktop app and MCP helper together. The first process to start applies pending migrations in one transaction. If a migration fails, SQLite rolls back the transaction. Correct the error and retry.
4. Verify the board and create a new backup. Version 18 imports only schema 18 backups. Restore older snapshots with the matching binaries first, then upgrade.

To roll back, stop both clients and restore the pre-upgrade backup with the
previous binaries. Keep a separate copy of any work done after the upgrade.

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
project details, task and defect history, Agent claims and attachments. Theme,
language and notification settings are separate. Keep the filename intact so
the board can verify the SHA-256 checksum on import.

**Import backup** adds a trusted standalone snapshot to the list without changing
the live board. Use the same schema version. A running board's main database
file may be missing changes still in its WAL, so export through Settings.
Pause Agents, submit any drafts you want to keep and close other board windows. Choose **Preview
restore**, check the counts and select **Confirm restore** within ten minutes.
If the board changed, preview again. The board saves a safety copy before
replacing records in a single transaction. To undo, restore the **Before
restore** copy. Unsaved drafts are discarded.

## Local drafts

The desktop app saves unfinished task, subtask, defect and project forms locally,
including pasted screenshots, files and logs. It also saves review notes,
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

The claim-release migration preserves existing task history and criteria
snapshots. The archive migration leaves
existing tasks on the board until you archive them. The planning migration gives
existing tasks normal priority and preserves their status, claims, and history.
The relationships migration adds empty relationship tables, and the deadline
migration leaves dates unset for existing tasks.

Schema 12 keeps prior reports
ungraded. Reports linked to completed tasks start in **Awaiting verification**,
including archived tasks. Other linked reports remain **Converted** and unlinked
reports remain in **Needs review**. Schema 13 adds an empty attachment table.
Existing Markdown and links stay unchanged. Schema 14 adds a nullable planned
date and an index for open plans. Existing tasks keep their deadlines and start
with no planned date. Schema 15 begins recording edits and verification briefs.
Older verifications retain their original criteria. Their past titles and
descriptions are unknown. Schema 16 creates an empty task tag table and index.
Existing tasks start without tags.

Schema 17 adds project favorites and archive
flags, manual board positions, task templates, recurrence rules and subtask
proposals. Existing projects start active and unpinned. Existing cards keep
their default ordering until dragged.

Schema 18 renames `tasks.codex_url` and `tasks.codex_launch_id` to `session_url` and `session_launch_id`. It preserves links and tokens and updates session field names in edit history once. Compare the number of tasks and non-null values in both columns before and after upgrading. Check `PRAGMA integrity_check` and `PRAGMA foreign_key_check`. Update MCP clients to use `context.session_url`, `changes.session_url` and `session_linked`. The Codex draft callback still accepts `link_codex_session`.

Each UI host upgrades its own local drafts on first open. Close all older views first. Submit or copy any important drafts before upgrading because SQLite backups exclude drafts and earlier clients cannot read the newer draft format.
