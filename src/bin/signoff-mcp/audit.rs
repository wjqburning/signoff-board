use super::{ErrorData, RequestContext, RoleServer, Server};
use rmcp::{
    handler::server::tool::ToolCallContext,
    model::{CallToolRequestParams, CallToolResponse},
};
use serde_json::Value;
use signoff_board::mcp_audit::{Operation, Target};
use std::sync::Arc;

// Only model-facing mutations. Human actions from embedded cards and background
// refreshes must not be attributed to an agent.
fn write_target(request: &CallToolRequestParams) -> Option<Target> {
    let arg = |name: &str| request.arguments.as_ref()?.get(name);
    let id = |value: Option<&Value>| value.and_then(Value::as_i64).filter(|n| *n > 0);
    let task = |value| id(value).map(Target::Task);
    let name = request.name.as_ref();
    let target = match name {
        "claim_task"
        | "update_progress"
        | "record_verification"
        | "add_task_comment"
        | "link_agent_session"
        | "link_codex_session"
        | "link_delivery_review"
        | "patch_delivery_environments"
        | "record_delivery_report"
        | "propose_subtasks"
        | "edit_task"
        | "unarchive_task"
        | "delete_archived_task" => task(arg("task_id")),
        "task_git"
            if arg("action")
                .is_some_and(|a| matches!(a["kind"].as_str(), Some("link" | "sync_commits"))) =>
        {
            task(arg("task_id"))
        }
        "set_delivery_environment" => task(arg("update").and_then(|update| update.get("task_id"))),
        "batch_tasks" => arg("batch")
            .and_then(|b| b["tasks"].as_array())
            .map(|rows| Target::Batch(rows.iter().filter_map(|t| id(t.get("task_id"))).collect())),
        "update_project" | "delete_project" => id(arg("project_id")).map(Target::Project),
        "edit_defect" | "convert_defect" | "close_defect" => {
            id(arg("defect_id")).map(Target::Defect)
        }
        "add_attachments" | "prepare_task" => arg("target").and_then(|target| {
            task(target.get("task")).or_else(|| id(target.get("defect")).map(Target::Defect))
        }),
        "report_defect"
        | "report_defects"
        | "manage_prompt"
        | "sync_watch_items"
        | "update_watch_links"
        | "create_task_from_source"
        | "create_project"
        | "propose_task_batch"
        | "create_task" => None,
        _ => return None,
    };
    Some(target.unwrap_or(Target::Call))
}

fn failed(response: &Result<CallToolResponse, ErrorData>) -> bool {
    match response {
        Err(_) => true,
        Ok(CallToolResponse::Complete(result)) => {
            if result.is_error == Some(true) {
                return true;
            }
            // These two tools commit successful items independently.
            result.structured_content.as_ref().is_some_and(|body| {
                body["reports"]
                    .as_array()
                    .is_some_and(|rows| rows.iter().any(|row| row.get("error").is_some()))
                    || body["results"].as_array().is_some_and(|rows| {
                        rows.iter().any(|row| {
                            matches!(row["status"].as_str(), Some("conflict" | "rejected"))
                        })
                    })
            })
        }
        _ => false,
    }
}

impl Server {
    pub(super) async fn dispatch(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let Some(target) = write_target(&request) else {
            return self
                .tool_router
                .call(ToolCallContext::new(self, request, context))
                .await;
        };
        let peer = context.peer.peer_info();
        let client = peer
            .as_ref()
            .map(|info| info.client_info.name.as_str())
            .unwrap_or("MCP");
        let operation = Arc::new(Operation::new(&request.name, client));
        // Use a request-local Store so awaiting confirmation or spawning Git
        // work cannot change the attribution of another concurrent request.
        let scoped = Self {
            store: self.store.for_mcp_write(&operation),
            ..self.clone()
        };
        let response = self
            .tool_router
            .call(ToolCallContext::new(&scoped, request, context))
            .await;
        if failed(&response) {
            operation.failed(&self.store, target).map_err(|err| {
                eprintln!("Could not record failed MCP write: {err}");
                ErrorData::internal_error(
                    "Audit unavailable. Check the board before retrying any changes.",
                    None,
                )
            })?;
        }
        response
    }
}
