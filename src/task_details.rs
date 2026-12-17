use super::{
    EVENT_PAGE_SIZE, Error, PROJECT_FIELDS, PROJECT_TASK_COUNT, Page, Priority, ProgressState,
    Result, Status, Store, Task, TaskContext, TaskDetail, TaskEvent, VERIFICATION_PAGE_SIZE,
    Verification, active_claim_event_id, attachments, column_error, comments, comparison,
    dashboard, delivery, eligible_retest, git_links, history, planning, read_project, source, tags,
    task_relations, verification,
};
#[cfg(feature = "mcp")]
use crate::agents::changes::{ChangeCursor, TaskChanges};
use rusqlite::{Connection, OptionalExtension, params};

impl TaskDetail {
    // The dedicated latest verification also carries current delivery reminders.
    // Keep that version and reference it from the timeline, never the reverse.
    pub fn deduplicate_events(mut self) -> Self {
        let shared: std::collections::HashSet<_> = self
            .latest_verification
            .iter()
            .chain(&self.latest_return)
            .chain(&self.latest_release)
            .chain(
                self.earlier_verifications
                    .iter()
                    .flat_map(|page| &page.items),
            )
            .map(|event| event.id)
            .collect();
        if self
            .events
            .items
            .iter()
            .any(|event| shared.contains(&event.id))
        {
            self.event_order = self.events.items.iter().map(|event| event.id).collect();
            self.events
                .items
                .retain(|event| !shared.contains(&event.id));
        }
        self
    }
}

impl Store {
    pub fn detail(&self, id: i64, before_event_id: Option<i64>) -> Result<TaskDetail> {
        self.detail_at_depth(id, before_event_id, 1, 0)
    }

