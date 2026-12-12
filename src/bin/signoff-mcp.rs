use signoff_board::agents::{self, codex};
#[path = "signoff-mcp/cards.rs"]
mod cards;
#[path = "signoff-mcp/management.rs"]
mod management;

use base64::{Engine, engine::general_purpose::STANDARD};
use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{
        CallToolResult, ContentBlock, Icon, ListResourcesResult, MetaObject,
        PaginatedRequestParams, ReadResourceRequestParams, ReadResourceResponse,
        ReadResourceResult, Resource, ResourceContents, ServerCapabilities, ServerConfig,
    },
    service::RequestContext,
    tool, tool_handler, tool_router,
    transport::stdio,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, json};
use signoff_board::backups::{BackupAction, Backups};
use signoff_board::{
    AttachmentChanges, BoardScope, CardChanges, DashboardPages, Decision, DefectAction,
    DefectDraft, DefectQuery, DependencyAction, DuePeriod, Error, Project, ProjectDraft,
    ProjectFilters, Status, Store, TaskAction, TaskContext, TaskDraft, TaskFilters, Verification,
    board_ui,
};
use std::collections::HashMap;
use std::sync::Arc;

const BOARD_URI: &str = "ui://signoff-board/board.html";
const CARD_TITLE: &str = "验收卡片";
const CARD_URI: &str = "ui://signoff-board/card.html";
const BOARD_TITLE: &str = "验收看板";
const BOARD_MIME: &str = "text/html;profile=mcp-app";
const BOARD_SHELL: &str = include_str!("../../assets/board-shell.html");

#[derive(Clone)]
struct Server {
    backups: Arc<Backups>,
    store: Store,
    revision: Arc<board_ui::BoardRevision>,
    tool_router: ToolRouter<Self>,
}

