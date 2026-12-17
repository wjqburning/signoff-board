# Signoff Board product and architecture design

**English** · [简体中文](design.zh-CN.md) · [Home](../README.md) · [User guide](guide.md) · [Roadmap](../TODO.md)

**Items 50–57 are implemented in the development version.** For the released app, see the [v0.2.0 guide](https://github.com/wjqburning/signoff-board/blob/v0.2.0/docs/guide.md).

## Product goals

Signoff Board is a local workspace where individual developers collaborate with AI agents and review their work. The first screen should answer three questions.

1. **What needs my decision?** Show the reason, available actions and original evidence.
2. **How far has the agent progressed?** Show the latest report, blockers and handoff details. When reports stop, show the last update time and mark unknown status explicitly.
3. **Can I sign off?** Compare the evidence with this round's criteria, highlight gaps and show what changed after a return.

## Markdown first

**Use Markdown by default for the work people and agents need to understand.** People set goals, authorize changes and decide whether to accept the result. Agents choose how to work and maintain the explanation and evidence. The board validates actions and records outcomes. People can still manage work manually.

Before adding a required field, form step or MCP parameter, identify the decision that depends on it. Start with a sentence, list, table or link. Use a typed value when the board must enforce a rule, identify a record, track a relationship or produce a reliable filter or count. Capture values from the operation when possible. Ask people only for missing decisions. Templates can suggest sections. Changing their order or omitting a heading must leave business state intact.

| Area | What the agent explains in Markdown | What the board tracks separately |
| --- | --- | --- |
| Projects and prompts | Conventions, sources, examples, goals and constraints | Project identity, repository, branch mappings, template scope and version |
| Tasks and defects | Requirements, reproduction steps, impact and proposed fixes | Ownership, priority, severity, dates, dependencies and state |
| Progress and discussion | Steps taken, observations, questions and handoff notes | Claim, progress state, author, time and record references |
| Review and rework | Evidence, gaps, reasons for a return and responses | Numbered criteria, outcomes, round, snapshot and human decision |
| Git and watchlist | Delivery context, rollback findings and remote changes | Commit IDs, environment state, source URL, check time and pending decision |
| Reports and cards | Findings, exceptions and evidence links | Totals and available actions derived from current records |

**One source for each fact.** A checklist describes steps, a task status records a transition and a review records a decision. Show the authoritative value alongside the explanation. Never infer approval, deployment or a relationship from prose, a checkbox or a diagram. Preserve versions and append new evidence to the appropriate round. The [data guide](data.md#markdown-and-records) distinguishes record content from task transfer files.

**The action determines how to interpret the text.** When a reviewer returns a task, the board splits [return feedback](guide.md#compare-submissions-after-a-return) into points for the next round. Pasting the same text into a comment only adds a comment. Importing tasks likewise requires a preview and confirmation in the import flow.

## Current implementation

The development [sidebar](../frontend/src/board-sidebar.tsx) groups ten main destinations into four sections and lists pinned views and active favorite projects. In narrow windows it becomes a menu. Search and quick creation stay in the top bar.

[Dashboard](../frontend/src/dashboard.tsx) reads the unfiltered queue, agent counts and the five latest task events from [one database snapshot](../src/dashboard.rs). The queue keeps its own project and item type filters. Reports retain the date and project. [Project, task and defect details](../frontend/src/record-page.tsx) share the layout and prompt picker.

### Runtime architecture

```text
Desktop UI                         → Tauri commands → Rust business logic → local SQLite
Full board and cards in MCP Apps   → MCP server     → same Rust business logic
Agent clients                      → MCP server     → same Rust business logic
```

- The [shared frontend](../frontend/src/main.tsx) uses React and TypeScript. The [host bridge](../assets/board-shell.html) calls Tauri commands on desktop and MCP tools in an MCP client. Conversation cards show only the information needed for the current interaction.
- The [desktop app](../src/desktop.rs) and [MCP server](../src/bin/signoff-mcp.rs) share the [Rust business logic](../src/lib.rs). Clients connected to the same database see the same tasks and reviews. See [local data](data.md) for draft storage and backup coverage.
- Agents use authorized platform tools to check GitHub, Codeup and other remote systems and report results to the board. Detailed code review stays in an external IDE. Delivery and rollback entries document actions taken elsewhere.

## Desktop layout

| Area | Responsibility |
| --- | --- |
| Collapsible sidebar | Switch sections and pin frequent projects and custom views. |
| Top bar | Show the current location, global search and quick creation. Keep filters, batch actions and view controls on their own pages. |
| Main area | Show the current queue, list, board, calendar or report. Dashboard highlights decisions, work in progress, exceptions and recent activity. |
| Optional detail panel | Review a summary, evidence and next actions beside the list. Expand long content to a full page and return to the original row on close. |

### Navigation changes

| Group | Destinations | Where existing features go |
| --- | --- | --- |
| Workspace | Dashboard, Review queue, Inbox | Keep the overview on Dashboard. Give reviews, approvals, defect triage and interrupted work a dedicated queue. Keep unprocessed ideas in Inbox. |
| Development | Tasks, Projects, Defects, Watchlist | Under Tasks, switch between board and list, access Today, This week, Calendar, custom views and archived tasks. Projects retain linked tasks, defects and settings. Watchlist keeps its own archive and contribution totals. |
| Agents | Agent status, Prompts | Move status out of Dashboard for direct access to progress, blockers and handoffs. Allow prompt selection from the current record. |
| Data | Statistics & reports | Move daily and weekly reports to a dedicated page and preserve project filters. |
| System | Settings | Keep client connections, notifications, shortcuts, appearance and data maintenance at the bottom of the sidebar. |

**Inbox captures ideas. The queue collects decisions.** An idea starts in Inbox. When an agent submits work, the current review round enters the queue. Dashboard counters, the queue and conversation cards share item and round identifiers so one decision resolves the same item everywhere.

### Example handoff

Suppose an agent needs to fix a login defect.

1. The agent documents the failure, reproduction steps and evidence in the defect description. A person confirms the problem and authorizes the repair. Converting the defect creates a Planning task or returns its existing repair task.
2. The agent can propose a plan and criteria for confirmation. The user can also set the criteria and mark the task ready. A prompt draft carries context without claiming the task or granting permission.
3. After claiming the task, the agent reports observations in Markdown. If the fix requires a scope decision, the agent asks a concrete question and reports `waiting_input`. The board uses that state to surface the request.
4. The agent maps evidence to the agreed criteria. A person approves or returns the round. After a return, the agent submits new evidence in the next round, preserving the first. Approval sends the defect to verification. A person verifies the fix before closing the defect.

### Narrow windows and conversation cards

On a narrow full board, collapse navigation into a menu and show details on a separate page. Restore filters, pagination, scroll position and keyboard focus on return. Conversation cards stay focused on a record or queue, with refresh, evidence, decision and back controls. Full navigation stays in the board.

### Card addresses and caching

Antigravity checks the full URI saved in a conversation before requesting the resource. Three broken cards referenced the unversioned `ui://signoff-board/card.html`, which no longer matches the advertised URI. The client rejects it before the server can handle the read. Item 83 covers currently working entry points only. Leave conversation history untouched and skip aliases for broken cards. Use `show_card` to display the record again if needed.

**V1 starts with the current working entry points**

- The card and board keep their full URIs. Their original `?v=` values are fixed V1 identifiers. Changing them to `?v=1` would invalidate saved addresses. Tests pin the addresses and shell contents and verify that the URIs declared by `show_card` and `open_board` match `resources/list` and work with `resources/read`.
- Routine UI updates stay on V1. The cached shell fetches the latest UI through `ui_board_source` on open and refresh, reloads it when it changes and reads current data.
- Introduce V2 when the shell or startup protocol next changes. Use distinct addresses for the new entry points, keep V1 resources listed and readable, and verify that cached V1 shells can still complete the handshake.
- Obtain session credentials from private metadata on the current connection. Keep them out of resource URIs and persistent caches. Retain request signatures, replay protection, draft isolation across boards and human approval checks.

**Acceptance**　Save working project, queue and review cards in Codex and Antigravity. Keep caches intact across two consecutive upgrades that change the UI. After each upgrade, reopen the same conversation. Verify the latest UI and data on saved cards, new cards and the standalone board. Check refresh, details and back navigation. In isolated tests, verify rejection of signatures from previous connections, replayed requests and agent attempts to approve on a person's behalf.

## Implementation boundaries

The [navigation changes](../TODO.md) reuse business rules, MCP tools, the database schema and shared components. Pages handle presentation and navigation. The business layer continues to enforce human confirmation, valid claims and stale write protection. Navigation changes alone require no business data migration.

Keep the board local-first. Agent clients provide models and chat. Platform tools handle credentials and remote operations. Embedded models, a chat system and platform plugins are outside the scope of this redesign. Templates, attachments, external comments and execution results cannot extend authorization.

## Simpler agent collaboration

**Items 58–66** apply [Markdown first](#markdown-first) to agent collaboration. The development version includes shorter instructions and [compact reads](guide.md#agent-workflow). Draft checklists, progress counts and GitHub alerts are available. The board also supports [versioned Markdown handoffs](guide.md#write-a-markdown-handoff). Existing tool contracts and confirmation requirements remain in force.

### Managing work in Markdown

A progress update may be a single sentence. Use a checklist when individual steps help someone resume the work. An agent can post a new update with revised steps without editing the task description or weakening the agreed criteria.

**Checklist example (development version)**　For the [sample update on task #42](guide.md#writing-readable-agent-updates), the board shows “Steps 2/3”. Select **Unfinished only** to see the outstanding keyboard check. After an agent submits an update over MCP, recompute the count from the latest progress for the current claim. Exclude previous updates, comments, quotations and code examples. Omit the count when there is no checklist. The UI derives the count and filtered view from the full progress event and active claim event ID at read time. No separate checklist state is stored.

- **Editable content.** Toggle only the selected marker in the draft. Preserve indentation, links and surrounding text. Save through the existing editor with its permission, revision and confirmation checks. Show conflicts before overwriting changes.
- **Submitted records.** Progress events, posted comments and review snapshots remain read-only. To revise a progress checklist, the current claimant submits a new update. A checked list never submits a review or marks a task complete.
- **Independent work.** Propose a subtask through the existing approval process when a step needs a separate claim, dependency or review. A reference in the text leaves the dependency graph unchanged.

### Markdown implementation choices

**Keep the current Markdown parser. Phase one adds Mermaid for diagrams.** [Cargo.lock](../Cargo.lock) pins `pulldown-cmark 0.13.6`. The [Rust renderer](../src/markdown.rs) enables footnotes, alerts, task lists, tables and strikethrough and filters raw HTML, images and links. The [shared UI](../frontend/src/markdown.tsx) displays the output. Keep source editing and preview, with the same parsing rules for desktop and MCP conversation cards.

#### Phase one · Reuse parser events

Phase one of [item 61](../TODO.md#markdown-implementation-plan) covers seven enhancements. The first six reuse the existing parser. The seventh passes code blocks marked `mermaid` to the diagram renderer. The board handles interaction and persistence.

| Capability | Implementation and acceptance checks |
| --- | --- |
| Interactive checklists | Locate the source using [`TaskListMarker` events](https://docs.rs/pulldown-cmark/0.13.6/pulldown_cmark/enum.Event.html#variant.TaskListMarker) and [`into_offset_iter`](https://docs.rs/pulldown-cmark/latest/pulldown_cmark/struct.Parser.html#method.into_offset_iter). Rust verifies the marker by byte range and supplies reversible replacements with UTF-16 offsets. The editor checks the draft against the preview source before applying the change synchronously and triggering autosave. Test Chinese text, emoji and repeated labels to ensure only the intended marker changes. Keep history read-only. |
| Nested checklists | Count each explicit checkbox once. Skip plain list headings. Keep parent context when filtering unfinished items. Toggling a parent leaves its children unchanged. |
| GitHub alerts | Use [`ENABLE_GFM`](https://docs.rs/pulldown-cmark/latest/pulldown_cmark/struct.Options.html#associatedconstant.ENABLE_GFM) for `[!NOTE]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]` and `[!CAUTION]`. Use labels and icons to distinguish them. A warning block never triggers a notification. |
| Outline and folding | Derive the outline from heading levels. Resolve duplicate headings and headings in separate cards independently. Folding affects only the current view. |
| Footnotes | Enable [`ENABLE_FOOTNOTES`](https://docs.rs/pulldown-cmark/latest/pulldown_cmark/struct.Options.html#associatedconstant.ENABLE_FOOTNOTES). Keep navigation to notes and back within the same record, even with multiple cards on a page. |
| Record and attachment references | Resolve task, defect and attachment references within existing access rights. Preserve readable text if unavailable. References never create record relationships or download files automatically. |
| [Mermaid diagrams](https://mermaid.js.org/config/usage.html) | Use flowcharts for branches, sequence diagrams for call order and state diagrams for transitions. Readers can switch between the diagram and its source and copy the original text. |

**Diagram acceptance checks**　Agents submit a [Markdown code block](guide.md#mermaid-example). Render from source. States and arrows in diagrams have no effect on board records. Bundle the renderer locally and load it on demand. Keep the existing content security policy and prevent external requests, scripts and click callbacks from diagrams.

Test the same content offline in the desktop app, the full MCP board and a narrow conversation card. Large diagrams should scroll within the card. For invalid syntax, rendering limits or unsupported hosts, explain the issue and show copyable source. Other diagrams and surrounding text must remain readable.

**Offline rendering**　The desktop and app-only `ui_diagram_source` endpoints serve chunks of a bundled asset. The first visible diagram loads Mermaid 11.17.2 and checks its SHA-256 digest before reuse. Reject configuration, links and script directives. Check SVG elements and references before display. Offline Chrome tests cover the full MCP board, narrow cards and a simulated desktop bridge. Desktop CSP blocks inline styles used for temporary layout measurements. The final SVG uses a nonce-bearing stylesheet in a shadow root. Tests check the blocked operations, resulting stylesheet and geometry. The installed WebView and live Codex were not tested here.

#### Phase two · Interactive tables and source comparisons

- [Table controls](../frontend/src/markdown-table.ts) reuse rendered rows and preserve links, formatting and original order. Sort numeric columns by value and other columns with the active locale. Keep empty cells last. Each table owns its filter and sort state.
- [Source comparison](../frontend/src/markdown-diff.tsx) uses the bundled `diff` library to compare original lines locally. Open comparisons on demand. Reuse existing edits and snapshots. Fetch only the requested prompt version. If the edit search exceeds its time or edit budget, display both sources in full. No database or MCP changes are required.

Defer WYSIWYG editors such as [Milkdown](https://github.com/Milkdown/milkdown). The current priorities are reading, checking evidence and making small edits. If frequent manual editing becomes necessary, evaluate whether the editor can round-trip agent-written Markdown without losing formatting.

### What to provide by default

FreeHand uses a short [runtime prompt](https://github.com/microsoft/FreeHand/blob/main/src/freehand/prompt.md) and lets the model inspect tools on demand through its [MCP client](https://github.com/microsoft/FreeHand/blob/main/src/freehand/mcp.py). The idea we can apply is when to provide information. The host client controls command execution, model context and tool discovery. Signoff Board keeps typed MCP tools with explicit permissions. In the development version, the `signoff://board/tools` index and single definitions come from the same registry and respect model visibility. The resources provide guidance only. Execution and confirmation still use the original tools.

[MCP initialization](../src/bin/signoff-mcp.rs) covers authorization and common entry points. [Task handoffs](../src/agents/handoff.rs) retain revision, session and claim checks. Git, environment and rollback guidance lives with the relevant tools. The Markdown component accepts only `RenderedHtml` from the Rust UI layer. Editing, submission and version comparisons use source text.

| When | What the agent needs | What to check |
| --- | --- | --- |
| Starting a task | Goal, task ID, scope and claim prerequisites | Check current requirements, prerequisites and revision. Keep required launch credentials in the existing handoff flow. |
| Resuming work | Recent changes, open questions and evidence references | Read changes when the full prior context is available. Read the full context again if the cursor expires or the prior context is lost. |
| Using a specific capability | Relevant tool parameters, constraints and examples | Provide branch or environment instructions when the task involves delivery. Recording a deployment or rollback grants no permission to perform it. |
| Submitting for review | Current criteria, results, evidence and gaps | Explain results in Markdown. Use structured fields to link criteria and rounds. Recheck changed requirements and leave approval or return to a person. |

### One task across sessions

Suppose task #42 requires the list to retain its filters when a user returns from a detail page. A person specifies the goal, constraints and evidence needed. The agent chooses how to reproduce and test it. If the fix requires changing filter semantics, the agent explains the impact and asks for a decision. The [sample request](guide.md#current-responsibilities) already works as a manual brief.

A new agent could start with a summary that cites the reproduction steps and identifies the author and task revision. Original requirements, comments, evidence and decisions remain available. If the user adds keyboard focus restoration, the old summary should flag the change. A passing filter test proves nothing about focus. A summary cannot replace a claim credential or a human transfer.

### How to evaluate the change

Use identical tasks and client settings on an isolated board. Compare a first claim, a resume with no changes, a requirements change and a resubmission after a return. Count calls per task and measure bytes for startup instructions, tool definitions and business responses separately. Record client-reported token usage when available and mark it unknown otherwise. Tool list size alone cannot establish model context usage.

Compare evidence, final state and human decisions for each round. Missed changes, duplicate writes or skipped approvals fail the check even if the agent makes fewer calls. See the [roadmap](../TODO.md) for the individual checks.

**2026-12-16 · FreeHand 0.1.5**　Run [FreeHand’s Python MCP client](https://github.com/microsoft/FreeHand/blob/31462c92fb9125e97dcdfd32da294c522831ac06/src/freehand/mcp.py) against isolated boards. Put that revision’s `src` on `PYTHONPATH` and run `python3 scripts/check_freehand.py NEW_MCP_PATH OLD_MCP_PATH`. Omit the last path to compare both read modes on the new binary. No model or credentials are needed.

| Mode | Startup instructions | All tool definitions | Workflow calls | Requests | Results | Client result text |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Installed baseline, full | 3,770 | 123,936 | 15 | 2,090 | 39,625 | 18,115 |
| Development, full | 951 | 85,081 | 15 | 2,090 | 39,625 | 18,115 |
| Development, deltas and compact receipts | 951 | 85,081 | 15 | 2,308 | 29,906 | 13,537 |

The workflow covers reads, claims, resumes, reporting, verification, rework and final inspection. Request parameters and results count UTF-8 bytes of compact JSON excluding JSON-RPC envelopes. Client text is shown separately. Startup, discovery, failure probes, cards and board actions are separate checks. FreeHand supplied no model token counts. Workflow traffic fell by 22.8% at the same call count. Before the access review, FreeHand received all 132 development tools in 147,575 bytes. Filtering by client capabilities reduced this to 64 tools and cut definition size by 42.3%.

After a restart, an expired cursor failed and a full resume with the original claim succeeded. Changed requirements appeared, both rounds kept identical evidence across runs and the final state was approved. FreeHand returned readable `show_card` text and advertised neither card rendering nor confirmation forms. A confirmation-dependent proposal failed without changing the task. A separate board fixture returned and approved the work. FreeHand now receives the same tool names through `tools/list` and `signoff://board/tools`.

**Trust boundary for app actions**　Discovery, individual definitions and dispatch share the registry’s visibility rules. The MCP Apps host delivers the connection key in `ui_board_source` result metadata only to the app. The app keeps the key in memory and uses Web Crypto to compute HMAC-SHA256 over the tool name, timestamp, nonce and exact JSON payload. Before dispatching private actions, the server rejects missing or invalid signatures, timestamps more than 60 seconds from server time, replays and cross-connection requests. Review rounds, record versions and workflow rules still apply. This relies on the host isolating app metadata from the model. Clients with direct control of stdio and processes with database access are inside the trust boundary.
