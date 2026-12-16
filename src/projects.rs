use super::{
    Error, NEXT_PROJECT_UPDATE, NOW, OPEN_DEADLINES, Project, ProjectDraft, ProjectFilters,
    ProjectOverview, ProjectSnapshot, Result, Store, board_queries, column_error, context_field,
    defects, git_links, markdown, optional, required, tags,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::path::Path;

impl Store {
    pub fn get_project(&self, id: i64) -> Result<Project> {
        project_by_id(&self.connect()?, id)
    }

    #[cfg(feature = "mcp")]
    pub fn project_overview(&self, id: i64) -> Result<ProjectOverview> {
        project_overviews(&self.connect()?, Some(id))?
            .pop()
            .ok_or(Error::ProjectNotFound(id))
    }

    #[cfg(feature = "mcp")]
    pub fn editor_options(&self) -> Result<crate::EditorOptions> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        Ok(crate::EditorOptions {
            projects: project_overviews(&tx, None)?,
            tags: tags::list(&tx, None)?,
        })
    }

    #[cfg(feature = "mcp")]
    pub fn project_choices(&self) -> Result<Vec<impl serde::Serialize>> {
        #[derive(serde::Serialize)]
        struct Choice {
            id: i64,
            name: String,
            archived: bool,
        }
        let db = self.connect()?;
        let mut statement = db.prepare(&format!(
            "SELECT p.id, p.name, p.archived FROM projects AS p ORDER BY {PROJECT_ORDER}"
        ))?;
        Ok(statement
            .query_map([], |row| {
                Ok(Choice {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    archived: row.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn list_projects(&self) -> Result<Vec<Project>> {
        let db = self.connect()?;
        let mut statement = db.prepare(&format!(
            "SELECT {PROJECT_FIELDS}, {PROJECT_TASK_COUNT} FROM projects AS p ORDER BY {PROJECT_ORDER}"
        ))?;
        Ok(statement
            .query_map([], |row| read_project(row, 0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn project_snapshot(
        &self,
        project_id: i64,
        before_task: Option<i64>,
        before_defect: Option<i64>,
        filters: &ProjectFilters,
    ) -> Result<ProjectSnapshot> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        let project = project_by_id(&tx, project_id)?;
        let (tasks, task_count) =
            board_queries::project_tasks(&tx, &project, before_task, filters)?;
        let (defects, defect_count) =
            defects::project_page(&tx, project_id, before_defect, filters)?;
        Ok(ProjectSnapshot {
            tags: tags::list(&tx, Some(project_id))?,
            project,
            tasks,
            task_count,
            defects,
            defect_count,
        })
    }

    pub fn create_project(&self, draft: ProjectDraft) -> Result<Project> {
        self.insert_project(draft.validated()?)
    }

    pub(super) fn insert_project(&self, draft: ProjectDraft) -> Result<Project> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure_unique_project_name(&tx, &draft.name, None)?;
        let id: i64 = tx.query_row(
            &format!(
                "INSERT INTO projects (name, repository, default_branch, notes, target_environments, environment_branches, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, {NOW}, {NOW}) RETURNING id"
            ),
            params![
                draft.name, draft.repository, draft.default_branch, draft.notes,
                serde_json::to_string(&draft.target_environments)?,
                serde_json::to_string(&draft.environment_branches)?
            ],
            |row| row.get(0),
        )?;
        let project = project_by_id(&tx, id)?;
        tx.commit()?;
        Ok(project)
    }

    pub fn update_project(
        &self,
        id: i64,
        expected_updated_at: &str,
        draft: ProjectDraft,
    ) -> Result<Project> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let previous = project_by_id(&tx, id)?;
        previous.check_version(expected_updated_at)?;
        Self::write_project(tx, previous, draft.validated()?)
    }

    pub(super) fn write_project(
        tx: rusqlite::Transaction<'_>,
        previous: Project,
        draft: ProjectDraft,
    ) -> Result<Project> {
        let id = previous.id;
        ensure_unique_project_name(&tx, &draft.name, Some(id))?;
        if previous.repository != draft.repository {
            expire_project_drafts(&tx, id)?;
        }
        tx.execute(
            &format!(
                "UPDATE projects SET name = ?2, repository = ?3, default_branch = ?4, notes = ?5, target_environments = ?6, environment_branches = ?7,
                 updated_at = {NEXT_PROJECT_UPDATE} WHERE id = ?1"
            ),
            params![
                id,
                draft.name,
                draft.repository,
                draft.default_branch,
                draft.notes,
                serde_json::to_string(&draft.target_environments)?,
                serde_json::to_string(&draft.environment_branches)?
            ],
        )?;
        let project = project_by_id(&tx, id)?;
        tx.commit()?;
        Ok(project)
    }

    pub fn delete_project(&self, id: i64, expected_updated_at: &str) -> Result<()> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        project_by_id(&tx, id)?.check_version(expected_updated_at)?;
        if tx
            .prepare("SELECT 1 FROM prompts WHERE project_id=?1")?
            .exists([id])?
        {
            return Err(Error::Conflict(
                "Move this project's prompts, including archived prompts, before deleting the project.",
            ));
        }
        expire_project_drafts(&tx, id)?;
        let deleted = tx.execute("DELETE FROM projects WHERE id = ?1", [id])?;
        if deleted == 0 {
            return Err(Error::ProjectNotFound(id));
        }
        tx.commit()?;
        Ok(())
    }
}

// A pending agent draft already points to the old repository. Linked sessions
// keep their token so a retry can still return the original conversation.
fn expire_project_drafts(tx: &Connection, id: i64) -> Result<()> {
    tx.execute(
        "UPDATE tasks SET session_launch_id = NULL
         WHERE project_id = ?1 AND session_url IS NULL AND session_launch_id IS NOT NULL",
        [id],
    )?;
    Ok(())
}

pub(super) fn ensure_project_exists(connection: &Connection, id: i64) -> Result<()> {
    let exists: Option<i64> = connection
        .query_row("SELECT id FROM projects WHERE id = ?1", [id], |row| {
            row.get(0)
        })
        .optional()?;
    if exists.is_none() {
        return Err(Error::ProjectNotFound(id));
    }
    Ok(())
}

pub(super) fn ensure_unique_project_name(
    connection: &Connection,
    name: &str,
    exclude_id: Option<i64>,
) -> Result<()> {
    let duplicate: Option<i64> = connection
        .query_row(
            "SELECT id FROM projects WHERE name = ?1 COLLATE NOCASE AND (?2 IS NULL OR id != ?2)",
            params![name, exclude_id],
            |row| row.get(0),
        )
        .optional()?;
    if duplicate.is_some() {
        return Err(Error::Conflict("A project with this name already exists."));
    }
    Ok(())
}

pub(super) const PROJECT_FIELDS: &str = "p.id, p.name, p.repository, p.default_branch, p.notes,
    p.created_at, p.updated_at, p.target_environments, p.environment_branches";
pub(super) const PROJECT_TASK_COUNT: &str =
    "(SELECT COUNT(*) FROM tasks AS pt WHERE pt.project_id = p.id)";
const PROJECT_ORDER: &str = "p.archived, p.favorite DESC, p.name COLLATE NOCASE, p.id";

pub(super) fn project_overviews(
    connection: &Connection,
    id: Option<i64>,
) -> Result<Vec<ProjectOverview>> {
    // Aggregate each relationship separately so a project's defects never multiply its tasks.
    let mut statement = connection.prepare(&format!(
        "SELECT {PROJECT_FIELDS}, COUNT(t.id),
                COUNT(*) FILTER (WHERE t.archived_at IS NULL AND t.status <> 'done'),
                COUNT(*) FILTER (WHERE {OPEN_DEADLINES} AND t.due_date < date('now', 'localtime')),
                coalesce(d.pending, 0), p.favorite, p.archived, COUNT(*) FILTER (WHERE t.status = 'done')
         FROM projects AS p
         LEFT JOIN tasks AS t ON t.project_id = p.id
         LEFT JOIN (SELECT project_id, COUNT(*) AS pending FROM defect_overview
                    WHERE project_id IS NOT NULL AND status = 'needs_review'
                      AND (?1 IS NULL OR project_id = ?1) GROUP BY project_id) AS d
           ON d.project_id = p.id
         WHERE ?1 IS NULL OR p.id = ?1
         GROUP BY p.id
         ORDER BY {PROJECT_ORDER}",
    ))?;
    let items = statement
        .query_map([id], |row| {
            let project = read_project(row, 0)?;
            Ok(ProjectOverview {
                notes_excerpt: markdown::excerpt(&project.notes, 160),
                repository_shortcuts: project.repository_shortcut_path().is_ok(),
                project,
                unfinished_count: row.get(10)?,
                overdue_count: row.get(11)?,
                pending_defect_count: row.get(12)?,
                favorite: row.get(13)?,
                archived: row.get(14)?,
                completed_count: row.get(15)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(items)
}

pub(super) fn project_by_id(connection: &Connection, id: i64) -> Result<Project> {
    connection
        .query_row(
            &format!(
                "SELECT {PROJECT_FIELDS}, {PROJECT_TASK_COUNT} FROM projects AS p WHERE p.id = ?1"
            ),
            [id],
            |row| read_project(row, 0),
        )
        .optional()?
        .ok_or(Error::ProjectNotFound(id))
}

pub(super) fn read_project_json<T: serde::de::DeserializeOwned>(
    row: &rusqlite::Row<'_>,
    index: usize,
) -> rusqlite::Result<T> {
    serde_json::from_str(&row.get::<_, String>(index)?).map_err(|error| column_error(index, error))
}

pub(super) fn read_project(row: &rusqlite::Row<'_>, start: usize) -> rusqlite::Result<Project> {
    Ok(Project {
        id: row.get(start)?,
        name: row.get(start + 1)?,
        repository: row.get(start + 2)?,
        default_branch: row.get(start + 3)?,
        notes: row.get(start + 4)?,
        created_at: row.get(start + 5)?,
        updated_at: row.get(start + 6)?,
        target_environments: read_project_json(row, start + 7)?,
        environment_branches: read_project_json(row, start + 8)?,
        task_count: row.get(start + 9)?,
    })
}

impl Project {
    pub(crate) fn check_version(&self, expected: &str) -> Result<()> {
        if expected != self.updated_at {
            return Err(Error::Conflict(
                "The project changed. Read it again before continuing.",
            ));
        }
        Ok(())
    }
}

impl ProjectDraft {
    pub(super) fn validated(mut self) -> Result<Self> {
        self.name = required(self.name.trim(), "Project name", 120)?;
        self.repository = context_field(self.repository, "Repository", 2_000)?;
        self.default_branch = context_field(self.default_branch, "Default branch", 255)?
            .map(|branch| git_links::branch_name(&branch))
            .transpose()?;
        git_links::validate_environments(
            &mut self.target_environments,
            &mut self.environment_branches,
        )?;
        self.notes = optional(&self.notes, "Project notes", 4_000)?;
        if let Some(path) = self.repository.take() {
            if path.chars().any(char::is_control) {
                return Err(Error::Conflict(
                    "Repository paths and URLs cannot contain control characters.",
                ));
            }
            self.repository = Some(if Path::new(&path).is_absolute() {
                path
            } else {
                markdown::web_link(&path).ok_or_else(|| {
                    Error::Invalid("Enter an absolute repository path or HTTP(S) URL.".into())
                })?
            });
        }
        Ok(self)
    }
}
