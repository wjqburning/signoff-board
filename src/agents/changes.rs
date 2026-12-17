//! Independent task streams use monotonically increasing IDs. Timestamps can tie,
//! and comments do not advance the task's edit revision.
use crate::{Error, Field, Result, Status, Store, Task, history, markdown};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::Digest;

const LIMIT: usize = 10;
const STALE: Error = Error::Conflict(
    "Invalid task change cursor. Read get_task or get_resume_context without since and review the latest task.",
);

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ChangeCursor {
    board: String,
    task_id: i64,
    pub(super) comment_id: i64,
    edit_id: i64,
    event_id: i64,
}

#[derive(Serialize)]
pub struct TaskChanges {
    status: Status,
    notices: Vec<Notice>,
    has_more: bool,
    change_cursor: ChangeCursor,
}

#[derive(Serialize)]
struct Notice {
    id: i64,
    actor: String,
    created_at: String,
    #[serde(flatten)]
    change: Change,
}

#[derive(Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Change {
    ReviewCommentAndReplyIfNeeded { preview: String },
    RecheckRequirements { fields: Vec<Field> },
    AddressReturn { preview: String },
    StopAfterApproval { preview: String },
    RecheckAssignment { event: String, preview: String },
}

#[derive(Serialize)]
pub struct ProgressReceipt<T = Task> {
    #[serde(flatten)]
    pub task: T,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changes: Option<TaskChanges>,
}

#[cfg(feature = "mcp")]
#[derive(Serialize)]
pub struct CompactTask {
    id: i64,
    status: Status,
    edit_revision: i64,
}

#[cfg(feature = "mcp")]
impl From<&Task> for CompactTask {
    fn from(task: &Task) -> Self {
        Self {
            id: task.id,
            status: task.status,
            edit_revision: task.edit_revision,
        }
    }
}

#[cfg(feature = "mcp")]
impl ProgressReceipt {
    pub fn compact(self) -> ProgressReceipt<CompactTask> {
        ProgressReceipt {
            task: CompactTask::from(&self.task),
            changes: self.changes,
        }
    }
}

impl ChangeCursor {
    // Validate each cursor against this task in the same snapshot as the three
    // high-water marks. A valid ID from a different task must never skip work.
    pub(crate) fn read(
        store: &Store,
        db: &Connection,
        id: i64,
        since: Option<&Self>,
    ) -> Result<(Self, Status)> {
        let board = store.board_scope_hash()?;
        if since.is_some_and(|c| c.task_id != id) {
            return Err(STALE);
        }
        let (position, status, valid) = db
            .query_row(
                "SELECT status,
                    coalesce((SELECT max(id) FROM task_comments WHERE task_id=?1),0),
                    coalesce((SELECT max(id) FROM edit_history WHERE task_id=?1),0),
                    coalesce((SELECT max(id) FROM task_events WHERE task_id=?1),0),
                    (?2=0 OR EXISTS(SELECT 1 FROM task_comments WHERE task_id=?1 AND id=?2))
                    AND (?3=0 OR EXISTS(SELECT 1 FROM edit_history WHERE task_id=?1 AND id=?3))
                    AND (?4 IS NULL OR EXISTS(SELECT 1 FROM task_events WHERE task_id=?1 AND id=?4)),
                    (SELECT token FROM board_generation WHERE id=1)
             FROM tasks WHERE id=?1",
                rusqlite::params![
                    id,
                    since.map_or(0, |c| c.comment_id),
                    since.map_or(0, |c| c.edit_id),
                    since.map(|c| c.event_id)
                ],
                |row| {
                    Ok((
                        Self {
                            board: crate::sha256_hex(board.chain_update(row.get::<_, String>(5)?)),
                            task_id: id,
                            comment_id: row.get(1)?,
                            edit_id: row.get(2)?,
                            event_id: row.get(3)?,
                        },
                        row.get::<_, String>(0)?,
                        row.get::<_, bool>(4)?,
                    ))
                },
            )
            .optional()?
            .ok_or(Error::NotFound(id))?;
        if !valid || since.is_some_and(|c| c.board != position.board) {
            return Err(STALE);
        }
        Ok((position, status.parse()?))
    }

    pub(crate) fn ensure_comments_current(
        &self,
        store: &Store,
        db: &Connection,
        id: i64,
    ) -> Result<()> {
        let (current, _) = Self::read(store, db, id, Some(self))?;
        if self.comment_id != current.comment_id {
            return Err(Error::Conflict(
                "New comments. Read get_task with compact=true and since, review all pages, then submit with the latest change_cursor.",
            ));
        }
        Ok(())
    }

