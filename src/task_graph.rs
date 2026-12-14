use crate::{Error, Result, Status, Store, TaskReference, read_task_reference};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

const MAX_TASKS: i64 = 80;

#[derive(Debug, Serialize)]
pub struct TaskGraph {
    pub tasks: Vec<GraphTask>,
    pub critical: Vec<CriticalPrerequisite>,
    pub truncated: bool,
}

#[derive(Debug, Serialize)]
pub struct GraphTask {
    #[serde(flatten)]
    pub task: TaskReference,
    pub parent_id: Option<i64>,
    pub prerequisite_ids: Vec<i64>,
    pub blocked: bool,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct CriticalPrerequisite {
    pub task_id: i64,
    pub affected: usize,
}

impl Store {
    pub fn task_graph(&self, task_id: i64) -> Result<TaskGraph> {
        let connection = self.connect()?;
        // Walk both directions. UNION deduplicates IDs even when a dependency
        // points back up the hierarchy. Keep the starting task in a capped walk.
        let mut query = connection.prepare(
            "WITH RECURSIVE related(id) AS (
                SELECT id FROM tasks WHERE id = ?1
                UNION SELECT parent_id FROM task_parents JOIN related ON child_id = related.id
                UNION SELECT child_id FROM task_parents JOIN related ON parent_id = related.id
                UNION SELECT blocker_id FROM task_dependencies JOIN related ON task_id = related.id
                UNION SELECT task_id FROM task_dependencies JOIN related ON blocker_id = related.id
                LIMIT ?2 + 1
             ), shown AS MATERIALIZED (SELECT id FROM related LIMIT ?2)
             SELECT t.id, t.title, t.status, p.parent_id,
                    (SELECT json_group_array(blocker_id ORDER BY blocker_id)
                       FROM task_dependencies WHERE task_id = t.id AND blocker_id IN shown),
                    EXISTS(SELECT 1 FROM unfinished_task_dependencies WHERE task_id = t.id),
                    (SELECT count(*) FROM related) > ?2
             FROM shown JOIN tasks AS t USING(id)
             LEFT JOIN task_parents AS p ON p.child_id = t.id AND p.parent_id IN shown",
        )?;
        let mut rows = query.query([task_id, MAX_TASKS])?;
        let mut tasks = BTreeMap::new();
        let mut truncated = false;
        while let Some(row) = rows.next()? {
            let task = read_task_reference(row)?;
            truncated = row.get(6)?;
            tasks.insert(
                task.id,
                GraphTask {
                    task,
                    parent_id: row.get(3)?,
                    prerequisite_ids: serde_json::from_str(&row.get::<_, String>(4)?)?,
                    blocked: row.get(5)?,
                },
            );
        }
        if !tasks.contains_key(&task_id) {
            return Err(Error::NotFound(task_id));
        }
        Ok(TaskGraph {
            critical: critical_prerequisites(&tasks),
            tasks: tasks.into_values().collect(),
            truncated,
        })
    }
}

fn critical_prerequisites(tasks: &BTreeMap<i64, GraphTask>) -> Vec<CriticalPrerequisite> {
    let mut waiting: HashMap<i64, Vec<i64>> = HashMap::new();
    for (&id, node) in tasks {
        if matches!(node.task.status, Status::Done | Status::Canceled) {
            continue;
        }
        for &blocker in &node.prerequisite_ids {
            if tasks[&blocker].task.status != Status::Done {
                waiting.entry(blocker).or_default().push(id);
            }
        }
    }
    let mut critical = Vec::new();
    for &task_id in waiting.keys() {
        // A canceled prerequisite still blocks its dependents until removed.
        // For live tasks also check prerequisites outside the displayed graph.
        let node = &tasks[&task_id];
        if node.blocked && node.task.status != Status::Canceled {
            continue;
        }
        let mut seen = HashSet::new();
        let mut pending = vec![task_id];
        while let Some(id) = pending.pop() {
            if seen.insert(id)
                && let Some(next) = waiting.get(&id)
            {
                pending.extend(next);
            }
        }
        critical.push(CriticalPrerequisite {
            task_id,
            affected: seen.len() - 1,
        });
    }
    critical.sort_by_key(|item| (std::cmp::Reverse(item.affected), item.task_id));
    critical
}
