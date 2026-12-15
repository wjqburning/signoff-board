use crate::{CardChanges, Decision, Result, Store, Task, TaskAction};
use serde::Deserialize;

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct EditCard {
    task_id: i64,
    expected_revision: i64,
    changes: CardChanges,
}

impl EditCard {
    pub fn save(self, store: &Store) -> Result<Task> {
        store.edit_task_card(self.task_id, self.expected_revision, self.changes)
    }
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct TodayPlan {
    task_id: i64,
    expected_revision: i64,
    /// Local calendar date (YYYY-MM-DD).
    date: String,
    planned: bool,
}

impl TodayPlan {
    pub fn save(self, store: &Store) -> Result<Task> {
        store.set_today_plan(
            self.task_id,
            self.expected_revision,
            &self.date,
            self.planned,
        )
    }
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct AdvanceTask {
    task_id: i64,
    expected_revision: i64,
    action: TaskAction,
}

impl AdvanceTask {
    pub fn save(self, store: &Store) -> Result<Task> {
        store.advance_task(self.task_id, self.expected_revision, self.action)
    }
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct Review {
    task_id: i64,
    verification_id: i64,
    decision: Decision,
    note: String,
}

impl Review {
    pub fn save(self, store: &Store) -> Result<Task> {
        store.review(
            self.task_id,
            self.verification_id,
            self.decision,
            &self.note,
        )
    }
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct ReleaseClaim {
    task_id: i64,
    claim_event_id: i64,
    reason: String,
}

impl ReleaseClaim {
    pub fn save(self, store: &Store) -> Result<Task> {
        store.release_claim(self.task_id, self.claim_event_id, &self.reason)
    }
}
