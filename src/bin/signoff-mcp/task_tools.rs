use super::{
    BatchRequest, Deleted, DependencyAction, Deserialize, DuePage, JsonSchema, Server, TaskPage,
    TaskVersion, agents, board_ui, cards, codex, json, result, ui_only,
};
use rmcp::{handler::server::wrapper::Parameters, model::CallToolResult, tool, tool_router};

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
struct TaskTransferRequest {
    action: signoff_board::transfer::Action,
}

#[derive(Deserialize, JsonSchema)]
struct TemplatesRequest {
    action: signoff_board::TemplateAction,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct BatchId {
    proposal_id: i64,
}

#[derive(Deserialize, JsonSchema)]
struct PlanRequest {
    action: signoff_board::PlanningAction,
}

#[derive(Deserialize, JsonSchema)]
struct TransferAgentTask {
    transfer: agents::Transfer,
}

#[derive(Deserialize, JsonSchema)]
struct StartAgentTask {
    mode: agents::LaunchMode,
    task_id: i64,
    expected_revision: i64,
    locale: Option<board_ui::BoardLocale>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct BoardDetail {
    task_id: i64,
    before_event_id: Option<i64>,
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
struct SourceUrl {
    url: String,
}

#[derive(Deserialize, JsonSchema)]
struct CodexDraft {
    url: String,
    prompt: String,
}

#[tool_router(router = task_tools_router, vis = "pub(super)")]
impl Server {
    #[tool(description = "Find the task already created by this conversation card.", meta = ui_only())]
    async fn ui_card_task(
        &self,
        Parameters(input): Parameters<cards::CardRequest>,
    ) -> CallToolResult {
        result(
            board_ui::card_task(&self.store, &input.request_id)
                .map(|task_id| json!({"task_id":task_id})),
        )
    }

    #[tool(description = "Export task content or preview and confirm an import from Settings.", meta = ui_only())]
    async fn ui_task_transfer(
        &self,
        Parameters(input): Parameters<TaskTransferRequest>,
    ) -> CallToolResult {
        result(self.store.task_transfer(input.action).await)
    }

    #[tool(description = "Read a task batch for human review.",meta=ui_only())]
    async fn ui_get_task_batch(&self, Parameters(input): Parameters<BatchId>) -> CallToolResult {
        result(
            self.store
                .task_batch(input.proposal_id)
                .map(board_ui::BoardTaskBatch::from),
        )
    }

    #[tool(description = "Manage reusable task templates.",meta=ui_only())]
    async fn ui_task_templates(
        &self,
        Parameters(input): Parameters<TemplatesRequest>,
    ) -> CallToolResult {
        result(self.store.templates(input.action))
    }

    #[tool(description = "Manage projects, Git links, delivery environments and worktree shortcuts, board order, recurrence and human decisions on task batches and subtask proposals.",meta=ui_only())]
    async fn ui_plan(&self, Parameters(input): Parameters<PlanRequest>) -> CallToolResult {
        result(self.store.plan(input.action).map(|()| json!({"ok":true})))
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

    #[tool(description = "Archive a completed task after the user confirms. Preserve all history and verification evidence.", meta = ui_only())]
    async fn ui_archive_task(&self, Parameters(input): Parameters<TaskVersion>) -> CallToolResult {
        result(
            self.store
                .archive_task(input.task_id, input.expected_revision),
        )
    }

    #[tool(description = "Restore an archived task to Done after confirmation in the board. Preserve its history and evidence.", meta = ui_only())]
    async fn ui_unarchive_task(
        &self,
        Parameters(input): Parameters<TaskVersion>,
    ) -> CallToolResult {
        result(
            self.store
                .unarchive_task(input.task_id, input.expected_revision),
        )
    }

    #[tool(description = "Permanently delete an archived task and its events after explicit confirmation in the board. Preserve related tasks and the original defect report.", meta = ui_only())]
    async fn ui_delete_archived_task(
        &self,
        Parameters(input): Parameters<TaskVersion>,
    ) -> CallToolResult {
        result(
            self.store
                .delete_archived_task(input.task_id, input.expected_revision)
                .map(|()| Deleted { deleted: true }),
        )
    }

    #[tool(description = "After explicit confirmation in task details, transfer the current assignment and issue new instructions.", meta = ui_only())]
    async fn ui_transfer_agent_task(
        &self,
        Parameters(input): Parameters<TransferAgentTask>,
    ) -> CallToolResult {
        result(agents::transfer_agent_task(&self.store, input.transfer))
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
            input.task_id,
            input.before_event_id,
            input.activity_pages,
            input.verification_pages,
        ))
    }

    #[tool(description = "Post a human comment from task details.", meta = ui_only())]
    async fn ui_add_task_comment(
        &self,
        Parameters(input): Parameters<signoff_board::CommentDraft>,
    ) -> CallToolResult {
        result(self.store.add_task_comment(input, None))
    }

    #[tool(description = "Read rendered comments in task details.", meta = ui_only())]
    async fn ui_list_task_comments(
        &self,
        Parameters(input): Parameters<TaskPage>,
    ) -> CallToolResult {
        result(
            self.store
                .list_task_comments(input.task_id, input.before_id)
                .map(board_ui::render_comments),
        )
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

    #[tool(description = "Check a saved verification against local Git and reported CI commit IDs.", meta = ui_only())]
    async fn ui_audit_verification(
        &self,
        Parameters(input): Parameters<board_ui::AuditQuery>,
    ) -> CallToolResult {
        result(input.check(self.store.clone()).await)
    }

    #[tool(description = "Create a task from the board form.", meta = ui_only())]
    async fn ui_create_task(
        &self,
        Parameters(input): Parameters<board_ui::CreateTask>,
    ) -> CallToolResult {
        result(input.save(&self.store))
    }

    #[tool(description = "Inspect a Codex chat, GitHub Issue/PR or Codeup MR source URL. For public GitHub items, fetch the title and Markdown description for the new task form.", meta = ui_only())]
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

    #[tool(description = "Archive completed tasks or change task projects or priorities atomically.", meta = ui_only())]
    async fn ui_batch_tasks(&self, Parameters(input): Parameters<BatchRequest>) -> CallToolResult {
        result(self.store.batch_tasks(input.batch))
    }

    #[tool(description = "Change an unfinished task card's priority or deadline with revision checking.", meta = ui_only())]
    async fn ui_edit_task_card(
        &self,
        Parameters(input): Parameters<board_ui::EditCard>,
    ) -> CallToolResult {
        result(input.save(&self.store))
    }

    #[tool(description = "Set or remove an unfinished task's planned date without changing its deadline.", meta = ui_only())]
    async fn ui_set_today_plan(
        &self,
        Parameters(input): Parameters<board_ui::TodayPlan>,
    ) -> CallToolResult {
        result(input.save(&self.store))
    }

    #[tool(description = "Save board task details, priority, and schedule using the current edit revision.", meta = ui_only())]
    async fn ui_edit_task(
        &self,
        Parameters(input): Parameters<board_ui::EditTask>,
    ) -> CallToolResult {
        result(input.save(&self.store))
    }

    #[tool(description = "Apply a user's explicit planning, start, completion, cancellation or reopen action from the board.", meta = ui_only())]
    async fn ui_advance_task(
        &self,
        Parameters(input): Parameters<board_ui::AdvanceTask>,
    ) -> CallToolResult {
        result(input.save(&self.store))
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

    #[tool(description = "Record the user's explicit approval, approval with defect closure, or return on the displayed verification.", meta = ui_only())]
    async fn ui_review_task(
        &self,
        Parameters(input): Parameters<board_ui::Review>,
    ) -> CallToolResult {
        result(input.save(&self.store))
    }

    #[tool(description = "Release the current in-progress claim when the user confirms in the board, with a reason.", meta = ui_only())]
    async fn ui_release_claim(
        &self,
        Parameters(input): Parameters<board_ui::ReleaseClaim>,
    ) -> CallToolResult {
        result(input.save(&self.store))
    }
}
