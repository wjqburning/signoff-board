use super::{DuePeriod, JsonSchema, Status, Store, TaskFilters};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use signoff_board::{DefectStatus, Error, QueueKind, QueueQuery, Result};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CardRequest {
    pub request_id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ShowCard {
    pub card: Card,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Card {
    Task {
        id: i64,
    },
    Review {
        id: i64,
    },
    Defect {
        id: i64,
    },
    Project {
        id: i64,
    },
    TaskBatch {
        id: i64,
    },
    Watch {
        id: i64,
    },
    Queue,
    AgentStatus,
    NewTask {
        /// Optional one-line draft. The user previews and confirms before creation.
        #[serde(skip_serializing_if = "Option::is_none")]
        sentence: Option<String>,
    },
    VerifyDefect {
        id: i64,
    },
    Ready,
    Plan {
        /// Local plan date, YYYY-MM-DD. Not the deadline.
        date: String,
    },
}

impl Card {
    // A useful text/JSON fallback for clients without MCP Apps. The widget reads
    // live records through UI tools, never HTML or action parameters from chat.
    pub(super) fn present(&self, store: &Store) -> Result<Value> {
        let summary = match self {
            Self::Task { id } | Self::Review { id } => {
                let detail = store.detail(*id, None)?;
                let task = detail.task;
                let mut summary = json!({
                    "title": task.title, "status": task.status,
                    "priority": task.priority, "due_date": task.due_date,
                });
                if let Some(activity) = &detail.agent_activity {
                    summary["agent_activity"] = json!(activity);
                }
                if matches!(self, Self::Review { .. }) {
                    let event = detail
                        .latest_verification
                        .ok_or(Error::Conflict("This task has no verification yet."))?;
                    summary["verification_id"] = json!(event.id);
                    if let Some(count) = detail.comments_since_verification {
                        summary["comments_since_verification"] = json!(count);
                    }
                    if !event.environment_observations.is_empty() {
                        summary["environment_observations"] = json!(event.environment_observations);
                    }
                    if !event.delivery_reports.is_empty() {
                        summary["delivery_reports"] = json!(event.delivery_reports);
                    }
                    if !event.delivery_reminders.is_empty() {
                        summary["delivery_reminders"] = json!(event.delivery_reminders);
                    }
                    if let Some(comparison) = detail.comparison {
                        summary["comparison"] = json!(comparison);
                    }
                    if let Some(feedback) = detail.latest_return
                        && feedback.id < event.id
                        && !detail.return_items.is_empty()
                    {
                        summary["return_id"] = json!(feedback.id);
                        summary["return_items"] = json!(detail.return_items);
                    }
                    if let Some(report) = event.verification {
                        if let Some(activity) = &detail.agent_activity
                            && activity.event_id == Some(event.id)
                            && let Some(key) = &activity.decision_key
                        {
                            summary["decision_key"] = json!(key);
                        }
                        if !report.responses.is_empty() {
                            summary["responses"] = json!(report.responses);
                        }
                        if let Some(retest) = &report.defect_retest {
                            summary["defect_retest"] = json!(retest);
                            summary["can_close_defect"] = json!(detail.can_close_defect);
                        }
                        summary["outcome"] = json!(report.outcome());
                        summary["summary"] = json!(report.summary);
                        summary["references"] = json!(report.references);
                        summary["checks"] = json!(report.checks);
                    }
                }
                summary
            }
            Self::TaskBatch { id } => {
                let batch = store.task_batch(*id)?;
                let tasks: Vec<_> = batch
                    .tasks
                    .iter()
                    .map(|item| json!({"title":item.draft.title,"depends_on":item.depends_on}))
                    .collect();
                let mut summary = json!({"agent":batch.agent,"project_id":batch.project_id,"project_name":batch.project_name,
                    "tasks":tasks,"stages":batch.stages,"decision":batch.decision,"task_ids":batch.task_ids});
                if batch.decision.is_none() {
                    summary["decision_key"] = json!(QueueKind::TaskBatch.decision_key(*id, *id));
                }
                summary
            }
            Self::Watch { id } => {
                json!(store.watch_summary::<signoff_board::watchlist::Snapshot>(*id)?)
            }
            Self::Queue => json!(store.review_queue(&QueueQuery::default())?),
            Self::AgentStatus => json!(store.agent_status()?),
            Self::NewTask { sentence } => {
                if sentence.as_ref().is_some_and(|text| {
                    text.trim().is_empty()
                        || text.encode_utf16().count() > 1000
                        || text.contains(['\n', '\r'])
                }) {
                    return Err(Error::Invalid(
                        "Enter a single task sentence of up to 1000 characters.".into(),
                    ));
                }
                json!({"request_id":uuid::Uuid::new_v4().to_string(), "requires_confirmation":true})
            }
            Self::Defect { id } | Self::VerifyDefect { id } => {
                let defect = store.get_defect(*id)?;
                let status = defect.summary.status;
                if matches!(self, Self::VerifyDefect { .. })
                    && status != DefectStatus::AwaitingVerification
                {
                    return Err(Error::Conflict("This defect is not awaiting verification."));
                }
                let mut summary = json!(defect.summary);
                summary["edit_revision"] = json!(defect.edit_revision);
                let decision = match status {
                    DefectStatus::NeedsReview => Some(QueueKind::NeedsReview),
                    DefectStatus::AwaitingVerification => Some(QueueKind::AwaitingVerification),
                    _ => None,
                };
                if let Some(kind) = decision {
                    summary["decision_key"] = json!(kind.decision_key(*id, defect.edit_revision));
                }
                summary
            }
            Self::Project { id } => {
                let p = store.project_overview(*id)?;
                json!({
                    "name": p.project.name, "task_count": p.project.task_count,
                    "completed_count": p.completed_count, "overdue_count": p.overdue_count,
                    "pending_defect_count": p.pending_defect_count,
                })
            }
            Self::Ready => json!(store.list_board_tasks(
                Status::Ready,
                None,
                &TaskFilters::default(),
                false,
            )?),
            Self::Plan { date } => json!(store.list_due_tasks(
                date,
                DuePeriod::PlannedToday,
                None,
                &TaskFilters::default(),
            )?),
        };
        Ok(json!({ "card": self, "summary": summary }))
    }
}
