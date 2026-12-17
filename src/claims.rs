use super::{
    Entry, Error, NOW, ProgressState, Result, Status, Store, Task, TaskDraft, Verification,
    delivery, ensure_unblocked, history, identifier, required, task_by_id,
};
use crate::agents::changes::{ChangeCursor, ProgressReceipt};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

enum AgentUpdate<'a> {
    Progress(&'a str, ProgressState),
    Verification {
        report: &'a Verification,
        requirements_change_id: Option<i64>,
        since: Option<&'a ChangeCursor>,
    },
}

impl Store {
    pub fn claim(&self, id: i64, agent: &str, claim_id: &str) -> Result<Task> {
        self.claim_with_launch(id, agent, claim_id, None)
    }

    pub fn claim_with_launch(
        &self,
        id: i64,
        agent: &str,
        claim_id: &str,
        launch_id: Option<&str>,
    ) -> Result<Task> {
        self.claim_with_receipt(id, agent, claim_id, launch_id, None)
            .map(|(task, _)| task)
    }

    pub fn claim_with_receipt(
        &self,
        id: i64,
        agent: &str,
        claim_id: &str,
        launch_id: Option<&str>,
        expected_revision: Option<i64>,
    ) -> Result<(Task, i64)> {
        let agent = required(agent.trim(), "Agent name", 120)?;
        let claim_id = identifier(claim_id)?;
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current = task_by_id(&tx, id)?;
        let mut entry = Entry {
            kind: "claimed",
            actor: &agent,
            note: "",
            data: None,
            request_id: Some(&claim_id),
            claim_id: Some(&claim_id),
        };
        if let Some((_, event_id)) = replayed_event(&tx, Some(id), &entry)? {
            require_claim(&tx, &current, &claim_id)?;
            return Ok((current, event_id));
        }
        if expected_revision.is_some_and(|revision| revision != current.edit_revision) {
            return Err(Error::Conflict(
                "Task changed. Read get_task again before claiming.",
            ));
        }
        if current.status != Status::Ready {
            return Err(Error::Conflict("This task is already claimed or closed."));
        }
        if current.requires_launch_id || launch_id.is_some() {
            let token = launch_id.ok_or(Error::Conflict(
                "Use the latest handoff prompt to claim this task.",
            ))?;
            let valid: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM pending_agent_launches h JOIN tasks t ON t.id=h.task_id
                               WHERE t.id=?1 AND t.session_launch_id=?2)",
                params![id, identifier(token)?],
                |row| row.get(0),
            )?;
            if !valid {
                return Err(Error::Conflict(
                    "This agent draft is out of date. Start a new draft from the board.",
                ));
            }
        }
        ensure_unblocked(&tx, id)?;
        tx.execute(
            &format!(
                "UPDATE tasks SET status = 'in_progress', agent = ?2, claim_id = ?3,
                 session_launch_id = CASE WHEN session_url IS NOT NULL THEN session_launch_id END,
                 updated_at = {NOW} WHERE id = ?1"
            ),
            params![id, agent, claim_id],
        )?;
        let snapshot = serde_json::to_string(&TaskDraft::from(&current))?;
        entry.data = Some(&snapshot);
        let event_id = insert_event(&tx, id, entry)?;
        let task = task_by_id(&tx, id)?;
        tx.commit()?;
        Ok((task, event_id))
    }

    pub fn progress(&self, id: i64, claim_id: &str, request_id: &str, note: &str) -> Result<Task> {
        self.report_progress(id, claim_id, request_id, note, ProgressState::Running)
    }

    pub fn report_progress(
        &self,
        id: i64,
        claim_id: &str,
        request_id: &str,
        note: &str,
        state: ProgressState,
    ) -> Result<Task> {
        Ok(self
            .report_progress_since(id, claim_id, request_id, note, state, None)?
            .task)
    }

    pub fn report_progress_since(
        &self,
        id: i64,
        claim_id: &str,
        request_id: &str,
        note: &str,
        state: ProgressState,
        since: Option<ChangeCursor>,
    ) -> Result<ProgressReceipt> {
        let note = required(note, "Progress note", 8_000)?;
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (task, _) = self.agent_write_in(
            &tx,
            id,
            claim_id,
            request_id,
            AgentUpdate::Progress(&note, state),
        )?;
        let changes = since
            .map(|cursor| cursor.changes(self, &tx, id))
            .transpose()?;
        tx.commit()?;
        Ok(ProgressReceipt { task, changes })
    }

    pub fn release_claim(&self, id: i64, claim_event_id: i64, reason: &str) -> Result<Task> {
        let reason = required(reason, "Release reason", 8_000)?;
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        task_by_id(&tx, id)?;
        release_assignment(&tx, id, claim_event_id, &reason)?;
        let task = task_by_id(&tx, id)?;
        tx.commit()?;
        Ok(task)
    }

    pub fn verify(
        &self,
        id: i64,
        claim_id: &str,
        request_id: &str,
        verification: Verification,
    ) -> Result<Task> {
        self.verify_current(id, claim_id, request_id, verification, None)
    }

    pub fn verify_current(
        &self,
        id: i64,
        claim_id: &str,
        request_id: &str,
        verification: Verification,
        requirements_change_id: Option<i64>,
    ) -> Result<Task> {
        self.verify_with_receipt(
            id,
            claim_id,
            request_id,
            verification,
            requirements_change_id,
            None,
        )
        .map(|receipt| receipt.task)
    }

    pub fn verify_with_receipt(
        &self,
        id: i64,
        claim_id: &str,
        request_id: &str,
        mut verification: Verification,
        requirements_change_id: Option<i64>,
        since: Option<ChangeCursor>,
    ) -> Result<crate::VerificationReceipt> {
        verification.normalize()?;
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (task, verification_id) = self.agent_write_in(
            &tx,
            id,
            claim_id,
            request_id,
            AgentUpdate::Verification {
                report: &verification,
                requirements_change_id,
                since: since.as_ref(),
            },
        )?;
        let unanswered_items = verification.unanswered_items(&tx, id)?;
        tx.commit()?;
        Ok(crate::VerificationReceipt {
            task,
            verification_id,
            unanswered_items,
        })
    }

    fn agent_write_in(
        &self,
        tx: &rusqlite::Transaction<'_>,
        id: i64,
        claim_id: &str,
        request_id: &str,
        update: AgentUpdate<'_>,
    ) -> Result<(Task, i64)> {
        let claim_id = identifier(claim_id)?;
        let request_id = identifier(request_id)?;
        let current = task_by_id(tx, id)?;
        let agent = require_claim(tx, &current, &claim_id)?;
        let (kind, note, data) = match update {
            // Ordinary progress has always had a NULL payload. Keep retries byte-stable.
            AgentUpdate::Progress(note, state) => (
                "progress",
                note,
                (state != ProgressState::Running)
                    .then(|| serde_json::to_string(&state))
                    .transpose()?,
            ),
            AgentUpdate::Verification { report, .. } => (
                "agent_verification",
                report.summary.as_str(),
                Some(serde_json::to_string(report)?),
            ),
        };
        let entry = Entry {
            kind,
            actor: agent,
            note,
            data: data.as_deref(),
            request_id: Some(&request_id),
            claim_id: Some(&claim_id),
        };
        if let Some((_, event_id)) = replayed_event(tx, Some(id), &entry)? {
            return Ok((current, event_id));
        }
        if current.status != Status::InProgress {
            return Err(Error::Conflict("This task is not in progress."));
        }
        if let AgentUpdate::Verification {
            report,
            requirements_change_id,
            since,
        } = update
        {
            let latest = history::latest_change(tx, active_claim_event_id(tx, id)?)?;
            if latest.map(|change| change.id) != requirements_change_id {
                return Err(Error::Conflict(
                    "Requirements changed. Read get_task again, recheck all criteria, and pass requirements_change.id as requirements_change_id.",
                ));
            }
            // A successful replay still refers to the original round, even after new comments.
            if let Some(cursor) = since {
                cursor.ensure_comments_current(self, tx, id)?;
            }
            report.validate_criteria(current.criteria.len())?;
            report.validate_defect_retest(tx, id)?;
            delivery::check_links(tx, &current, &report.deliveries)?;
        }
        let event_id = insert_event(tx, id, entry)?;
        if let AgentUpdate::Verification { report, .. } = update {
            let status = if report.passed() {
                Status::InReview
            } else {
                Status::InProgress
            };
            tx.execute(
                &format!("UPDATE tasks SET status = ?2, latest_verification_id = ?3, updated_at = {NOW} WHERE id = ?1"),
                params![id, status.key(), event_id],
            )?;
        } else {
            tx.execute(
                &format!("UPDATE tasks SET updated_at = {NOW} WHERE id = ?1"),
                [id],
            )?;
        }
        Ok((task_by_id(tx, id)?, event_id))
    }
}

