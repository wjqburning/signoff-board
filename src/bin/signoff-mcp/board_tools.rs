use super::{
    BOARD_TITLE, BackupAction, Board, CARD_PAGE_V1, ContentBlock, DashboardPages, Deserialize,
    DuePeriod, HashMap, JsonSchema, Map, MetaObject, Server, TaskFilters, TaskListPage, Week,
    board_icon, board_ui, cards, json, result, ui_only, widget_tool,
};
use rmcp::{handler::server::wrapper::Parameters, model::CallToolResult, tool, tool_router};

#[derive(Deserialize, JsonSchema)]
struct RecordLabel {
    target: String,
}

#[derive(Deserialize, JsonSchema)]
struct DiagramOffset {
    offset: usize,
}

#[derive(Deserialize, JsonSchema)]
struct BackupRequest {
    action: BackupAction,
}

#[derive(Deserialize, JsonSchema)]
struct RevisionQuery {
    /// Conversation cards check for changes without generating recurring tasks.
    #[serde(default)]
    read_only: bool,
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
struct Calendar {
    /// Selected local date in the month to display, as YYYY-MM-DD.
    date: String,
    filters: Option<TaskFilters>,
    pages: Option<u16>,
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
struct MarkdownPreview {
    source: String,
}

#[derive(Deserialize, JsonSchema)]
struct GlobalSearch {
    query: String,
    page: u32,
}

#[tool_router(router = board_tools_router, vis = "pub(super)")]
impl Server {
    #[tool(
        title = "验收卡片",
        description = "Show one interactive card in chat. Use task/review, defect/verify_defect, project, task_batch or watch (watch item ID for the latest Markdown summary and pending question). Supply the corresponding id. Use plan with local YYYY-MM-DD, new_task with optional sentence, or ready, queue, agent_status. Read-only.",
        meta = MetaObject(Map::from_iter([("ui".into(), json!({ "resourceUri": CARD_PAGE_V1.uri }))])),
        icons = vec![board_icon()]
    )]
    async fn show_card(&self, Parameters(input): Parameters<cards::ShowCard>) -> CallToolResult {
        result(input.card.present(&self.store))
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
        let mut response = result(board_ui::source().map(|source| {
            json!({
                "html": source.html, "draft_scope": self.revision.draft_scope(),
            })
        }));
        if response.is_error != Some(true) {
            response.meta = Some(self.ui_session.source_meta());
        }
        response
    }

    #[tool(description = "Resolve a local Markdown reference without loading file content.", meta = ui_only())]
    async fn ui_record_label(&self, Parameters(input): Parameters<RecordLabel>) -> CallToolResult {
        result(board_ui::record_label(&self.store, &input.target))
    }

    #[tool(description = "Load a chunk of the bundled offline diagram renderer.", meta = ui_only())]
    async fn ui_diagram_source(
        &self,
        Parameters(input): Parameters<DiagramOffset>,
    ) -> CallToolResult {
        result(board_ui::diagram_source(input.offset))
    }

    #[tool(description = "Render Markdown for an unsaved board field preview.", meta = ui_only())]
    async fn ui_preview_markdown(
        &self,
        Parameters(input): Parameters<MarkdownPreview>,
    ) -> CallToolResult {
        result(board_ui::preview_markdown(&input.source))
    }

    #[tool(description = "Check whether the board database changed since the last refresh.", meta = ui_only())]
    async fn ui_board_revision(
        &self,
        Parameters(query): Parameters<RevisionQuery>,
    ) -> CallToolResult {
        result(if query.read_only {
            self.revision.read_only()
        } else {
            self.revision.read()
        })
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

    #[tool(description = "Read planned and due markers for the month and unfinished tasks scheduled or due on the selected day.", meta = ui_only())]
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

    #[tool(description = "Read a page of completed tasks in the archive, newest archive first.", meta = ui_only())]
    async fn ui_list_archived(
        &self,
        Parameters(input): Parameters<TaskListPage>,
    ) -> CallToolResult {
        result(
            self.store
                .list_archived(input.before_id, &input.filters.unwrap_or_default()),
        )
    }

    #[tool(description = "Search all tasks, defects and projects by text or number.", meta = ui_only())]
    async fn ui_global_search(
        &self,
        Parameters(input): Parameters<GlobalSearch>,
    ) -> CallToolResult {
        result(self.store.global_search(&input.query, input.page))
    }
}
