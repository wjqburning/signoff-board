use super::AgentLaunch;
use crate::{
    CommentDraft, CommentReference, Error, RepositoryApp, Result, Status, Store,
    board_ui::BoardLocale, claims::release_assignment, comments, ensure_unblocked, optional,
    planning, task_by_id,
};
use rusqlite::{TransactionBehavior, params};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Clone, Copy)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Client {
    Codex,
    ClaudeCode,
    Cursor,
    GeminiCli,
    Antigravity,
    Other,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum LaunchMode {
    Open(Client),
    Copy(Client),
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Handoff {
    Draft,
    Prompt { prompt: String },
}

impl Client {
    fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::ClaudeCode => "Claude Code",
            Self::Cursor => "Cursor",
            Self::GeminiCli => "Gemini CLI",
            Self::Antigravity => "Antigravity",
            Self::Other => "Agent",
        }
    }
}

fn prompt(launch: &AgentLaunch, locale: BoardLocale, client: Client) -> String {
    if matches!(client, Client::Codex) {
        return super::codex::draft(launch, locale).0;
    }
    let agent = client.name();
    let AgentLaunch { task, launch_id } = launch;
    let id = task.id;
    let revision = task.edit_revision;
    let reporting = super::reporting_instructions(locale);
    match locale {
        BoardLocale::English => format!(
            "{agent}, work on Signoff Board task #{id}. Call get_task with task_id {id}. Stop unless Ready, unblocked and edit_revision is {revision}.\n\
             If this session has a real HTTP(S) link, call link_agent_session with task_id {id}, launch_id {launch_id} and session_url before claiming. Never invent a link. Stop on failure.\n\
             Read the current requirements and latest feedback. Use claim_task with launch_id {launch_id}, a fresh UUID v4 for claim_id and your agent name. Record progress, recheck requirements_change and submit verification with evidence for every criterion. {reporting}"
        ),
        BoardLocale::Chinese => format!(
            "{agent}，请处理验收看板任务 #{id}。用 task_id {id} 调用 get_task，确认任务待领取、无阻塞且 edit_revision 为 {revision}，否则停止。\n\
             如果当前会话有真实的 HTTP(S) 链接，在领取前调用 link_agent_session，传入 task_id {id}、launch_id {launch_id} 和 session_url。不要编造链接。关联失败则停止。\n\
             阅读最新要求和反馈，调用 claim_task，传入 launch_id {launch_id}、新生成的 UUID v4 作为 claim_id 和自己的 Agent 名称。记录进度，复查 requirements_change，按每条验收条件提交验证证据。{reporting}"
        ),
    }
}

pub fn start_agent_task(
    store: &Store,
    task_id: i64,
    expected_revision: i64,
    locale: BoardLocale,
    mode: LaunchMode,
) -> Result<Handoff> {
    let launch = store.prepare_agent_launch(task_id, expected_revision)?;
    let client = mode.client();
    let handoff = dispatch(&launch, locale, mode)?;
    // Opening another app is not transactional. Do not mark a failed launch,
    // or revive a handoff invalidated by an edit or claim in the meantime.
    let saved = store.connect()?.execute(
        &format!(
            "INSERT INTO pending_agent_launches(task_id, agent, created_at)
             SELECT id, ?3, {} FROM tasks
             WHERE id=?1 AND session_launch_id=?2 AND status='ready' AND edit_revision=?4
             ON CONFLICT(task_id) DO UPDATE SET agent=excluded.agent, created_at=excluded.created_at",
            crate::NOW
        ),
        rusqlite::params![task_id, launch.launch_id, client.name(), expected_revision],
    )?;
    if saved == 0 {
        return Err(Error::Conflict(
            "The task changed during handoff. Check the current task before proceeding.",
        ));
    }
    Ok(handoff)
}

impl LaunchMode {
    fn client(&self) -> Client {
        match self {
            Self::Open(client) | Self::Copy(client) => *client,
        }
    }
}

