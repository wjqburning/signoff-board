use crate::{EditTarget, Editor, Error, NOW, Priority, Result, Store, history::Changes};
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct BatchTasks {
    pub tasks: Vec<TaskVersion>,
    pub action: BatchAction,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskVersion {
    pub task_id: i64,
    pub expected_revision: i64,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BatchAction {
    Archive,
    SetPriority { priority: Priority },
    SetProject { project_id: i64 },
    RemoveProject,
}

#[derive(Debug, Serialize)]
pub struct BatchResult {
    pub changed: usize,
}

pub(super) fn archive_tasks(db: &Transaction<'_>, ids: &[i64]) -> Result<()> {
    let changed = db.execute(
        &format!(
            "UPDATE tasks SET archived_at = {NOW}, edit_revision = edit_revision + 1
                  WHERE status = 'done' AND archived_at IS NULL
                    AND id IN (SELECT value FROM json_each(?1))"
        ),
        [serde_json::to_string(ids)?],
    )?;
    if changed != ids.len() {
        return Err(Error::Conflict("Only completed tasks can be archived."));
    }
    Ok(())
}

impl Store {
    pub fn batch_tasks(&self, batch: BatchTasks) -> Result<BatchResult> {
        self.batch_edit(batch, Editor::Human)
    }

    pub fn batch_edit(&self, batch: BatchTasks, editor: Editor) -> Result<BatchResult> {
        let mut expected = HashMap::new();
        for task in batch.tasks {
            if expected
                .insert(task.task_id, task.expected_revision)
                .is_some()
            {
                return Err(Error::Invalid(
                    "Each task may only be selected once.".into(),
                ));
            }
        }
        if expected.is_empty() {
            return Err(Error::Invalid("Select at least one task.".into()));
        }

        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let project = match batch.action {
            BatchAction::SetProject { project_id } => {
                let name: String = tx
                    .query_row(
                        "SELECT name FROM projects WHERE id = ?1",
                        [project_id],
                        |r| r.get(0),
                    )
                    .optional()?
                    .ok_or(Error::ProjectNotFound(project_id))?;
                Some((project_id, name))
            }
            _ => None,
        };
        // Validate even unchanged rows under the write lock. Only actual changes get a revision.
        let mut changes = Vec::new();
        {
            let mut stmt = tx.prepare(
                "SELECT t.id, t.edit_revision, t.priority, p.id, p.name FROM tasks AS t
                 LEFT JOIN projects AS p ON p.id = t.project_id
                 WHERE t.archived_at IS NULL AND t.id IN (SELECT value FROM json_each(?1))",
            )?;
            let mut rows =
                stmt.query([serde_json::to_string(&expected.keys().collect::<Vec<_>>())?])?;
            while let Some(row) = rows.next()? {
                let id: i64 = row.get(0)?;
                if expected.remove(&id) != Some(row.get(1)?) {
                    return Err(Error::Conflict(crate::task_writes::STALE_EDIT));
                }
                let mut edits = Changes::default();
                match batch.action {
                    BatchAction::Archive => {}
                    BatchAction::SetPriority { priority } => {
                        let old = Priority::read(row, 2)?;
                        if priority == old {
                            continue;
                        }
                        edits.priority(old, priority)?;
                    }
                    BatchAction::SetProject { .. } | BatchAction::RemoveProject => {
                        let old: Option<i64> = row.get(3)?;
                        if old == project.as_ref().map(|p| p.0) {
                            continue;
                        }
                        let name: Option<String> = row.get(4)?;
                        edits.project(
                            old.zip(name.as_deref()),
                            project.as_ref().map(|(id, name)| (*id, name.as_str())),
                        );
                    }
                }
                changes.push((id, edits));
            }
        }
        if !expected.is_empty() {
            return Err(Error::Conflict(crate::task_writes::STALE_EDIT));
        }
        let ids: Vec<_> = changes.iter().map(|(id, _)| *id).collect();
        if matches!(batch.action, BatchAction::Archive) {
            archive_tasks(&tx, &ids)?;
        } else if !ids.is_empty() {
            let (assignment, value) = match batch.action {
                BatchAction::SetPriority { priority } => ("priority = ?1", Some(priority as i64)),
                BatchAction::SetProject { .. } | BatchAction::RemoveProject => (
                    "project_id = ?1, session_launch_id = CASE WHEN session_url IS NOT NULL THEN session_launch_id END",
                    project.map(|p| p.0),
                ),
                BatchAction::Archive => unreachable!(),
            };
            let count = tx.execute(
                &format!("UPDATE tasks SET {assignment}, updated_at = {NOW}, edit_revision = edit_revision + 1
                          WHERE id IN (SELECT value FROM json_each(?2))"),
                params![value, serde_json::to_string(&ids)?],
            )?;
            if count != ids.len() {
                return Err(Error::Conflict(crate::task_writes::STALE_EDIT));
            }
            for (id, edits) in changes {
                edits.save(&tx, EditTarget::Task(id), None, editor)?;
            }
        }
        tx.commit()?;
        Ok(BatchResult { changed: ids.len() })
    }
}
