use super::{
    AuditQuery, DefectDraft, Deserialize, Error, JsonSchema, List, Serialize, Server, TaskContext,
    TaskDraft, TaskId, TaskListPage, TaskPage, agents, json, model_and_app, result,
};
use agents::changes::{ChangeCursor, CompactTask, ProgressReceipt};
use rmcp::{handler::server::wrapper::Parameters, model::CallToolResult, tool, tool_router};
use signoff_board::{Status, Task, Verification};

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
struct AgentComment {
    /// Current claimant only. For a handoff, summarize confirmed facts, evidence sources and open questions in body. Never include credentials.
    handoff: Option<signoff_board::HandoffStamp>,
    /// Your Agent name, displayed alongside the Agent label.
    agent: String,
    #[serde(flatten)]
    draft: signoff_board::CommentDraft,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GetTask {
    /// With compact=true, check changes since this task's change_cursor.
    since: Option<ChangeCursor>,
    #[serde(default)]
    compact: bool,
    task_id: i64,
    before_event_id: Option<i64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Progress {
    #[serde(default)]
    compact: bool,
    /// Include the last change_cursor to check for feedback while reporting progress.
    since: Option<ChangeCursor>,
    /// Omit for running. Use waiting_input for a decision, blocked for a dependency, failed for a stopped attempt.
    #[serde(default)]
    state: signoff_board::ProgressState,
    task_id: i64,
    claim_id: String,
    /// Generate a new UUID v4 for each distinct update. Reuse it when retrying.
    request_id: String,
    note: String,
}

#[derive(Deserialize, JsonSchema)]
struct Verify {
    /// Last reviewed change_cursor. Reject a new submission if comments have arrived since then.
    since: Option<ChangeCursor>,
    #[serde(default)]
    compact: bool,
    task_id: i64,
    claim_id: String,
    /// Generate a new UUID v4 for each distinct verification. Reuse it when retrying.
    request_id: String,
    verification: Verification,
    /// When get_task reports a requirements_change, recheck the latest requirements and include its id.
    requirements_change_id: Option<i64>,
}

#[derive(Serialize)]
struct CompactClaim {
    #[serde(flatten)]
    task: CompactTask,
    claim_event_id: i64,
    next_step: &'static str,
}

#[derive(Serialize)]
struct CompactVerification {
    #[serde(flatten)]
    task: CompactTask,
    verification_id: i64,
    latest_verification_id: Option<i64>,
    unanswered_items: Vec<usize>,
    next_step: &'static str,
}

#[derive(Serialize)]
struct FullVerification {
    #[serde(flatten)]
    task: Task,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    unanswered_items: Vec<usize>,
}

fn receipt_step(status: Status) -> &'static str {
    match status {
        Status::InProgress => "continue_claim",
        Status::InReview => "await_human_review",
        Status::Done | Status::Canceled => "closed",
        Status::Ready | Status::Planned => "refresh_task",
    }
}

#[derive(Deserialize, JsonSchema)]
struct Claim {
    #[serde(default)]
    compact: bool,
    /// Pass get_task.task.edit_revision to reject a stale claim.
    expected_revision: Option<i64>,
    /// Use the launch_id from the current handoff prompt. Required for a reserved transfer.
    launch_id: Option<String>,
    task_id: i64,
    agent: String,
    /// Generate one UUID v4 for this claim and reuse it only when retrying.
    claim_id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CheckTaskChanges {
    task_id: i64,
    /// Copy this task’s change_cursor from get_task, get_resume_context or the previous change page.
    since: ChangeCursor,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RecordDeliveryReport {
    task_id: i64,
    claim_id: String,
    verification_id: i64,
    report: signoff_board::DeliveryReport,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetDeliveryEnvironment {
    /// Original claim that reported the verification.
    claim_id: String,
    update: signoff_board::EnvironmentUpdate,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LinkDeliveryReview {
    task_id: i64,
    /// Original claim for the verification.
    claim_id: String,
    /// The task's latest_verification_id, never a round number.
    verification_id: i64,
    /// The link_id in that verification's deliveries.
    link_id: i64,
    review_url: String,
}

#[derive(Serialize)]
struct ProjectList<T> {
    items: Vec<T>,
}

#[derive(Deserialize, JsonSchema)]
struct ProjectQuery {
    #[serde(default)]
    compact: bool,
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

#[tool_router(router = agent_tools_router, vis = "pub(super)")]
impl Server {
    #[tool(
        description = "Select projects with compact=true (id, name, archived). Use get_project for settings. Omit compact for full projects."
    )]
    async fn list_projects(&self, Parameters(query): Parameters<ProjectQuery>) -> CallToolResult {
        if query.compact {
            return result(
                self.store
                    .project_choices()
                    .map(|items| ProjectList { items }),
            );
        }
        result(
            self.store
                .list_projects()
                .map(|items| ProjectList { items }),
        )
    }

    #[tool(
        description = "Preview claimable work, returned/released and newly unblocked first. Excludes pending handoffs. Read get_task and claim_task before work."
    )]
    async fn list_follow_ups(
        &self,
        Parameters(query): Parameters<signoff_board::follow_up::FollowUpQuery>,
    ) -> CallToolResult {
        result(self.store.list_follow_ups(&query))
    }

    #[tool(
        description = "List a lane. Ready excludes blocked tasks and reserved transfers unless include_blocked. Continue with before_id=next_before_id."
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
        description = "Resume instead of rereading get_task. Only the original claim_id proves ownership. Progress may predate it. Recheck handoff sources if needs_review. With retained context pass since=resume_cursor. Merge changes.task fields, replace other sections, clear nulls and append new_comments. Page while has_more. Omit since if expired. Keep change_cursor separately."
    )]
    async fn get_resume_context(
        &self,
        Parameters(query): Parameters<agents::resume::ResumeQuery>,
    ) -> CallToolResult {
        result(self.resumes.read(&self.store, query))
    }

