use super::{
    DEADLINE_SORT, DefectSummary, DuePeriod, PRIORITY_SORT, ProjectOverview, Result, Store,
    TASK_SUMMARY_SQL, TaskSummary, defects, list_projects_tx, read_task_summary,
    validate_calendar_date,
};
use rusqlite::{ToSql, named_params, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const GROUP_SIZE: i64 = 4;
const AGENT_WORK: &str =
    "t.archived_at IS NULL AND t.status = 'in_progress' AND t.agent IS NOT NULL";
const REVIEW: &str = "t.archived_at IS NULL AND t.status = 'in_review'";
// Only the most recent transition counts. A new claim or a return to planning ends the interruption.
const INTERRUPTED: &str = "t.archived_at IS NULL AND t.status = 'ready' AND
    (SELECT kind FROM task_events WHERE task_id = t.id ORDER BY id DESC LIMIT 1) IN ('returned', 'released')";
const NEW_DEFECTS: &str = "FROM defect_overview WHERE status = 'needs_review'";

#[derive(Serialize)]
pub struct PendingCounts {
    pub review: i64,
    pub defects: i64,
}

pub(crate) fn pending_counts(db: &rusqlite::Connection) -> Result<PendingCounts> {
    Ok(db.query_row(
        &format!(
            "SELECT (SELECT COUNT(*) FROM tasks AS t WHERE {REVIEW}),
                         (SELECT COUNT(*) {NEW_DEFECTS})"
        ),
        [],
        |row| {
            Ok(PendingCounts {
                review: row.get(0)?,
                defects: row.get(1)?,
            })
        },
    )?)
}

#[derive(Default, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(default)]
pub struct DashboardPages {
    pub planned: u32,
    pub overdue: u32,
    pub review: u32,
    pub agent: u32,
    pub interrupted: u32,
    pub defects: u32,
}

#[derive(Serialize)]
pub struct DashboardGroup<T> {
    pub total: i64,
    pub page: i64,
    pub pages: i64,
    pub items: Vec<T>,
}

#[derive(Serialize)]
pub struct AgentActivity {
    pub kind: String,
    pub created_at: String,
    pub agent: String,
    pub note: String,
}

#[derive(Serialize)]
pub struct DashboardSnapshot {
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

fn group<T>(
    total: i64,
    requested: u32,
    load: impl FnOnce(i64) -> Result<Vec<T>>,
) -> Result<DashboardGroup<T>> {
    // A completed task or triaged defect can remove the last page during refresh.
    let pages = ((total + GROUP_SIZE - 1) / GROUP_SIZE).max(1);
    let page = i64::from(requested).clamp(1, pages);
    let items = if total == 0 {
        Vec::new()
    } else {
        load((page - 1) * GROUP_SIZE)?
    };
    Ok(DashboardGroup {
        total,
        page,
        pages,
        items,
    })
}

impl Store {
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
        let (plan_count, overdue_count, review_count, agent_count, interrupted_count, defect_count) =
            tx.query_row(
                &format!(
                    "SELECT COUNT(*) FILTER (WHERE {planned}), COUNT(*) FILTER (WHERE {overdue}),
                            COUNT(*) FILTER (WHERE {REVIEW}), COUNT(*) FILTER (WHERE {AGENT_WORK}),
                            COUNT(*) FILTER (WHERE {INTERRUPTED}), (SELECT COUNT(*) {NEW_DEFECTS})
                     FROM tasks AS t WHERE t.archived_at IS NULL AND t.status <> 'done'"
                ),
                named_params! { ":selection": date },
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
        let tasks = |total, page, filter: &str, order: &str| {
            group(total, page, |offset| {
                let mut statement = tx.prepare(&format!(
                    "{TASK_SUMMARY_SQL} WHERE {filter} ORDER BY {order} LIMIT :limit OFFSET :offset"
                ))?;
                let mut bindings: Vec<(&str, &dyn ToSql)> =
                    vec![(":limit", &GROUP_SIZE), (":offset", &offset)];
                if statement.parameter_index(":selection")?.is_some() {
                    bindings.push((":selection", &date));
                }
                Ok(statement
                    .query_map(bindings.as_slice(), read_task_summary)?
                    .collect::<rusqlite::Result<Vec<_>>>()?)
            })
        };
        let agent = tasks(
            agent_count,
            pages.agent,
            AGENT_WORK,
            "(SELECT id FROM task_events WHERE task_id = t.id ORDER BY id DESC LIMIT 1), t.id",
        )?;
        let review = tasks(
            review_count,
            pages.review,
            REVIEW,
            "verification.created_at, t.id",
        )?;
        let interrupted = tasks(
            interrupted_count,
            pages.interrupted,
            INTERRUPTED,
            "(SELECT id FROM task_events WHERE task_id = t.id ORDER BY id DESC LIMIT 1) DESC, t.id DESC",
        )?;
        // Look up the last event only for the three visible pages. Human edits to dates
        // or priority change tasks.updated_at but must not reset the Agent progress clock.
        let ids: Vec<_> = [&agent, &review, &interrupted]
            .into_iter()
            .flat_map(|group| group.items.iter().map(|task| task.id))
            .collect();
        let mut statement = tx.prepare(
            "SELECT e.task_id, e.kind, e.created_at, substr(e.note, 1, 180),
                    coalesce(t.agent, (SELECT actor FROM task_events
                        WHERE task_id = t.id AND kind = 'claimed' ORDER BY id DESC LIMIT 1))
             FROM json_each(?1) AS visible JOIN tasks AS t ON t.id = visible.value
             JOIN task_events AS e ON e.id = (SELECT id FROM task_events
                 WHERE task_id = t.id ORDER BY id DESC LIMIT 1)",
        )?;
        let activity = statement
            .query_map([serde_json::to_string(&ids)?], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    AgentActivity {
                        kind: row.get(1)?,
                        created_at: row.get(2)?,
                        note: row.get(3)?,
                        agent: row.get(4)?,
                    },
                ))
            })?
            .collect::<rusqlite::Result<BTreeMap<_, _>>>()?;
        Ok(DashboardSnapshot {
            planned: tasks(plan_count, pages.planned, &planned, PRIORITY_SORT)?,
            overdue: tasks(overdue_count, pages.overdue, &overdue, DEADLINE_SORT)?,
            review,
            agent,
            interrupted,
            activity,
            defects: group(defect_count, pages.defects, |offset| {
                let mut statement = tx.prepare(&format!(
                    "SELECT {} {NEW_DEFECTS} ORDER BY id DESC LIMIT ?1 OFFSET ?2",
                    defects::SUMMARY_COLUMNS
                ))?;
                Ok(statement
                    .query_map(params![GROUP_SIZE, offset], defects::read_summary)?
                    .collect::<rusqlite::Result<Vec<_>>>()?)
            })?,
            projects: list_projects_tx(&tx)?,
            tags: crate::tags::list(&tx, None)?,
        })
    }
}
