//! Read-only board, inbox, archive, project and calendar queries.
use super::{
    BoardScope, BoardSnapshot, CalendarDay, CalendarMarker, CalendarSnapshot, DEADLINE_SORT,
    DeadlineSnapshot, DueLane, DuePeriod, Lane, OPEN_DEADLINES, PAGE_SIZE, PRIORITY_SORT,
    PROJECT_PAGE_SIZE, Page, Priority, Project, ProjectFilters, Result, Status, Store, TaskFilters,
    TaskSummary, WeekLane, column_error, dashboard, project_overviews, tags, title_search,
    validate_calendar_date,
};
use rusqlite::{Connection, named_params, params};
use std::collections::{BTreeMap, HashMap};

const TASK_FILTERS_SQL: &str = "
    (:query IS NULL OR instr(lower(t.title), lower(:query)) > 0)
    AND (:project_id IS NULL OR t.project_id = :project_id)
    AND (:agent IS NULL OR t.agent = :agent)
    AND (:tag IS NULL OR t.id IN (SELECT task_id FROM task_tags WHERE name = :tag))";

impl<L> DeadlineSnapshot<L> {
    fn load(db: &Connection, lanes: Vec<L>) -> Result<Self> {
        Ok(Self {
            lanes,
            tags: tags::list(db, None)?,
            pending: dashboard::pending_counts(db)?,
            projects: project_overviews(db, None)?,
            agents: list_agents(db, BoardScope::Board)?,
        })
    }
}

