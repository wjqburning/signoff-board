pub(crate) mod batches;
pub(crate) mod recurrence;
mod templates;
pub(crate) mod workspace;

use super::{
    Error, InitialStatus, NEXT_PROJECT_UPDATE, Result, Status, Store, Task, TaskAction,
    TaskContext, TaskDraft, TaskPlacement, identifier, required, task_by_id,
    validate_calendar_date,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

pub use recurrence::{Cadence, Recurrence};
pub use templates::{TaskTemplate, TemplateAction, TemplateList};
pub use workspace::RepositoryApp;
use workspace::open_repository;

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
    SyncGitCommits {
        task_id: i64,
        expected_revision: i64,
        link_id: i64,
        decision: Option<crate::git_links::commits::Decision>,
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
    DecideBatch {
        proposal_id: i64,
        request_id: String,
        accept: bool,
    },
    Decide {
        task_id: i64,
        expected_revision: i64,
        proposal_id: i64,
        accept: bool,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct ProposedTask {
    pub draft: TaskDraft,
    /// 1-based positions in the plan. Subtask proposals require earlier positions.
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
            children: PlanKind::Subtasks.validate(serde_json::from_str(&json)?)?,
        })
    })
    .transpose()
}

pub(crate) enum PlanKind {
    Subtasks,
    Batch,
}

impl PlanKind {
    pub(crate) fn validate(self, tasks: Vec<ProposedTask>) -> Result<Vec<ProposedTask>> {
        let count = tasks.len();
        if !(1..=30).contains(&count) {
            return Err(Error::Invalid(
                match self {
                    PlanKind::Subtasks => "Propose 1–30 subtasks.",
                    PlanKind::Batch => "Propose 1–30 tasks.",
                }
                .into(),
            ));
        }
        let mut titles = std::collections::HashSet::new();
        let mut validated = Vec::with_capacity(count);
        for (index, mut task) in tasks.into_iter().enumerate() {
            task.draft = task.draft.validated(matches!(self, PlanKind::Batch))?;
            if matches!(self, PlanKind::Batch) && !titles.insert(task.draft.title.to_lowercase()) {
                return Err(Error::Invalid(
                    "Each task in a batch needs a distinct title.".into(),
                ));
            }
            task.depends_on.sort_unstable();
            let limit = match self {
                PlanKind::Subtasks => index,
                PlanKind::Batch => count,
            };
            if task
                .depends_on
                .iter()
                .any(|&p| p == 0 || p > limit || p == index + 1)
                || task.depends_on.windows(2).any(|w| w[0] == w[1])
            {
                let message = match self {
                    PlanKind::Subtasks => {
                        "Dependencies must be unique earlier positions starting at 1."
                    }
                    PlanKind::Batch => "Use unique 1-based positions of other tasks in this batch.",
                };
                return Err(Error::Invalid(message.into()));
            }
            validated.push(task);
        }
        Ok(validated)
    }
}

fn create_plan(
    tx: &rusqlite::Transaction<'_>,
    tasks: Vec<ProposedTask>,
    project_id: Option<i64>,
    parent_task_id: Option<i64>,
) -> Result<Vec<i64>> {
    let mut ids = Vec::with_capacity(tasks.len());
    let mut dependencies = Vec::with_capacity(tasks.len());
    for task in tasks {
        ids.push(Store::insert_task_in(
            tx,
            task.draft,
            project_id,
            TaskContext::default(),
            None,
            None,
            TaskPlacement {
                parent_task_id,
                status: if parent_task_id.is_some() {
                    InitialStatus::Planned
                } else {
                    InitialStatus::Ready
                },
                ..Default::default()
            },
        )?);
        dependencies.push(task.depends_on);
    }
    let mut edge = tx.prepare("INSERT INTO task_dependencies(task_id,blocker_id) VALUES(?,?)")?;
    for (&id, positions) in ids.iter().zip(dependencies) {
        for position in positions {
            edge.execute(params![id, ids[position - 1]])?;
        }
    }
    Ok(ids)
}

enum ProposalTarget {
    Parent(i64),
    Project(Option<i64>),
}

