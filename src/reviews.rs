use super::{
    Decision, DefectAction, DefectRetest, EVENT_COLUMNS, Editor, Entry, Error, NOW, Result, Status,
    Store, Task, TaskEvent, insert_event, optional, read_event, required, task_by_id,
};
use rusqlite::{Connection, TransactionBehavior, params};

impl Store {
    pub fn review(
        &self,
        id: i64,
        verification_id: i64,
        decision: Decision,
        note: &str,
    ) -> Result<Task> {
        let note = match decision {
            Decision::Approve | Decision::ApproveAndClose => optional(note, "Review note", 8_000)?,
            Decision::Return => required(note, "Return reason", 8_000)?,
        };
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current = task_by_id(&tx, id)?;
        if current.status != Status::InReview
            || current.latest_verification_id != Some(verification_id)
        {
            return Err(Error::Conflict(
                "The task changed since you opened it. Reload the latest verification.",
            ));
        }
        let retest = if decision == Decision::ApproveAndClose {
            let event = verification_event(&tx, id, verification_id)?;
            Some(
                eligible_retest(&tx, id, Some(&event))?.ok_or(Error::Conflict(
                    "This review has no current defect retest. Refresh before continuing.",
                ))?,
            )
        } else {
            None
        };
        apply_review(&tx, id, decision, &note, Editor::Human)?;
        if let Some(retest) = retest {
            Self::act_on_defect_in(
                &tx,
                retest.defect_id,
                retest.expected_revision,
                DefectAction::Verify,
            )?;
        }
        let task = task_by_id(&tx, id)?;
        tx.commit()?;
        Ok(task)
    }
}

fn verification_event(db: &Connection, task_id: i64, event_id: i64) -> Result<TaskEvent> {
    Ok(db.query_row(
        &format!("SELECT {EVENT_COLUMNS} FROM task_events WHERE id=?1 AND task_id=?2 AND kind='agent_verification'"),
        params![event_id, task_id], read_event,
    )?)
}

pub(super) fn eligible_retest(
    db: &Connection,
    task_id: i64,
    event: Option<&TaskEvent>,
) -> Result<Option<DefectRetest>> {
    if let Some(event) = event
        && let Some(result) = &event.verification
        && let Some(retest) = &result.defect_retest
        && result.passed()
        && retest.is_current(db, task_id)?
    {
        result.validate_criteria(event.verification_criteria.as_ref().map_or(0, Vec::len))?;
        result.validate_references()?;
        return Ok(Some(retest.clone()));
    }
    Ok(None)
}

pub(super) fn detach_defect(tx: &Connection, task_id: i64) -> Result<()> {
    tx.execute(
        "UPDATE defects SET task_id = NULL, resolution = NULL, edit_revision = edit_revision + 1 WHERE task_id = ?1",
        [task_id],
    )?;
    Ok(())
}

pub(super) fn apply_review(
    tx: &Connection,
    id: i64,
    decision: Decision,
    note: &str,
    editor: Editor,
) -> Result<()> {
    let kind = match decision {
        Decision::Approve | Decision::ApproveAndClose => {
            tx.execute(
                &format!("UPDATE tasks SET status = 'done', updated_at = {NOW} WHERE id = ?1"),
                [id],
            )?;
            "approved"
        }
        Decision::Return => {
            tx.execute(
                    &format!("UPDATE tasks SET status = 'ready', agent = NULL, claim_id = NULL, updated_at = {NOW} WHERE id = ?1"),
                    [id],
                )?;
            "returned"
        }
    };
    insert_event(
        tx,
        id,
        Entry {
            kind,
            actor: editor.name(),
            note,
            data: None,
            request_id: None,
            claim_id: None,
        },
    )?;
    Ok(())
}
