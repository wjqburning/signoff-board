use super::{
    Error, InitialStatus, NEXT_PROJECT_UPDATE, Project, Result, Status, Store, Task, TaskAction,
    TaskContext, TaskDraft, TaskPlacement, column_error, identifier, project_by_id, required,
    task_by_id, validate_calendar_date,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PlanningAction {
    Favorite {
        project_id: i64,
        value: bool,
    },
    ArchiveProject {
        project_id: i64,
        value: bool,
    },
    SetDeliveryEnvironment {
        update: crate::EnvironmentUpdate,
    },
    LinkGit {
        task_id: i64,
        expected_revision: i64,
        repository: String,
        worktree: crate::GitWorktree,
        base_sha: Option<String>,
    },
    UnlinkGit {
        task_id: i64,
        expected_revision: i64,
        link_id: i64,
    },
    OpenWorktree {
        task_id: i64,
        link_id: i64,
        expected_head: Option<String>,
        app: RepositoryApp,
    },
    OpenRepository {
        project_id: i64,
        app: RepositoryApp,
    },
    Move {
        task_id: i64,
        expected_revision: i64,
        target: Status,
        before_id: Option<i64>,
    },
    Repeat {
        task_id: i64,
        expected_revision: i64,
        rule: Option<Recurrence>,
    },
    Decide {
        task_id: i64,
        expected_revision: i64,
        proposal_id: i64,
        accept: bool,
    },
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum RepositoryApp {
    Finder,
    Terminal,
    Editor,
    #[serde(rename = "openidea")]
    OpenIdea,
    Codex,
    Cursor,
    Antigravity,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Cadence {
    Daily,
    Weekly,
    Monthly,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct Recurrence {
    pub cadence: Cadence,
    pub next_on: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct ProposedTask {
    pub draft: TaskDraft,
    /// 1-based positions of earlier items in this plan.
    #[serde(default)]
    pub depends_on: Vec<usize>,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct ProposalInput {
    pub task_id: i64,
    pub agent: String,
    pub request_id: String,
    pub children: Vec<ProposedTask>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Proposal {
    pub id: i64,
    pub agent: String,
    pub children: Vec<ProposedTask>,
}

pub(super) fn proposal(db: &Connection, id: i64) -> Result<Option<Proposal>> {
    let row = db
        .query_row(
            "SELECT id, agent, plan_json FROM subtask_proposals
         WHERE parent_id = ? AND decision IS NULL",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get::<_, String>(2)?)),
        )
        .optional()?;
    row.map(|(id, agent, json)| {
        Ok(Proposal {
            id,
            agent,
            children: validate_plan(serde_json::from_str(&json)?)?,
        })
    })
    .transpose()
}

pub(crate) fn validate_plan(children: Vec<ProposedTask>) -> Result<Vec<ProposedTask>> {
    if !(1..=30).contains(&children.len()) {
        return Err(Error::Invalid("Propose 1–30 subtasks.".into()));
    }
    children
        .into_iter()
        .enumerate()
        .map(|(index, mut child)| {
            child.draft = child.draft.validated(false)?;
            child.depends_on.sort_unstable();
            if child
                .depends_on
                .iter()
                .any(|position| *position == 0 || *position > index)
                || child.depends_on.windows(2).any(|w| w[0] == w[1])
            {
                return Err(Error::Invalid(
                    "Dependencies must be unique earlier positions starting at 1.".into(),
                ));
            }
            Ok(child)
        })
        .collect()
}

pub(super) fn recurrence(db: &Connection, id: i64) -> Result<Option<Recurrence>> {
    let row = db
        .query_row(
            "SELECT cadence,next_on FROM recurrences WHERE task_id=?",
            [id],
            |r| Ok((r.get::<_, String>(0)?, r.get(1)?)),
        )
        .optional()?;
    row.map(|(value, next_on)| {
        Ok(Recurrence {
            cadence: serde_json::from_value(value.into())?,
            next_on,
        })
    })
    .transpose()
}

impl Project {
    pub(super) fn repository_shortcut_path(&self) -> Result<&Path> {
        if !cfg!(target_os = "macos") {
            return Err(Error::Conflict("Repository shortcuts require macOS."));
        }
        let path = self
            .repository
            .as_deref()
            .ok_or(Error::Conflict("Set a local repository first."))?;
        let path = Path::new(path);
        if !path.is_absolute() {
            return Err(Error::Conflict(
                "Set an existing absolute repository directory.",
            ));
        }
        Ok(path)
    }
}

fn open_repository(db: &Connection, project_id: i64, app: RepositoryApp) -> Result<()> {
    let project = project_by_id(db, project_id)?;
    open_workspace(&project, app)
}

pub(crate) fn open_workspace(project: &Project, app: RepositoryApp) -> Result<()> {
    open_directory(project.repository_shortcut_path()?, app)
}

pub(super) fn open_directory(path: &Path, app: RepositoryApp) -> Result<()> {
    if !cfg!(target_os = "macos") {
        return Err(Error::Conflict("Repository shortcuts require macOS."));
    }
    if !path.is_absolute() || !path.is_dir() {
        return Err(Error::Conflict(
            "Set an existing absolute repository directory.",
        ));
    }
    let name = match app {
        RepositoryApp::Finder => "Finder",
        RepositoryApp::Terminal => "Terminal",
        RepositoryApp::Editor => "Visual Studio Code",
        RepositoryApp::OpenIdea => {
            let installed = |name: &str| {
                let bundle = format!("Applications/{name}.app");
                Path::new("/").join(&bundle).is_dir()
                    || std::env::var_os("HOME")
                        .is_some_and(|home| Path::new(&home).join(&bundle).is_dir())
            };
            if !installed("OpenIDEA") && installed("OpenIDEA Local") {
                "OpenIDEA Local"
            } else {
                "OpenIDEA"
            }
        }
        RepositoryApp::Codex => "Codex",
        RepositoryApp::Cursor => "Cursor",
        RepositoryApp::Antigravity => "Antigravity",
    };
    if !std::process::Command::new("/usr/bin/open")
        .args(["-a", name])
        .arg(path.canonicalize()?)
        .status()?
        .success()
    {
        return Err(Error::Conflict(
            "Could not open this directory. Check the application is installed.",
        ));
    }
    Ok(())
}

impl Store {
    pub fn propose_subtasks(&self, input: ProposalInput) -> Result<i64> {
        let agent = required(input.agent.trim(), "Agent name", 120)?;
        let request = identifier(&input.request_id)?;
        let plan = serde_json::to_string(&validate_plan(input.children)?)?;
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let previous = tx
            .query_row(
                "SELECT id, parent_id=?1 AND agent=?2 AND plan_json=?3
             FROM subtask_proposals WHERE request_id=?4",
                params![input.task_id, agent, plan, request],
                |r| Ok((r.get(0)?, r.get::<_, bool>(1)?)),
            )
            .optional()?;
        if let Some((id, same)) = previous {
            return if same {
                Ok(id)
            } else {
                Err(Error::Conflict(
                    "Request ID already used for another proposal.",
                ))
            };
        }
        let task = task_by_id(&tx, input.task_id)?;
        if matches!(task.status, Status::Done | Status::Canceled)
            || proposal(&tx, input.task_id)?.is_some()
        {
            return Err(Error::Conflict(
                "Choose an unfinished task without a pending proposal.",
            ));
        }
        let id = tx.query_row(
            "INSERT INTO subtask_proposals(parent_id, agent, request_id, plan_json)
             VALUES(?,?,?,?) RETURNING id",
            params![task.id, agent, request, plan],
            |r| r.get(0),
        )?;
        tx.commit()?;
        Ok(id)
    }

    pub fn plan(&self, action: PlanningAction) -> Result<()> {
        use PlanningAction::*;
        if let LinkGit {
            task_id,
            expected_revision,
            repository,
            worktree,
            base_sha,
        } = action
        {
            return self.link_git(task_id, expected_revision, &repository, &worktree, base_sha);
        }
        if let OpenWorktree {
            task_id,
            link_id,
            expected_head,
            app,
        } = action
        {
            return self.open_git_worktree(task_id, link_id, expected_head.as_deref(), app);
        }
        let mut db = self.connect()?;
        if let OpenRepository { project_id, app } = action {
            return open_repository(&db, project_id, app);
        }
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        match action {
            Favorite { project_id, value } | ArchiveProject { project_id, value } => {
                let column = if matches!(action, Favorite { .. }) {
                    "favorite"
                } else {
                    "archived"
                };
                if tx.execute(
                    &format!(
                        "UPDATE projects SET {column}=?1, updated_at={NEXT_PROJECT_UPDATE} WHERE id=?2"
                    ),
                    params![value, project_id],
                )? == 0
                {
                    return Err(Error::ProjectNotFound(project_id));
                }
            }
            Move {
                task_id,
                expected_revision,
                target,
                before_id,
            } => {
                let task = checked_task(&tx, task_id, expected_revision)?;
                if task.archived_at.is_some() {
                    return Err(Error::Conflict("Cannot move archived tasks."));
                }
                if task.status != target {
                    let step = match target {
                        Status::Planned => TaskAction::Plan,
                        Status::Ready => TaskAction::MarkReady,
                        Status::InProgress => TaskAction::Start,
                        Status::Done => TaskAction::Complete,
                        Status::Canceled => {
                            return Err(Error::Conflict(
                                "Cancel the task from its details and provide a reason.",
                            ));
                        }
                        Status::InReview => {
                            return Err(Error::Conflict(
                                "Submit Agent verification before review.",
                            ));
                        }
                    };
                    Self::advance_in(&tx, task_id, expected_revision, step)?;
                } else {
                    tx.execute(
                        "UPDATE tasks SET edit_revision=edit_revision+1 WHERE id=?",
                        [task_id],
                    )?;
                }
                reorder(&tx, &task, target, before_id)?;
            }
            Repeat {
                task_id,
                expected_revision,
                rule,
            } => {
                if checked_task(&tx, task_id, expected_revision)?.status == Status::Canceled {
                    return Err(Error::Conflict("Canceled tasks cannot repeat."));
                }
                if let Some(rule) = rule {
                    validate_calendar_date(&tx, &rule.next_on)?;
                    let past: bool =
                        tx.query_row("SELECT ?<date('now','localtime')", [&rule.next_on], |r| {
                            r.get(0)
                        })?;
                    if past {
                        return Err(Error::Conflict("Choose today or a future start date."));
                    }
                    tx.execute(
                        "INSERT INTO recurrences(task_id, cadence, next_on, anchor_day)
                         VALUES (?1, ?2, ?3, CAST(substr(?3, 9, 2) AS INTEGER))
                         ON CONFLICT(task_id) DO UPDATE SET
                            cadence = excluded.cadence, next_on = excluded.next_on,
                            anchor_day = excluded.anchor_day",
                        params![
                            task_id,
                            serde_json::to_value(rule.cadence)?.as_str(),
                            rule.next_on
                        ],
                    )?;
                } else {
                    tx.execute("DELETE FROM recurrences WHERE task_id=?", [task_id])?;
                }
                tx.execute(
                    "UPDATE tasks SET edit_revision=edit_revision+1 WHERE id=?",
                    [task_id],
                )?;
            }
            Decide {
                task_id,
                expected_revision,
                proposal_id,
                accept,
            } => {
                let parent = checked_task(&tx, task_id, expected_revision)?;
                let plan = proposal(&tx, task_id)?
                    .filter(|p| p.id == proposal_id)
                    .ok_or(Error::Conflict("Proposal changed. Refresh the task."))?;
                if accept {
                    if parent.status == Status::Done {
                        return Err(Error::Conflict("Cannot split a completed task."));
                    }
                    let mut child_ids = Vec::with_capacity(plan.children.len());
                    for child in plan.children {
                        let id = Self::insert_task_in(
                            &tx,
                            child.draft,
                            parent.project.as_ref().map(|p| p.id),
                            TaskContext::default(),
                            None,
                            None,
                            TaskPlacement {
                                parent_task_id: Some(task_id),
                                status: InitialStatus::Planned,
                                ..Default::default()
                            },
                        )?;
                        for position in child.depends_on {
                            tx.execute(
                                "INSERT INTO task_dependencies(task_id,blocker_id) VALUES(?,?)",
                                params![id, child_ids[position - 1]],
                            )?;
                        }
                        child_ids.push(id);
                    }
                }
                tx.execute(
                    "UPDATE subtask_proposals SET decision=? WHERE id=?",
                    params![if accept { "accepted" } else { "rejected" }, proposal_id],
                )?;
            }
            SetDeliveryEnvironment { update } => {
                use crate::delivery::{Reporter, environments};
                environments::save(&tx, update, Reporter::Human)?;
            }
            UnlinkGit {
                task_id,
                expected_revision,
                link_id,
            } => crate::git_links::unlink(&tx, task_id, expected_revision, link_id)?,
            OpenRepository { .. } | OpenWorktree { .. } | LinkGit { .. } => unreachable!(),
        }
        tx.commit()?;
        Ok(())
    }

    // The schedule and generated rows commit together. Concurrent UI instances serialize here.
    pub fn generate_due(&self, today: &str) -> Result<usize> {
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        validate_calendar_date(&tx, today)?;
        let mut count = 0;
        while count < 50 {
            let due = tx
                .query_row(
                    "SELECT task_id, next_on FROM recurrences WHERE next_on<=?
                 ORDER BY next_on, task_id LIMIT 1",
                    [today],
                    |r| Ok((r.get(0)?, r.get::<_, String>(1)?)),
                )
                .optional()?;
            let Some((id, date)) = due else { break };
            let task = task_by_id(&tx, id)?;
            Self::insert_task_in(
                &tx,
                TaskDraft {
                    title: task.title,
                    description: task.description,
                    criteria: task.criteria,
                },
                task.project.map(|p| p.id),
                TaskContext::default(),
                None,
                None,
                TaskPlacement {
                    tags: task.tags,
                    priority: task.priority,
                    status: InitialStatus::Planned,
                    planned_date: Some(date),
                    ..Default::default()
                },
            )?;
            tx.execute(
                "UPDATE recurrences SET next_on=CASE cadence
                WHEN 'daily' THEN date(next_on,'+1 day')
                WHEN 'weekly' THEN date(next_on,'+7 days')
                ELSE min(date(next_on,'start of month','+1 month',printf('+%d days',anchor_day-1)),
                         date(next_on,'start of month','+2 months','-1 day')) END WHERE task_id=?",
                [id],
            )?;
            tx.execute(
                "UPDATE tasks SET edit_revision=edit_revision+1 WHERE id=?",
                [id],
            )?;
            count += 1;
        }
        tx.commit()?;
        Ok(count)
    }
}

fn checked_task(db: &Connection, id: i64, revision: i64) -> Result<Task> {
    let task = task_by_id(db, id)?;
    if task.edit_revision != revision {
        return Err(Error::Conflict(
            "The task changed. Refresh it before moving it.",
        ));
    }
    Ok(task)
}

// Ready keeps its priority groups. Untouched lanes retain newest-first order.
fn reorder(db: &Connection, task: &Task, target: Status, before: Option<i64>) -> Result<()> {
    if let Some(id) = before {
        let anchor = task_by_id(db, id)?;
        if id == task.id
            || anchor.archived_at.is_some()
            || anchor.status != target
            || (target == Status::Ready && anchor.priority != task.priority)
        {
            return Err(Error::Conflict(
                "Drop within the same priority group or at the end of the lane.",
            ));
        }
    }
    db.execute(
        "WITH ranked AS MATERIALIZED (
            SELECT id, row_number() OVER (ORDER BY coalesce(board_position, id) DESC, id DESC) AS pos
            FROM tasks
            WHERE status = ?1 AND archived_at IS NULL AND id <> ?2
              AND (?1 <> 'ready' OR priority = ?3)
         ), insertion AS (
            SELECT coalesce((SELECT pos FROM ranked WHERE id = ?4),
                            (SELECT count(*) + 1 FROM ranked)) AS slot
         ), positions AS MATERIALIZED (
            SELECT id, -pos - (pos >= slot) AS rank FROM ranked, insertion
            UNION ALL SELECT ?2, -slot FROM insertion
         )
         UPDATE tasks SET board_position = rank FROM positions
         WHERE tasks.id = positions.id AND board_position IS NOT rank",
        params![target.key(), task.id, task.priority as i64, before],
    )?;
    Ok(())
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TemplateAction {
    List,
    Save { draft: TaskDraft },
    Delete { id: i64 },
}

#[derive(Serialize)]
pub struct TemplateList {
    pub items: Vec<TaskTemplate>,
}

#[derive(Serialize)]
pub struct TaskTemplate {
    pub id: i64,
    pub draft: TaskDraft,
}

impl Store {
    pub fn templates(&self, action: TemplateAction) -> Result<TemplateList> {
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(if matches!(action, TemplateAction::List) {
            TransactionBehavior::Deferred
        } else {
            TransactionBehavior::Immediate
        })?;
        match action {
            TemplateAction::List => {}
            TemplateAction::Save { draft } => {
                let draft = draft.validated(false)?;
                if draft.criteria.is_empty() && draft.description.trim().is_empty() {
                    return Err(Error::Conflict("Add a description or acceptance criteria."));
                }
                let inserted = tx.execute(
                    "INSERT INTO task_templates(name, description, criteria_json)
                     SELECT ?, ?, ? WHERE (SELECT count(*) FROM task_templates) < 50
                     ON CONFLICT(name) DO NOTHING",
                    params![
                        draft.title,
                        draft.description,
                        serde_json::to_string(&draft.criteria)?
                    ],
                )?;
                if inserted == 0 {
                    return Err(Error::Conflict(
                        "Use a unique template name and keep at most 50 templates.",
                    ));
                }
            }
            TemplateAction::Delete { id } => {
                tx.execute("DELETE FROM task_templates WHERE id=?", [id])?;
            }
        }
        let items = tx
            .prepare(
                "SELECT id, name, description, criteria_json FROM task_templates
             ORDER BY name COLLATE NOCASE",
            )?
            .query_map([], |r| {
                let criteria = r.get::<_, String>(3)?;
                Ok(TaskTemplate {
                    id: r.get(0)?,
                    draft: TaskDraft {
                        title: r.get(1)?,
                        description: r.get(2)?,
                        criteria: serde_json::from_str(&criteria)
                            .map_err(|err| column_error(3, err))?,
                    },
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        tx.commit()?;
        Ok(TemplateList { items })
    }
}
