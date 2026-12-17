use crate::{
    Attachment, Error, NOW, Page, Result, Store, Upload, attachments, identifier, required,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum CommentReference {
    Event(i64),
    Edit(i64),
    Comment(i64),
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct CommentDraft {
    pub task_id: i64,
    /// New UUID v4 for each comment. Reuse on retry.
    pub request_id: String,
    /// Markdown, up to 8000 characters.
    pub body: String,
    /// One earlier event, edit or comment on this task.
    pub reference: Option<CommentReference>,
    /// File names and base64 data only, never local paths.
    #[serde(default)]
    pub files: Vec<Upload>,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct HandoffStamp {
    pub claim_id: String,
    pub expected_revision: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandoffSummary {
    pub(crate) comment_id: i64,
    agent: String,
    created_at: String,
    revision: i64,
    needs_review: bool,
    pub body: String,
}

pub(crate) fn latest_handoff(
    db: &Connection,
    task: &crate::Task,
    recent: Option<&Page<TaskComment>>,
) -> Result<Option<HandoffSummary>> {
    let summary = |comment_id, agent, created_at, revision, body| HandoffSummary {
        comment_id,
        agent,
        created_at,
        revision,
        needs_review: revision != task.edit_revision,
        body,
    };
    // The detail view already read comments newest first in this transaction.
    if let Some(page) = recent {
        for comment in &page.items {
            if let Some(revision) = comment.handoff_revision {
                let agent = comment
                    .agent
                    .clone()
                    .ok_or(Error::Conflict("Missing handoff author."))?;
                return Ok(Some(summary(
                    comment.id,
                    agent,
                    comment.created_at.clone(),
                    revision,
                    comment.body.clone(),
                )));
            }
        }
        if page.next_before_id.is_none() {
            return Ok(None);
        }
    }
    Ok(db
        .query_row(
            "SELECT id, agent, created_at, handoff_revision, body FROM task_comments
         WHERE task_id=?1 AND handoff_revision IS NOT NULL ORDER BY id DESC LIMIT 1",
            [task.id],
            |row| {
                Ok(summary(
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?)
}

#[derive(Serialize)]
pub struct CommentReceipt {
    pub id: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Quote {
    pub target: CommentReference,
    pub actor: String,
    pub created_at: String,
    pub excerpt: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TaskComment {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff_revision: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_session_url: Option<String>,
    pub id: i64,
    pub agent: Option<String>,
    pub created_at: String,
    pub body: String,
    pub reference: Option<Quote>,
    pub attachments: Vec<Attachment>,
}

impl Store {
    pub fn add_task_comment(
        &self,
        draft: CommentDraft,
        agent: Option<&str>,
    ) -> Result<CommentReceipt> {
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let receipt = insert(&tx, draft, agent, None, None)?;
        tx.commit()?;
        Ok(receipt)
    }

    pub fn add_handoff(
        &self,
        draft: CommentDraft,
        agent: &str,
        stamp: HandoffStamp,
    ) -> Result<CommentReceipt> {
        let claim = identifier(&stamp.claim_id)?;
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = crate::task_by_id(&tx, draft.task_id)?;
        if crate::require_claim(&tx, &task, &claim)? != agent.trim()
            || task.status != crate::Status::InProgress
        {
            return Err(Error::Conflict(
                "Only the current claimant can write a handoff.",
            ));
        }
        if task.edit_revision != stamp.expected_revision {
            return Err(Error::Conflict(
                "Task changed. Read it again before writing the handoff.",
            ));
        }
        let receipt = insert(&tx, draft, Some(agent), None, Some(task.edit_revision))?;
        tx.commit()?;
        Ok(receipt)
    }

    pub fn list_task_comments(&self, task: i64, before: Option<i64>) -> Result<Page<TaskComment>> {
        let mut db = self.connect()?;
        let tx = db.transaction()?;
        archived(&tx, task)?;
        page(&tx, task, before)
    }
}

pub(crate) fn insert(
    tx: &rusqlite::Transaction<'_>,
    draft: CommentDraft,
    agent: Option<&str>,
    previous_session_url: Option<&str>,
    handoff_revision: Option<i64>,
) -> Result<CommentReceipt> {
    let agent = agent
        .map(|name| required(name.trim(), "Agent name", 120))
        .transpose()?;
    let request_id = identifier(&draft.request_id)?;
    let body = required(&draft.body, "Comment", 8000)?;
    if handoff_revision.is_some() {
        // Only probe the unique request_id index for possible credentials in this bounded note.
        let text = format!("{} {}", body, agent.as_deref().unwrap_or_default()).replace('-', "");
        let candidates: Vec<_> = text
            .as_bytes()
            .windows(32)
            .filter(|bytes| bytes[12] == b'4')
            .filter_map(|bytes| uuid::Uuid::try_parse_ascii(bytes).ok())
            .map(|id| id.to_string())
            .collect();
        if !candidates.is_empty()
            && tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM task_events WHERE kind='claimed'
             AND request_id IN (SELECT value FROM json_each(?1)))",
                [serde_json::to_string(&candidates)?],
                |row| row.get::<_, bool>(0),
            )?
        {
            return Err(Error::Conflict(
                "Remove claim credentials from the handoff.",
            ));
        }
    }
    let task = draft.task_id;
    let mut hash = Sha256::new();
    hash.update(serde_json::to_vec(&(task, &agent, &body, draft.reference))?);
    // Hash fixed-size digests so retry checks don't copy or reread attachment blobs.
    for file in &draft.files {
        hash.update(Sha256::digest(file.name.as_bytes()));
        hash.update(Sha256::digest(file.data.as_bytes()));
    }
    let hash = hash.finalize();
    if let Some((id, matches)) = tx
        .query_row(
            "SELECT id, request_hash = ?2 AND previous_session_url IS ?3 AND handoff_revision IS ?4 FROM task_comments WHERE request_id = ?1",
            params![request_id, &hash[..], previous_session_url, handoff_revision],
            |row| Ok((row.get(0)?, row.get::<_, bool>(1)?)),
        )
        .optional()?
    {
        return if matches {
            Ok(CommentReceipt { id })
        } else {
            Err(Error::Conflict(
                "Request ID already used for another comment.",
            ))
        };
    }
    if archived(tx, task)? {
        return Err(Error::Conflict("Restore the task before commenting."));
    }
    let (event, edit, reply) = match draft.reference {
        Some(CommentReference::Event(id)) => (Some(id), None, None),
        Some(CommentReference::Edit(id)) => (None, Some(id), None),
        Some(CommentReference::Comment(id)) => (None, None, Some(id)),
        None => (None, None, None),
    };
    let written = tx.execute(
        &format!("INSERT INTO task_comments(task_id,agent,body,created_at,request_id,request_hash,event_id,edit_id,reply_id,previous_session_url,handoff_revision)
            SELECT ?1,?2,?3,{NOW},?4,?5,?6,?7,?8,?9,?10
            WHERE (?6 IS NULL OR EXISTS(SELECT 1 FROM task_events WHERE task_id=?1 AND id=?6))
              AND (?7 IS NULL OR EXISTS(SELECT 1 FROM edit_history WHERE task_id=?1 AND id=?7))
              AND (?8 IS NULL OR EXISTS(SELECT 1 FROM task_comments WHERE task_id=?1 AND id=?8))"),
        params![task, agent, body, request_id, &hash[..], event, edit, reply, previous_session_url, handoff_revision],
    )?;
    if written == 0 {
        return Err(Error::Conflict("Reference not found on this task."));
    }
    let id = tx.last_insert_rowid();
    attachments::insert_files(
        tx,
        attachments::Owner::Task(task),
        Some(id),
        &[],
        draft.files,
    )?;
    Ok(CommentReceipt { id })
}

fn archived(db: &Connection, task: i64) -> Result<bool> {
    db.query_row(
        "SELECT archived_at IS NOT NULL FROM tasks WHERE id=?1",
        [task],
        |r| r.get(0),
    )
    .optional()?
    .ok_or(Error::NotFound(task))
}

pub(crate) fn count_since(
    db: &Connection,
    task_id: i64,
    recent: &Page<TaskComment>,
    after: i64,
) -> Result<usize> {
    // Only count in SQLite when the newest page does not reach the snapshot.
    if recent.next_before_id.is_some_and(|oldest| oldest > after) {
        return Ok(db.query_row(
            "SELECT count(*) FROM task_comments WHERE task_id = ?1 AND id > ?2",
            params![task_id, after],
            |row| row.get(0),
        )?);
    }
    Ok(recent.items.partition_point(|comment| comment.id > after))
}

pub(crate) fn page(db: &Connection, task: i64, before: Option<i64>) -> Result<Page<TaskComment>> {
    const LIMIT: usize = 10;
    let mut statement = db.prepare(
        "SELECT c.id,c.agent,c.created_at,c.body,c.event_id,c.edit_id,c.reply_id,
                coalesce(e.actor,h.actor,r.agent,'Human'),coalesce(e.created_at,h.created_at,r.created_at),
                substr(coalesce(nullif(e.note,''),e.kind,
                    json_extract(h.changes_json,'$[0].field') || ': ' ||
                    substr(json_extract(h.changes_json,'$[0].before'),1,90) || ' → ' ||
                    substr(json_extract(h.changes_json,'$[0].after'),1,90),r.body),1,240),c.previous_session_url,c.handoff_revision
         FROM task_comments c
         LEFT JOIN task_events e ON e.id=c.event_id AND e.task_id=c.task_id
         LEFT JOIN edit_history h ON h.id=c.edit_id AND h.task_id=c.task_id
         LEFT JOIN task_comments r ON r.id=c.reply_id AND r.task_id=c.task_id
         WHERE c.task_id=?1 AND c.id < ?2 ORDER BY c.id DESC LIMIT ?3",
    )?;
    let before = before.unwrap_or(i64::MAX);
    let items = statement
        .query_map(params![task, before, (LIMIT + 1) as i64], |row| {
            let target = row
                .get::<_, Option<i64>>(4)?
                .map(CommentReference::Event)
                .or(row.get::<_, Option<i64>>(5)?.map(CommentReference::Edit))
                .or(row.get::<_, Option<i64>>(6)?.map(CommentReference::Comment));
            let reference = match target {
                Some(target) => Some(Quote {
                    target,
                    actor: row.get(7)?,
                    created_at: row.get(8)?,
                    excerpt: row.get(9)?,
                }),
                None => None,
            };
            Ok(TaskComment {
                previous_session_url: row.get(10)?,
                handoff_revision: row.get(11)?,
                id: row.get(0)?,
                agent: row.get(1)?,
                created_at: row.get(2)?,
                body: row.get(3)?,
                reference,
                attachments: vec![],
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut page = Page::from_rows(items, LIMIT, |comment| comment.id);
    // The page is a contiguous range of this task's comments. Fetch metadata in one scan.
    if let Some(last) = page.items.last() {
        let mut files = db.prepare(
            "SELECT comment_id,id,name,length(content) FROM attachments
             WHERE task_id=?1 AND comment_id >= ?2 AND comment_id < ?3 ORDER BY comment_id, id",
        )?;
        let mut rows = files.query(params![task, last.id, before])?;
        while let Some(row) = rows.next()? {
            let comment: i64 = row.get(0)?;
            if let Some(item) = page.items.iter_mut().find(|item| item.id == comment) {
                item.attachments.push(Attachment {
                    id: row.get(1)?,
                    name: row.get(2)?,
                    size: row.get::<_, u32>(3)? as usize,
                    defect_id: None,
                });
            }
        }
    }
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AttachmentChanges, TaskAction, TaskContext, TaskEditOptions};

    fn comment(task_id: i64, reference: Option<CommentReference>) -> CommentDraft {
        CommentDraft {
            task_id,
            request_id: uuid::Uuid::new_v4().to_string(),
            body: "**Reproduced**".into(),
            files: vec![],
            reference,
        }
    }

    #[test]
    fn discussion_is_append_only_atomic_and_independent_of_the_workflow() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("comments.db")).unwrap();
        let task = store.create("Task", "", vec!["Test".into()]).unwrap();
        let other = store.create("Other", "", vec!["Test".into()]).unwrap();
        let event = store.detail(task.id, None).unwrap().events.items[0].id;
        let target = Some(CommentReference::Event(event));
        assert!(
            store
                .add_task_comment(comment(other.id, target), None)
                .is_err()
        );
        let request = uuid::Uuid::new_v4().to_string();
        let draft = || CommentDraft {
            request_id: request.clone(),
            files: vec![Upload {
                name: "test.log".into(),
                data: "YWJj".into(),
            }],
            ..comment(task.id, target)
        };
        let mut invalid = draft();
        invalid.files.push(Upload {
            name: "bad".into(),
            data: "!".into(),
        });
        assert!(store.add_task_comment(invalid, None).is_err());
        assert!(
            store
                .list_task_comments(task.id, None)
                .unwrap()
                .items
                .is_empty()
        );
        let first = store.add_task_comment(draft(), None).unwrap();
        assert_eq!(store.add_task_comment(draft(), None).unwrap().id, first.id);
        let mut changed = draft();
        changed.files[0].data = "ZA==".into();
        assert!(store.add_task_comment(changed, None).is_err());
        assert!(store.add_task_comment(draft(), Some("Bot")).is_err());

        let reply = Some(CommentReference::Comment(first.id));
        assert!(
            store
                .add_task_comment(comment(other.id, reply), Some("Bot"))
                .is_err()
        );
        store
            .add_task_comment(comment(task.id, reply), Some("Bot"))
            .unwrap();
        let detail = store.detail(task.id, None).unwrap();
        assert_eq!(detail.task.edit_revision, task.edit_revision);
        assert_eq!(detail.task.status, task.status);
        assert_eq!(detail.events.items.len(), 1);
        assert!(detail.attachments.is_empty());
        let comments = detail.comments.items;
        assert_eq!(comments.len(), 2);
        assert_eq!(comments[0].agent.as_deref(), Some("Bot"));
        assert_eq!(
            comments[0].reference.as_ref().unwrap().excerpt,
            comments[1].body
        );
        let file = comments[1].attachments[0].id;
        assert_eq!(store.read_attachment(file, 3).unwrap().data, "YWJj");
        assert!(
            store
                .edit_task(
                    task.id,
                    task.edit_revision,
                    None,
                    None,
                    TaskContext::default(),
                    TaskEditOptions {
                        attachments: AttachmentChanges {
                            add: vec![],
                            remove: vec![file]
                        },
                        ..Default::default()
                    }
                )
                .is_err()
        );
        let started = store
            .advance_task(task.id, task.edit_revision, TaskAction::Start)
            .unwrap();
        store
            .advance_task(task.id, started.edit_revision, TaskAction::Complete)
            .unwrap();
        let archived = store
            .archive_task(
                task.id,
                store.detail(task.id, None).unwrap().task.edit_revision,
            )
            .unwrap();
        assert!(
            store
                .add_task_comment(comment(task.id, None), None)
                .is_err()
        );
        assert_eq!(
            store.list_task_comments(task.id, None).unwrap().items.len(),
            2
        );
        store
            .delete_archived_task(task.id, archived.edit_revision)
            .unwrap();
        assert!(store.read_attachment(file, 3).is_err());
    }

    #[test]
    fn pages_and_edit_references_stay_on_the_same_task() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("pages.db")).unwrap();
        let task = store.create("Example", "", vec!["Test".into()]).unwrap();
        let other = store.create("Other", "", vec!["Test".into()]).unwrap();
        store
            .edit_task_card(
                task.id,
                task.edit_revision,
                crate::CardChanges {
                    priority: Some(crate::Priority::High),
                    due_date: None,
                },
            )
            .unwrap();
        let edit = store
            .edit_history(crate::EditTarget::Task(task.id), None)
            .unwrap()
            .items[0]
            .id;
        let target = Some(CommentReference::Edit(edit));
        assert!(
            store
                .add_task_comment(comment(other.id, target), None)
                .is_err()
        );
        for _ in 0..11 {
            store
                .add_task_comment(comment(task.id, target), None)
                .unwrap();
        }
        let first = store.list_task_comments(task.id, None).unwrap();
        let second = store
            .list_task_comments(task.id, first.next_before_id)
            .unwrap();
        assert_eq!(first.items.len(), 10);
        assert_eq!(second.items.len(), 1);
        assert!(first.items.last().unwrap().id > second.items[0].id);
        assert!(second.next_before_id.is_none());
        assert!(
            second.items[0]
                .reference
                .as_ref()
                .unwrap()
                .excerpt
                .contains("priority")
        );
    }
}
