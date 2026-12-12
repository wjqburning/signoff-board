# Using Signoff Board

**English** · [简体中文](guide.zh-CN.md)

[Set up the app](../README.md#quick-start) · [Local data](data.md) · [Agent workflow](#agent-workflow)

## Dashboard and board views

**Dashboard** opens by default. Its counters show today's plan, overdue tasks,
tasks awaiting human review, and defects needing confirmation across all projects.
Select a counter to jump to its list. A task planned for today can also be overdue.
The lists page independently and ignore board filters. Agent work excludes tasks
you started yourself. Reviews show the oldest submissions first and new defects
show the latest untriaged reports first. The frequent projects list shows up to five
active projects. Favorites come first, followed by total linked tasks and pending defects.
Open a card to work on it and press **Esc** to return. Select **Board** to see
the full workflow.

Use **Card view** or **Compact list** next to Search to switch layouts. Cards
are the default. Your choice is shared across views and saved locally when
storage is available. Switching keeps filters, loaded pages and quick edits.
The list groups board tasks by status and weekly tasks by date. Calendar
keeps the month grid and changes the selected day's task list.

Use **Select tasks** in the toolbar to change priorities, assign or clear a
project, or archive completed tasks. Select cards or rows individually, or
choose **Select loaded tasks** to include the current view's loaded tasks once
each. Switching filters or pages clears the selection. A stale selection or
one unfinished task in an archive request stops the whole operation.

The **Board** badge counts tasks awaiting human review. The **Defects** badge
counts defects awaiting confirmation. Both counts cover all projects, even
when you filter the current view.

## Agent status and notifications

Choose **Agent status** on the dashboard to see work in progress, submissions
awaiting review, and interrupted tasks grouped by status. Interrupted tasks are Ready
cards whose last event was a returned review or released claim. Reclaiming or
replanning removes them from that list. Active work is ordered by oldest activity
first. An hour without a claim, progress report or verification shows a reminder
to check progress. It never changes the claim or workflow status.

In the packaged macOS app, enable **Settings → macOS notifications** and allow
alerts in System Settings. Notifications are off by default. While running,
the desktop app checks about every 30 seconds, including when minimized.
Alerts group counts for unfinished tasks due today, new submissions still awaiting
review, new defects still awaiting confirmation, and Agent tasks with no activity
for an hour. A quiet task triggers one reminder until the Agent posts another update. The first opt-in skips
existing submissions and defects. On restart, outstanding new submissions and
defects since the previous check are included. Due reminders follow the local
calendar date, once per task per day. Only counts appear on the lock screen.
The desktop app keeps the preference and delivery cursors beside the database
in `<database>.notifications.json` and uses a separate lock file to coordinate
app instances. The Codex sidebar does not request permissions or send alerts.

## Search and shortcuts

Press **⌘N** to open the task form. From a project detail page the project
is preselected. **⌘F** selects the current search field or opens global search
if the page has none. Both shortcuts also work with **Ctrl**.

Press **⌘K** or **Ctrl+K**, or select the search icon, to search across tasks
(including archived tasks), defects, and projects. Search by title, description,
project notes, repository, or **#number**. Use the arrow keys to move through
results, **Enter** to open a detail page, and **Esc** to return to the results.

On an unfinished task card, use the pencil to change the priority or set or clear
the deadline without changing the planned date. Use the play button to start a
Planning or Ready task once its prerequisites are complete.

## Plan and complete tasks

New cards start in **Planning** by default and only need a title. Choose **Start myself**
on a Planning or Ready card to work on it personally, then **Mark complete** when done.
To make a card available to an Agent, add at least one acceptance criterion and choose
**Mark ready**. Ready cards sort high, normal, then low priority, with newer cards first
within each priority by default. Drag a card in **Board** to reorder it within
its group, or to another lane to perform an allowed manual transition. Dragging
cannot skip prerequisites, submit evidence, or approve Agent work. To change
priority, use **Edit task** or the card's quick edit.

Use **Planned date** for the day you intend to work on a task and **Due date**
for its deadline. Both dates are optional and can be set or cleared independently.
Use the calendar button on a card or the action on its details page to add it
to **Today's plan**, move it from another day, or remove it. This preserves
the deadline and task status.

**Today** groups unfinished work into **Today's plan**, **Overdue**, and
**Due today** using the device's local date. Planned tasks appear in both
relevant lists when due or overdue. Plans stay on the chosen date until you
reschedule them. New tasks created here default to today's plan with no deadline.
**This week** shows unfinished tasks grouped by due date from Monday through
Sunday, including tasks already overdue within that week.
**Calendar** shows the number of unfinished tasks due on each day. Switch
months or select a day to see its tasks. New tasks created in Calendar default
to the selected due date. Week and calendar views use deadlines only.

### Templates and repeating tasks

Expand **Task templates** on a new task or subtask to save the current description
and criteria under a name. Choose a saved template to apply it. Replacing existing
text requires confirmation. Each board can store up to 50 templates.

In task details, choose **Repeat task**, a daily, weekly or monthly interval,
and the date of the first copy. The board checks local dates when opened and
during live refresh. It catches up missed dates in batches of 50. A monthly
schedule uses the last day of shorter months and returns to the original day
when possible. Each new Planning card copies the current title, description,
criteria, priority, tags and project. The occurrence date is its planned date.
Copies have no deadlines, claims, attachments or recurrence of their own.
**Stop repeating** on the original task stops future copies. Archiving the
original keeps its rule active. Deleting the original also deletes its rule.

### Task relationships

Open a card and choose **Add subtask** to break work into separate cards. Each
subtask links back to its parent and has its own status. Use **Add prerequisite**
on a Planning or Ready card to choose an existing task by title or number. The
board shows what the card is waiting for. Once all prerequisites are Done,
the card can start or, if Ready, be claimed. For Agent work, Done requires
human approval. You can remove a prerequisite before the card starts.

An Agent can use `propose_subtasks` with `task_id`, `agent`, a UUID v4
`request_id` and 1–30 `children`. Each child contains a `draft` with
`title`, `description` and `criteria`, plus optional `depends_on` referencing
earlier positions starting at 1. Review the pending proposal on the parent
and accept or reject it. Acceptance creates all Planning tasks and their
prerequisites in one transaction.

### Filters, tags and edit history

Use the board filters to search titles and narrow tasks by project, status, tag,
or Agent. Tasks can store a project, a repository path or URL, a branch, a pull
request URL, and an agent session link. **Edit task** is available on all unarchived
tasks. Ready and Agent-owned tasks must keep at least one criterion. Editing a
completed task preserves its status. Changing criteria during **Human Review**
returns the task to **Ready** for another verification. Other edits keep the
current review open.

Add tags to tasks and subtasks in the task form. Choose a previous tag or type
a new one, then press **Enter** or **Add tag**. Separate several names with
commas (including Chinese commas). Saving also includes any pending input.
Select a tag in the editor to remove it. A task can have 20 distinct tags of
up to 32 characters each. Names ignore surrounding whitespace and ASCII case.

Use **Tag** to match one whole name across the board, Today, This week,
Calendar, Archive or the task list in a project. Filters apply before paging and
calendar counts. MCP clients can pass `filters.tag` to `list_tasks`. The task
form sends `placement.tags` when creating a task. When editing, omit `tags` to
keep them or send `[]` to clear them.

Open **Edit history** on a task or defect to compare saved changes, newest first.
Entries show who edited each field and when. File changes record names and IDs,
without storing additional copies of the files. Open **Verification snapshot**
on a verification to see the title, description and criteria checked at that time.

### Refresh and archive

While the board is visible, it checks for Agent updates every four seconds.
Both automatic updates and **Refresh** keep the selected task, loaded pages in
each lane and in task history, and any unsent note for the displayed verification.

On a **Done** card, choose **Archive task** to move it off the daily board.
Use **Archive** in the toolbar to find archived tasks and read their activity,
review notes, and verification evidence. The archive sorts by archive date,
with the latest archives first.

## Projects

In **Projects**, each card shows unfinished tasks, defects needing review, and
overdue tasks. Counts cover the whole project regardless of board filters.
Only unfinished tasks due before today (local time) are overdue.
Progress counts all completed tasks, including archived ones, divided by
all linked tasks. Favorite a project to pin it. Archiving a project hides it
from the active project list and frequent projects while keeping linked
records and history. Use **Show archived projects** to restore it.
For a local absolute directory on macOS, **Open repository** offers Finder,
Terminal, Visual Studio Code, Codex, Cursor and Antigravity. The selected app must be installed.

Open a project to see its tasks, including archived ones, and defects in every
status. Each column has its own search by title or number (for example, `#42`),
status filter, and pagination. Tasks can also be filtered by priority. The column
count includes all matches across pages. **Clear filters** resets just that column.
Choose **New task** or **New defect** to start with the project selected.
Press **Esc** from a card’s details to return to the same filters, pages and scroll position.

## Defects

Open **Defects** to record a problem you found, with Markdown notes and an optional
project. An Agent can submit its findings and evidence through the MCP
`report_defect` tool. Set `draft.severity` to `critical`, `major`, `normal` or
`minor` when known. New manual reports default to **Normal**. Search by title or
defect number and filter by status and severity.

Agents can call `report_defects` with a `reports` array of 1–50 individual
`report_defect` inputs, each with a distinct UUID v4 `request_id`. Check each
result separately and reuse the same ID when retrying the same report.
Both tools return up to five possible duplicates from the same project
(including unassigned reports grouped together) if one title contains the
other. Open a candidate from defect details to compare. Only a person can
mark a report as a duplicate or convert it to a task.

Review reports from either source in **Needs review**. You can ignore a report,
mark it as a false positive, defer it, or link a duplicate to the original
defect by number. Restore a report to **Needs review** to reconsider it.
Choose **Convert to task** to create one Planning card with the defect's title,
description, and project. Repeating the conversion opens the same linked task.
You can edit a defect in any status, even after closing it. Changes keep its
status and link intact. The task keeps its own title, description and project.
Attachments on the source defect remain shared with the task.

Completing the task yourself or approving an Agent's work moves the defect to
**Awaiting verification**. Check the fix and choose **Verify and close**.
If the problem persists, choose **Verification failed** and enter a reason.
This returns the same task to **Planning** for personal work or **Ready** for
Agent work, removes it from the archive if necessary, and preserves its evidence.
If a closed issue recurs, choose **Reopen defect** and give a reason. The
same repair task returns to the appropriate lane and keeps previous evidence.
Deleting an archived task returns its original report to **Needs review**.

## Screenshots, logs and files

In a new or editable task or defect form, paste a screenshot with **⌘V**, use
**Add files** to select files, or expand **Paste a log** to save text as a
`.log` attachment. Saving the form writes the record and file changes together
in the local SQLite database. Each record can store 12 files, up to 10 MiB per
file and 20 MiB in total.

Cancelling leaves the record unchanged. See [Local drafts](data.md#local-drafts)
for how to resume editing.

Open a record to preview images or the first 64 KiB of text and logs inline.
**Save to Downloads** exports the original file, adding a suffix if the name
is taken. A converted task also shows its defect's attachments as read-only
evidence. These stay with the original report if the archived task is deleted.
Task-owned attachments are deleted along with the task.

Task descriptions, progress notes, and verification reports support Markdown in both views.
Use lists, inline code, fenced code blocks, and HTTP(S) links. Task descriptions,
review notes, and release reasons can be previewed while editing. Acceptance criteria
support inline Markdown and use one item per line so the Agent can report each check independently.

## Agent workflow

1. List the **Ready** lane and use `get_task` to read the task, return feedback, and release reason.
2. Generate a UUID v4 and call `claim_task`. Keep the UUID as your claim ID. One Agent wins a concurrent claim.
3. Use `update_progress` with a new request UUID for each update. Reuse that UUID only to retry the same write.
4. Use `record_verification` to write a pass or fail with evidence for every numbered acceptance criterion. Add relevant test, branch, commit, or artifact references. Failed checks keep the task in progress. All checks passing sends it to **Human Review**.
5. A human approves or returns the specific verification shown on the board. Returning reopens the task for a new claim and retains the feedback and prior evidence.

When reporting verification, include the optional string arrays `files`,
`commits` and `tests` in the verification object. The board displays these
Agent-reported details with the corresponding review round.

If the title, description or criteria change during an Agent claim, the claim
stays active. Before submitting, call `get_task` again. When `requirements_change`
is present, recheck the entire task and pass its latest `id` as
`requirements_change_id` to `record_verification`. Stale submissions are rejected.
This reminder is delivered through MCP when reading or submitting a task.
Changes to scheduling, tags or priority do not require acknowledgment.

If an Agent stalls on an **In Progress** card, open it and choose **Release claim**.
Enter a reason to move the task to **Ready**. The old claim can no longer send
progress or verification, and the release reason remains in the task history.

The desktop uses Tauri commands to call the same Rust library as the MCP server.
The MCP catalog marks `ui_create_task` and `ui_review_task` as UI-only.
Supporting hosts use this to limit which tools agents can call.
Treat clients and local processes with direct
access to the service or database as trusted.

### View cards in a conversation

Try “Show task #18 as a Signoff card” or “Show today's plan”. The agent calls `show_card`. Clients with inline MCP Apps support can display the card in the conversation. The client controls placement. Text-only clients still receive a summary and structured data. Use `open_board` for the full board.

| View | Example arguments for `show_card` |
| --- | --- |
| Inspect, edit or advance a task | `{"card":{"kind":"task","id":18}}` |
| Check a defect or convert it to a task | `{"card":{"kind":"defect","id":7}}` |
| Review a task's evidence, approve or return with a reason | `{"card":{"kind":"review","id":18}}` |
| List tasks planned for a local date | `{"card":{"kind":"plan","date":"2026-12-12"}}` |
| List claimable tasks, excluding blocked work | `{"card":{"kind":"ready"}}` |
| See project progress, unfinished work, pending defects and overdue tasks | `{"card":{"kind":"project","id":1}}` |

`show_card` is read-only. After creating a task, reporting a defect or submitting evidence, the agent can display a card using the record ID. Cards fetch current data when opened or refreshed. Old messages do not poll in the background. Each review card refers to one submission. Open task details to inspect any newer submission. Only a person can sign off or convert a defect in the card.

### Manage the board through MCP

These tools are available in builds after v0.1.0. Restart the MCP client after replacing the helper. You can ask it to “list overdue tasks in this project” or “plan task #18 for tomorrow and keep its deadline”.

| Goal | Tools |
| --- | --- |
| Search by text or number across projects, tasks and defects | `global_search` |
| Inspect project tasks and defects, create or edit a project | `get_project`, `create_project`, `update_project` |
| Create a task without a source link, change its fields or plan its dates | `create_task`, `edit_task` |
| Change project or priority in bulk, archive completed tasks and restore cards | `batch_tasks`, `list_archived_tasks`, `unarchive_task` |
| List planned, due or overdue tasks and view the week's deadlines | `list_due_tasks`, `get_week` |
| Find, inspect or edit a defect | `list_defects`, `get_defect`, `edit_defect` |
| Append screenshots, logs or files to a task or defect | `add_attachments` |
| Request a human decision | `convert_defect`, `close_defect`, `delete_archived_task`, `delete_project` |

- **Create** with a title and a fresh UUID v4 in `request_id`. The task starts in Planning by default. To delegate immediately, set `placement.status` to `ready`, supply `placement.priority` and include at least one acceptance criterion. Retry the same request with the same UUID.
- **Edit** using the latest `edit_revision` from `get_task` or `get_defect` as `expected_revision`. For projects use `project.updated_at` as `expected_updated_at`. Send only the fields you want to change. On conflict, read again before deciding whether the edit still applies. The board attributes task and defect edits to Agent.
- **Plan** using local dates in `YYYY-MM-DD`. For example, `"changes":{"schedule":{"planned_date":"2026-12-15"}}` leaves the deadline intact. Use `null` to clear one date. For `list_due_tasks` choose `planned_today`, `due_today` or `overdue`. Continue with `next_before_id` as `before_id`. For a week, continue each date with `due_today`.
- **Attach** with `target` set to `{"task":18}` or `{"defect":7}`, the latest `expected_revision` and a `files` array of names and base64 data. The tool cannot read local paths or remove files. The board's [attachment limits](#screenshots-logs-and-files) apply.
- **Confirm** each conversion, closure or permanent deletion in the MCP client's confirmation form. A declined, cancelled, expired or unsupported prompt makes no change. If the client cannot show the form, use the board. Only archived tasks can be deleted. Deleting a project unlinks its tasks and defects. Task sign-off and claim release stay in the board.

### Create a task from a source

In **New task**, paste a Codex chat link (`codex://threads/<id>`), a GitHub
Issue URL, or a GitHub pull request URL. **Use source** fills empty title and
description fields from GitHub. If GitHub's public API cannot return the item,
Signoff Board tries an existing signed-in `gh` session when available. You can
also fill in the draft yourself. Review the draft and enter the acceptance
criteria before saving.

To create a card from a chat or a GitHub item an Agent has already read, ask
the Agent to use `create_task_from_source` with the original link and the
task draft. Use the same request ID when retrying the same creation.

Open **Source** in the task details to return to the original chat, Issue, or
pull request. The source remains available after editing or archiving the task.

### Hand off a task

**Settings → Agent management** saves your default agent and handoff method locally in each host. Cards use that default. In task details, choose another agent for one handoff. The task stays **Ready** until an agent explicitly claims it.

| Client | Handoff | Desktop MCP setup |
| --- | --- | --- |
| Codex | Open an unsent draft or copy instructions | `codex mcp add` |
| Claude Code | Copy instructions, optionally open Terminal | `claude mcp add --scope user` |
| Cursor | Copy instructions, optionally open Cursor | `~/.cursor/mcp.json` |
| Gemini CLI | Copy instructions, optionally open Terminal | `~/.gemini/settings.json` |
| Antigravity | Copy instructions, optionally open Antigravity | CLI config at `~/.gemini/config/mcp_config.json` |
| Other MCP client | Copy instructions | Copy the preview into your client's stdio configuration |

Opening a project folder requires macOS and a local repository directory. The board never types commands in Terminal. If clipboard access fails, select the instructions on the card or detail page. Paste them into a client connected to the same board. Where a real HTTP(S) session URL is available, the agent can use `link_agent_session` before claiming. You can also edit **Agent session URL** yourself. On a returned task with a web session, copy the retry prompt and open the linked session.

The desktop setup uses the installed CLI for Codex and Claude Code. JSON clients need valid JSON. Close the client before changing its settings. A conflicting entry blocks registration. Other clients may require manual setup. See the client documentation for configuration details.

[Codex](https://developers.openai.com/codex/mcp/) · [Claude Code](https://code.claude.com/docs/en/mcp) · [Cursor](https://cursor.com/docs/context/mcp) · [Gemini CLI](https://geminicli.com/docs/tools/mcp-server/) · [Antigravity CLI](https://antigravity.google/docs/mcp/)

### Start a Codex chat from a task

With Codex selected and draft mode enabled, choose **Hand off to agent** on an unblocked **Ready** card without a linked
chat or in its details. The Codex desktop app opens a draft with the task
description and numbered acceptance criteria.
If the task specifies a local repository directory or a Git remote that Codex
recognizes, the draft opens in that workspace. For long tasks, the draft
instructs Codex to read the full brief from the board tool.

Send the draft in Codex. The Agent uses the Signoff Board MCP connection to
write the chat link back to the task, then claims the task. **Open agent session**
appears in the task details and returns you to that working chat. **Source**
continues to link to the original chat or GitHub item. Both apps must use
the same Signoff Board database.

### Continue a returned task in Codex

On a returned **Ready** card with a linked Codex chat, choose **Continue fixing**
under **Latest return feedback**. The board opens the original chat with the retry
prompt in its composer. Review the draft in Codex and press **Send**. Prefilling
replaces unsent text in that chat. If your Codex version opens an empty composer,
use **Copy retry prompt manually** to paste it yourself. The Agent reads the current
return reason through MCP, claims the task again, and submits a new verification.
The card keeps each round's results and evidence under **Earlier verifications**.

## Language and appearance

The interface follows the system language by default. In **Settings**, choose
**简体中文**, **English**, or **Follow system**. Task content and verification
evidence are displayed in the language they were written in.

The default theme follows the host in the sidebar and the system on desktop.
Choose **Light** or **Dark** in **Settings** to set the board's theme manually.