#[derive(Deserialize, JsonSchema)]
struct List {
    status: Status,
    before_id: Option<i64>,
    filters: Option<TaskFilters>,
    /// Include blocked tasks in the Ready lane. Defaults to false.
    include_blocked: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
struct PrerequisiteSearch {
    task_id: i64,
    query: String,
}

#[derive(Deserialize, JsonSchema)]
struct UpdateDependency {
    task_id: i64,
    blocker_id: i64,
    action: DependencyAction,
}

#[derive(Deserialize, JsonSchema)]
struct Board {
    status: Option<Status>,
    filters: Option<TaskFilters>,
    lane_pages: Option<HashMap<Status, u16>>,
    scope: Option<BoardScope>,
}

#[derive(Deserialize, JsonSchema)]
struct ArchivePage {
    before_id: Option<i64>,
    filters: Option<TaskFilters>,
}

#[derive(Deserialize, JsonSchema)]
struct BackupRequest {
    action: BackupAction,
}

#[derive(Deserialize, JsonSchema)]
struct Dashboard {
    /// The calendar date in the viewer's local timezone, as YYYY-MM-DD.
    date: String,
    pages: Option<DashboardPages>,
}

#[derive(Deserialize, JsonSchema)]
struct Today {
    /// The calendar date in the viewer's local timezone, as YYYY-MM-DD.
    date: String,
    filters: Option<TaskFilters>,
    pages: Option<HashMap<DuePeriod, u16>>,
}

#[derive(Deserialize, JsonSchema)]
struct Week {
    /// The calendar date in the viewer's local timezone, as YYYY-MM-DD.
    date: String,
    filters: Option<TaskFilters>,
    pages: Option<HashMap<String, u16>>,
}

#[derive(Deserialize, JsonSchema)]
struct Calendar {
    /// Selected local date in the month to display, as YYYY-MM-DD.
    date: String,
    filters: Option<TaskFilters>,
    pages: Option<u16>,
}

#[derive(Deserialize, JsonSchema)]
struct ProjectId {
    project_id: i64,
}

#[derive(Deserialize, JsonSchema)]
struct ProjectPage {
    project_id: i64,
    before_task: Option<i64>,
    before_defect: Option<i64>,
    filters: Option<ProjectFilters>,
}

#[derive(Deserialize, JsonSchema)]
struct ApplyDefectAction {
    defect_id: i64,
    expected_revision: i64,
    action: DefectAction,
}

#[derive(Deserialize, JsonSchema)]
struct DefectId {
    defect_id: i64,
}

#[derive(Deserialize, JsonSchema)]
struct AttachmentPreview {
    attachment_id: i64,
    limit: usize,
}

#[derive(Deserialize, JsonSchema)]
struct AttachmentId {
    attachment_id: i64,
}

#[derive(Deserialize, JsonSchema)]
struct CreateDefect {
    attachments: Option<AttachmentChanges>,
    draft: DefectDraft,
}

#[derive(Deserialize, JsonSchema)]
struct TemplatesRequest {
    action: signoff_board::TemplateAction,
}

#[derive(Deserialize, JsonSchema)]
struct PlanRequest {
    action: signoff_board::PlanningAction,
}

#[derive(Deserialize, JsonSchema)]
struct Reports {
    reports: Vec<ReportDefect>,
}

#[derive(Deserialize, JsonSchema)]
struct ReportDefect {
    /// Identifies the Agent that found the defect.
    agent: String,
    /// Generate a UUID v4 for each new report and reuse it when retrying.
    request_id: String,
    /// Include the observed problem, evidence, and reproduction details if known.
    draft: DefectDraft,
}

#[derive(Deserialize, JsonSchema)]
struct EditDefect {
    attachments: Option<AttachmentChanges>,
    defect_id: i64,
    expected_revision: i64,
    draft: DefectDraft,
}

#[derive(Deserialize, JsonSchema)]
struct DefectVersion {
    defect_id: i64,
    expected_revision: i64,
}

#[derive(Deserialize, JsonSchema)]
struct DuePage {
    date: String,
    period: DuePeriod,
    before_id: Option<i64>,
    filters: Option<TaskFilters>,
}

#[derive(Deserialize, JsonSchema)]
struct ArchiveTask {
    task_id: i64,
}

#[derive(Deserialize, JsonSchema)]
struct ArchivedTaskAction {
    task_id: i64,
    expected_revision: i64,
}

#[derive(Deserialize, JsonSchema)]
struct StartAgentTask {
    mode: agents::LaunchMode,
    task_id: i64,
    expected_revision: i64,
    locale: Option<board_ui::BoardLocale>,
}

#[derive(Deserialize, JsonSchema)]
struct LinkAgentSession {
    task_id: i64,
    launch_id: String,
    /// Actual session link from the current client. Never guess a URL.
    session_url: String,
}

#[derive(Deserialize, JsonSchema)]
struct LinkCodexSession {
    task_id: i64,
    /// Use the launch ID from the Signoff Board draft prompt.
    launch_id: String,
    /// Read the current Codex chat UUID from CODEX_THREAD_ID in the command environment.
    thread_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct Detail {
    task_id: i64,
    before_event_id: Option<i64>,
}

#[derive(Deserialize, JsonSchema)]
struct BoardDetail {
    #[serde(flatten)]
    detail: Detail,
    activity_pages: Option<u16>,
    verification_pages: Option<u16>,
}

#[derive(Deserialize, JsonSchema)]
struct EditHistoryQuery {
    target: signoff_board::EditTarget,
    before_id: Option<i64>,
}

#[derive(Deserialize, JsonSchema)]
struct VerificationHistory {
    task_id: i64,
    before_event_id: i64,
}

#[derive(Deserialize, JsonSchema)]
struct MarkdownPreview {
    source: String,
}

#[derive(Deserialize, JsonSchema)]
struct Claim {
    task_id: i64,
    agent: String,
    /// Generate one UUID v4 for this claim and reuse it only when retrying.
    claim_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct Progress {
    task_id: i64,
    claim_id: String,
    /// Generate a new UUID v4 for each distinct update. Reuse it when retrying.
    request_id: String,
    note: String,
}

#[derive(Deserialize, JsonSchema)]
struct Verify {
    task_id: i64,
    claim_id: String,
    /// Generate a new UUID v4 for each distinct verification. Reuse it when retrying.
    request_id: String,
    verification: Verification,
    /// When get_task reports a requirements_change, recheck the latest requirements and include its id.
    requirements_change_id: Option<i64>,
}

#[derive(Deserialize, JsonSchema)]
struct CreateProject {
    name: String,
    repository: Option<String>,
    default_branch: Option<String>,
    #[serde(default)]
    notes: String,
}

#[derive(Deserialize, JsonSchema)]
struct UpdateProject {
    project_id: i64,
    name: String,
    repository: Option<String>,
    default_branch: Option<String>,
    #[serde(default)]
    notes: String,
}

#[derive(Deserialize, JsonSchema)]
struct DeleteProject {
    project_id: i64,
}

#[derive(Serialize)]
struct ProjectList {
    items: Vec<Project>,
}

#[derive(Serialize)]
struct Deleted {
    deleted: bool,
}

#[derive(Deserialize, JsonSchema)]
struct SourceUrl {
    url: String,
}

#[derive(Deserialize, JsonSchema)]
struct CodexDraft {
    url: String,
    prompt: String,
}

#[derive(Deserialize, JsonSchema)]
struct ImportTask {
    source_url: String,
    /// Generate a UUID v4 for the new task. Reuse it only to retry the identical request.
    request_id: String,
    title: String,
    description: String,
    criteria: Vec<String>,
    project_id: Option<i64>,
    context: Option<TaskContext>,
}

#[derive(Deserialize, JsonSchema)]
struct GlobalSearch {
    query: String,
    page: u32,
}

#[derive(Deserialize, JsonSchema)]
struct BatchRequest {
    batch: signoff_board::BatchTasks,
}

#[derive(Deserialize, JsonSchema)]
struct EditCard {
    task_id: i64,
    expected_revision: i64,
    changes: CardChanges,
}

#[derive(Deserialize, JsonSchema)]
struct TodayPlan {
    task_id: i64,
    expected_revision: i64,
    /// Local calendar date (YYYY-MM-DD).
    date: String,
    planned: bool,
}

#[derive(Deserialize, JsonSchema)]
struct AdvanceTask {
    task_id: i64,
    expected_revision: i64,
    action: TaskAction,
}

#[derive(Deserialize, JsonSchema)]
struct Review {
    task_id: i64,
    verification_id: i64,
    decision: Decision,
    note: String,
}

#[derive(Deserialize, JsonSchema)]
struct ReleaseClaim {
    task_id: i64,
    claim_event_id: i64,
    reason: String,
}

fn widget_tool() -> MetaObject {
    MetaObject(Map::from_iter([
        ("ui".into(), json!({ "resourceUri": BOARD_URI })),
        (
            "openai/ui".into(),
            json!({ "entrypoints": [{"type": "global"}, {"type": "thread"}] }),
        ),
        (
            "com.google.antigravity/ui".into(),
            json!({
                "entrypoints": [
                    { "type": "aux_pane", "title": BOARD_TITLE },
                    { "type": "global", "title": BOARD_TITLE },
                ]
            }),
        ),
    ]))
}

fn board_icon() -> Icon {
    let png = STANDARD.encode(include_bytes!("../../assets/sidebar-icon.png"));
    Icon::new(format!("data:image/png;base64,{png}"))
        .with_mime_type("image/png")
        .with_sizes(vec!["64x64".into()])
}

fn ui_only() -> MetaObject {
    MetaObject(Map::from_iter([
        ("ui".into(), json!({ "visibility": ["app"] })),
        ("openai/visibility".into(), json!("private")),
        ("openai/widgetAccessible".into(), json!(true)),
    ]))
}

fn result<T: Serialize>(value: signoff_board::Result<T>) -> CallToolResult {
    let serialized = value.and_then(|value| serde_json::to_value(value).map_err(Error::from));
    match serialized {
        Ok(value) => CallToolResult::structured(value),
        Err(error) => CallToolResult::error(vec![ContentBlock::text(error.to_string())]),
    }
}

#[tool_router]
impl Server {
    fn new(store: Store) -> signoff_board::Result<Self> {
        Ok(Self {
            backups: Backups::start(store.clone())?,
            revision: Arc::new(board_ui::BoardRevision::new(&store)?),
            store,
            tool_router: Self::tool_router() + Self::management_router(),
        })
    }

