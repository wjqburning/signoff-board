use super::{
    Entry, Error, NOW, Result, Status, Store, Task, TaskAction, TaskDraft, batch, detach_defect,
    ensure_unblocked, insert_event, required, task_by_id,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

pub(super) const STALE_MOVE: &str = "The task changed. Refresh it before moving it.";

impl Store {
    pub fn advance_task(
        &self,
        id: i64,
        expected_revision: i64,
        action: TaskAction,
    ) -> Result<Task> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        Self::advance_in(&tx, id, expected_revision, action)?;
        let task = task_by_id(&tx, id)?;
        tx.commit()?;
        Ok(task)
    }

    pub(super) fn advance_in(
        tx: &Connection,
        id: i64,
        expected_revision: i64,
        action: TaskAction,
    ) -> Result<()> {
        let task = task_by_id(tx, id)?;
        if task.archived_at.is_some() || task.edit_revision != expected_revision {
            return Err(Error::Conflict(STALE_MOVE));
        }
        let mut note = String::new();
        let (status, kind) = match (action, task.status) {
            (TaskAction::Plan, Status::Planned) if task.in_inbox => {
                tx.execute("DELETE FROM task_inbox WHERE task_id = ?1", [id])?;
                (Status::Planned, "planned")
            }
            (TaskAction::Plan, Status::Ready) => (Status::Planned, "planned"),
            (TaskAction::MarkReady, Status::Planned) => {
                if task.criteria.is_empty() {
                    return Err(Error::Conflict(
                        "Add an acceptance criterion before making the task Ready.",
                    ));
                }
                (Status::Ready, "marked_ready")
            }
            (TaskAction::Start, Status::Planned | Status::Ready) => {
                ensure_unblocked(tx, id)?;
                (Status::InProgress, "manual_started")
            }
            (TaskAction::Complete, Status::InProgress) if task.agent.is_none() => {
                (Status::Done, "manual_completed")
            }
            (TaskAction::Reopen, Status::Done) if task.defect_id.is_none() => {
                (Status::Planned, "reopened")
            }
            (
                TaskAction::Cancel {
                    reason,
                    expected_event_id,
                },
                status,
            ) if status != Status::Done => {
                note = required(&reason, "Cancellation reason", 8_000)?;
                // Claims and reviews can change without changing the edit revision.
                let last: Option<i64> = tx.query_row(
                    "SELECT max(id) FROM task_events WHERE task_id = ?1",
                    [id],
                    |row| row.get(0),
                )?;
                if last != expected_event_id {
                    return Err(Error::Conflict(STALE_MOVE));
                }
                tx.execute("DELETE FROM recurrences WHERE task_id = ?1", [id])?;
                tx.execute(
                    "UPDATE subtask_proposals SET decision = 'rejected' WHERE parent_id = ?1 AND decision IS NULL",
                    [id],
                )?;
                detach_defect(tx, id)?;
                (Status::Canceled, "canceled")
            }
            _ => {
                return Err(Error::Conflict(
                    "This action is unavailable for the current task status.",
                ));
            }
        };
        let snapshot = (kind == "manual_started")
            .then(|| serde_json::to_string(&TaskDraft::from(&task)))
            .transpose()?;
        Self::record_transition(
            tx,
            &task,
            status,
            Entry {
                kind,
                actor: "Human",
                note: &note,
                data: snapshot.as_deref(),
                request_id: None,
                claim_id: None,
            },
        )
    }

    pub(super) fn record_transition(
        tx: &Connection,
        task: &Task,
        status: Status,
        entry: Entry<'_>,
    ) -> Result<()> {
        tx.execute(
            &format!(
                "UPDATE tasks SET status = ?2, session_launch_id = NULL, agent = NULL, claim_id = NULL,
                 archived_at = CASE WHEN ?2 = 'canceled' THEN {NOW} END,
                 canceled_defect_id = CASE WHEN ?2 = 'canceled' THEN ?3 END,
                 edit_revision = edit_revision + 1, updated_at = {NOW} WHERE id = ?1"
            ),
            params![task.id, status.key(), task.defect_id],
        )?;
        insert_event(tx, task.id, entry)?;
        Ok(())
    }

    pub fn archive_task(&self, id: i64, expected_revision: i64) -> Result<Task> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = task_by_id(&tx, id)?;
        if task.archived_at.is_some() {
            return Ok(task);
        }
        if task.edit_revision != expected_revision {
            return Err(Error::Conflict(crate::task_writes::STALE_EDIT));
        }
        batch::archive_tasks(&tx, &[id])?;
        let archived = task_by_id(&tx, id)?;
        tx.commit()?;
        Ok(archived)
    }

    pub fn archived_task_title(&self, id: i64, expected_revision: i64) -> Result<String> {
        require_archived_revision(&self.connect()?, id, expected_revision)
    }

    pub fn unarchive_task(&self, id: i64, expected_revision: i64) -> Result<Task> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        require_archived_revision(&tx, id, expected_revision)?;
        if tx.execute(
            "UPDATE tasks SET archived_at = NULL, edit_revision = edit_revision + 1 WHERE id = ?1 AND status = 'done'",
            [id],
        )? == 0 {
            return Err(Error::Conflict("Canceled tasks cannot be unarchived."));
        }
        let restored = task_by_id(&tx, id)?;
        tx.commit()?;
        Ok(restored)
    }

    pub fn delete_archived_task(&self, id: i64, expected_revision: i64) -> Result<()> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        require_archived_revision(&tx, id, expected_revision)?;
        detach_defect(&tx, id)?;
        // Remove the whole discussion before its cited events, without cascading down reply chains.
        tx.execute("DELETE FROM task_comments WHERE task_id = ?1", [id])?;
        tx.execute("DELETE FROM task_events WHERE task_id = ?1", [id])?;
        // Remove links while the unblock trigger can still distinguish canceled from done.
        tx.execute("DELETE FROM task_dependencies WHERE blocker_id = ?1", [id])?;
        tx.execute("DELETE FROM tasks WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(())
    }
}

fn require_archived_revision(
    connection: &Connection,
    id: i64,
    expected_revision: i64,
) -> Result<String> {
    let (archived, revision, title) = connection
        .query_row(
            "SELECT archived_at IS NOT NULL, edit_revision, title FROM tasks WHERE id = ?1",
            [id],
            |row| Ok((row.get::<_, bool>(0)?, row.get::<_, i64>(1)?, row.get(2)?)),
        )
        .optional()?
        .ok_or(Error::NotFound(id))?;
    if !archived {
        return Err(Error::Conflict(
            "Only archived tasks can be restored or deleted.",
        ));
    }
    if revision != expected_revision {
        return Err(Error::Conflict(
            "The archive record changed. Refresh it before continuing.",
        ));
    }
    Ok(title)
}