    #[tool(
        description = "Keep change_cursor. If present, event_order lists timeline IDs from events.items and latest_*. Before submitting use compact=true and since=change_cursor for requirements, evidence, return_items and changes in one call. Read notices. Page check_task_changes only while changes.has_more. Older events: compact=true with before_event_id alone."
    )]
    async fn get_task(&self, Parameters(input): Parameters<GetTask>) -> CallToolResult {
        let id = input.task_id;
        match (input.compact, input.before_event_id, input.since) {
            (true, None, since) => result(self.store.verification_context(id, since)),
            (true, Some(before), None) => result(self.store.earlier_events(id, before)),
            (false, None, None) => result(self.store.agent_detail(id)),
            (false, before, None) => result(
                self.store
                    .detail(id, before)
                    .map(signoff_board::TaskDetail::deduplicate_events),
            ),
            (_, _, Some(_)) => result::<()>(Err(Error::Invalid(
                "Use since with compact=true and no before_event_id.".into(),
            ))),
        }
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
        description = "Claim a Ready task with expected_revision. Reserved transfer requires launch_id. Keep claim_id until return or release. compact=true returns an assignment receipt."
    )]
    async fn claim_task(&self, Parameters(input): Parameters<Claim>) -> CallToolResult {
        let receipt = self.store.claim_with_receipt(
            input.task_id,
            &input.agent,
            &input.claim_id,
            input.launch_id.as_deref(),
            input.expected_revision,
        );
        if input.compact {
            result(receipt.map(|(task, claim_event_id)| CompactClaim {
                task: CompactTask::from(&task),
                claim_event_id,
                next_step: if task.status == Status::InProgress
                    && input.expected_revision != Some(task.edit_revision)
                {
                    "refresh_task"
                } else {
                    receipt_step(task.status)
                },
            }))
        } else {
            result(receipt.map(|(task, _)| task))
        }
    }

    #[tool(
        description = "Changes only or next page: since=change_cursor. Follow notices and page while has_more. Skip this poll when passing since to update_progress or compact get_task."
    )]
    async fn check_task_changes(
        &self,
        Parameters(input): Parameters<CheckTaskChanges>,
    ) -> CallToolResult {
        result(self.store.check_task_changes(input.task_id, input.since))
    }

    #[tool(
        description = "Append Markdown progress for your claim. Explain questions, blockers or failures. Use compact=true for id, status and edit_revision. Pass since=change_cursor for changes in either mode. Page check_task_changes while changes.has_more. Does not release or verify."
    )]
    async fn update_progress(&self, Parameters(input): Parameters<Progress>) -> CallToolResult {
        let receipt = self.store.report_progress_since(
            input.task_id,
            &input.claim_id,
            &input.request_id,
            &input.note,
            input.state,
            input.since,
        );
        if input.compact {
            result(receipt.map(ProgressReceipt::compact))
        } else {
            result(receipt)
        }
    }

    #[tool(
        description = "Recheck get_task changes. Pass the final change_cursor as since and requirements_change.id if present. Submit immutable Markdown summary, gaps and checks covering each 1-based criterion once. Group identical outcomes and evidence with criteria:[1,2]. Answer return_items via responses (latest_return.id, item, note, current evidence). compact=true reports unanswered_items and next_step. Only passing checks without CI conflicts reach human review. New request_id for corrections. defect_retest requires a passing reproduction, environment, steps, outcome and get_defect revision. Only humans close defects."
    )]
    async fn record_verification(&self, Parameters(input): Parameters<Verify>) -> CallToolResult {
        let receipt = self.store.verify_with_receipt(
            input.task_id,
            &input.claim_id,
            &input.request_id,
            input.verification,
            input.requirements_change_id,
            input.since,
        );
        if input.compact {
            result(receipt.map(|receipt| CompactVerification {
                task: CompactTask::from(&receipt.task),
                verification_id: receipt.verification_id,
                latest_verification_id: receipt.task.latest_verification_id,
                unanswered_items: receipt.unanswered_items,
                next_step: receipt_step(receipt.task.status),
            }))
        } else {
            result(receipt.map(|receipt| FullVerification {
                task: receipt.task,
                unanswered_items: receipt.unanswered_items,
            }))
        }
    }

    #[tool(
        description = "Attach an HTTP(S) MR or PR URL to one reported branch in the latest verification. Requires the same active claim on an unarchived task. Retrying the same URL is safe. Does not overwrite a link, record another verification, change push status or approve work."
    )]
    async fn link_delivery_review(
        &self,
        Parameters(input): Parameters<LinkDeliveryReview>,
    ) -> CallToolResult {
        result(self.store.link_delivery_review(
            input.task_id, &input.claim_id, input.verification_id, input.link_id, &input.review_url
        ).map(|url| json!({"verification_id": input.verification_id, "link_id": input.link_id, "review_url": url})))
    }

    #[tool(
        description = "Patch observed environments on the latest unarchived verification with original claim. Pass expected_revision from get_task (0 if absent). Omit to preserve, null to clear. Retry only rejected/conflicting rows with same request_id after rereading. No Git or deployment actions."
    )]
    async fn patch_delivery_environments(
        &self,
        Parameters(input): Parameters<signoff_board::EnvironmentBatch>,
    ) -> CallToolResult {
        result(
            self.store
                .patch_delivery_environments(input)
                .map(|results| json!({"results":results})),
        )
    }

    #[tool(
        description = "For partial updates prefer patch_delivery_environments. Use this to replace one environment on the latest Git verification. Read get_task.latest_verification.delivery_environments first. On creation use revision 0 and default target from project.environment_branches. Report push, merge and deployment independently."
    )]
    async fn set_delivery_environment(
        &self,
        Parameters(input): Parameters<SetDeliveryEnvironment>,
    ) -> CallToolResult {
        result(
            self.store
                .set_delivery_environment(&input.claim_id, input.update),
        )
    }

    #[tool(
        description = "Record rollback or dependency evidence for the latest linked round using the original claim. No execution, authorization or deployment change. Include risks and gaps, current environment revision (0 if absent) and fresh request_id for corrections."
    )]
    async fn record_delivery_report(
        &self,
        Parameters(input): Parameters<RecordDeliveryReport>,
    ) -> CallToolResult {
        result(self.store.record_delivery_report(
            input.task_id,
            &input.claim_id,
            input.verification_id,
            input.report,
        ))
    }

    #[tool(
        description = "Daily/weekly statistics by local date. Use after=last resource_uri without page for items only, up to pages. Set include_markdown=true only for numbered page exports. Count totals once. Cite IDs and source links. Use get_task for full evidence. Task spans do not measure hours worked.",
        meta = model_and_app(),
    )]
    async fn get_work_report(
        &self,
        Parameters(query): Parameters<signoff_board::reports::ReportQuery>,
    ) -> CallToolResult {
        result(self.store.work_report(&query))
    }

    #[tool(
        description = "One defect with full result. For compact results use report_defects even for one item. Include Markdown reproduction steps, environment, observations, evidence and known severity. Check possible_duplicates."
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
        description = "Use a Markdown checklist for shared steps. Propose 1–30 subtasks of an unfinished parent only for separate claims, dependencies or reviews. Use a fresh UUID v4 request_id. depends_on lists earlier 1-based child positions. No tasks are created until human approval."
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

    #[tool(
        description = "Use Markdown checklists for shared steps. Propose 1–30 independent top-level Ready tasks in one optional project. Each needs distinct title and acceptance criteria. depends_on references other 1-based positions, including later ones. Use a fresh UUID v4 request_id, reusing it on retry. Show task_batch with the returned proposal_id for human approval. Creates no tasks."
    )]
    async fn propose_task_batch(
        &self,
        Parameters(input): Parameters<signoff_board::TaskBatchInput>,
    ) -> CallToolResult {
        result(
            self.store
                .propose_task_batch(input)
                .map(|id| json!({"proposal_id":id})),
        )
    }

    #[tool(
        description = "List unsorted inbox tasks, newest first. Pass next_before_id as before_id for older entries. Use edit_task to assign a project or schedule the same task."
    )]
    async fn list_inbox(&self, Parameters(input): Parameters<TaskListPage>) -> CallToolResult {
        result(
            self.store
                .list_inbox(input.before_id, &input.filters.unwrap_or_default()),
        )
    }

    #[tool(
        description = "Append a Markdown comment without changing status. Only handoff summaries require a current claim and edit revision. Optional files contain name and base64 data. Reference an event from get_task, an edit from list_task_edits or an earlier comment on this task. Reuse the request UUID v4 only for exact retries."
    )]
    async fn add_task_comment(
        &self,
        Parameters(input): Parameters<AgentComment>,
    ) -> CallToolResult {
        result(match input.handoff {
            Some(stamp) => self.store.add_handoff(input.draft, &input.agent, stamp),
            None => self.store.add_task_comment(input.draft, Some(&input.agent)),
        })
    }

    #[tool(
        description = "Read human and Agent comments as Markdown, including quotes and attachment metadata. Newest first. Pass next_before_id as before_id for older comments."
    )]
    async fn list_task_comments(&self, Parameters(input): Parameters<TaskPage>) -> CallToolResult {
        result(
            self.store
                .list_task_comments(input.task_id, input.before_id),
        )
    }

    #[tool(
        description = "Read task edits to reference in a comment. Newest first. Pass next_before_id as before_id for older edits."
    )]
    async fn list_task_edits(&self, Parameters(input): Parameters<TaskPage>) -> CallToolResult {
        result(self.store.edit_history(
            signoff_board::EditTarget::Task(input.task_id),
            input.before_id,
        ))
    }

    #[tool(
        description = "When the user asks to create a task from a Codex chat, GitHub Issue, pull request or Codeup MR, create a Ready card with its source URL, a title, Markdown description and actionable acceptance criteria. Use the original source link and reuse the request ID only for an identical retry."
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

    #[tool(
        description = "Inspect MCP agent writes and failed attempts by task or across the board. Returns client, agent when known, tool, targets, fields and outcome, newest first. Records with the same operation belong to one call. Use next_before_id as before_id. Read-only.",
        meta = model_and_app(),
    )]
    async fn list_mcp_audit(&self, Parameters(input): Parameters<AuditQuery>) -> CallToolResult {
        result(self.store.list_mcp_audit(input.task_id, input.before_id))
    }

    #[tool(
        description = "Read connected tasks, parent links and prerequisite chains. Critical lists unresolved roots by distinct affected open tasks, including canceled blockers. Parent links do not block. If truncated, counts only cover visible paths. Use get_task to check before acting.",
        meta = model_and_app(),
    )]
    async fn get_task_graph(&self, Parameters(input): Parameters<TaskId>) -> CallToolResult {
        result(self.store.task_graph(input.task_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use signoff_board::Store;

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
