use super::AgentLaunch;
use crate::{Error, RepositoryApp, Result, Store, board_ui::BoardLocale, planning};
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

fn prompt(launch: &AgentLaunch, locale: BoardLocale, client: Client) -> String {
    let agent = match client {
        Client::Codex => return super::codex::draft(launch, locale).0,
        Client::ClaudeCode => "Claude Code",
        Client::Cursor => "Cursor",
        Client::GeminiCli => "Gemini CLI",
        Client::Antigravity => "Antigravity",
        Client::Other => "Agent",
    };
    let AgentLaunch { task, launch_id } = launch;
    let id = task.id;
    let revision = task.edit_revision;
    match locale {
        BoardLocale::English => format!(
            "{agent}, work on Signoff Board task #{id}. Call get_task with task_id {id}. Stop unless Ready, unblocked and edit_revision is {revision}.\n\
             If this session has a real HTTP(S) link, call link_agent_session with task_id {id}, launch_id {launch_id} and session_url before claiming. Never invent a link. Stop on failure.\n\
             Read the current requirements and latest feedback. Use claim_task with a fresh UUID v4 and your agent name. Record progress, recheck requirements_change and submit verification with evidence for every criterion."
        ),
        BoardLocale::Chinese => format!(
            "{agent}，请处理验收看板任务 #{id}。用 task_id {id} 调用 get_task，确认任务待领取、无阻塞且 edit_revision 为 {revision}，否则停止。\n\
             如果当前会话有真实的 HTTP(S) 链接，在领取前调用 link_agent_session，传入 task_id {id}、launch_id {launch_id} 和 session_url。不要编造链接。关联失败则停止。\n\
             阅读最新要求和反馈，用新的 UUID v4 和自己的 Agent 名称调用 claim_task。记录进度，复查 requirements_change，按每条验收条件提交验证证据。"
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
    let client = match mode {
        LaunchMode::Copy(client) => client,
        LaunchMode::Open(Client::Codex) => {
            let url = super::codex::codex_launch_url(&launch, locale)?;
            open::that(url.as_str()).map_err(|error| {
                Error::Invalid(format!("Could not open a new Codex draft: {error}"))
            })?;
            return Ok(Handoff::Draft);
        }
        LaunchMode::Open(client) => {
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
            planning::open_workspace(project, app)?;
            client
        }
    };
    Ok(Handoff::Prompt {
        prompt: prompt(&launch, locale, client),
    })
}
