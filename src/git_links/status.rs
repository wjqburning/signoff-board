use super::{Checkout, common_dir, registered_worktrees, verify_identity, worktree_dirty};
use crate::{Error, Result, Store, TaskReference, read_task_reference};
use rusqlite::{Connection, params};
use serde::Serialize;
use std::{collections::BTreeMap, path::Path};

const PAGE_SIZE: usize = 6;

#[derive(Debug, Serialize)]
pub struct WorktreePage {
    pub items: Vec<WorktreeStatus>,
    pub has_more: bool,
}

#[derive(Debug, Serialize)]
pub struct WorktreeStatus {
    pub path: String,
    pub tasks: Vec<Occupant>,
    pub task_count: i64,
    pub active_count: i64,
    pub retained: bool,
    pub checkout: CheckoutState,
}

#[derive(Debug, Serialize)]
pub struct Occupant {
    #[serde(flatten)]
    pub task: TaskReference,
    pub branches: Vec<String>,
    pub agent: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CheckoutState {
    Missing,
    Unavailable {
        reason: String,
    },
    Present {
        branch: Option<String>,
        head: String,
        main: bool,
        configured: bool,
        locked: bool,
        dirty: bool,
    },
}

fn inspect(tree: &Checkout, common: &[u8], configured: &Path) -> Result<CheckoutState> {
    let path = Path::new(&tree.path);
    if !path.is_absolute() || !path.join(".git").try_exists()? {
        return Ok(CheckoutState::Missing);
    }
    verify_identity(common, &tree.path, tree.branch.as_deref(), &tree.head)?;
    Ok(CheckoutState::Present {
        branch: tree.branch.clone(),
        head: tree.head.clone(),
        main: tree.main,
        configured: path.canonicalize()? == configured,
        locked: tree.locked,
        dirty: worktree_dirty(&tree.path)?,
    })
}

impl Store {
    pub fn worktree_status(
        &self,
        project_id: i64,
        task_id: Option<i64>,
        page: u32,
    ) -> Result<WorktreePage> {
        let db = self.connect()?;
        let project = crate::project_by_id(&db, project_id)?;
        let repo = project
            .repository
            .ok_or(Error::Conflict("Set a local repository first."))?;
        if let Some(id) = task_id
            && !db.query_row(
                "SELECT EXISTS(SELECT 1 FROM tasks WHERE id=? AND project_id=?)",
                [id, project_id],
                |row| row.get::<_, bool>(0),
            )?
        {
            return Err(super::STALE_LINK);
        }
        snapshot(&db, &repo, project_id, task_id, page)
    }
}

pub(super) fn snapshot(
    db: &Connection,
    repo: &str,
    project_id: i64,
    task_id: Option<i64>,
    page: u32,
) -> Result<WorktreePage> {
    // Only Git's current registry can supply command directories. Historical
    // links stay visible after removal but must never authorize filesystem reads.
    let trees: BTreeMap<_, _> = registered_worktrees(repo)?
        .into_iter()
        .map(|tree| (tree.path.clone(), tree))
        .collect();
    let branches: BTreeMap<_, _> = trees
        .iter()
        .map(|(path, tree)| (path, &tree.branch))
        .collect();
    let mut items = usage(
        db,
        repo,
        project_id,
        task_id,
        page,
        &serde_json::to_string(&branches)?,
    )?;
    let has_more = items.len() > PAGE_SIZE;
    items.truncate(PAGE_SIZE);
    let common = common_dir(repo)?;
    let configured = Path::new(repo).canonicalize()?;
    for item in &mut items {
        let Some(tree) = trees.get(&item.path) else {
            continue;
        };
        item.checkout = inspect(tree, &common, &configured).unwrap_or_else(|error| {
            CheckoutState::Unavailable {
                reason: error.to_string(),
            }
        });
        item.retained = item.retained
            && matches!(
                item.checkout,
                CheckoutState::Present {
                    main: false,
                    configured: false,
                    locked: false,
                    ..
                }
            );
    }
    Ok(WorktreePage { items, has_more })
}

// Page directories before inspecting them. Compute totals across all linked
// tasks, including those outside the preview, counting each task once per path.
fn usage(
    db: &Connection,
    repo: &str,
    project_id: i64,
    task_id: Option<i64>,
    page: u32,
    branches: &str,
) -> Result<Vec<WorktreeStatus>> {
    let mut stmt = db.prepare(
        "WITH live AS (SELECT key AS path, value AS branch FROM json_each(?1)),
         links AS (
            SELECT l.worktree AS path, l.branch, l.task_id AS id
            FROM task_git_links l JOIN tasks t ON t.id=l.task_id
            WHERE t.project_id=?2 AND l.repository=?3
         ), paths AS (
            SELECT path FROM live WHERE ?4 IS NULL
            UNION SELECT path FROM links WHERE ?4 IS NULL OR id=?4
            ORDER BY path LIMIT ?5 OFFSET ?6
         ), occupants AS (
            SELECT l.path, l.id, t.status IN ('in_progress','in_review') AS active,
                   t.status NOT IN ('done','canceled') AS unfinished,
                   max(t.status='done' AND l.branch=live.branch) AS completed,
                   json_group_array(l.branch ORDER BY l.branch) AS branches
            FROM paths JOIN links l USING(path) JOIN tasks t ON t.id=l.id
            LEFT JOIN live ON live.path=l.path GROUP BY l.path,l.id
         ), ranked AS (
            SELECT *, count(*) OVER w AS total, sum(active) OVER w AS busy,
                   (max(completed) OVER w AND NOT max(unfinished) OVER w) AS retained,
                   row_number() OVER (PARTITION BY path ORDER BY id=?4 DESC, active DESC, unfinished DESC, id DESC) AS position
            FROM occupants WINDOW w AS (PARTITION BY path)
         )
         SELECT t.id,t.title,t.status,p.path,r.branches,CASE WHEN r.active THEN t.agent END,
                coalesce(r.total,0),coalesce(r.busy,0),coalesce(r.retained,0)
         FROM paths p LEFT JOIN ranked r ON r.path=p.path AND r.position<=12
         LEFT JOIN tasks t ON t.id=r.id ORDER BY p.path,r.position",
    )?;
    let limit = PAGE_SIZE as i64;
    let mut rows = stmt.query(params![
        branches,
        project_id,
        repo,
        task_id,
        limit + 1,
        i64::from(page) * limit
    ])?;
    let mut items = BTreeMap::new();
    while let Some(row) = rows.next()? {
        let path: String = row.get(3)?;
        let item = items.entry(path.clone()).or_insert(WorktreeStatus {
            path,
            tasks: Vec::new(),
            task_count: row.get(6)?,
            active_count: row.get(7)?,
            retained: row.get(8)?,
            checkout: CheckoutState::Missing,
        });
        if row.get::<_, Option<i64>>(0)?.is_some() {
            item.tasks.push(Occupant {
                task: read_task_reference(row)?,
                branches: serde_json::from_str(&row.get::<_, String>(4)?)?,
                agent: row.get(5)?,
            });
        }
    }
    Ok(items.into_values().collect())
}

#[cfg(test)]
mod tests;