impl Store {
    pub fn propose_subtasks(&self, input: ProposalInput) -> Result<i64> {
        self.submit_proposal(
            ProposalTarget::Parent(input.task_id),
            &input.agent,
            &input.request_id,
            input.children,
        )
    }

    pub fn propose_task_batch(&self, input: batches::TaskBatchInput) -> Result<i64> {
        self.submit_proposal(
            ProposalTarget::Project(input.project_id),
            &input.agent,
            &input.request_id,
            input.tasks,
        )
    }

    fn submit_proposal(
        &self,
        target: ProposalTarget,
        agent: &str,
        request_id: &str,
        tasks: Vec<ProposedTask>,
    ) -> Result<i64> {
        let agent = required(agent.trim(), "Agent name", 120)?;
        let request = identifier(request_id)?;
        let (scope, tasks, lookup, insert) = match target {
            ProposalTarget::Parent(id) => (
                Some(id),
                PlanKind::Subtasks.validate(tasks)?,
                "SELECT id, parent_id=?1 AND agent=?2 AND plan_json=?3
                 FROM subtask_proposals WHERE request_id=?4",
                "INSERT INTO subtask_proposals(parent_id,agent,plan_json,request_id)
                 VALUES(?,?,?,?) RETURNING id",
            ),
            ProposalTarget::Project(id) => (
                id,
                batches::schedule(tasks)?.0,
                "SELECT id, project_id IS ?1 AND agent=?2 AND plan_json=?3
                 FROM task_batch_proposals WHERE request_id=?4",
                "INSERT INTO task_batch_proposals(project_id,agent,plan_json,request_id)
                 VALUES(?,?,?,?) RETURNING id",
            ),
        };
        let plan = serde_json::to_string(&tasks)?;
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Replay the normalized request even if its parent or project has since changed.
        let args = params![scope, agent, plan, request];
        if let Some((id, same)) = tx
            .query_row(lookup, args, |r| Ok((r.get(0)?, r.get::<_, bool>(1)?)))
            .optional()?
        {
            return if same {
                Ok(id)
            } else {
                Err(Error::Conflict(
                    "Request ID already used for another proposal.",
                ))
            };
        }
        match target {
            ProposalTarget::Parent(id) => {
                let unavailable: bool = tx
                    .query_row(
                        "SELECT status IN ('done','canceled') OR EXISTS (
                            SELECT 1 FROM subtask_proposals WHERE parent_id=?1 AND decision IS NULL
                         ) FROM tasks WHERE id=?1",
                        [id],
                        |row| row.get(0),
                    )
                    .optional()?
                    .ok_or(Error::NotFound(id))?;
                if unavailable {
                    return Err(Error::Conflict(
                        "Choose an unfinished task without a pending proposal.",
                    ));
                }
            }
            ProposalTarget::Project(id) => batches::check_pending(&tx, id, &plan)?,
        }
        let id = tx.query_row(insert, args, |r| r.get(0))?;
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
        if let SyncGitCommits {
            task_id,
            expected_revision,
            link_id,
            decision,
        } = action
        {
            crate::git_links::commits::sync(
                &mut db,
                task_id,
                link_id,
                expected_revision,
                decision,
                |db| task_by_id(db, task_id),
            )?;
            return Ok(());
        }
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
            DecideBatch {
                proposal_id,
                request_id,
                accept,
            } => batches::decide(&tx, proposal_id, &request_id, accept)?,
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
                    create_plan(
                        &tx,
                        plan.children,
                        parent.project.as_ref().map(|p| p.id),
                        Some(task_id),
                    )?;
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
            OpenRepository { .. }
            | OpenWorktree { .. }
            | LinkGit { .. }
            | SyncGitCommits { .. } => unreachable!(),
        }
        tx.commit()?;
        Ok(())
    }
}

fn checked_task(db: &Connection, id: i64, revision: i64) -> Result<Task> {
    let task = task_by_id(db, id)?;
    if task.edit_revision != revision {
        return Err(Error::Conflict(crate::task_lifecycle::STALE_MOVE));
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
