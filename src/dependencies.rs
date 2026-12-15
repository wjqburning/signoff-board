use super::{
    DependencyAction, Error, Result, Status, Store, TaskReference, TaskRelations, column_error,
    optional, task_by_id,
};
use rusqlite::{Connection, TransactionBehavior, params};

impl Store {
    pub fn search_prerequisites(&self, id: i64, query: &str) -> Result<Vec<TaskReference>> {
        let query = optional(query, "Task search", 160)?;
        let number = query.trim_start_matches('#').parse::<i64>().ok();
        let connection = self.connect()?;
        let mut statement = connection.prepare(
            "SELECT t.id, t.title, t.status FROM tasks AS t
             WHERE t.id <> ?1 AND t.archived_at IS NULL
               AND NOT EXISTS (SELECT 1 FROM task_dependencies WHERE task_id = ?1 AND blocker_id = t.id)
               AND (t.id = ?3 OR instr(lower(t.title), lower(?2)) > 0)
             ORDER BY coalesce(t.id = ?3, 0) DESC, (t.status <> 'done') DESC, t.id DESC LIMIT 20",
        )?;
        Ok(statement
            .query_map(params![id, query, number], read_task_reference)?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn update_dependency(
        &self,
        id: i64,
        blocker_id: i64,
        action: DependencyAction,
    ) -> Result<TaskRelations> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = task_by_id(&tx, id)?;
        if !matches!(task.status, Status::Planned | Status::Ready) {
            return Err(Error::Conflict(
                "Prerequisites can only be changed before a task starts.",
            ));
        }
        match action {
            DependencyAction::Add => {
                Self::check_prerequisites(&tx, Some(id), &[blocker_id])?;
                Self::add_prerequisites(&tx, id, &[blocker_id])?;
            }
            DependencyAction::Remove => {
                tx.execute(
                    "DELETE FROM task_dependencies WHERE task_id = ?1 AND blocker_id = ?2",
                    params![id, blocker_id],
                )?;
            }
        }
        let relations = task_relations(&tx, id)?;
        tx.commit()?;
        Ok(relations)
    }

    pub(super) fn check_prerequisites(
        db: &Connection,
        id: Option<i64>,
        ids: &[i64],
    ) -> Result<Vec<TaskReference>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        if id.is_some_and(|id| ids.contains(&id)) {
            return Err(Error::Conflict("A task cannot wait for itself."));
        }
        let json = serde_json::to_string(ids)?;
        let mut query = db.prepare(
            "SELECT t.id, t.title, t.status FROM tasks t
             WHERE t.id IN (SELECT value FROM json_each(?1)) ORDER BY t.id",
        )?;
        let mut rows = query.query([&json])?;
        let mut tasks = Vec::new();
        while let Some(row) = rows.next()? {
            tasks.push(read_task_reference(row)?);
        }
        for &blocker_id in ids {
            if !tasks.iter().any(|task| task.id == blocker_id) {
                return Err(Error::NotFound(blocker_id));
            }
        }
        if tasks.iter().any(|task| task.status == Status::Canceled) {
            return Err(Error::Conflict(
                "A canceled task cannot be added as a prerequisite.",
            ));
        }
        if let Some(id) = id
            && db.query_row(
                "WITH RECURSIVE prerequisites(id) AS (
                SELECT value FROM json_each(?2)
                UNION
                SELECT d.blocker_id FROM task_dependencies AS d
                JOIN prerequisites AS p ON d.task_id = p.id
            ) SELECT EXISTS (SELECT 1 FROM prerequisites WHERE id = ?1)",
                params![id, json],
                |row| row.get::<_, bool>(0),
            )?
        {
            return Err(Error::Conflict(
                "This prerequisite would create a dependency cycle.",
            ));
        }
        Ok(tasks)
    }

    pub(super) fn add_prerequisites(tx: &Connection, id: i64, ids: &[i64]) -> Result<()> {
        if !ids.is_empty() {
            tx.execute(
                "INSERT INTO task_dependencies (task_id, blocker_id)
                 SELECT ?1, value FROM json_each(?2) WHERE true
                 ON CONFLICT (task_id, blocker_id) DO NOTHING",
                params![id, serde_json::to_string(ids)?],
            )?;
        }
        Ok(())
    }
}

pub(super) fn read_task_reference(row: &rusqlite::Row<'_>) -> rusqlite::Result<TaskReference> {
    let status: String = row.get(2)?;
    Ok(TaskReference {
        id: row.get(0)?,
        title: row.get(1)?,
        status: status.parse().map_err(|error| column_error(2, error))?,
    })
}

pub(super) fn task_relations(connection: &Connection, id: i64) -> Result<TaskRelations> {
    let mut statement = connection.prepare(
        "SELECT t.id, t.title, t.status, 0 AS relation
         FROM task_parents AS p JOIN tasks AS t ON t.id = p.parent_id WHERE p.child_id = ?1
         UNION ALL
         SELECT t.id, t.title, t.status, 1
         FROM task_parents AS p JOIN tasks AS t ON t.id = p.child_id WHERE p.parent_id = ?1
         UNION ALL
         SELECT t.id, t.title, t.status, 2
         FROM task_dependencies AS d JOIN tasks AS t ON t.id = d.blocker_id WHERE d.task_id = ?1
         ORDER BY relation, id",
    )?;
    let mut rows = statement.query([id])?;
    let mut relations = TaskRelations::default();
    while let Some(row) = rows.next()? {
        let task = read_task_reference(row)?;
        match row.get::<_, i64>(3)? {
            0 => relations.parent = Some(task),
            1 => relations.children.push(task),
            _ => relations.prerequisites.push(task),
        }
    }
    Ok(relations)
}

pub(super) fn ensure_unblocked(connection: &Connection, id: i64) -> Result<()> {
    let blocked = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM unfinished_task_dependencies WHERE task_id = ?1)",
        [id],
        |row| row.get::<_, bool>(0),
    )?;
    if blocked {
        return Err(Error::Conflict(
            "Finish the prerequisite tasks before starting this task.",
        ));
    }
    Ok(())
}
