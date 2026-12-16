//! A read-only checkpoint for a known task. Never recover credentials by agent name.
mod incremental;

use super::changes::ChangeCursor;
use crate::{
    AgentActivity, AgentState, CheckOutcome, GitLink, RequirementsChange, Result, Status, Store,
    Task, TaskEvent, TaskReference, active_claim_event_id, dashboard, git_links, history,
    identifier, read_task_reference, require_claim, task_by_id, task_details::LatestEvents,
    verification,
};
pub use incremental::{Response, ResumeHistory};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResumeQuery {
    pub task_id: i64,
    /// Optional UUID v4 from your existing claim. Omit if lost. Never guess or create one here.
    pub claim_id: Option<String>,
    /// Resume cursor from a retained get_resume_context response. Omit for a full read.
    pub since: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum NextStep {
    AwaitPlanning,
    ResolvePrerequisites,
    FollowHandoff,
    ClaimTask,
    RequestTransferOrUseOriginalClaim,
    ManualWorkInProgress,
    AwaitInput,
    CheckBlocker,
    InvestigateFailure,
    CheckExistingWork,
    ContinueClaim,
    AwaitHumanReview,
    Closed,
}

#[derive(Serialize)]
struct CommentPreview {
    id: i64,
    agent: Option<String>,
    created_at: String,
    body: String,
    truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    previous_session_url: Option<String>,
}

#[derive(Serialize)]
struct Progress {
    from_current_claim: bool,
    #[serde(flatten)]
    event: TaskEvent,
}

#[derive(Serialize)]
struct Round {
    id: i64,
    actor: String,
    created_at: String,
    summary: String,
    outcome: CheckOutcome,
    unmet_criteria: Vec<usize>,
}

#[derive(Serialize)]
struct Details {
    #[serde(skip_serializing_if = "Option::is_none")]
    handoff_summary: Option<crate::HandoffSummary>,
    blockers: Vec<TaskReference>,
    git_links: Vec<GitLink>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_activity: Option<AgentActivity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    active_claim_event_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    requirements_change: Option<RequirementsChange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    latest_progress: Option<Progress>,
    #[serde(skip_serializing_if = "Option::is_none")]
    latest_verification: Option<Round>,
    #[serde(skip_serializing_if = "Option::is_none")]
    latest_return: Option<TaskEvent>,
    return_items: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    latest_release: Option<TaskEvent>,
}

fn next_step(
    task: &Task,
    activity: Option<&AgentActivity>,
    blockers: &[TaskReference],
    validated_claim: Option<&str>,
) -> NextStep {
    let state = activity.map(|a| a.state);
    match task.status {
        Status::Done | Status::Canceled => NextStep::Closed,
        Status::InReview => NextStep::AwaitHumanReview,
        Status::Planned => NextStep::AwaitPlanning,
        Status::Ready if !blockers.is_empty() => NextStep::ResolvePrerequisites,
        Status::Ready if state == Some(AgentState::WaitingStart) => NextStep::FollowHandoff,
        Status::Ready => NextStep::ClaimTask,
        Status::InProgress if task.agent.is_none() => NextStep::ManualWorkInProgress,
        Status::InProgress if validated_claim.is_none() => {
            NextStep::RequestTransferOrUseOriginalClaim
        }
        Status::InProgress => match state {
            Some(AgentState::WaitingInput) => NextStep::AwaitInput,
            Some(AgentState::Blocked) => NextStep::CheckBlocker,
            Some(AgentState::Failed) => NextStep::InvestigateFailure,
            Some(AgentState::Running) => NextStep::ContinueClaim,
            _ => NextStep::CheckExistingWork,
        },
    }
}

impl ResumeHistory {
    pub fn read(&self, store: &Store, query: ResumeQuery) -> Result<Response> {
        let id = query.task_id;
        let mut db = store.connect()?;
        let tx = db.transaction()?;
        let task = task_by_id(&tx, id)?;
        let validated_claim = query
            .claim_id
            .as_deref()
            .map(|token| require_claim(&tx, &task, &identifier(token)?))
            .transpose()?;
        let previous = query
            .since
            .as_deref()
            .map(|key| self.lookup(key))
            .transpose()?;
        let (position, _) =
            ChangeCursor::read(store, &tx, id, previous.as_ref().map(|s| &s.position))?;
        let active_claim_event_id = active_claim_event_id(&tx, id)?;
        let latest = LatestEvents::read(&tx, &task, None)?;
        let latest_return = latest.returned;
        let latest_verification = latest
            .verification
            .map(|event| -> Result<Round> {
                let report = event
                    .verification
                    .ok_or(crate::Error::Conflict("Missing verification."))?;
                Ok(Round {
                    id: event.id,
                    actor: event.actor,
                    created_at: event.created_at,
                    outcome: report.outcome(),
                    unmet_criteria: report
                        .checks
                        .iter()
                        .filter(|check| check.outcome() != CheckOutcome::Passed)
                        .flat_map(|check| check.criteria().iter().copied())
                        .collect(),
                    summary: report.summary,
                })
            })
            .transpose()?;
        let blockers: Vec<_> = tx.prepare(
            "SELECT id,title,status FROM unfinished_task_dependencies WHERE task_id=?1 ORDER BY id",
        )?.query_map([id], read_task_reference)?.collect::<rusqlite::Result<_>>()?;
        let agent_activity = dashboard::activities(&tx, &[id])?.remove(&id);
        let latest_progress = latest.progress.map(|event| Progress {
            from_current_claim: active_claim_event_id.is_some_and(|start| event.id > start),
            event,
        });
        let step = next_step(&task, agent_activity.as_ref(), &blockers, validated_claim);
        let details = Details {
            handoff_summary: if position.comment_id == 0 {
                None
            } else {
                crate::comments::latest_handoff(&tx, &task, None)?
            },
            blockers,
            git_links: git_links::list(&tx, id)?,
            agent_activity,
            active_claim_event_id,
            requirements_change: history::latest_change(&tx, active_claim_event_id)?,
            latest_progress,
            latest_verification,
            return_items: verification::return_items(&tx, id, latest_return.as_ref())?,
            latest_return,
            latest_release: latest.released,
        };
        let after = previous
            .as_ref()
            .map(|snapshot| snapshot.position.comment_id);
        let comments = if after.unwrap_or(0) == position.comment_id {
            Vec::new()
        } else {
            comments(&tx, id, after)?
        };
        drop(tx);
        let context = Context {
            position,
            task,
            details,
            step,
            comments,
        };
        self.response(context, previous.as_deref())
    }
}

struct Context {
    position: ChangeCursor,
    task: Task,
    details: Details,
    step: NextStep,
    comments: Vec<CommentPreview>,
}

const RECENT: usize = 3;

fn comments(db: &Connection, task_id: i64, after: Option<i64>) -> Result<Vec<CommentPreview>> {
    // The initial read shows the newest previews. Deltas drain oldest first
    // so new arrivals cannot push an unread comment off the page.
    let (order, limit) = if after.is_some() {
        ("ASC", 10)
    } else {
        ("DESC", RECENT as i64 + 1)
    };
    let mut statement = db.prepare(&format!(
        "SELECT id,agent,created_at,substr(body,1,500),length(body)>500,previous_session_url
         FROM task_comments WHERE task_id=?1 AND id>?2 ORDER BY id {order} LIMIT ?3"
    ))?;
    let rows = statement
        .query_map(
            rusqlite::params![task_id, after.unwrap_or(0), limit],
            |row| {
                Ok(CommentPreview {
                    id: row.get(0)?,
                    agent: row.get(1)?,
                    created_at: row.get(2)?,
                    body: row.get(3)?,
                    truncated: row.get(4)?,
                    previous_session_url: row.get(5)?,
                })
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}