pub(super) fn release_assignment(
    tx: &rusqlite::Transaction<'_>,
    id: i64,
    claim_event_id: i64,
    reason: &str,
) -> Result<()> {
    if active_claim_event_id(tx, id)? != Some(claim_event_id) {
        return Err(Error::Conflict(
            "The task or its claim changed. Refresh to see its current status.",
        ));
    }
    tx.execute(
        &format!(
            "UPDATE tasks SET status = 'ready', agent = NULL, claim_id = NULL,
                  updated_at = {NOW} WHERE id = ?1"
        ),
        [id],
    )?;
    insert_event(
        tx,
        id,
        Entry {
            kind: "released",
            actor: "Human",
            note: reason,
            data: None,
            request_id: None,
            claim_id: None,
        },
    )?;
    Ok(())
}

pub(super) fn active_claim_event_id(connection: &Connection, id: i64) -> Result<Option<i64>> {
    // The claim event's numeric ID identifies the assignment without exposing its Agent UUID.
    Ok(connection
        .query_row(
            "SELECT e.id FROM tasks AS t JOIN task_events AS e ON e.request_id = t.claim_id
         WHERE t.id = ?1 AND t.status = 'in_progress' AND e.task_id = t.id AND e.kind = 'claimed'",
            [id],
            |row| row.get(0),
        )
        .optional()?)
}

