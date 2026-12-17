use super::{
    AttachmentChanges, CardChanges, Editor, Entry, Error, InitialStatus, NOW, Result, Status,
    Store, Task, TaskContext, TaskDraft, TaskEditOptions, TaskPatch, TaskPlacement, TaskSource,
    attachments, ensure_project_exists, history, identifier, insert_event, replayed_event,
    requirements, source, tags, task_by_id, validate_calendar_date,
};
use rusqlite::{TransactionBehavior, params};
use serde::Serialize;
use sha2::{Digest, Sha256};

pub(super) const STALE_EDIT: &str = "The task changed. Refresh it before editing.";

impl Store {
    pub fn create(&self, title: &str, description: &str, criteria: Vec<String>) -> Result<Task> {
        self.create_task(
            TaskDraft {
                title: title.into(),
                description: description.into(),
                criteria,
            },
            None,
            TaskContext::default(),
            None,
            TaskPlacement::default(),
            AttachmentChanges::default(),
        )
    }

    pub fn create_task(
        &self,
        draft: TaskDraft,
        project_id: Option<i64>,
        context: TaskContext,
        source_url: Option<&str>,
        placement: TaskPlacement,
        attachments: AttachmentChanges,
    ) -> Result<Task> {
        let source = source_url
            .map(source::SourceLink::parse)
            .transpose()?
            .map(|link| link.source());
        self.insert_task(
            draft,
            project_id,
            context,
            (source, None),
            placement,
            attachments,
        )
    }

    pub fn create_from_source(
        &self,
        draft: TaskDraft,
        project_id: Option<i64>,
        context: TaskContext,
        source_url: &str,
        request_id: &str,
    ) -> Result<Task> {
        let source = source::SourceLink::parse(source_url)?.source();
        let request_id = identifier(request_id)?;
        self.insert_task(
            draft,
            project_id,
            context,
            (Some(source), Some((&request_id, Editor::Agent))),
            TaskPlacement::default(),
            AttachmentChanges::default(),
        )
    }

    pub fn create_agent_task(
        &self,
        draft: TaskDraft,
        project_id: Option<i64>,
        context: TaskContext,
        placement: TaskPlacement,
        request_id: &str,
    ) -> Result<Task> {
        let request_id = identifier(request_id)?;
        self.insert_task(
            draft,
            project_id,
            context,
            (None, Some((&request_id, Editor::Agent))),
            placement,
            AttachmentChanges::default(),
        )
    }