    #[tool(
        description = "List configured Signoff Board projects with their repository, default branch, notes, and task counts."
    )]
    async fn list_projects(&self) -> CallToolResult {
        result(
            self.store
                .list_projects()
                .map(|items| ProjectList { items }),
        )
    }

    #[tool(
        description = "List Signoff Board tasks in one lane. Ready lists tasks that can be claimed unless include_blocked is set. Pass next_before_id as before_id to continue."
    )]
    async fn list_tasks(&self, Parameters(input): Parameters<List>) -> CallToolResult {
        result(self.store.list_board_tasks(
            input.status,
            input.before_id,
            &input.filters.unwrap_or_default(),
            input.include_blocked.unwrap_or(false),
        ))
    }

    #[tool(
        description = "Read a task, its subtasks and prerequisites, acceptance criteria, latest Agent verification, changes during the current claim (requirements_change), and paginated event history."
    )]
    async fn get_task(&self, Parameters(input): Parameters<Detail>) -> CallToolResult {
        result(self.store.detail(input.task_id, input.before_event_id))
    }

    #[tool(
        description = "Only when requested by a board handoff prompt, link the current session to that task before claiming. Requires the launch ID from the prompt."
    )]
    async fn link_agent_session(
        &self,
        Parameters(input): Parameters<LinkAgentSession>,
    ) -> CallToolResult {
        result(
            self.store
                .link_agent_session(input.task_id, &input.launch_id, &input.session_url),
        )
    }

    #[tool(
        description = "Only when a Signoff Board launch draft asks you to, link the current Codex chat to that task and return its full description and acceptance criteria. Link before claiming."
    )]
    async fn link_codex_session(
        &self,
        Parameters(input): Parameters<LinkCodexSession>,
    ) -> CallToolResult {
        result(
            self.store
                .link_codex_session(input.task_id, &input.launch_id, &input.thread_id),
        )
    }

    #[tool(
        description = "Claim one Ready task atomically. Keep your claim_id for progress and verification. Use a fresh claim ID after a return or release."
    )]
    async fn claim_task(&self, Parameters(input): Parameters<Claim>) -> CallToolResult {
        result(
            self.store
                .claim(input.task_id, &input.agent, &input.claim_id),
        )
    }

    #[tool(
        description = "Append a progress note to a task you own. Describe actual work or a blocker."
    )]
    async fn update_progress(&self, Parameters(input): Parameters<Progress>) -> CallToolResult {
        result(self.store.progress(
            input.task_id,
            &input.claim_id,
            &input.request_id,
            &input.note,
        ))
    }

    #[tool(
        description = "Record Agent verification against every acceptance criterion. Failed checks keep the task In Progress. All checks passing sends the task to Human Review. Report only observed results and evidence. Include changed file paths in files, commit hashes or subjects in commits, and test commands with actual outcomes in tests. Refresh get_task first and provide requirements_change_id if requirements changed."
    )]
    async fn record_verification(&self, Parameters(input): Parameters<Verify>) -> CallToolResult {
        result(self.store.verify_current(
            input.task_id,
            &input.claim_id,
            &input.request_id,
            input.verification,
            input.requirements_change_id,
        ))
    }

    #[tool(
        title = "验收卡片",
        description = "Show one interactive Signoff card inline in chat. Use card.kind task or review with a task id, defect or project with its id, ready for claimable tasks, or plan with local YYYY-MM-DD date. Read-only. Review shows the latest verification, never approves it.",
        meta = MetaObject(Map::from_iter([("ui".into(), json!({ "resourceUri": CARD_URI }))])),
        icons = vec![board_icon()]
    )]
    async fn show_card(&self, Parameters(input): Parameters<cards::ShowCard>) -> CallToolResult {
        result(input.card.present(&self.store))
    }

    #[tool(description = "Read project totals for a conversation card.", meta = ui_only())]
    async fn ui_project_overview(
        &self,
        Parameters(input): Parameters<ProjectId>,
    ) -> CallToolResult {
        result(self.store.project_overview(input.project_id))
    }

    #[tool(description = "Load project and tag choices for inline editors.", meta = ui_only())]
    async fn ui_editor_options(&self) -> CallToolResult {
        result(self.store.editor_options())
    }

    #[tool(
        title = "验收看板",
        description = "Open the interactive Signoff Board.",
        meta = widget_tool(),
        icons = vec![board_icon()]
    )]
    async fn open_board(&self) -> CallToolResult {
        CallToolResult::success(vec![ContentBlock::text(BOARD_TITLE)])
    }

    #[tool(description = "Read the board UI source for initial load or refresh.", meta = ui_only())]
    async fn ui_board_source(&self) -> CallToolResult {
        result(board_ui::source().map(|source| {
            json!({
                "html": source.html, "draft_scope": self.revision.draft_scope(),
            })
        }))
    }

    #[tool(description = "Render Markdown for an unsaved board field preview.", meta = ui_only())]
    async fn ui_preview_markdown(
        &self,
        Parameters(input): Parameters<MarkdownPreview>,
    ) -> CallToolResult {
        result(board_ui::preview_markdown(&input.source))
    }

    #[tool(description = "Check whether the board database changed since the last refresh.", meta = ui_only())]
    async fn ui_board_revision(&self) -> CallToolResult {
        result(self.revision.read())
    }

    #[tool(description = "Read the requested pages of the board or archive as one snapshot.", meta = ui_only())]
    async fn ui_board_snapshot(&self, Parameters(input): Parameters<Board>) -> CallToolResult {
        result(board_ui::snapshot(
            &self.store,
            input.status,
            input.filters,
            input.lane_pages,
            input.scope,
        ))
    }

    #[tool(description = "Read a project with independently filtered pages of its tasks and defects.", meta = ui_only())]
    async fn ui_project_snapshot(
        &self,
        Parameters(input): Parameters<ProjectPage>,
    ) -> CallToolResult {
        result(self.store.project_snapshot(
            input.project_id,
            input.before_task,
            input.before_defect,
            &input.filters.unwrap_or_default(),
        ))
    }

    #[tool(description = "Manage local backups and restore an explicitly confirmed preview from Settings.", meta = ui_only())]
    async fn ui_backup(&self, Parameters(input): Parameters<BackupRequest>) -> CallToolResult {
        result(self.backups.clone().execute(input.action).await)
    }

    #[tool(description = "Read the personal dashboard with global counts and independently paged work lists.", meta = ui_only())]
    async fn ui_dashboard_snapshot(
        &self,
        Parameters(input): Parameters<Dashboard>,
    ) -> CallToolResult {
        result(
            self.store
                .dashboard_snapshot(&input.date, &input.pages.unwrap_or_default()),
        )
    }

    #[tool(description = "Read planned, overdue and due-today tasks for a local calendar date.", meta = ui_only())]
    async fn ui_today_snapshot(&self, Parameters(input): Parameters<Today>) -> CallToolResult {
        result(self.store.today_snapshot(
            &input.date,
            &input.filters.unwrap_or_default(),
            &input.pages.unwrap_or_default(),
        ))
    }

    #[tool(description = "Read unfinished tasks grouped by due date in the Monday–Sunday week containing the supplied local date.", meta = ui_only())]
    async fn ui_week_snapshot(&self, Parameters(input): Parameters<Week>) -> CallToolResult {
        result(self.store.week_snapshot(
            &input.date,
            &input.filters.unwrap_or_default(),
            &input.pages.unwrap_or_default(),
        ))
    }

    #[tool(description = "Read unfinished task counts for the selected month and tasks due on the selected date.", meta = ui_only())]
    async fn ui_calendar_snapshot(
        &self,
        Parameters(input): Parameters<Calendar>,
    ) -> CallToolResult {
        result(self.store.calendar_snapshot(
            &input.date,
            &input.filters.unwrap_or_default(),
            input.pages.unwrap_or(1),
        ))
    }

    #[tool(description = "Search defects by status, severity, title or ID.", meta = ui_only())]
    async fn ui_list_defects(&self, Parameters(input): Parameters<DefectQuery>) -> CallToolResult {
        result(self.store.list_defects(input))
    }

    #[tool(description = "Apply a human triage or verification decision to a defect.", meta = ui_only())]
    async fn ui_defect_action(
        &self,
        Parameters(input): Parameters<ApplyDefectAction>,
    ) -> CallToolResult {
        result(
            self.store
                .act_on_defect(input.defect_id, input.expected_revision, input.action)
                .map(board_ui::BoardDefect::from),
        )
    }

    #[tool(description = "Preview a selected attachment in the board.", meta = ui_only())]
    async fn ui_read_attachment(
        &self,
        Parameters(input): Parameters<AttachmentPreview>,
    ) -> CallToolResult {
        result(self.store.read_attachment(input.attachment_id, input.limit))
    }

    #[tool(description = "Save a copy of a selected attachment in Downloads.", meta = ui_only())]
    async fn ui_export_attachment(
        &self,
        Parameters(input): Parameters<AttachmentId>,
    ) -> CallToolResult {
        result(self.store.export_attachment(input.attachment_id))
    }

    #[tool(description = "Read a defect and its linked task, if it has been converted.", meta = ui_only())]
    async fn ui_get_defect(&self, Parameters(input): Parameters<DefectId>) -> CallToolResult {
        result(
            self.store
                .get_defect(input.defect_id)
                .map(board_ui::BoardDefect::from),
        )
    }

    #[tool(description = "Record a new defect from the board form.", meta = ui_only())]
    async fn ui_create_defect(
        &self,
        Parameters(input): Parameters<CreateDefect>,
    ) -> CallToolResult {
        result(
            self.store
                .create_defect(input.draft, input.attachments.unwrap_or_default())
                .map(board_ui::BoardDefect::from),
        )
    }

    #[tool(
        description = "Report an observed defect to Signoff Board for human review. Include evidence, reproduction details and severity (critical, major, normal or minor) if known. Check possible_duplicates for existing candidates. The human can convert the report into a task from the board."
    )]
    async fn report_defect(&self, Parameters(input): Parameters<ReportDefect>) -> CallToolResult {
        result(
            self.store
                .report_defect(input.draft, &input.agent, &input.request_id),
        )
    }

    #[tool(
        description = "Report 1–50 independent observations. Supply an agent, unique UUID v4 request_id and draft per item. Check each result for errors or possible_duplicates. Only humans decide how to resolve or convert reports."
    )]
    async fn report_defects(&self, Parameters(input): Parameters<Reports>) -> CallToolResult {
        if !(1..=50).contains(&input.reports.len()) {
            return result::<()>(Err(Error::Invalid("Report 1–50 defects per batch.".into())));
        }
        let mut reports = Vec::with_capacity(input.reports.len());
        for item in input.reports {
            // Per-report transactions keep successes and allow retry by the original UUID.
            let reply = match self
                .store
                .report_defect(item.draft, &item.agent, &item.request_id)
            {
                Ok(d) => json!({
                    "request_id": item.request_id,
                    "id": d.summary.id,
                    "status": d.summary.status,
                    "possible_duplicates": d.possible_duplicates,
                }),
                Err(err) => json!({"request_id": item.request_id, "error": err.to_string()}),
            };
            reports.push(reply);
        }
        result(Ok(json!({"reports":reports})))
    }

    #[tool(
        description = "Suggest 1–30 subtasks for an unfinished parent. Use a fresh UUID v4 request_id. depends_on lists earlier 1-based child positions. No tasks are created until human approval."
    )]
    async fn propose_subtasks(
        &self,
        Parameters(input): Parameters<signoff_board::ProposalInput>,
    ) -> CallToolResult {
        result(
            self.store
                .propose_subtasks(input)
                .map(|id| json!({"proposal_id":id})),
        )
    }

    #[tool(description = "Manage reusable task templates.",meta=ui_only())]
    async fn ui_task_templates(
        &self,
        Parameters(input): Parameters<TemplatesRequest>,
    ) -> CallToolResult {
        result(self.store.templates(input.action))
    }

    #[tool(description = "Manage projects, board order, recurrence and human decisions on subtask proposals.",meta=ui_only())]
    async fn ui_plan(&self, Parameters(input): Parameters<PlanRequest>) -> CallToolResult {
        result(self.store.plan(input.action).map(|()| json!({"ok":true})))
    }

    #[tool(description = "Save edits without changing the defect status or linked task.", meta = ui_only())]
    async fn ui_edit_defect(&self, Parameters(input): Parameters<EditDefect>) -> CallToolResult {
        result(
            self.store
                .edit_defect(
                    input.defect_id,
                    input.expected_revision,
                    input.draft,
                    input.attachments.unwrap_or_default(),
                )
                .map(board_ui::BoardDefect::from),
        )
    }

    #[tool(description = "Convert the selected defect into one planned task and preserve the link.", meta = ui_only())]
    async fn ui_convert_defect(
        &self,
        Parameters(input): Parameters<DefectVersion>,
    ) -> CallToolResult {
        result(
            self.store
                .convert_defect(input.defect_id, input.expected_revision),
        )
    }

    #[tool(description = "Read the next page of planned, overdue or due-today tasks for the supplied date.", meta = ui_only())]
    async fn ui_list_due_tasks(&self, Parameters(input): Parameters<DuePage>) -> CallToolResult {
        result(self.store.list_due_tasks(
            &input.date,
            input.period,
            input.before_id,
            &input.filters.unwrap_or_default(),
        ))
    }

    #[tool(description = "Read a page of completed tasks in the archive, newest archive first.", meta = ui_only())]
    async fn ui_list_archived(&self, Parameters(input): Parameters<ArchivePage>) -> CallToolResult {
        result(
            self.store
                .list_archived(input.before_id, &input.filters.unwrap_or_default()),
        )
    }

    #[tool(description = "Archive a completed task after the user confirms. Preserve all history and verification evidence.", meta = ui_only())]
    async fn ui_archive_task(&self, Parameters(input): Parameters<ArchiveTask>) -> CallToolResult {
        result(self.store.archive_task(input.task_id))
    }

    #[tool(description = "Restore an archived task to Done after confirmation in the board. Preserve its history and evidence.", meta = ui_only())]
    async fn ui_unarchive_task(
        &self,
        Parameters(input): Parameters<ArchivedTaskAction>,
    ) -> CallToolResult {
        result(
            self.store
                .unarchive_task(input.task_id, input.expected_revision),
        )
    }

    #[tool(description = "Permanently delete an archived task and its events after explicit confirmation in the board. Preserve related tasks and the original defect report.", meta = ui_only())]
    async fn ui_delete_archived_task(
        &self,
        Parameters(input): Parameters<ArchivedTaskAction>,
    ) -> CallToolResult {
        result(
            self.store
                .delete_archived_task(input.task_id, input.expected_revision)
                .map(|()| Deleted { deleted: true }),
        )
    }

    #[tool(description = "Prepare the selected Ready task for the chosen agent after a user click.", meta = ui_only())]
    async fn ui_start_agent_task(
        &self,
        Parameters(input): Parameters<StartAgentTask>,
    ) -> CallToolResult {
        result(agents::start_agent_task(
            &self.store,
            input.task_id,
            input.expected_revision,
            input.locale.unwrap_or_default(),
            input.mode,
        ))
    }

    #[tool(description = "Read a task with rendered Markdown for the board UI.", meta = ui_only())]
    async fn ui_get_task(&self, Parameters(input): Parameters<BoardDetail>) -> CallToolResult {
        result(board_ui::task_detail(
            &self.store,
            input.detail.task_id,
            input.detail.before_event_id,
            input.activity_pages,
            input.verification_pages,
        ))
    }

    #[tool(description = "Read edits to a task or defect, newest first.", meta = ui_only())]
    async fn ui_edit_history(
        &self,
        Parameters(input): Parameters<EditHistoryQuery>,
    ) -> CallToolResult {
        result(self.store.edit_history(input.target, input.before_id))
    }

    #[tool(description = "Read earlier Agent verification rounds for a board task, before the specified event ID.", meta = ui_only())]
    async fn ui_verification_history(
        &self,
        Parameters(input): Parameters<VerificationHistory>,
    ) -> CallToolResult {
        result(board_ui::verification_history(
            &self.store,
            input.task_id,
            input.before_event_id,
        ))
    }

    #[tool(description = "Create a managed project from the board.", meta = ui_only())]
    async fn ui_create_project(
        &self,
        Parameters(input): Parameters<CreateProject>,
    ) -> CallToolResult {
        result(self.store.create_project(ProjectDraft {
            name: input.name,
            repository: input.repository,
            default_branch: input.default_branch,
            notes: input.notes,
        }))
    }

    #[tool(description = "Update a managed project from the board.", meta = ui_only())]
    async fn ui_update_project(
        &self,
        Parameters(input): Parameters<UpdateProject>,
    ) -> CallToolResult {
        result(self.store.update_project(
            input.project_id,
            ProjectDraft {
                name: input.name,
                repository: input.repository,
                default_branch: input.default_branch,
                notes: input.notes,
            },
        ))
    }

    #[tool(description = "Delete a managed project from the board. Linked tasks keep their history and become unassigned.", meta = ui_only())]
    async fn ui_delete_project(
        &self,
        Parameters(input): Parameters<DeleteProject>,
    ) -> CallToolResult {
        result(
            self.store
                .delete_project(input.project_id)
                .map(|()| Deleted { deleted: true }),
        )
    }

    #[tool(description = "Create a task from the board form.", meta = ui_only())]
    async fn ui_create_task(
        &self,
        Parameters(input): Parameters<board_ui::CreateTask>,
    ) -> CallToolResult {
        result(input.save(&self.store))
    }

    #[tool(description = "Inspect a Codex chat or GitHub Issue/PR source URL. For public GitHub items, fetch the title and Markdown description for the new task form.", meta = ui_only())]
    async fn ui_preview_task_source(
        &self,
        Parameters(input): Parameters<SourceUrl>,
    ) -> CallToolResult {
        result(board_ui::preview_task_source(&input.url).await)
    }

    #[tool(description = "Open a Codex chat from a link clicked in the board.", meta = ui_only())]
    async fn ui_open_codex_chat(&self, Parameters(input): Parameters<SourceUrl>) -> CallToolResult {
        result(codex::open_codex_chat(&input.url, None))
    }

    #[tool(description = "Open the linked Codex chat with an unsent retry draft when the user clicks Continue fixing.", meta = ui_only())]
    async fn ui_open_codex_draft(
        &self,
        Parameters(input): Parameters<CodexDraft>,
    ) -> CallToolResult {
        result(codex::open_codex_chat(&input.url, Some(&input.prompt)))
    }

    #[tool(
        description = "When the user asks to create a task from a Codex chat, GitHub Issue or pull request, create a Ready card with its source URL, a title, Markdown description and actionable acceptance criteria. Use the original source link and reuse the request ID only for an identical retry."
    )]
    async fn create_task_from_source(
        &self,
        Parameters(input): Parameters<ImportTask>,
    ) -> CallToolResult {
        result(self.store.create_from_source(
            TaskDraft {
                title: input.title,
                description: input.description,
                criteria: input.criteria,
            },
            input.project_id,
            input.context.unwrap_or_default(),
            &input.source_url,
            &input.request_id,
        ))
    }

    #[tool(description = "Search all tasks, defects and projects by text or number.", meta = ui_only())]
    async fn ui_global_search(
        &self,
        Parameters(input): Parameters<GlobalSearch>,
    ) -> CallToolResult {
        result(self.store.global_search(&input.query, input.page))
    }

    #[tool(description = "Archive completed tasks or change task projects or priorities atomically.", meta = ui_only())]
    async fn ui_batch_tasks(&self, Parameters(input): Parameters<BatchRequest>) -> CallToolResult {
        result(self.store.batch_tasks(input.batch))
    }

    #[tool(description = "Change an unfinished task card's priority or deadline with revision checking.", meta = ui_only())]
    async fn ui_edit_task_card(&self, Parameters(input): Parameters<EditCard>) -> CallToolResult {
        result(
            self.store
                .edit_task_card(input.task_id, input.expected_revision, input.changes),
        )
    }

    #[tool(description = "Add an unfinished task to today's plan or remove it without changing its deadline.", meta = ui_only())]
    async fn ui_set_today_plan(&self, Parameters(input): Parameters<TodayPlan>) -> CallToolResult {
        result(self.store.set_today_plan(
            input.task_id,
            input.expected_revision,
            &input.date,
            input.planned,
        ))
    }

    #[tool(description = "Save board task details, priority, and schedule using the current edit revision.", meta = ui_only())]
    async fn ui_edit_task(
        &self,
        Parameters(input): Parameters<board_ui::EditTask>,
    ) -> CallToolResult {
        result(input.save(&self.store))
    }

    #[tool(description = "Apply a user's explicit planning action, personal start, or personal completion from the board.", meta = ui_only())]
    async fn ui_advance_task(&self, Parameters(input): Parameters<AdvanceTask>) -> CallToolResult {
        result(
            self.store
                .advance_task(input.task_id, input.expected_revision, input.action),
        )
    }

    #[tool(description = "Find possible prerequisite tasks by title or task number.", meta = ui_only())]
    async fn ui_search_prerequisites(
        &self,
        Parameters(input): Parameters<PrerequisiteSearch>,
    ) -> CallToolResult {
        result(
            self.store
                .search_prerequisites(input.task_id, &input.query)
                .map(|items| board_ui::PrerequisiteChoices { items }),
        )
    }

    #[tool(description = "Add or remove a prerequisite identified by the user for an unstarted task.", meta = ui_only())]
    async fn ui_update_dependency(
        &self,
        Parameters(input): Parameters<UpdateDependency>,
    ) -> CallToolResult {
        result(
            self.store
                .update_dependency(input.task_id, input.blocker_id, input.action),
        )
    }

    #[tool(description = "Record the user's explicit Approve or Return action on the displayed verification.", meta = ui_only())]
    async fn ui_review_task(&self, Parameters(input): Parameters<Review>) -> CallToolResult {
        result(self.store.review(
            input.task_id,
            input.verification_id,
            input.decision,
            &input.note,
        ))
    }

    #[tool(description = "Release the current in-progress claim when the user confirms in the board, with a reason.", meta = ui_only())]
    async fn ui_release_claim(
        &self,
        Parameters(input): Parameters<ReleaseClaim>,
    ) -> CallToolResult {
        result(
            self.store
                .release_claim(input.task_id, input.claim_event_id, &input.reason),
        )
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().enable_resources().build())
            .with_instructions(
                "Use list_projects to discover configured projects (with repository, default branch, and notes). Find work with list_tasks(status=ready). Read the criteria, project context, return feedback, and release reason with get_task, then claim the task with claim_task. Generate a random UUID v4 for each new claim and request. Log progress while working. Refresh get_task before verification. If requirements_change is present, recheck the latest requirements and include its id as requirements_change_id. Verify every acceptance criterion and report actual evidence with record_verification. Include observed files, commits and tests in verification. Use report_defect or report_defects for human review and flag possible_duplicates. Use propose_subtasks for plans requiring human approval. Manage the board only at the user’s request. Use global_search, get_project, list_due_tasks and get_week to find work. Create ordinary tasks with create_task. Read the latest revision before editing. Never change requirements to make verification pass. Permanent deletion, defect conversion and closure require human confirmation via the client or board. Only the board can release a claim or sign off on a task. Use show_card for user-facing results after creating or editing a task, reporting a defect, or recording verification (review). Use it for requested project, ready or plan views. Skip cards for background reads and batch items.",
            )
    }

    async fn list_resources(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let resource = Resource::new(BOARD_URI, "signoff-board")
            .with_title(BOARD_TITLE)
            .with_mime_type(BOARD_MIME);
        let card = Resource::new(CARD_URI, "signoff-card")
            .with_title(CARD_TITLE)
            .with_mime_type(BOARD_MIME);
        Ok(ListResourcesResult::with_all_items(vec![resource, card]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        if request.uri != BOARD_URI && request.uri != CARD_URI {
            return Err(ErrorData::resource_not_found("Unknown resource.", None));
        }
        // Tauri fills its placeholder at page load. The MCP host supplies its own CSP.
        let shell = BOARD_SHELL.replace(" nonce=\"__TAURI_SCRIPT_NONCE__\"", "");
        let shell = if request.uri == CARD_URI {
            shell.replacen("<html ", "<html data-inline ", 1)
        } else {
            shell
        };
        Ok(ReadResourceResponse::Complete(ReadResourceResult::new(
            vec![ResourceContents::text(shell, request.uri).with_mime_type(BOARD_MIME)],
        )))
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let service = Server::new(Store::local()?)?.serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn batch_reports_retry_independently_and_never_create_tasks() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("reports.sqlite3")).unwrap();
        let server = Server::new(store.clone()).unwrap();
        let entry = |title: &str| {
            json!({
                "agent": "Codex", "request_id": uuid::Uuid::new_v4().to_string(),
                "draft": {"title":title, "description":"repro"}
            })
        };
        let request = json!({"reports":[entry("Crash"),entry(" "),entry("Crash on save")]});
        let mut prior = None;
        for _ in 0..2 {
            let response = server
                .report_defects(Parameters(serde_json::from_value(request.clone()).unwrap()))
                .await;
            let value = response.structured_content.unwrap();
            let reports = &value["reports"];
            assert_eq!(reports[0]["status"], "needs_review");
            assert!(reports[1]["error"].is_string());
            assert_eq!(reports[2]["possible_duplicates"][0]["id"], reports[0]["id"]);
            let ids = [reports[0]["id"].clone(), reports[2]["id"].clone()];
            if let Some(previous) = prior {
                assert_eq!(ids, previous);
            }
            prior = Some(ids);
        }
        assert!(store.list(Status::Planned, None).unwrap().items.is_empty());
    }
}
