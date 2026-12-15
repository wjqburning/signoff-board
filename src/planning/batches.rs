use super::{PlanKind, ProposedTask, create_plan};
use crate::{Error, Result, Store, identifier, required};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskBatchInput {
    pub agent: String,
    /// Fresh UUID v4. Reuse only for a retry of this exact proposal.
    pub request_id: String,
    pub project_id: Option<i64>,
    /// 1–30 independent tasks with acceptance criteria. Forward references are allowed.
    pub tasks: Vec<ProposedTask>,
}

#[derive(Serialize)]
pub struct TaskBatch {
    pub id: i64,
    pub request_id: String,
    pub agent: String,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub tasks: Vec<ProposedTask>,
    pub stages: Vec<Vec<usize>>,
    pub decision: Option<String>,
    pub task_ids: Option<Vec<i64>>,
}

// Keep the agent's original positions stable across the preview, edges and receipt.
fn schedule(items: Vec<ProposedTask>) -> Result<(Vec<ProposedTask>, Vec<Vec<usize>>)> {
    let tasks = PlanKind::Batch.validate(items)?;
    let mut done = vec![false; tasks.len()];
    let mut stages = Vec::new();
    while done.contains(&false) {
        let next: Vec<_> = tasks
            .iter()
            .enumerate()
            .filter(|(i, task)| !done[*i] && task.depends_on.iter().all(|p| done[p - 1]))
            .map(|(i, _)| i + 1)
            .collect();
        if next.is_empty() {
            return Err(Error::Invalid(
                "The task batch contains a dependency cycle.".into(),
            ));
        }
        for &position in &next {
            done[position - 1] = true;
        }
        stages.push(next);
    }
    Ok((tasks, stages))
}

fn active_project(db: &Connection, project: Option<i64>) -> Result<()> {
    if let Some(id) = project
        && !db
            .prepare("SELECT 1 FROM projects WHERE id=? AND archived=0")?
            .exists([id])?
    {
        return Err(Error::Conflict(
            "Choose an active project for the task batch.",
        ));
    }
    Ok(())
}

impl Store {
    pub fn propose_task_batch(&self, input: TaskBatchInput) -> Result<i64> {
        let request = identifier(&input.request_id)?;
        let agent = required(input.agent.trim(), "Agent name", 120)?;
        let (tasks, _) = schedule(input.tasks)?;
        let plan = serde_json::to_string(&tasks)?;
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some((id, same)) = tx
            .query_row(
                "SELECT id, agent=?2 AND project_id IS ?3 AND plan_json=?4
             FROM task_batch_proposals WHERE request_id=?1",
                params![request, agent, input.project_id, plan],
                |r| Ok((r.get(0)?, r.get::<_, bool>(1)?)),
            )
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
        active_project(&tx, input.project_id)?;
        if tx
            .prepare(
                "SELECT 1 FROM task_batch_proposals
             WHERE decision IS NULL AND project_id IS ?1 AND plan_json=?2",
            )?
            .exists(params![input.project_id, plan])?
        {
            return Err(Error::Conflict(
                "An identical task batch is already pending.",
            ));
        }
        let id = tx.query_row(
            "INSERT INTO task_batch_proposals(request_id,agent,project_id,plan_json)
             VALUES(?,?,?,?) RETURNING id",
            params![request, agent, input.project_id, plan],
            |r| r.get(0),
        )?;
        tx.commit()?;
        Ok(id)
    }

    pub fn task_batch(&self, id: i64) -> Result<TaskBatch> {
        read(&self.connect()?, id)
    }
}

// A receipt maps proposal positions to generated IDs even after task deletion.
fn receipt(json: Option<String>, count: usize) -> Result<Option<Vec<i64>>> {
    let Some(json) = json else { return Ok(None) };
    let ids: Vec<i64> = serde_json::from_str(&json)?;
    if ids.len() != count || ids.iter().any(|id| *id <= 0) || ids.windows(2).any(|w| w[0] >= w[1]) {
        return Err(Error::Conflict("Invalid task batch receipt."));
    }
    Ok(Some(ids))
}

fn read(db: &Connection, id: i64) -> Result<TaskBatch> {
    let (request_id, agent, project_id, project_name, plan, decision, ids) = db
        .query_row(
            "SELECT b.request_id,b.agent,b.project_id,p.name,b.plan_json,b.decision,b.task_ids
         FROM task_batch_proposals b LEFT JOIN projects p ON p.id=b.project_id WHERE b.id=?",
            [id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get::<_, String>(4)?,
                    r.get(5)?,
                    r.get::<_, Option<String>>(6)?,
                ))
            },
        )
        .optional()?
        .ok_or(Error::Conflict("Task batch not found."))?;
    let (tasks, stages) = schedule(serde_json::from_str(&plan)?)?;
    Ok(TaskBatch {
        id,
        request_id,
        agent,
        project_id,
        project_name,
        stages,
        task_ids: receipt(ids, tasks.len())?,
        tasks,
        decision,
    })
}

pub(super) fn decide(tx: &Transaction<'_>, id: i64, request: &str, accept: bool) -> Result<()> {
    let batch = read(tx, id)?;
    if batch.request_id != request || batch.decision.is_some() {
        return Err(Error::Conflict("Task batch changed. Refresh the proposal."));
    }
    let ids = if accept {
        active_project(tx, batch.project_id)?;
        Some(serde_json::to_string(&create_plan(
            tx,
            batch.tasks,
            batch.project_id,
            None,
        )?)?)
    } else {
        None
    };
    tx.execute(
        "UPDATE task_batch_proposals SET decision=?,task_ids=? WHERE id=?",
        params![if accept { "accepted" } else { "rejected" }, ids, id],
    )?;
    Ok(())
}

#[cfg(any(feature = "desktop", feature = "mcp", test))]
pub(crate) fn validate_backup(db: &Connection) -> Result<()> {
    if db.prepare(
        "SELECT 1 FROM incoming.task_batch_proposals b LEFT JOIN incoming.projects p ON p.id=b.project_id
         WHERE b.decision IS NULL AND b.project_id IS NOT NULL AND p.id IS NULL",
    )?.exists([])? {
        return Err(Error::Conflict("A pending task batch refers to a missing project."));
    }
    let mut stmt = db.prepare(
        "SELECT request_id, plan_json, task_ids, agent FROM incoming.task_batch_proposals",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        identifier(&row.get::<_, String>(0)?)?;
        required(row.get::<_, String>(3)?.trim(), "Agent name", 120)?;
        let (tasks, _) = schedule(serde_json::from_str(&row.get::<_, String>(1)?)?)?;
        receipt(row.get(2)?, tasks.len())?;
    }
    Ok(())
}
