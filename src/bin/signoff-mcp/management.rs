use super::{
    ArchivePage, ArchivedTaskAction, BatchRequest, DefectId, Deleted, DuePage, ProjectPage, Server,
    result,
};
use rmcp::{
    RoleServer, handler::server::wrapper::Parameters, model::CallToolResult,
    service::RequestContext, tool, tool_router,
};
use schemars::JsonSchema;
use serde::Deserialize;
use signoff_board::{
    AttachmentChanges, DefectAction, DefectPatch, DefectQuery, DefectStatus, EditTarget, Editor,
    Error, InitialStatus, ProjectDraft, ProjectPatch, Result, TaskContext, TaskDraft, TaskFilters,
    TaskPatch, TaskPlacement, Upload,
};
use std::time::Duration;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreateTask {
    /// Fresh UUID v4. Reuse only for the identical retry.
    request_id: String,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    criteria: Vec<String>,
    project_id: Option<i64>,
    context: Option<TaskContext>,
    /// Omit to create a normal-priority planned task. Ready requires criteria.
    placement: Option<TaskPlacement>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EditTask {
    task_id: i64,
    expected_revision: i64,
    changes: TaskPatch,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EditDefect {
    defect_id: i64,
    expected_revision: i64,
    changes: DefectPatch,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddAttachments {
    target: EditTarget,
    expected_revision: i64,
    /// Provide a filename and standard base64 data for each file, never a local path.
    files: Vec<Upload>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EditProject {
    project_id: i64,
    expected_updated_at: String,
    changes: ProjectPatch,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DeleteProject {
    project_id: i64,
    expected_updated_at: String,
}

#[derive(Deserialize, JsonSchema)]
struct Search {
    query: String,
    /// First page is 1.
    page: Option<u32>,
}

#[derive(Deserialize, JsonSchema)]
struct Week {
    /// Local date YYYY-MM-DD within the desired week.
    date: String,
    filters: Option<TaskFilters>,
}

#[derive(Deserialize, JsonSchema)]
struct Confirmation {
    /// Confirm this action on the indicated record.
    confirm: bool,
}
rmcp::elicit_safe!(Confirmation);

// Only a client response can confirm. Never accept a model-supplied confirmation flag.
// Keep the database unlocked during the prompt and check the version again on write.
async fn confirm(context: &RequestContext<RoleServer>, message: String) -> Result<()> {
    let reply = context.peer
        .elicit_with_timeout::<Confirmation>(message, Some(Duration::from_secs(120)))
        .await
        .map_err(|e| Error::Invalid(format!(
            "Human confirmation failed ({e}). No change made. Use the board to confirm manually."
        )))?;
    if !matches!(reply, Some(Confirmation { confirm: true })) {
        return Err(Error::Conflict("Not confirmed. No change made."));
    }
    Ok(())
}

#[tool_router(router = management_router, vis = "pub(super)")]
impl Server {
    #[tool(
        description = "Search tasks (including archived), defects and projects by text or #id. Start at page 1 and follow has_more."
    )]
    async fn global_search(&self, Parameters(q): Parameters<Search>) -> CallToolResult {
        result(self.store.global_search(&q.query, q.page.unwrap_or(1)))
    }

    #[tool(
        description = "Read a project and its separately filtered and paged tasks and defects. Use project.updated_at for project changes."
    )]
    async fn get_project(&self, Parameters(q): Parameters<ProjectPage>) -> CallToolResult {
        result(self.store.project_snapshot(
            q.project_id,
            q.before_task,
            q.before_defect,
            &q.filters.unwrap_or_default(),
        ))
    }

    #[tool(
        description = "Create a project with a unique name and optional repository path or URL, default branch and notes."
    )]
    async fn create_project(&self, Parameters(draft): Parameters<ProjectDraft>) -> CallToolResult {
        result(self.store.create_project(draft))
    }

    #[tool(
        description = "Patch selected project fields using updated_at from get_project. Null clears the repository or default branch."
    )]
    async fn update_project(&self, Parameters(q): Parameters<EditProject>) -> CallToolResult {
        if q.changes == ProjectPatch::default() {
            return result::<()>(Err(Error::Conflict("Specify project changes.")));
        }
        result(
            self.store
                .patch_project(q.project_id, Some(&q.expected_updated_at), q.changes),
        )
    }

    #[tool(
        description = "Create an ordinary planned or ready task without a source link. Supply placement for priority, dates, tags or parent. Use a fresh UUID v4 per new task."
    )]
    async fn create_task(&self, Parameters(q): Parameters<CreateTask>) -> CallToolResult {
        let placement = q.placement.unwrap_or(TaskPlacement {
            status: InitialStatus::Planned,
            ..Default::default()
        });
        result(self.store.create_agent_task(
            TaskDraft {
                title: q.title,
                description: q.description,
                criteria: q.criteria,
            },
            q.project_id,
            q.context.unwrap_or_default(),
            placement,
            &q.request_id,
        ))
    }

    #[tool(
        description = "Apply only requested changes to an unarchived task using edit_revision. In schedule, planned_date and due_date are independent YYYY-MM-DD values. Null clears a date, project or link. Tags and criteria replace their lists. Changing criteria in review returns work to Ready."
    )]
    async fn edit_task(&self, Parameters(q): Parameters<EditTask>) -> CallToolResult {
        let mut changes = q.changes;
        changes.schedule = changes.schedule.filter(|s| *s != Default::default());
        if changes == TaskPatch::default() {
            return result::<()>(Err(Error::Conflict("Specify task changes.")));
        }
        result(self.store.patch_task(
            q.task_id,
            q.expected_revision,
            changes,
            AttachmentChanges::default(),
            Editor::Agent,
        ))
    }

    #[tool(
        description = "Archive one or more completed tasks, change priority or change project atomically. Include task_id and expected_revision per task. Use only on explicit request."
    )]
    async fn batch_tasks(&self, Parameters(q): Parameters<BatchRequest>) -> CallToolResult {
        result(self.store.batch_edit(q.batch, Editor::Agent))
    }

    #[tool(description = "List archived tasks. Use next_before_id to continue.")]
    async fn list_archived_tasks(&self, Parameters(q): Parameters<ArchivePage>) -> CallToolResult {
        result(
            self.store
                .list_archived(q.before_id, &q.filters.unwrap_or_default()),
        )
    }

    #[tool(description = "Restore an archived task to Done using its latest edit_revision.")]
    async fn unarchive_task(
        &self,
        Parameters(q): Parameters<ArchivedTaskAction>,
    ) -> CallToolResult {
        result(self.store.unarchive_task(q.task_id, q.expected_revision))
    }

    #[tool(
        description = "List unfinished tasks planned for, due on or overdue as of a local date. Use planned_today, due_today or overdue. Continue with next_before_id."
    )]
    async fn list_due_tasks(&self, Parameters(q): Parameters<DuePage>) -> CallToolResult {
        result(self.revision.read().and_then(|_| {
            self.store.list_due_tasks(
                &q.date,
                q.period,
                q.before_id,
                &q.filters.unwrap_or_default(),
            )
        }))
    }

    #[tool(
        description = "List unfinished tasks by due date in the Monday–Sunday week containing date. Continue each day via list_due_tasks with due_today and next_before_id."
    )]
    async fn get_week(&self, Parameters(q): Parameters<Week>) -> CallToolResult {
        result(
            self.revision
                .read()
                .and_then(|_| {
                    self.store
                        .week_tasks(&q.date, &q.filters.unwrap_or_default())
                })
                .map(|lanes| serde_json::json!({"lanes":lanes})),
        )
    }

    #[tool(
        description = "List defects filtered by status, severity, title or #id. Follow next_before_id for more."
    )]
    async fn list_defects(&self, Parameters(q): Parameters<DefectQuery>) -> CallToolResult {
        result(self.store.list_defects(q))
    }

    #[tool(
        description = "Read a defect, its edit_revision, attachment metadata, possible duplicates and linked task ID."
    )]
    async fn get_defect(&self, Parameters(q): Parameters<DefectId>) -> CallToolResult {
        result(self.store.get_defect(q.defect_id))
    }

    #[tool(
        description = "Patch defect title, description, project or severity without changing its status or linked task. Null clears the project or severity."
    )]
    async fn edit_defect(&self, Parameters(q): Parameters<EditDefect>) -> CallToolResult {
        if q.changes == DefectPatch::default() {
            return result::<()>(Err(Error::Conflict("Specify defect changes.")));
        }
        result(self.store.patch_defect(
            q.defect_id,
            q.expected_revision,
            q.changes,
            AttachmentChanges::default(),
            Editor::Agent,
        ))
    }

    #[tool(
        description = "Append screenshots, logs or files to one task or defect using its edit_revision. Provide base64 bytes, up to 12 files, 10 MiB each, 20 MiB total per record. No filesystem access or removal."
    )]
    async fn add_attachments(&self, Parameters(q): Parameters<AddAttachments>) -> CallToolResult {
        if q.files.is_empty() {
            return result::<()>(Err(Error::Conflict("Provide at least one attachment.")));
        }
        let files = AttachmentChanges {
            add: q.files,
            remove: vec![],
        };
        match q.target {
            EditTarget::Task(id) => result(self.store.patch_task(
                id,
                q.expected_revision,
                TaskPatch::default(),
                files,
                Editor::Agent,
            )),
            EditTarget::Defect(id) => result(self.store.patch_defect(
                id,
                q.expected_revision,
                DefectPatch::default(),
                files,
                Editor::Agent,
            )),
        }
    }

    #[tool(
        description = "Ask a human to permanently delete an archived task and its history. Requires client form confirmation. Never use to archive a task."
    )]
    async fn delete_archived_task(
        &self,
        Parameters(q): Parameters<ArchivedTaskAction>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let outcome = async {
            let title = self.store.archived_task_title(q.task_id, q.expected_revision)?;
            let message = format!(
                "Permanently delete archived task #{} with its history and attachments? This cannot be undone.\n永久删除归档任务及其历史和附件？此操作无法撤销。\n{title:?}",
                q.task_id
            );
            confirm(&context, message).await?;
            self.store.delete_archived_task(q.task_id, q.expected_revision)?;
            Ok(Deleted { deleted: true })
        }.await;
        result(outcome)
    }

    #[tool(
        description = "Ask a human to delete a project, keeping its tasks and defects. Requires client form confirmation and the latest project.updated_at."
    )]
    async fn delete_project(
        &self,
        Parameters(q): Parameters<DeleteProject>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let outcome = async {
            let project = self.store.get_project(q.project_id)?;
            if project.updated_at != q.expected_updated_at {
                return Err(Error::Conflict("Read the current project before deletion."));
            }
            let message = format!(
                "Permanently delete project #{} and unlink its tasks and defects?\n永久删除项目并解除任务和缺陷的项目关联？\n{:?}",
                project.id, project.name
            );
            confirm(&context, message).await?;
            self.store.delete_project_if_current(q.project_id, Some(&q.expected_updated_at))?;
            Ok(Deleted { deleted: true })
        }.await;
        result(outcome)
    }

    #[tool(
        description = "Ask a human to confirm a pending defect and create its linked planned task. Requires client form confirmation and current edit_revision."
    )]
    async fn convert_defect(
        &self,
        Parameters(q): Parameters<super::DefectVersion>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let outcome = async {
            let defect = self.store.get_defect(q.defect_id)?;
            if defect.edit_revision != q.expected_revision || defect.summary.status != DefectStatus::NeedsReview {
                return Err(Error::Conflict("Read the current pending defect before conversion."));
            }
            let message = format!(
                "Confirm defect #{} and create a linked planned task?\n确认缺陷并转为待规划任务？\n{:?}",
                q.defect_id, defect.summary.title
            );
            confirm(&context, message).await?;
            self.store.convert_defect(q.defect_id, q.expected_revision)
        }.await;
        result(outcome)
    }

    #[tool(
        description = "Ask a human to verify a completed fix and close its awaiting_verification defect. Requires client form confirmation. Cannot approve a task."
    )]
    async fn close_defect(
        &self,
        Parameters(q): Parameters<super::DefectVersion>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let outcome = async {
            let defect = self.store.get_defect(q.defect_id)?;
            if defect.edit_revision != q.expected_revision || defect.summary.status != DefectStatus::AwaitingVerification {
                return Err(Error::Conflict("Only a current defect awaiting verification can be closed."));
            }
            let message = format!(
                "Have you verified the fix for defect #{} and want to close it?\n已验证修复并确认关闭缺陷？\n{:?}",
                q.defect_id, defect.summary.title
            );
            confirm(&context, message).await?;
            self.store.act_on_defect(q.defect_id, q.expected_revision, DefectAction::Verify)
        }.await;
        result(outcome)
    }
}