    pub(super) fn insert_task(
        &self,
        draft: TaskDraft,
        project_id: Option<i64>,
        context: TaskContext,
        (source, request_id): (Option<TaskSource>, Option<(&str, Editor)>),
        placement: TaskPlacement,
        attachments: AttachmentChanges,
    ) -> Result<Task> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id = Self::insert_task_in(
            &tx, draft, project_id, context, source, request_id, placement,
        )?;
        attachments.apply(&tx, attachments::Owner::Task(id))?;
        let task = task_by_id(&tx, id)?;
        tx.commit()?;
        Ok(task)
    }

    pub(super) fn insert_task_in(
        tx: &rusqlite::Transaction<'_>,
        draft: TaskDraft,
        project_id: Option<i64>,
        context: TaskContext,
        source: Option<TaskSource>,
        request: Option<(&str, Editor)>,
        placement: TaskPlacement,
    ) -> Result<i64> {
        let inbox = matches!(placement.status, InitialStatus::Inbox);
        if inbox
            && (project_id.is_some()
                || placement.parent_task_id.is_some()
                || placement.planned_date.is_some()
                || placement.due_date.is_some())
        {
            return Err(Error::Invalid(
                "Save scheduled, project or child tasks in Planning.".into(),
            ));
        }
        let status = match placement.status {
            InitialStatus::Inbox | InitialStatus::Planned => Status::Planned,
            InitialStatus::Ready => Status::Ready,
        };
        let draft = draft.validated(status == Status::Ready)?;
        let context = context.validated()?;
        // Compare retries against the original input even if the task has since been edited.
        let request_id = request.map(|(id, _)| id);
        let fingerprint = if request_id.is_some() {
            // Request fingerprints must stay byte-stable across schema upgrades.
            #[derive(Serialize)]
            struct RequestContext<'a> {
                branch: &'a Option<String>,
                pr_url: &'a Option<String>,
                codex_url: &'a Option<String>,
            }
            let context = RequestContext {
                branch: &context.branch,
                pr_url: &context.pr_url,
                codex_url: &context.session_url,
            };
            let input = match &source {
                Some(link) => serde_json::to_vec(&(&draft, project_id, &context, link))?,
                None => serde_json::to_vec(&(&draft, project_id, &context, &placement))?,
            };
            Some(serde_json::to_string(&Sha256::digest(input)[..])?)
        } else {
            None
        };
        let entry = Entry {
            kind: "created",
            actor: request.map_or(Editor::Human, |(_, actor)| actor).name(),
            note: if source.is_some() {
                "Task created from a source link."
            } else {
                "Task created."
            },
            data: fingerprint.as_deref(),
            request_id,
            claim_id: None,
        };
        let TaskDraft {
            title,
            description,
            criteria,
        } = draft;
        let TaskContext {
            branch,
            pr_url,
            session_url,
        } = context;
        if request_id.is_some()
            && let Some((prior, _)) = replayed_event(tx, None, &entry)?
        {
            return Ok(prior);
        }
        if let Some(pid) = project_id {
            ensure_project_exists(tx, pid)?;
        }
        if let Some(parent_id) = placement.parent_task_id
            && task_by_id(tx, parent_id)?.archived_at.is_some()
        {
            return Err(Error::Conflict(
                "An archived task cannot have new subtasks.",
            ));
        }
        for date in placement.due_date.iter().chain(&placement.planned_date) {
            validate_calendar_date(tx, date)?;
        }
        let id = tx.query_row(
            &format!(
                "INSERT INTO tasks (title, description, criteria_json, project_id, branch, pr_url, session_url,
                    source_url, status, priority, due_date, planned_date, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, {NOW}, {NOW}) RETURNING id"
            ),
            params![title, description, serde_json::to_string(&criteria)?, project_id, branch, pr_url,
                session_url, source.map(|source| source.url), status.key(), placement.priority as i64,
                placement.due_date, placement.planned_date],
            |row| row.get(0),
        )?;
        if inbox {
            tx.execute("INSERT INTO task_inbox(task_id) VALUES (?1)", [id])?;
        }
        if !placement.tags.is_empty() {
            tags::replace(tx, id, &tags::normalize(placement.tags)?)?;
        }
        if let Some(parent_id) = placement.parent_task_id {
            tx.execute(
                "INSERT INTO task_parents (child_id, parent_id) VALUES (?1, ?2)",
                params![id, parent_id],
            )?;
        }
        insert_event(tx, id, entry)?;
        Ok(id)
    }

    pub fn edit_task(
        &self,
        id: i64,
        expected_revision: i64,
        draft: Option<TaskDraft>,
        project_id: Option<i64>,
        context: TaskContext,
        options: TaskEditOptions,
    ) -> Result<Task> {
        let (title, description, criteria) = match draft {
            Some(d) => (Some(d.title), Some(d.description), Some(d.criteria)),
            None => (None, None, None),
        };
        self.patch_task(
            id,
            expected_revision,
            TaskPatch {
                title,
                description,
                criteria,
                project_id: Some(project_id),
                branch: Some(context.branch),
                pr_url: Some(context.pr_url),
                session_url: Some(context.session_url),
                tags: options.tags,
                priority: options.priority,
                schedule: options.schedule,
            },
            options.attachments,
            Editor::Human,
        )
    }

    pub fn patch_task(
        &self,
        id: i64,
        expected_revision: i64,
        patch: TaskPatch,
        attachments: AttachmentChanges,
        editor: Editor,
    ) -> Result<Task> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let edit = requirements::TaskEdit::read(&tx, id, expected_revision, patch)?;
        if matches!(editor, Editor::Agent) && edit.changes.requirements_changed() {
            return Err(Error::Conflict(
                "Request human confirmation for requirement changes.",
            ));
        }
        edit.save(tx, attachments, editor)
    }

    pub fn edit_task_card(
        &self,
        id: i64,
        expected_revision: i64,
        changes: CardChanges,
    ) -> Result<Task> {
        if changes.priority.is_none() && changes.due_date.is_none() {
            return Err(Error::Invalid(
                "Choose a priority or due date to change.".into(),
            ));
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(Some(date)) = &changes.due_date {
            validate_calendar_date(&tx, date)?;
        }
        let current = task_by_id(&tx, id)?;
        let changed = tx.execute(
            &format!("UPDATE tasks SET priority = coalesce(?3, priority),
                      due_date = CASE WHEN ?4 THEN ?5 ELSE due_date END,
                      edit_revision = edit_revision + 1, updated_at = {NOW}
                      WHERE id = ?1 AND edit_revision = ?2 AND archived_at IS NULL AND status <> 'done'"),
            params![id, expected_revision, changes.priority.map(|p| p as i64), changes.due_date.is_some(), changes.due_date.flatten()],
        )?;
        if changed != 1 {
            return Err(Error::Conflict(STALE_EDIT));
        }
        let task = task_by_id(&tx, id)?;
        history::task_changes(&current, &task)?.save_task(&tx, &task, None, Editor::Human)?;
        tx.commit()?;
        Ok(task)
    }

    pub fn set_today_plan(
        &self,
        id: i64,
        expected_revision: i64,
        date: &str,
        planned: bool,
    ) -> Result<Task> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        validate_calendar_date(&tx, date)?;
        let current = task_by_id(&tx, id)?;
        let changed = tx.execute(
            &format!("UPDATE tasks SET planned_date = ?3, edit_revision = edit_revision + 1, updated_at = {NOW}
                      WHERE id = ?1 AND edit_revision = ?2 AND archived_at IS NULL AND status <> 'done'
                        AND (?3 IS NOT NULL OR planned_date = ?4)"),
            params![id, expected_revision, planned.then_some(date), date],
        )?;
        if changed != 1 {
            return Err(Error::Conflict(
                "The task or its plan changed. Refresh and try again.",
            ));
        }
        let task = task_by_id(&tx, id)?;
        history::task_changes(&current, &task)?.save_task(&tx, &task, None, Editor::Human)?;
        tx.commit()?;
        Ok(task)
    }
}