pub(super) fn require_claim<'a>(
    connection: &Connection,
    task: &'a Task,
    claim_id: &str,
) -> Result<&'a str> {
    let actual: Option<String> = connection.query_row(
        "SELECT claim_id FROM tasks WHERE id = ?1",
        [task.id],
        |row| row.get(0),
    )?;
    match (actual.as_deref(), task.agent.as_deref()) {
        (Some(active), Some(agent)) if active == claim_id => Ok(agent),
        _ => Err(Error::Conflict("This claim no longer owns the task.")),
    }
}

// An older failed round can be retried after another round on the same claim.
pub(super) fn replayed_event(
    connection: &Connection,
    task_id: Option<i64>,
    entry: &Entry<'_>,
) -> Result<Option<(i64, i64)>> {
    let prior = connection
        .query_row(
            "SELECT task_id, id, (?2 IS NULL OR task_id = ?2) AND kind = ?3 AND actor = ?4 AND note = ?5
             -- Claim snapshots describe the server state at first execution, never the retry payload.
             AND (kind = 'claimed' OR data_json IS ?6) AND claim_id IS ?7
         FROM task_events WHERE request_id = ?1",
            params![
                entry.request_id,
                task_id,
                entry.kind,
                entry.actor,
                entry.note,
                entry.data,
                entry.claim_id
            ],
            |row| Ok(((row.get(0)?, row.get(1)?), row.get::<_, bool>(2)?)),
        )
        .optional()?;
    match prior {
        None => Ok(None),
        Some((id, true)) => Ok(Some(id)),
        Some((_, false)) => Err(Error::Conflict(
            "This request ID has already been used for another write.",
        )),
    }
}

pub(super) fn insert_event(connection: &Connection, id: i64, entry: Entry<'_>) -> Result<i64> {
    let event_id = connection.query_row(
        &format!("INSERT INTO task_events (task_id, kind, actor, note, data_json, request_id, claim_id, created_at)
                  VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, {NOW}) RETURNING id"),
        params![id, entry.kind, entry.actor, entry.note, entry.data, entry.request_id, entry.claim_id],
        |row| row.get(0),
    )?;
    Ok(event_id)
}
