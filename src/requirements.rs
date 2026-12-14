use super::{
    AttachmentChanges, Editor, Error, NOW, Result, Status, Store, Task, TaskContext, TaskDraft,
    TaskPatch, attachments, history, identifier, project_by_id, require_claim, tags, task_by_id,
    validate_calendar_date,
};
use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use serde::Deserialize;
use std::fmt::Write;

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct AgentTaskEdit {
    pub task_id: i64,
    pub expected_revision: i64,
    /// Required to change requirements during an agent assignment, including pending review.
    pub claim_id: Option<String>,
    pub changes: TaskPatch,
}

impl From<&Task> for TaskDraft {
    fn from(task: &Task) -> Self {
        Self {
            title: task.title.clone(),
            description: task.description.clone(),
            criteria: task.criteria.clone(),
        }
    }
}

pub(super) struct TaskEdit {
    current: Task,
    next: Task,
    pub(super) changes: history::Changes,
}

impl TaskEdit {
    pub(super) fn read(db: &Connection, id: i64, revision: i64, patch: TaskPatch) -> Result<Self> {
        let current = task_by_id(db, id)?;
        if current.archived_at.is_some() {
            return Err(Error::Conflict("This task is archived."));
        }
        if current.edit_revision != revision {
            return Err(Error::Conflict(
                "The task was edited elsewhere. Reopen it before editing.",
            ));
        }
        let mut next = current.clone();
        if let Some(project) = patch.project_id {
            next.project = project.map(|id| project_by_id(db, id)).transpose()?;
        }
        next.context = TaskContext {
            branch: patch.branch.unwrap_or(next.context.branch),
            pr_url: patch.pr_url.unwrap_or(next.context.pr_url),
            session_url: patch.session_url.unwrap_or(next.context.session_url),
        }
        .validated()?;
        if patch.title.is_some() || patch.description.is_some() || patch.criteria.is_some() {
            let draft = TaskDraft {
                title: patch.title.unwrap_or(next.title),
                description: patch.description.unwrap_or(next.description),
                criteria: patch.criteria.unwrap_or(next.criteria),
            }
            .validated(current.status == Status::Ready || current.agent.is_some())?;
            next.title = draft.title;
            next.description = draft.description;
            next.criteria = draft.criteria;
        }
        next.priority = patch.priority.unwrap_or(current.priority);
        let schedule = patch.schedule.unwrap_or_default();
        next.due_date = schedule.due_date.unwrap_or(next.due_date);
        next.planned_date = schedule.planned_date.unwrap_or(next.planned_date);
        for date in next.due_date.iter().chain(&next.planned_date) {
            validate_calendar_date(db, date)?;
        }
        if let Some(tags) = patch.tags {
            next.tags = tags::normalize(tags)?;
        }
        let changes = history::task_changes(&current, &next)?;
        Ok(Self {
            current,
            next,
            changes,
        })
    }

    // Ready can be claimed and released while a client is still displaying the same form.
    fn ready_claim_generation(&self, db: &Connection) -> Result<Option<i64>> {
        if self.current.status != Status::Ready {
            return Ok(None);
        }
        Ok(db.query_row(
            "SELECT max(id) FROM task_events WHERE task_id = ?1 AND kind = 'claimed'",
            [self.current.id],
            |row| row.get(0),
        )?)
    }

    fn needs_recheck(&self, editor: Editor) -> bool {
        self.current.status == Status::InReview
            && (self.current.criteria != self.next.criteria
                || (matches!(editor, Editor::Agent) && self.changes.requirements_changed()))
    }

    fn message(&self) -> String {
        let task = &self.current;
        let mut message = format!(
            "Change agreed requirements? / 确认修改任务要求？\n#{} {:?} · {} · revision {}",
            task.id,
            task.title,
            task.status.key(),
            task.edit_revision
        );
        for change in &self.changes.0 {
            let label = match change.field {
                super::Field::Title => "Title / 标题".to_owned(),
                super::Field::Description => "Description / 描述".to_owned(),
                super::Field::Criteria => "Acceptance criteria / 验收条件".to_owned(),
                field => format!("{field:?}"),
            };
            write!(
                message,
                "\n\n{label}\n− Before / 原内容\n{}\n+ After / 修改后\n{}",
                change.before, change.after
            )
            .unwrap();
        }
        if self.needs_recheck(Editor::Agent) {
            message.push_str("\n\nReturns this submission to Ready for new verification.\n当前验收将退回待领取，需要重新验证。");
        }
        message
    }

