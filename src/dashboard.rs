use super::{
    DEADLINE_SORT, DefectSummary, DuePeriod, PRIORITY_SORT, ProjectOverview, Result, Store,
    TaskSummary,
    board_queries::{TASK_SUMMARY_SQL, read_task_summary},
    defects, project_overviews, validate_calendar_date,
};
use rusqlite::{ToSql, named_params, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const GROUP_SIZE: i64 = 4;
const REVIEW: &str = "t.archived_at IS NULL AND t.status = 'in_review'";
const REVIEW_RISK: &str = "coalesce(
    (SELECT json_extract(r.value, '$.note') FROM json_each(verification.data_json,'$.responses') r
        WHERE json_extract(r.value,'$.addressed') = 0 LIMIT 1),
    (SELECT json_extract(d.value, '$.outstanding_issues[0]') FROM json_each(verification.data_json,'$.deliveries') d
        WHERE json_array_length(d.value,'$.outstanding_issues') > 0 LIMIT 1))";
const NEW_DEFECTS: &str = "FROM defect_overview WHERE status = 'needs_review'";

#[derive(Serialize)]
pub struct PendingCounts {
    pub inbox: i64,
    pub review: i64,
    pub defects: i64,
}

pub(crate) fn pending_counts(db: &rusqlite::Connection) -> Result<PendingCounts> {
    Ok(db.query_row(
        &format!(
            "SELECT (SELECT COUNT(*) FROM tasks AS t WHERE {REVIEW}),
                         (SELECT COUNT(*) {NEW_DEFECTS}), (SELECT COUNT(*) FROM task_inbox)"
        ),
        [],
        |row| {
            Ok(PendingCounts {
                review: row.get(0)?,
                defects: row.get(1)?,
                inbox: row.get(2)?,
            })
        },
    )?)
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum DashboardView {
    #[default]
    Overview,
    Agent,
    Queue,
    Report,
}

#[derive(Default, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(default)]
pub struct DashboardPages {
    pub view: DashboardView,
    pub planned: u32,
    pub overdue: u32,
    pub review: u32,
    pub agent: u32,
    pub interrupted: u32,
    pub defects: u32,
    pub queue: Option<QueueQuery>,
    pub recent: bool,
}

#[derive(Serialize)]
pub struct DashboardGroup<T> {
    pub total: i64,
    pub page: i64,
    pub pages: i64,
    pub items: Vec<T>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    WaitingStart,
    Running,
    WaitingInput,
    Blocked,
    Failed,
    InReview,
    Interrupted,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentActivity {
    pub state: AgentState,
    pub quiet_at: Option<i64>,
    pub event_id: Option<i64>,
    pub decision_key: Option<String>,
    pub verification_outcome: Option<crate::CheckOutcome>,
    pub kind: String,
    pub created_at: String,
    pub agent: String,
    pub note: String,
}

#[derive(Serialize)]
pub struct RecentTaskEvent {
    pub id: i64,
    pub task_id: i64,
    pub title: String,
    pub kind: String,
    pub actor: String,
    pub created_at: String,
}

#[derive(Serialize)]
pub struct DashboardSnapshot {
    pub recent: Vec<RecentTaskEvent>,
    pub running: i64,
    pub exceptions: i64,
    pub waiting_input: i64,
    pub watch_decisions: i64,
    pub inbox_count: i64,
    pub queue: Option<ReviewQueue>,
    pub tags: Vec<String>,
    pub planned: DashboardGroup<TaskSummary>,
    pub overdue: DashboardGroup<TaskSummary>,
    pub review: DashboardGroup<TaskSummary>,
    pub agent: DashboardGroup<TaskSummary>,
    pub interrupted: DashboardGroup<TaskSummary>,
    pub activity: BTreeMap<i64, AgentActivity>,
    pub defects: DashboardGroup<DefectSummary>,
    pub projects: Vec<ProjectOverview>,
}

pub(super) fn group<T>(
    total: i64,
    requested: i64,
    size: i64,
    load: impl FnOnce(i64) -> Result<Vec<T>>,
) -> Result<DashboardGroup<T>> {
    // A completed task or triaged defect can remove the last page during refresh.
    let pages = ((total + size - 1) / size).max(1);
    let page = requested.clamp(1, pages);
    let items = if total == 0 {
        Vec::new()
    } else {
        load((page - 1) * size)?
    };
    Ok(DashboardGroup {
        total,
        page,
        pages,
        items,
    })
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum QueueKind {
    Review,
    NeedsReview,
    AwaitingVerification,
    Interrupted,
    WaitingInput,
    Failed,
    Blocked,
    Proposal,
    TaskBatch,
    Watch,
}

impl QueueKind {
    pub fn decision_key(self, id: i64, round: i64) -> String {
        format!("{}:{id}:{round}", self.key())
    }

    fn key(self) -> &'static str {
        match self {
            Self::Review => "review",
            Self::NeedsReview => "needs_review",
            Self::AwaitingVerification => "awaiting_verification",
            Self::Interrupted => "interrupted",
            Self::WaitingInput => "waiting_input",
            Self::Failed => "failed",
            Self::Blocked => "blocked",
            Self::Proposal => "proposal",
            Self::TaskBatch => "task_batch",
            Self::Watch => "watch",
        }
    }
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct QueueKey {
    #[serde(default)]
    pub attention: bool,
    pub kind: QueueKind,
    pub id: i64,
}

#[derive(Default, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(default)]
pub struct QueueQuery {
    pub kind: Option<QueueKind>,
    // Zero selects records without a project. An omitted filter includes all projects.
    pub project_id: Option<i64>,
    pub page: u32,
    pub after: Option<QueueKey>,
}

#[derive(Serialize)]
pub struct QueueItem {
    pub decision_key: String,
    pub attention: bool,
    pub blocked: bool,
    pub preview: String,
    pub kind: QueueKind,
    pub id: i64,
    pub title: String,
    pub project_id: Option<i64>,
}

#[derive(Serialize)]
pub struct ReviewQueue {
    pub kind: Option<QueueKind>,
    pub project_id: Option<i64>,
    pub next_index: usize,
    #[serde(flatten)]
    pub group: DashboardGroup<QueueItem>,
}

fn parse_column<T: serde::de::DeserializeOwned>(
    value: String,
    index: usize,
) -> rusqlite::Result<T> {
    T::deserialize(serde::de::value::StringDeserializer::<
        serde::de::value::Error,
    >::new(value))
    .map_err(|error| super::column_error(index, error))
}

fn review_queue(
    db: &rusqlite::Connection,
    query: &QueueQuery,
    view: DashboardView,
) -> Result<ReviewQueue> {
    const SIZE: i64 = 12;
    // A task can have both a review and a proposal. Each is an independent decision.
    let pending = format!(
        "WITH pending(kind, id, title, project_id, round, risk, note) AS (
            SELECT 'review', t.id, t.title, t.project_id, verification.id,
                   {REVIEW_RISK}, substr(verification.note,1,180)
              FROM tasks t JOIN task_events verification ON verification.id=t.latest_verification_id
             WHERE {REVIEW}
            UNION ALL
            SELECT a.decision_kind, t.id, t.title, t.project_id, a.event_id, '', substr(a.note,1,180)
              FROM current_agent_activity a JOIN tasks t ON t.id=a.task_id
             WHERE a.decision_kind IS NOT NULL AND a.section <> 'review'
            UNION ALL
            SELECT status, id, title, project_id, edit_revision,
                   CASE WHEN severity >= ?5 THEN '' END, substr(description,1,180)
              FROM defect_overview WHERE status IN ('needs_review', 'awaiting_verification')
            UNION ALL
            SELECT 'proposal', t.id, t.title, t.project_id, p.id, NULL, ''
              FROM subtask_proposals p JOIN tasks t ON t.id=p.parent_id WHERE p.decision IS NULL
            UNION ALL
            SELECT 'task_batch', id, plan_json->>'$[0].draft.title', project_id, id, NULL, agent
              FROM task_batch_proposals WHERE decision IS NULL
            UNION ALL
            SELECT 'watch', w.watch_id, w.title, CASE WHEN ?2>0 THEN ?2 END, w.decision_id, '', w.question
              FROM pending_watch_decisions w
             WHERE ?2 IS NULL OR (?2=0 AND NOT EXISTS (
                       SELECT 1 FROM watch_projects p WHERE p.watch_id=w.watch_id))
                OR EXISTS (SELECT 1 FROM watch_projects p WHERE p.watch_id=w.watch_id AND p.project_id=?2)
        ), filtered AS (
            SELECT *, kind='blocked' OR kind IN ('review','interrupted','proposal') AND
                EXISTS(SELECT 1 FROM unfinished_task_dependencies WHERE task_id=pending.id) AS blocked
            FROM pending WHERE (?1 IS NULL OR kind = ?1)
                AND (?2 IS NULL OR coalesce(project_id, 0) = ?2)
        ), ranked AS (
            SELECT *, (risk IS NOT NULL OR blocked) AS attention FROM filtered
        )"
    );
    let major = crate::Severity::Major as i64;
    let kind = query.kind.map(QueueKind::key);
    let after = query.after.as_ref();
    // Locate the successor in the fresh snapshot, even if other items were added
    // or removed while the user was reading the detail page. Wrap at the end.
    let (total, rank): (i64, i64) = db.query_row(
        &format!("{pending} SELECT COUNT(*), COUNT(*) FILTER (WHERE ?3 IS NOT NULL AND (-attention, id, kind) <= (-?6, ?3, ?4)) FROM ranked"),
        params![kind, query.project_id, after.map(|k| k.id), after.map(|k| k.kind.key()), major, after.map(|k| k.attention)],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let index = if rank < total { rank } else { 0 };
    let page = if after.is_some() {
        index / SIZE + 1
    } else {
        query.page.into()
    };
    let group = group(total, page, SIZE, |offset| {
        if view != DashboardView::Queue {
            return Ok(Vec::new());
        }
        let mut statement = db.prepare(&format!(
            "{pending} SELECT kind, id, title, project_id, round, attention, blocked, substr(coalesce(nullif(risk,''), note),1,180)
             FROM ranked ORDER BY attention DESC, id, kind LIMIT ?3 OFFSET ?4"
        ))?;
        Ok(statement
            .query_map(
                params![kind, query.project_id, SIZE, offset, major],
                |row| {
                    let kind: QueueKind = parse_column(row.get(0)?, 0)?;
                    let id = row.get(1)?;
                    Ok(QueueItem {
                        decision_key: kind.decision_key(id, row.get(4)?),
                        attention: row.get(5)?,
                        blocked: row.get(6)?,
                        preview: crate::markdown::excerpt(&row.get::<_, String>(7)?, 150),
                        kind,
                        id,
                        title: row.get(2)?,
                        project_id: row.get(3)?,
                    })
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    })?;
    Ok(ReviewQueue {
        kind: query.kind,
        project_id: query.project_id,
        next_index: (index % SIZE) as usize,
        group,
    })
}

fn task_group(
    tx: &rusqlite::Connection,
    total: i64,
    page: u32,
    visible: bool,
    selector: &str,
    order: &str,
    date: Option<&str>,
) -> Result<DashboardGroup<TaskSummary>> {
    group(total, i64::from(page), GROUP_SIZE, |offset| {
        if !visible {
            return Ok(Vec::new());
        }
        let mut statement = tx.prepare(&format!(
            "{TASK_SUMMARY_SQL} {selector} ORDER BY {order} LIMIT :limit OFFSET :offset"
        ))?;
        let mut bindings: Vec<(&str, &dyn ToSql)> =
            vec![(":limit", &GROUP_SIZE), (":offset", &offset)];
        if date.is_some() {
            bindings.push((":selection", &date));
        }
        Ok(statement
            .query_map(bindings.as_slice(), read_task_summary)?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

#[derive(Serialize)]
pub struct AgentStatus {
    pub running: i64,
    pub exceptions: i64,
    pub waiting_input: i64,
    pub review: DashboardGroup<TaskSummary>,
    pub interrupted: DashboardGroup<TaskSummary>,
    pub agent: DashboardGroup<TaskSummary>,
    pub activity: BTreeMap<i64, AgentActivity>,
}

fn agent_status(tx: &rusqlite::Connection, pages: &DashboardPages) -> Result<AgentStatus> {
    let (review_count, agent_count, interrupted_count, running, exceptions, waiting_input) = tx
        .query_row(
        "SELECT COUNT(*) FILTER (WHERE section='review'), COUNT(*) FILTER (WHERE section='agent'),
                COUNT(*) FILTER (WHERE section='interrupted'),
                COUNT(*) FILTER (WHERE state='running'),
                COUNT(*) FILTER (WHERE state IN ('failed','blocked','interrupted','unknown')),
                COUNT(*) FILTER (WHERE state='waiting_input') FROM current_agent_activity",
        [],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        },
    )?;
    let section = |total, page, name: &str, order: &str| {
        task_group(
            tx,
            total,
            page,
            matches!(pages.view, DashboardView::Overview | DashboardView::Agent),
            &format!("JOIN current_agent_activity a ON a.task_id=t.id WHERE a.section='{name}'"),
            order,
            None,
        )
    };
    let agent = section(
        agent_count,
        pages.agent,
        "agent",
        "a.decision_kind IS NOT NULL DESC, a.created_at, t.id",
    )?;
    let review = section(
        review_count,
        pages.review,
        "review",
        &format!("{REVIEW_RISK} IS NOT NULL DESC, verification.created_at, t.id"),
    )?;
    let interrupted = section(
        interrupted_count,
        pages.interrupted,
        "interrupted",
        "a.event_id DESC, t.id DESC",
    )?;
    let ids: Vec<_> = [&agent, &review, &interrupted]
        .into_iter()
        .flat_map(|group| group.items.iter().map(|task| task.id))
        .collect();
    let activity = activities(tx, &ids)?;
    Ok(AgentStatus {
        running,
        exceptions,
        waiting_input,
        review,
        agent,
        interrupted,
        activity,
    })
}

// Only hydrate reports for the visible pages or the requested task.
pub(crate) fn activities(
    tx: &rusqlite::Connection,
    ids: &[i64],
) -> Result<BTreeMap<i64, AgentActivity>> {
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut statement = tx.prepare(
        "SELECT task_id, kind, created_at, substr(note,1,180), agent, verification_json,
                event_id, state, quiet_at, decision_kind
         FROM current_agent_activity WHERE task_id IN (SELECT value FROM json_each(?1))",
    )?;
    Ok(statement
        .query_map([serde_json::to_string(ids)?], |row| {
            let id = row.get(0)?;
            let kind: String = row.get(1)?;
            let round = row.get(6)?;
            let report = row
                .get::<_, Option<String>>(5)?
                .map(|json| {
                    serde_json::from_str::<crate::Verification>(&json)
                        .map_err(|e| super::column_error(5, e))
                })
                .transpose()?;
            let state = parse_column(row.get(7)?, 7)?;
            let decision_key = row
                .get::<_, Option<String>>(9)?
                .map(|key| parse_column::<QueueKind>(key, 9))
                .transpose()?
                .map(|kind| kind.decision_key(id, round));
            Ok((
                id,
                AgentActivity {
                    state,
                    quiet_at: row.get(8)?,
                    event_id: (kind != "handoff").then_some(round),
                    decision_key,
                    kind,
                    created_at: row.get(2)?,
                    note: crate::markdown::excerpt(&row.get::<_, String>(3)?, 180),
                    agent: row.get(4)?,
                    verification_outcome: report.map(|v| v.outcome()),
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?)
}

impl Store {
    pub fn agent_status(&self) -> Result<AgentStatus> {
        let mut db = self.connect()?;
        let tx = db.transaction()?;
        agent_status(&tx, &DashboardPages::default())
    }

    pub fn review_queue(&self, query: &QueueQuery) -> Result<ReviewQueue> {
        let mut db = self.connect()?;
        let tx = db.transaction()?;
        review_queue(&tx, query, DashboardView::Queue)
    }

    pub fn dashboard_snapshot(
        &self,
        date: &str,
        pages: &DashboardPages,
    ) -> Result<DashboardSnapshot> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        validate_calendar_date(&tx, date)?;
        let planned = DuePeriod::PlannedToday.filter();
        let overdue = DuePeriod::Overdue.filter();
        let (plan_count, overdue_count, defect_count, inbox_count, watch_decisions) = tx.query_row(
            &format!("SELECT COUNT(*) FILTER (WHERE {planned}), COUNT(*) FILTER (WHERE {overdue}),
                    (SELECT COUNT(*) {NEW_DEFECTS}), (SELECT COUNT(*) FROM task_inbox),
                    (SELECT COUNT(*) FROM pending_watch_decisions) FROM tasks AS t WHERE t.archived_at IS NULL AND t.status <> 'done'"),
            named_params! { ":selection": date }, |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?;
        let AgentStatus {
            running,
            exceptions,
            waiting_input,
            review,
            agent,
            interrupted,
            activity,
        } = agent_status(&tx, pages)?;
        // Read the overview and its activity in the same transaction, including completed work.
        let overview = pages.view == DashboardView::Overview;
        let mut recent = Vec::new();
        if overview && pages.recent {
            let mut statement = tx.prepare(
                "SELECT e.id, e.task_id, t.title, e.kind, e.actor, e.created_at
                 FROM task_events e JOIN tasks t ON t.id=e.task_id ORDER BY e.id DESC LIMIT 5",
            )?;
            recent = statement
                .query_map([], |row| {
                    Ok(RecentTaskEvent {
                        id: row.get(0)?,
                        task_id: row.get(1)?,
                        title: row.get(2)?,
                        kind: row.get(3)?,
                        actor: row.get(4)?,
                        created_at: row.get(5)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
        }
        Ok(DashboardSnapshot {
            running,
            exceptions,
            waiting_input,
            recent,
            watch_decisions,
            inbox_count,
            queue: pages
                .queue
                .as_ref()
                .map(|query| review_queue(&tx, query, pages.view))
                .transpose()?,
            planned: task_group(
                &tx,
                plan_count,
                pages.planned,
                overview,
                &format!("WHERE {planned}"),
                PRIORITY_SORT,
                Some(date),
            )?,
            overdue: task_group(
                &tx,
                overdue_count,
                pages.overdue,
                overview,
                &format!("WHERE {overdue}"),
                DEADLINE_SORT,
                Some(date),
            )?,
            review,
            agent,
            interrupted,
            activity,
            defects: group(defect_count, pages.defects.into(), GROUP_SIZE, |offset| {
                if !overview {
                    return Ok(Vec::new());
                }
                let mut statement = tx.prepare(&format!(
                    "SELECT {} {NEW_DEFECTS} ORDER BY id DESC LIMIT ?1 OFFSET ?2",
                    defects::SUMMARY_COLUMNS
                ))?;
                Ok(statement
                    .query_map(params![GROUP_SIZE, offset], defects::read_summary)?
                    .collect::<rusqlite::Result<Vec<_>>>()?)
            })?,
            projects: project_overviews(&tx, None)?,
            tags: crate::tags::list(&tx, None)?,
        })
    }
}