    pub(crate) fn changes(
        mut self,
        store: &Store,
        db: &Connection,
        id: i64,
    ) -> Result<TaskChanges> {
        let (current, status) = Self::read(store, db, id, Some(&self))?;
        let mut notices = Vec::new();
        let mut has_more = false;
        // Read each stream independently, so a burst of comments never hides a return.
        let mut page = |position: &mut i64,
                        last: i64,
                        sql: &str,
                        parse: fn(&rusqlite::Row<'_>) -> Result<Option<Change>>|
         -> Result<()> {
            if *position == last {
                return Ok(());
            }
            let mut statement = db.prepare(sql)?;
            let mut rows = statement.query([id, *position, (LIMIT + 1) as i64])?;
            for index in 0..=LIMIT {
                let Some(row) = rows.next()? else {
                    // Also consume filtered events after the last notice in this snapshot.
                    *position = last;
                    break;
                };
                if index == LIMIT {
                    has_more = true;
                    break;
                }
                *position = row.get(0)?;
                if let Some(change) = parse(row)? {
                    notices.push(Notice {
                        id: *position,
                        actor: row.get(1)?,
                        created_at: row.get(2)?,
                        change,
                    });
                }
            }
            Ok(())
        };
        page(
            &mut self.comment_id,
            current.comment_id,
            "SELECT id,coalesce(agent,'Human'),created_at,substr(body,1,500)
             FROM task_comments WHERE task_id=?1 AND id>?2 ORDER BY id LIMIT ?3",
            |row| {
                Ok(Some(Change::ReviewCommentAndReplyIfNeeded {
                    preview: markdown::excerpt(&row.get::<_, String>(3)?, 200),
                }))
            },
        )?;
        page(
            &mut self.edit_id,
            current.edit_id,
            "SELECT id,actor,created_at,changes_json FROM edit_history
             WHERE task_id=?1 AND id>?2 ORDER BY id LIMIT ?3",
            |row| {
                let fields = history::read_edit(row)?.requirement_fields();
                Ok((!fields.is_empty()).then_some(Change::RecheckRequirements { fields }))
            },
        )?;
        page(
            &mut self.event_id,
            current.event_id,
            "SELECT id,actor,created_at,kind,substr(note,1,500) FROM task_events
             WHERE task_id=?1 AND id>?2 AND kind NOT IN ('progress','agent_verification')
             ORDER BY id LIMIT ?3",
            |row| {
                let event: String = row.get(3)?;
                let preview = markdown::excerpt(&row.get::<_, String>(4)?, 200);
                Ok(Some(match event.as_str() {
                    "returned" => Change::AddressReturn { preview },
                    "approved" => Change::StopAfterApproval { preview },
                    "released" | "canceled" | "reopened" | "claimed" | "manual_started"
                    | "manual_completed" | "marked_ready" | "planned" => {
                        Change::RecheckAssignment { event, preview }
                    }
                    _ => return Ok(None),
                }))
            },
        )?;
        Ok(TaskChanges {
            status,
            notices,
            has_more,
            change_cursor: self,
        })
    }
}

impl Store {
    pub fn check_task_changes(&self, id: i64, since: ChangeCursor) -> Result<TaskChanges> {
        let mut db = self.connect()?;
        let tx = db.transaction()?;
        since.changes(self, &tx, id)
    }
}

#[cfg(all(test, feature = "mcp"))]
mod tests {
    use super::*;

    #[test]
    fn identical_ids_on_another_board_do_not_resume_the_same_watch() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("original.sqlite3");
        let original = Store::open(&path).unwrap();
        let other = Store::open(dir.path().join("other.sqlite3")).unwrap();
        let task = original.create("Task", "", vec!["Check".into()]).unwrap();
        let second = other.create("Task", "", vec!["Check".into()]).unwrap();
        assert_eq!(task.id, second.id);
        let db = original.connect().unwrap();
        let (cursor, _) = ChangeCursor::read(&original, &db, task.id, None).unwrap();
        assert!(
            !serde_json::to_string(&cursor)
                .unwrap()
                .contains("original.sqlite3")
        );
        assert!(matches!(
            other.check_task_changes(second.id, cursor),
            Err(Error::Conflict(_))
        ));
        let (cursor, _) = ChangeCursor::read(&original, &db, task.id, None).unwrap();
        let reopened = Store::open(path).unwrap();
        assert!(
            reopened
                .check_task_changes(task.id, cursor)
                .unwrap()
                .notices
                .is_empty()
        );
    }
}