    pub(crate) fn detail_at_depth(
        &self,
        id: i64,
        before_event_id: Option<i64>,
        activity_pages: u16,
        verification_pages: u16,
    ) -> Result<TaskDetail> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        Self::read_detail(&tx, id, before_event_id, activity_pages, verification_pages)
    }

    #[cfg(feature = "mcp")]
    pub fn agent_detail(&self, id: i64) -> Result<impl serde::Serialize> {
        #[derive(serde::Serialize)]
        struct AgentDetail {
            #[serde(flatten)]
            detail: TaskDetail,
            change_cursor: ChangeCursor,
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        let detail = Self::read_detail(&tx, id, None, 1, 0)?;
        Ok(AgentDetail {
            detail: detail.deduplicate_events(),
            change_cursor: ChangeCursor::read(self, &tx, id, None)?.0,
        })
    }

    fn read_detail(
        tx: &Connection,
        id: i64,
        before_event_id: Option<i64>,
        activity_pages: u16,
        verification_pages: u16,
    ) -> Result<TaskDetail> {
        let task = task_by_id(tx, id)?;
        let active_claim_event_id = active_claim_event_id(tx, id)?;
        let events = event_page(
            tx,
            id,
            before_event_id,
            None,
            EVENT_PAGE_SIZE * usize::from(activity_pages.max(1)),
        )?;
        // Older pages cannot establish what happened most recently.
        let first_page = before_event_id.is_none().then_some(&events);
        let latest = LatestEvents::read(tx, &task, first_page)?;
        let mut latest_verification = latest.verification;
        let latest_return = latest.returned;
        let earlier_progress = latest.progress.filter(|_| {
            first_page.is_some() && matches!(task.status, Status::InProgress | Status::Ready)
        });
        let return_items = verification::return_items(tx, id, latest_return.as_ref())?;
        let comparison = comparison::compare(
            tx,
            id,
            latest_verification.as_ref(),
            latest_return.as_ref().filter(|_| !return_items.is_empty()),
        )?;
        let can_close_defect = task.status == Status::InReview
            && eligible_retest(tx, id, latest_verification.as_ref())?.is_some();
        if let Some(event) = &mut latest_verification {
            event.delivery_reminders = delivery::reports::reminders(tx, &task, event)?;
        }
        let earlier_verifications = latest_verification
            .as_ref()
            .filter(|_| verification_pages > 0)
            .map(|event| {
                event_page(
                    tx,
                    id,
                    Some(event.id),
                    Some("agent_verification"),
                    VERIFICATION_PAGE_SIZE * usize::from(verification_pages),
                )
            })
            .transpose()?;
        let comments = comments::page(tx, id, None)?;
        let comments_since_verification = latest_verification
            .as_ref()
            .and_then(|event| event.verification_brief.as_ref()?.last_comment_id)
            .map(|after| comments::count_since(tx, id, &comments, after))
            .transpose()?;
        Ok(TaskDetail {
            comments_since_verification,
            handoff_summary: comments::latest_handoff(tx, &task, Some(&comments))?,
            agent_activity: dashboard::activities(tx, &[id])?.remove(&id),
            git_links: git_links::list(tx, id)?,
            comments,
            recurrence: planning::recurrence::for_task(tx, id)?,
            proposal: planning::proposal(tx, id)?,
            attachments: attachments::list(tx, Some(id), task.defect_id)?,
            active_claim_event_id,
            requirements_change: history::latest_change(tx, active_claim_event_id)?,
            task,
            relations: task_relations(tx, id)?,
            event_order: Vec::new(),
            events,
            earlier_progress,
            latest_verification,
            latest_return,
            return_items,
            comparison,
            can_close_defect,
            latest_release: latest.released,
            earlier_verifications,
        })
    }

    /// Read the current verification context without serializing the entire activity feed.
    #[cfg(feature = "mcp")]
    pub fn verification_context(
        &self,
        id: i64,
        since: Option<ChangeCursor>,
    ) -> Result<impl serde::Serialize> {
        #[derive(serde::Serialize)]
        struct Context {
            #[serde(skip_serializing_if = "Option::is_none")]
            changes: Option<TaskChanges>,
            task: Task,
            relations: crate::TaskRelations,
            git_links: Vec<crate::GitLink>,
            active_claim_event_id: Option<i64>,
            requirements_change: Option<crate::RequirementsChange>,
            latest_return: Option<ReturnRef>,
            return_items: Vec<String>,
            latest_verification: Option<Round>,
        }
        #[derive(serde::Serialize)]
        struct ReturnRef {
            id: i64,
        }
        #[derive(serde::Serialize)]
        struct Round {
            id: i64,
            actor: String,
            created_at: String,
            verification: Verification,
            verification_criteria: Option<Vec<String>>,
            verification_brief: Option<crate::VerificationBrief>,
            delivery_environments: Vec<crate::EnvironmentRecord>,
            delivery_reminders: Vec<crate::ReportReminder>,
        }
        let mut db = self.connect()?;
        let tx = db.transaction()?;
        let task = task_by_id(&tx, id)?;
        let claim = active_claim_event_id(&tx, id)?;
        let latest = LatestEvents::read(&tx, &task, None)?;
        let latest_verification = latest
            .verification
            .map(|event| -> Result<Round> {
                let delivery_reminders = delivery::reports::reminders(&tx, &task, &event)?;
                Ok(Round {
                    id: event.id,
                    actor: event.actor,
                    created_at: event.created_at,
                    verification: event
                        .verification
                        .ok_or(Error::Conflict("Missing verification."))?,
                    verification_criteria: event.verification_criteria,
                    verification_brief: event.verification_brief,
                    delivery_environments: event.delivery_environments,
                    delivery_reminders,
                })
            })
            .transpose()?;
        Ok(Context {
            changes: since
                .map(|cursor| cursor.changes(self, &tx, id))
                .transpose()?,
            task,
            relations: task_relations(&tx, id)?,
            git_links: git_links::list(&tx, id)?,
            active_claim_event_id: claim,
            requirements_change: history::latest_change(&tx, claim)?,
            latest_return: latest
                .returned
                .as_ref()
                .map(|event| ReturnRef { id: event.id }),
            return_items: verification::return_items(&tx, id, latest.returned.as_ref())?,
            latest_verification,
        })
    }

    #[cfg(feature = "mcp")]
    pub fn earlier_events(&self, id: i64, before: i64) -> Result<Page<TaskEvent>> {
        let mut db = self.connect()?;
        let tx = db.transaction()?;
        if !tx
            .prepare("SELECT 1 FROM tasks WHERE id=?1")?
            .exists([id])?
        {
            return Err(Error::NotFound(id));
        }
        event_page(&tx, id, Some(before), None, EVENT_PAGE_SIZE)
    }

    pub fn verification_history(&self, id: i64, before_event_id: i64) -> Result<Page<TaskEvent>> {
        event_page(
            &self.connect()?,
            id,
            Some(before_event_id),
            Some("agent_verification"),
            VERIFICATION_PAGE_SIZE,
        )
    }
}