    pub(super) fn save(
        self,
        tx: Transaction<'_>,
        attachments: AttachmentChanges,
        editor: Editor,
    ) -> Result<Task> {
        let next = &self.next;
        let id = next.id;
        tx.execute(
            &format!(
                "UPDATE tasks SET title = ?2, description = ?3, criteria_json = ?4,
                 project_id = ?5, branch = ?6, pr_url = ?7, session_url = ?8, priority = ?9, due_date = ?10, planned_date = ?11,
                 session_launch_id = CASE WHEN session_url IS NOT NULL AND session_url IS ?8
                                   THEN session_launch_id ELSE NULL END,
                 edit_revision = edit_revision + 1, updated_at = {NOW} WHERE id = ?1"
            ),
            params![
                id, next.title, next.description, serde_json::to_string(&next.criteria)?,
                next.project.as_ref().map(|p| p.id), next.context.branch, next.context.pr_url,
                next.context.session_url, next.priority as i64, next.due_date, next.planned_date,
            ],
        )?;
        if self.needs_recheck(editor) {
            super::apply_review(
                &tx,
                id,
                super::Decision::Return,
                "Requirements changed. Verify the updated requirements again.",
                editor,
            )?;
        }
        if next.tags != self.current.tags {
            tags::replace(&tx, id, &next.tags)?;
        }
        let old_files = (!attachments.add.is_empty() || !attachments.remove.is_empty())
            .then(|| attachments::list(&tx, Some(id), None))
            .transpose()?;
        attachments.apply(&tx, attachments::Owner::Task(id))?;
        let task = task_by_id(&tx, id)?;
        self.changes
            .save_task(&tx, &task, old_files.as_deref(), editor)?;
        tx.commit()?;
        Ok(task)
    }
}

impl AgentTaskEdit {
    fn read(&self, db: &Connection) -> Result<TaskEdit> {
        let edit = TaskEdit::read(
            db,
            self.task_id,
            self.expected_revision,
            self.changes.clone(),
        )?;
        let task = &edit.current;
        let assigned =
            task.agent.is_some() && matches!(task.status, Status::InProgress | Status::InReview);
        if let Some(id) = &self.claim_id {
            if !assigned {
                return Err(Error::Conflict("This claim no longer owns the task."));
            }
            require_claim(db, task, &identifier(id)?)?;
        } else if assigned && edit.changes.requirements_changed() {
            return Err(Error::Conflict(
                "Provide the current claim_id to change assigned task requirements.",
            ));
        }
        Ok(edit)
    }
}

impl Store {
    pub async fn edit_task_as_agent<F>(
        &self,
        mut request: AgentTaskEdit,
        confirm: impl FnOnce(String) -> F,
    ) -> Result<Task>
    where
        F: Future<Output = Result<()>>,
    {
        request.changes.schedule = request
            .changes
            .schedule
            .filter(|s| *s != Default::default());
        if request.changes == TaskPatch::default() {
            return Err(Error::Conflict("Specify task changes."));
        }
        let (preview, last_claim) = {
            let mut db = self.connect()?;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let edit = request.read(&tx)?;
            if !edit.changes.requirements_changed() {
                return edit.save(tx, AttachmentChanges::default(), Editor::Agent);
            }
            let last_claim = edit.ready_claim_generation(&tx)?;
            (edit, last_claim)
        };
        confirm(preview.message()).await?;

        // A claim, release or review can change ownership without incrementing edit_revision.
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let edit = request.read(&tx)?;
        if preview.current.status != edit.current.status
            || preview.current.latest_verification_id != edit.current.latest_verification_id
            || preview.current.project != edit.current.project
            || preview.next.project != edit.next.project
            || preview.changes != edit.changes
            || last_claim != edit.ready_claim_generation(&tx)?
        {
            return Err(Error::Conflict(
                "The task changed. Read it again and request confirmation.",
            ));
        }
        edit.save(tx, AttachmentChanges::default(), Editor::Agent)
    }
}

#[cfg(all(test, feature = "mcp"))]
#[tokio::test]
async fn assignment_changes_invalidate_pending_requirement_consent() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path().join("consent.sqlite3"))?;
    let task = store.create("Original", "", vec!["A".into()])?;
    let proposal = |claim_id| AgentTaskEdit {
        task_id: task.id,
        expected_revision: task.edit_revision,
        changes: TaskPatch {
            title: Some("Revised".into()),
            ..Default::default()
        },
        claim_id,
    };
    let release = || -> Result<()> {
        let event = store.detail(task.id, None)?.active_claim_event_id.unwrap();
        store.release_claim(task.id, event, "Paused")?;
        Ok(())
    };
    let ready = store
        .edit_task_as_agent(proposal(None), |_| async {
            store.claim(task.id, "First", &uuid::Uuid::new_v4().to_string())?;
            release()
        })
        .await;
    assert!(matches!(ready, Err(Error::Conflict(_))));
    let claim = uuid::Uuid::new_v4().to_string();
    store.claim(task.id, "First", &claim)?;
    let assigned = store
        .edit_task_as_agent(proposal(Some(claim)), |_| async {
            release()?;
            store.claim(task.id, "Second", &uuid::Uuid::new_v4().to_string())?;
            Ok(())
        })
        .await;
    assert!(matches!(assigned, Err(Error::Conflict(_))));
    let detail = store.detail(task.id, None)?;
    assert_eq!(detail.task.agent.as_deref(), Some("Second"));
    assert_eq!(detail.task.title, "Original");
    assert_eq!(detail.task.edit_revision, task.edit_revision);
    assert!(detail.requirements_change.is_none());
    Ok(())
}