impl Store {
    pub fn board(&self) -> Result<Vec<Lane>> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        board_lanes(
            &tx,
            None,
            &TaskFilters::default(),
            &HashMap::new(),
            BoardScope::Board,
        )
    }

    pub fn board_snapshot(
        &self,
        status: Option<Status>,
        filters: &TaskFilters,
        pages: &HashMap<Status, u16>,
        scope: BoardScope,
    ) -> Result<BoardSnapshot> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        let lanes = board_lanes(&tx, status, filters, pages, scope)?;
        Ok(BoardSnapshot {
            lanes,
            tags: tags::list(&tx, None)?,
            pending: dashboard::pending_counts(&tx)?,
            projects: project_overviews(&tx, None)?,
            agents: list_agents(&tx, scope)?,
        })
    }

    pub fn today_snapshot(
        &self,
        date: &str,
        filters: &TaskFilters,
        pages: &HashMap<DuePeriod, u16>,
    ) -> Result<DeadlineSnapshot<DueLane>> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        validate_calendar_date(&tx, date)?;
        let lanes = [
            DuePeriod::PlannedToday,
            DuePeriod::Overdue,
            DuePeriod::DueToday,
        ]
        .into_iter()
        .map(|period| {
            let count = usize::from(pages.get(&period).copied().unwrap_or(1).max(1));
            task_page(
                &tx,
                TaskSelection::Due { period, date },
                None,
                filters,
                PAGE_SIZE * count,
            )
            .map(|page| DueLane { period, page })
        })
        .collect::<Result<_>>()?;
        DeadlineSnapshot::load(&tx, lanes)
    }

    pub fn week_tasks(&self, date: &str, filters: &TaskFilters) -> Result<Vec<WeekLane>> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        week_lanes(&tx, date, filters, &HashMap::new())
    }

    pub fn week_snapshot(
        &self,
        date: &str,
        filters: &TaskFilters,
        pages: &HashMap<String, u16>,
    ) -> Result<DeadlineSnapshot<WeekLane>> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        let lanes = week_lanes(&tx, date, filters, pages)?;
        DeadlineSnapshot::load(&tx, lanes)
    }

    pub fn calendar_snapshot(
        &self,
        date: &str,
        filters: &TaskFilters,
        pages: u16,
    ) -> Result<CalendarSnapshot> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        validate_calendar_date(&tx, date)?;
        let days = calendar_days(&tx, date, filters)?;
        let page = task_page(
            &tx,
            TaskSelection::Calendar(date),
            None,
            filters,
            PAGE_SIZE * usize::from(pages.max(1)),
        )?;
        Ok(CalendarSnapshot {
            days,
            page,
            tags: tags::list(&tx, None)?,
            pending: dashboard::pending_counts(&tx)?,
            projects: project_overviews(&tx, None)?,
            agents: list_agents(&tx, BoardScope::Board)?,
        })
    }

    pub fn list_due_tasks(
        &self,
        date: &str,
        period: DuePeriod,
        before_id: Option<i64>,
        filters: &TaskFilters,
    ) -> Result<Page<TaskSummary>> {
        let connection = self.connect()?;
        validate_calendar_date(&connection, date)?;
        task_page(
            &connection,
            TaskSelection::Due { period, date },
            before_id,
            filters,
            PAGE_SIZE,
        )
    }

    pub fn list(&self, status: Status, before_id: Option<i64>) -> Result<Page<TaskSummary>> {
        self.list_board_tasks(status, before_id, &TaskFilters::default(), true)
    }

    pub fn list_board_tasks(
        &self,
        status: Status,
        before_id: Option<i64>,
        filters: &TaskFilters,
        include_blocked: bool,
    ) -> Result<Page<TaskSummary>> {
        task_page(
            &self.connect()?,
            TaskSelection::Lane {
                status,
                scope: if status == Status::Canceled {
                    BoardScope::Archive
                } else {
                    BoardScope::Board
                },
                claimable_only: status == Status::Ready && !include_blocked,
            },
            before_id,
            filters,
            PAGE_SIZE,
        )
    }

    pub fn list_inbox(
        &self,
        before_id: Option<i64>,
        filters: &TaskFilters,
    ) -> Result<Page<TaskSummary>> {
        task_page(
            &self.connect()?,
            TaskSelection::Lane {
                status: Status::Planned,
                scope: BoardScope::Inbox,
                claimable_only: false,
            },
            before_id,
            filters,
            PAGE_SIZE,
        )
    }

    pub fn list_archived(
        &self,
        before_id: Option<i64>,
        filters: &TaskFilters,
    ) -> Result<Page<TaskSummary>> {
        task_page(
            &self.connect()?,
            TaskSelection::Lane {
                status: Status::Done,
                scope: BoardScope::Archive,
                claimable_only: false,
            },
            before_id,
            filters,
            PAGE_SIZE,
        )
    }
}

fn list_agents(connection: &Connection, scope: BoardScope) -> Result<Vec<String>> {
    let scope_filter = scope.lane_filter();
    Ok(connection.prepare(&format!(
        "SELECT DISTINCT agent FROM tasks AS t WHERE {scope_filter} AND agent IS NOT NULL ORDER BY agent COLLATE NOCASE"
    ))?.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?)
}

fn board_lanes(
    connection: &Connection,
    status: Option<Status>,
    filters: &TaskFilters,
    pages: &HashMap<Status, u16>,
    scope: BoardScope,
) -> Result<Vec<Lane>> {
    let status = match scope {
        BoardScope::Board => status,
        BoardScope::Inbox => Some(Status::Planned),
        BoardScope::Archive => Some(Status::Done),
    };
    Status::ALL
        .into_iter()
        .filter(|lane| *lane != Status::Canceled)
        .filter(|lane| status.is_none_or(|filter| filter == *lane))
        .map(|status| {
            let count = usize::from(pages.get(&status).copied().unwrap_or(1).max(1));
            task_page(
                connection,
                TaskSelection::Lane {
                    status,
                    scope,
                    claimable_only: false,
                },
                None,
                filters,
                PAGE_SIZE * count,
            )
            .map(|page| Lane { status, page })
        })
        .collect()
}