fn dispatch(launch: &AgentLaunch, locale: BoardLocale, mode: LaunchMode) -> Result<Handoff> {
    let client = mode.client();
    if let LaunchMode::Open(client) = mode {
        if matches!(client, Client::Codex) {
            let url = super::codex::codex_launch_url(launch, locale)?;
            open::that(url.as_str()).map_err(|error| {
                Error::Invalid(format!("Could not open a new Codex draft: {error}"))
            })?;
            return Ok(Handoff::Draft);
        }
        let app = match client {
            Client::ClaudeCode | Client::GeminiCli => RepositoryApp::Terminal,
            Client::Cursor => RepositoryApp::Cursor,
            Client::Antigravity => RepositoryApp::Antigravity,
            _ => return Err(Error::Conflict("Use copy mode for this client.")),
        };
        let project = launch
            .task
            .project
            .as_ref()
            .ok_or(Error::Conflict("Set a local repository first."))?;
        planning::workspace::open_workspace(project, app)?;
    }
    Ok(Handoff::Prompt {
        prompt: prompt(launch, locale, client),
    })
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Transfer {
    task_id: i64,
    expected_revision: i64,
    expected_event_id: i64,
    claim_event_id: Option<i64>,
    #[serde(default)]
    reason: String,
    locale: BoardLocale,
    mode: LaunchMode,
}

#[derive(Serialize)]
pub struct TransferReceipt {
    revision: i64,
    handoff: Handoff,
    open_error: Option<String>,
}

// Only the board can confirm a takeover. Reserve the replacement claim before
// contacting a client so no agent can claim the task in between these steps.
pub fn transfer_agent_task(store: &Store, transfer: Transfer) -> Result<TransferReceipt> {
    let Transfer {
        task_id: id,
        expected_revision,
        expected_event_id,
        claim_event_id,
        reason,
        locale,
        mode,
    } = transfer;
    if matches!(mode, LaunchMode::Open(Client::Other)) {
        return Err(Error::Conflict("Use copy mode for this client."));
    }
    let client = mode.client();
    let target = client.name();
    let reason = optional(&reason, "Handoff note", 7600)?;
    let mut db = store.connect()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let task = task_by_id(&tx, id)?;
    let latest: Option<i64> = tx.query_row(
        "SELECT max(id) FROM task_events WHERE task_id=?1",
        [id],
        |r| r.get(0),
    )?;
    if task.archived_at.is_some()
        || task.edit_revision != expected_revision
        || latest != Some(expected_event_id)
    {
        return Err(Error::Conflict(
            "The task changed. Review the latest progress before transferring.",
        ));
    }
    ensure_unblocked(&tx, id)?;
    let heading = match locale {
        BoardLocale::English => format!("Handed off to {target}"),
        BoardLocale::Chinese => format!("转交给 {target}"),
    };
    match (task.status, claim_event_id) {
        (Status::InProgress, Some(claim)) => release_assignment(&tx, id, claim, &heading)?,
        (Status::Ready, None) => {}
        _ => {
            return Err(Error::Conflict(
                "The task or its claim changed. Refresh to see its current status.",
            ));
        }
    }
    comments::insert(
        &tx,
        CommentDraft {
            task_id: id,
            request_id: uuid::Uuid::new_v4().to_string(),
            body: format!("**{heading}**\n\n{reason}").trim_end().to_owned(),
            reference: Some(CommentReference::Event(expected_event_id)),
            files: Vec::new(),
        },
        None,
        task.context.session_url.as_deref(),
        None,
    )?;
    let launch_id = uuid::Uuid::new_v4().to_string();
    tx.execute(
        &format!(
            "UPDATE tasks SET session_url=NULL, session_launch_id=?2,
                edit_revision=edit_revision+1, updated_at={} WHERE id=?1",
            crate::NOW
        ),
        params![id, launch_id],
    )?;
    tx.execute(
        &format!(
            "INSERT INTO pending_agent_launches(task_id,agent,created_at,is_transfer)
             VALUES (?1,?2,{},1)",
            crate::NOW
        ),
        params![id, target],
    )?;
    let launch = AgentLaunch {
        task: task_by_id(&tx, id)?,
        launch_id,
    };
    tx.commit()?;

    // The old claim must stay invalid even if the OS cannot open the client.
    let (handoff, open_error) = match dispatch(&launch, locale, mode) {
        Ok(sent) => (sent, None),
        Err(error) => (
            Handoff::Prompt {
                prompt: prompt(&launch, locale, client),
            },
            Some(error.to_string()),
        ),
    };
    Ok(TransferReceipt {
        revision: launch.task.edit_revision,
        handoff,
        open_error,
    })
}
