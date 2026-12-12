use super::{DuePeriod, JsonSchema, Status, Store, TaskFilters};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use signoff_board::{Error, Result};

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
                if matches!(self, Self::Review { .. }) {
                    let event = detail
                        .latest_verification
                        .ok_or(Error::Conflict("This task has no verification yet."))?;
                    summary["verification_id"] = json!(event.id);
                    summary["checks"] = json!(event.verification.map(|v| v.checks));
                }
                summary
            }
            Self::Defect { id } => json!(store.get_defect(*id)?.summary),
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