enum TaskSelection<'a> {
    Calendar(&'a str),
    Lane {
        status: Status,
        scope: BoardScope,
        claimable_only: bool,
    },
    Due {
        period: DuePeriod,
        date: &'a str,
    },
}

pub(super) const TASK_SUMMARY_SQL: &str = "SELECT t.id, t.title, t.status, t.agent, verification.created_at, t.project_id, p.name, t.archived_at, t.priority,
             (SELECT json_group_array(json_object('id', blocker.id, 'title', blocker.title, 'status', blocker.status)
                                       ORDER BY blocker.id)
                FROM unfinished_task_dependencies AS blocker WHERE blocker.task_id = t.id), t.due_date,
             t.edit_revision, t.planned_date,
             (SELECT json_group_array(name ORDER BY name) FROM task_tags WHERE task_id = t.id),
             t.session_url IS NOT NULL,
             EXISTS(SELECT 1 FROM subtask_proposals WHERE parent_id=t.id AND decision IS NULL),
             EXISTS(SELECT 1 FROM pending_agent_launches WHERE task_id=t.id AND is_transfer) AS requires_launch_id,
             t.id IN (SELECT task_id FROM task_inbox)
         FROM tasks AS t
         LEFT JOIN projects AS p ON p.id = t.project_id
         LEFT JOIN task_events AS verification
           ON t.status = 'in_review' AND verification.id = t.latest_verification_id";

pub(super) fn read_task_summary(row: &rusqlite::Row<'_>) -> rusqlite::Result<TaskSummary> {
    let status: String = row.get(2)?;
    let waiting_on: String = row.get(9)?;
    let archived_at: Option<String> = row.get(7)?;
    let edit_revision = row.get(11)?;
    Ok(TaskSummary {
        tags: tags::read(row, 13)?,
        session_linked: row.get(14)?,
        has_proposal: row.get(15)?,
        requires_launch_id: row.get(16)?,
        in_inbox: row.get(17)?,
        id: row.get(0)?,
        title: row.get(1)?,
        status: status.parse().map_err(|error| column_error(2, error))?,
        agent: row.get(3)?,
        submitted_for_review_at: row.get(4)?,
        project_id: row.get(5)?,
        project: row.get(6)?,
        archived_revision: archived_at.as_ref().map(|_| edit_revision),
        archived_at,
        edit_revision,
        planned_date: row.get(12)?,
        priority: Priority::read(row, 8)?,
        due_date: row.get(10)?,
        waiting_on: serde_json::from_str(&waiting_on).map_err(|error| column_error(9, error))?,
    })
}

