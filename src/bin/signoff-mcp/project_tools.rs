use super::{
    AttachmentChanges, DefectAction, DefectDraft, DefectId, DefectQuery, DefectVersion, Deleted,
    Deserialize, EditDefect, JsonSchema, ProjectDraft, ProjectPage, Server, TaskId, board_ui,
    result, ui_only,
};
use rmcp::{handler::server::wrapper::Parameters, model::CallToolResult, tool, tool_router};

#[derive(Deserialize, JsonSchema)]
struct ProjectId {
    project_id: i64,
}

#[derive(Deserialize, JsonSchema)]
struct ApplyDefectAction {
    defect_id: i64,
    expected_revision: i64,
    action: DefectAction,
}

#[derive(Deserialize, JsonSchema)]
struct CreateDefect {
    attachments: Option<AttachmentChanges>,
    draft: DefectDraft,
}

#[derive(Deserialize, JsonSchema)]
struct GitLinkId {
    task_id: i64,
    link_id: i64,
}

#[tool_router(router = project_tools_router, vis = "pub(super)")]
impl Server {
    #[tool(description = "Read project totals for a conversation card.", meta = ui_only())]
    async fn ui_project_overview(
        &self,
        Parameters(input): Parameters<ProjectId>,
    ) -> CallToolResult {
        result(self.store.project_overview(input.project_id))
    }

    #[tool(description = "Read a project with independently filtered pages of its tasks and defects.", meta = ui_only())]
    async fn ui_project_snapshot(
        &self,
        Parameters(input): Parameters<ProjectPage>,
    ) -> CallToolResult {
        result(
            self.store
                .project_snapshot(
                    input.project_id,
                    input.before_task,
                    input.before_defect,
                    &input.filters.unwrap_or_default(),
                )
                .map(board_ui::BoardProjectSnapshot::from),
        )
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

    #[tool(description = "Create a managed project from the board.", meta = ui_only())]
    async fn ui_create_project(
        &self,
        Parameters(draft): Parameters<ProjectDraft>,
    ) -> CallToolResult {
        result(self.store.create_project(draft))
    }

    #[tool(description = "Update a managed project from the board.", meta = ui_only())]
    async fn ui_update_project(
        &self,
        Parameters(input): Parameters<board_ui::UpdateProject>,
    ) -> CallToolResult {
        result(
            self.store
                .update_project(input.project_id, &input.expected_updated_at, input.draft),
        )
    }

    #[tool(description = "Compare a linked branch or verification result with local environment refs without fetching or changing delivery records.", meta = ui_only())]
    async fn ui_check_git_delivery(
        &self,
        Parameters(input): Parameters<board_ui::GitDeliveryQuery>,
    ) -> CallToolResult {
        result(input.check(self.store.clone()).await)
    }

    #[tool(description = "Read committed changes and separate worktree status for a linked task branch.", meta = ui_only())]
    async fn ui_git_summary(&self, Parameters(input): Parameters<GitLinkId>) -> CallToolResult {
        result(self.store.git_summary(input.task_id, input.link_id))
    }

    #[tool(description = "Inspect project or task worktrees and their linked tasks without changing Git.", meta = ui_only())]
    async fn ui_worktree_status(
        &self,
        Parameters(input): Parameters<board_ui::WorktreeQuery>,
    ) -> CallToolResult {
        result(input.check(self.store.clone()).await)
    }

    #[tool(description = "List local branch worktrees for the task’s configured repository.", meta = ui_only())]
    async fn ui_git_worktrees(&self, Parameters(input): Parameters<TaskId>) -> CallToolResult {
        result(self.store.git_worktrees(input.task_id))
    }

    #[tool(description = "Delete a managed project from the board. Linked tasks keep their history and become unassigned.", meta = ui_only())]
    async fn ui_delete_project(
        &self,
        Parameters(input): Parameters<board_ui::ProjectVersion>,
    ) -> CallToolResult {
        result(
            self.store
                .delete_project(input.project_id, &input.expected_updated_at)
                .map(|()| Deleted { deleted: true }),
        )
    }
}