fn event_page(
    connection: &Connection,
    task_id: i64,
    before_event_id: Option<i64>,
    kind: Option<&str>,
    page_size: usize,
) -> Result<Page<TaskEvent>> {
    let mut statement = connection.prepare(&format!(
        "SELECT {EVENT_COLUMNS} FROM task_events
         WHERE task_id = ?1 AND id < ?2 AND (?3 IS NULL OR kind = ?3)
         ORDER BY id DESC LIMIT ?4"
    ))?;
    let items = statement
        .query_map(
            params![
                task_id,
                before_event_id.unwrap_or(i64::MAX),
                kind,
                (page_size + 1) as i64
            ],
            read_event,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Page::from_rows(items, page_size, |event| event.id))
}

#[derive(Default)]
pub(super) struct LatestEvents {
    pub(super) returned: Option<TaskEvent>,
    pub(super) released: Option<TaskEvent>,
    pub(super) progress: Option<TaskEvent>,
    pub(super) verification: Option<TaskEvent>,
}

impl LatestEvents {
    pub(super) fn read(
        db: &Connection,
        task: &Task,
        first_page: Option<&Page<TaskEvent>>,
    ) -> Result<Self> {
        let mut latest = Self::default();
        let mut need_progress = true;
        if let Some(page) = first_page {
            let find = |kind: &str| page.items.iter().find(|e| e.kind == kind);
            latest.returned = find("returned").cloned();
            latest.released = find("released").cloned();
            latest.verification = task.latest_verification_id.and_then(|id| {
                page.items
                    .iter()
                    .find(|e| e.id == id && e.kind == "agent_verification")
                    .cloned()
            });
            // Progress already visible in the timeline needs no second copy.
            need_progress = find("progress").is_none();
            if page.next_before_id.is_none() {
                return latest.validate(task);
            }
        }
        // A truncated page may still include a large verification report.
        // Seek only the missing kinds, once each, in the same read transaction.
        let mut stmt = db.prepare(&format!(
            "SELECT {EVENT_COLUMNS} FROM task_events WHERE task_id=?1 AND id IN (
                CASE WHEN ?2 THEN (SELECT max(id) FROM task_events WHERE task_id=?1 AND kind='returned') END,
                CASE WHEN ?3 THEN (SELECT max(id) FROM task_events WHERE task_id=?1 AND kind='released') END,
                CASE WHEN ?4 THEN (SELECT max(id) FROM task_events WHERE task_id=?1 AND kind='progress') END,
                ?5
             )"
        ))?;
        let verification_id = task
            .latest_verification_id
            .filter(|_| latest.verification.is_none());
        let args = params![
            task.id,
            latest.returned.is_none(),
            latest.released.is_none(),
            need_progress,
            verification_id
        ];
        for event in stmt.query_map(args, read_event)? {
            let event = event?;
            match event.kind.as_str() {
                "returned" => latest.returned = Some(event),
                "released" => latest.released = Some(event),
                "progress" => latest.progress = Some(event),
                "agent_verification" => latest.verification = Some(event),
                _ => return Err(rusqlite::Error::QueryReturnedNoRows.into()),
            }
        }
        latest.validate(task)
    }

    fn validate(self, task: &Task) -> Result<Self> {
        if self.verification.as_ref().map(|e| e.id) != task.latest_verification_id {
            return Err(rusqlite::Error::QueryReturnedNoRows.into());
        }
        Ok(self)
    }
}

pub(super) fn latest_event_of_kind(
    connection: &Connection,
    id: i64,
    kind: &str,
) -> Result<Option<TaskEvent>> {
    Ok(connection
        .query_row(
            &format!(
                "SELECT {EVENT_COLUMNS} FROM task_events
                 WHERE task_id = ?1 AND kind = ?2 ORDER BY id DESC LIMIT 1"
            ),
            params![id, kind],
            read_event,
        )
        .optional()?)
}

pub(super) fn task_by_id(connection: &Connection, id: i64) -> Result<Task> {
    connection
        .query_row(
            &format!(
                "SELECT t.id, t.title, t.description, t.criteria_json, t.status, t.agent,
                t.latest_verification_id, t.created_at, t.updated_at,
                t.branch, t.pr_url, t.session_url, t.edit_revision, t.archived_at, t.source_url,
                {PROJECT_FIELDS}, {PROJECT_TASK_COUNT},
                t.priority, t.due_date, coalesce(d.id, t.canceled_defect_id), t.planned_date,
                (SELECT json_group_array(name ORDER BY name) FROM task_tags WHERE task_id = t.id),
                EXISTS(SELECT 1 FROM pending_agent_launches WHERE task_id=t.id AND is_transfer),
                t.id IN (SELECT task_id FROM task_inbox)
         FROM tasks AS t
         LEFT JOIN projects AS p ON p.id = t.project_id
         LEFT JOIN defects AS d ON d.task_id = t.id
         WHERE t.id = ?1"
            ),
            [id],
            read_task,
        )
        .optional()?
        .ok_or(Error::NotFound(id))
}