pub(super) fn project_tasks(
    connection: &Connection,
    project: &Project,
    before: Option<i64>,
    filters: &ProjectFilters,
) -> Result<(Page<TaskSummary>, i64)> {
    const MATCH: &str = "t.project_id = ?1 AND (?2 IS NULL OR t.status = ?2)
        AND (?3 IS NULL OR t.priority = ?3)
        AND (?4 IS NULL OR instr(lower(t.title), lower(?4)) > 0 OR t.id = ?5)
        AND (?6 IS NULL OR t.id IN (SELECT task_id FROM task_tags WHERE name = ?6))";
    let (query, number) = title_search(filters.task_query.as_deref(), "Task search")?;
    let status = filters.task_status.map(Status::key);
    let priority = filters.priority.map(|value| value as i64);
    let project_id = project.id;
    let tag = filters.tag.as_deref().map(str::trim);
    let count = if tag.is_none() && status.is_none() && priority.is_none() && query.is_none() {
        project.task_count
    } else {
        connection.query_row(
            &format!("SELECT COUNT(*) FROM tasks t WHERE {MATCH}"),
            params![project_id, status, priority, query, number, tag],
            |row| row.get(0),
        )?
    };
    let mut statement = connection.prepare(&format!(
        "{TASK_SUMMARY_SQL} WHERE {MATCH} AND t.id < coalesce(?7, 9223372036854775807)
         ORDER BY t.id DESC LIMIT ?8"
    ))?;
    let items = statement
        .query_map(
            params![
                project_id,
                status,
                priority,
                query,
                number,
                tag,
                before,
                (PROJECT_PAGE_SIZE + 1) as i64
            ],
            read_task_summary,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok((
        Page::from_rows(items, PROJECT_PAGE_SIZE, |task| task.id),
        count,
    ))
}

fn week_lanes(
    tx: &Connection,
    date: &str,
    filters: &TaskFilters,
    pages: &HashMap<String, u16>,
) -> Result<Vec<WeekLane>> {
    validate_calendar_date(tx, date)?;
    // Start at the previous Monday, including the supplied date if it is a Monday.
    let mut days = tx.prepare(
        "WITH offsets(days) AS (VALUES (0), (1), (2), (3), (4), (5), (6))
             SELECT date(?1, '-6 days', 'weekday 1', printf('+%d days', days))
             FROM offsets ORDER BY days",
    )?;
    let dates = days
        .query_map([date], |row| row.get::<_, Option<String>>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut lanes = Vec::new();
    for date in dates.into_iter().flatten() {
        let count = usize::from(pages.get(&date).copied().unwrap_or(1).max(1));
        let page = task_page(
            tx,
            TaskSelection::Due {
                period: DuePeriod::DueToday,
                date: &date,
            },
            None,
            filters,
            PAGE_SIZE * count,
        )?;
        if !page.items.is_empty() {
            lanes.push(WeekLane { date, page });
        }
    }
    Ok(lanes)
}

fn calendar_days(db: &Connection, date: &str, filters: &TaskFilters) -> Result<Vec<CalendarDay>> {
    // Rank the two dates independently. A task can appear in both groups on the
    // same day, but the selected day's task query returns each task only once.
    let mut stmt = db.prepare(&format!(
        "WITH month AS (
            SELECT date(:date, 'start of month') AS first_day,
                   coalesce(date(:date, 'start of month', '+1 month', '-1 day'), '9999-12-31') AS last_day
         ), dates AS (
            SELECT id, planned_date AS day, 0 AS deadline FROM month CROSS JOIN tasks t
            WHERE t.archived_at IS NULL AND t.status <> 'done' AND planned_date BETWEEN first_day AND last_day
            UNION ALL
            SELECT id, due_date, 1 FROM month CROSS JOIN tasks t
            WHERE {OPEN_DEADLINES} AND due_date BETWEEN first_day AND last_day
         ), ranked AS (
            SELECT d.day, d.deadline, t.id, count(*) OVER (PARTITION BY d.day, d.deadline) AS total,
                   row_number() OVER (PARTITION BY d.day, d.deadline ORDER BY {PRIORITY_SORT}) AS rank
            FROM dates d JOIN tasks t ON t.id = d.id WHERE {TASK_FILTERS_SQL}
         )
         SELECT r.day, r.deadline, r.total, t.id, t.title, t.edit_revision
         FROM ranked r JOIN tasks t ON t.id = r.id WHERE r.rank = 1"
    ))?;
    let mut rows = stmt.query(named_params! {
        ":date": date,
        ":query": filters.query.as_deref().map(str::trim),
        ":project_id": filters.project_id,
        ":agent": filters.agent,
        ":tag": filters.tag.as_deref().map(str::trim),
    })?;
    let mut days = BTreeMap::new();
    while let Some(row) = rows.next()? {
        let date: String = row.get(0)?;
        let day = days.entry(date.clone()).or_insert_with(|| CalendarDay {
            date,
            planned: None,
            due: None,
        });
        let marker = CalendarMarker {
            count: row.get(2)?,
            id: row.get(3)?,
            title: row.get(4)?,
            edit_revision: row.get(5)?,
        };
        if row.get::<_, bool>(1)? {
            day.due = Some(marker);
        } else {
            day.planned = Some(marker);
        }
    }
    Ok(days.into_values().collect())
}

fn task_page(
    connection: &Connection,
    selection: TaskSelection<'_>,
    before_id: Option<i64>,
    filters: &TaskFilters,
    page_size: usize,
) -> Result<Page<TaskSummary>> {
    const PRIORITY_ORDER: (&str, &str) = (
        "(:before IS NULL OR (t.priority, t.id) < ((SELECT priority FROM tasks WHERE id = :before), :before))",
        PRIORITY_SORT,
    );
    let (selection_key, selection_filter, cursor_filter, order, claimable_only) = match selection {
        TaskSelection::Lane {
            status,
            scope,
            claimable_only,
        } => {
            let scope_filter = scope.lane_filter();
            let (cursor_filter, order) = match (scope, status) {
                (BoardScope::Board, Status::Ready) => (
                    "(:before IS NULL OR (t.priority,coalesce(t.board_position,t.id),t.id) < (SELECT priority,coalesce(board_position,id),id FROM tasks WHERE id=:before))",
                    "t.priority DESC, coalesce(t.board_position,t.id) DESC, t.id DESC",
                ),
                (BoardScope::Board, _) => (
                    "(:before IS NULL OR (coalesce(t.board_position,t.id),t.id) < (SELECT coalesce(board_position,id),id FROM tasks WHERE id=:before))",
                    "coalesce(t.board_position,t.id) DESC, t.id DESC",
                ),
                (BoardScope::Inbox, _) => ("(:before IS NULL OR t.id < :before)", "t.id DESC"),
                (BoardScope::Archive, _) => (
                    "(:before IS NULL OR (t.archived_at, t.id) < ((SELECT archived_at FROM tasks WHERE id = :before), :before))",
                    "t.archived_at DESC, t.id DESC",
                ),
            };
            (
                status.key(),
                match (scope, status) {
                    (BoardScope::Archive, Status::Done) => {
                        format!("t.status IN (:selection, 'canceled') AND {scope_filter}")
                    }
                    _ => format!("t.status = :selection AND {scope_filter}"),
                },
                cursor_filter,
                order,
                claimable_only,
            )
        }
        TaskSelection::Calendar(date) => (
            date,
            format!(
                "({}) OR ({})",
                DuePeriod::PlannedToday.filter(),
                DuePeriod::DueToday.filter()
            ),
            PRIORITY_ORDER.0,
            PRIORITY_ORDER.1,
            false,
        ),
        TaskSelection::Due { period, date } => {
            let (cursor, order) = match period {
                DuePeriod::PlannedToday => PRIORITY_ORDER,
                DuePeriod::Overdue | DuePeriod::DueToday => (
                    "(:before IS NULL OR (t.due_date, -t.priority, -t.id) >
                        (SELECT due_date, -priority, -id FROM tasks WHERE id = :before))",
                    DEADLINE_SORT,
                ),
            };
            (date, period.filter(), cursor, order, false)
        }
    };
    let mut statement = connection.prepare(&format!(
        "{TASK_SUMMARY_SQL}
         WHERE ({selection_filter}) AND {cursor_filter} AND {TASK_FILTERS_SQL}
           AND (NOT :claimable OR (NOT requires_launch_id AND NOT EXISTS (SELECT 1 FROM unfinished_task_dependencies WHERE task_id = t.id)))
         ORDER BY {order} LIMIT :limit",
    ))?;
    let items = statement
        .query_map(
            named_params! {
                ":selection": selection_key,
                ":before": before_id,
                ":limit": (page_size + 1) as i64,
                ":query": filters.query.as_deref().map(str::trim),
                ":project_id": filters.project_id,
                ":agent": filters.agent,
                ":tag": filters.tag.as_deref().map(str::trim),
                ":claimable": claimable_only,
            },
            read_task_summary,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Page::from_rows(items, page_size, |task| task.id))
}