fn read_task(row: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    let criteria: String = row.get(3)?;
    let status: String = row.get(4)?;
    let source_url: Option<String> = row.get(14)?;
    let project_id: Option<i64> = row.get(15)?;
    let project = project_id.map(|_| read_project(row, 15)).transpose()?;
    Ok(Task {
        requires_launch_id: row.get(30)?,
        in_inbox: row.get(31)?,
        tags: tags::read(row, 29)?,
        id: row.get(0)?,
        title: row.get(1)?,
        description: row.get(2)?,
        criteria: serde_json::from_str(&criteria).map_err(|error| column_error(3, error))?,
        status: status.parse().map_err(|error| column_error(4, error))?,
        priority: Priority::read(row, 25)?,
        due_date: row.get(26)?,
        planned_date: row.get(28)?,
        defect_id: row.get(27)?,
        agent: row.get(5)?,
        latest_verification_id: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
        context: TaskContext {
            branch: row.get(9)?,
            pr_url: row.get(10)?,
            session_url: row.get(11)?,
        },
        edit_revision: row.get(12)?,
        archived_at: row.get(13)?,
        source: source_url
            .as_deref()
            .map(source::SourceLink::parse)
            .transpose()
            .map_err(|error| column_error(14, error))?
            .map(|link| link.source()),
        project,
    })
}

pub(super) const EVENT_COLUMNS: &str = "id, kind, actor, note, data_json, created_at, verification_criteria_json, verification_brief_json, delivery_reviews_json, delivery_environments_json, delivery_reports_json, environment_observations_json";

pub(super) fn progress_state(data: Option<String>) -> serde_json::Result<ProgressState> {
    data.map(|value| serde_json::from_str(&value))
        .transpose()
        .map(Option::unwrap_or_default)
}

pub(super) fn read_event(row: &rusqlite::Row<'_>) -> rusqlite::Result<TaskEvent> {
    let kind: String = row.get(1)?;
    let data: Option<String> = if kind == "agent_verification" {
        row.get(4)?
    } else {
        None
    };
    let criteria: Option<String> = row.get(6)?;
    let brief: Option<String> = row.get(7)?;
    let mut verification: Option<Verification> = data
        .map(|data| serde_json::from_str(&data))
        .transpose()
        .map_err(|error| column_error(4, error))?;
    if let Some(json) = row.get::<_, Option<String>>(8)? {
        let round = verification
            .as_mut()
            .ok_or_else(|| column_error(8, Error::Conflict("Missing verification.")))?;
        delivery::apply_reviews(round, &json).map_err(|error| column_error(8, error))?;
    }
    let delivery_environments = row
        .get::<_, Option<String>>(9)?
        .map(|json| serde_json::from_str(&json))
        .transpose()
        .map_err(|error| column_error(9, error))?
        .unwrap_or_default();
    let execution_snapshot = if matches!(kind.as_str(), "claimed" | "manual_started") {
        row.get::<_, Option<String>>(4)?
            .map(|json| serde_json::from_str(&json))
            .transpose()
            .map_err(|error| column_error(4, error))?
    } else {
        None
    };
    let progress_state = if kind == "progress" {
        Some(progress_state(row.get(4)?).map_err(|error| column_error(4, error))?)
    } else {
        None
    };
    Ok(TaskEvent {
        progress_state,
        execution_snapshot,
        delivery_environments,
        delivery_reports: row
            .get::<_, Option<String>>(10)?
            .map(|json| serde_json::from_str(&json))
            .transpose()
            .map_err(|error| column_error(10, error))?
            .unwrap_or_default(),
        environment_observations: row
            .get::<_, Option<String>>(11)?
            .map(|json| serde_json::from_str(&json))
            .transpose()
            .map_err(|error| column_error(11, error))?
            .unwrap_or_default(),
        delivery_reminders: Vec::new(),
        verification_brief: brief
            .map(|text| serde_json::from_str(&text))
            .transpose()
            .map_err(|error| column_error(7, error))?,
        id: row.get(0)?,
        kind,
        actor: row.get(2)?,
        note: row.get(3)?,
        verification,
        created_at: row.get(5)?,
        verification_criteria: criteria
            .map(|criteria| serde_json::from_str(&criteria))
            .transpose()
            .map_err(|error| column_error(6, error))?,
    })
}
