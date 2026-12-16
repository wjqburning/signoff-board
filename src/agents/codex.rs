#[cfg(any(feature = "desktop", feature = "mcp"))]
use crate::{Error, Result, agents::AgentLaunch, board_ui::BoardLocale};
#[cfg(feature = "mcp")]
use crate::{Store, Task};
#[cfg(any(feature = "desktop", feature = "mcp"))]
use std::path::Path;

pub fn codex_chat_link(value: &str) -> Option<String> {
    let id = value
        .strip_prefix("codex://threads/")?
        .parse::<uuid::Uuid>()
        .ok()?;
    Some(format!("codex://threads/{id}"))
}

#[cfg(feature = "mcp")]
impl Store {
    pub fn link_codex_session(&self, id: i64, launch_id: &str, thread_id: &str) -> Result<Task> {
        let url = codex_chat_link(&format!("codex://threads/{thread_id}"))
            .ok_or_else(|| Error::Invalid("The Codex thread ID must be a UUID.".into()))?;
        self.link_agent_session(id, launch_id, &url)
    }
}

#[cfg(any(feature = "desktop", feature = "mcp"))]
pub(crate) fn codex_chat_url(url: &str, prompt: Option<&str>) -> Result<url::Url> {
    let canonical = codex_chat_link(url)
        .ok_or_else(|| Error::Invalid("Enter a codex://threads/ chat link.".into()))?;
    let mut url = url::Url::parse(&canonical).expect("canonical Codex chat link");
    if let Some(prompt) = prompt {
        if prompt.trim().is_empty() {
            return Err(Error::Invalid("Enter a Codex draft prompt.".into()));
        }
        url.query_pairs_mut().append_pair("prompt", prompt);
    }
    Ok(url)
}

#[cfg(any(feature = "desktop", feature = "mcp"))]
pub fn open_codex_chat(url: &str, prompt: Option<&str>) -> Result<CodexDraftOpened> {
    let url = codex_chat_url(url, prompt)?;
    open_draft_url(&url)
}

#[cfg(any(feature = "desktop", feature = "mcp"))]
pub(crate) fn open_draft_url(url: &url::Url) -> Result<CodexDraftOpened> {
    open::that(url.as_str())
        .map_err(|error| Error::Invalid(format!("Could not open the Codex chat: {error}")))
        .map(|()| CodexDraftOpened { opened: true })
}

#[cfg(any(feature = "desktop", feature = "mcp"))]
#[derive(serde::Serialize)]
pub struct CodexDraftOpened {
    opened: bool,
}

#[cfg(any(feature = "desktop", feature = "mcp"))]
pub(super) fn draft(launch: &AgentLaunch, locale: BoardLocale) -> (String, String) {
    let AgentLaunch { task, launch_id } = launch;
    let (instructions, description, criteria, full_brief) = match locale {
        BoardLocale::English => (
            format!(
                concat!(
                    "Work on Signoff Board task #{} — {}\n\n",
                    "Read get_task first. Stop unless Ready, unblocked and edit_revision is {}. Read this chat’s UUID from CODEX_THREAD_ID. ",
                    "Call the Signoff Board MCP tool link_codex_session with task_id {}, launch_id {}, and thread_id set to that UUID. ",
                    "Stop if linking fails. Use the task returned by the tool as the current brief. ",
                    "Call claim_task with the same launch_id and a fresh claim_id (UUID v4). Before verification check get_task for requirements_change.\n"
                ),
                task.id, task.title, task.edit_revision, task.id, launch_id
            ),
            "Task description",
            "Acceptance criteria",
            "Use the full description and acceptance criteria from the MCP tool result.",
        ),
        BoardLocale::Chinese => (
            format!(
                concat!(
                    "处理 Signoff Board 任务 #{}：{}\n\n",
                    "先调用 get_task，确认待领取、无阻塞且 edit_revision 为 {}，否则停止。用 CODEX_THREAD_ID 读取当前会话的 UUID。",
                    "调用 Signoff Board MCP 工具 link_codex_session，传入 task_id {}、launch_id {}，并将 thread_id 设为这个 UUID。",
                    "如果关联失败，请停止。以工具返回的任务内容为准。",
                    "调用 claim_task，沿用 launch_id，并用新的 UUID v4 作为 claim_id。验收前用 get_task 核对 requirements_change。\n"
                ),
                task.id, task.title, task.edit_revision, task.id, launch_id
            ),
            "任务描述",
            "验收条件",
            "请从 MCP 工具的返回结果读取完整任务描述和验收条件。",
        ),
    };
    let instructions = format!("{instructions}{}\n", super::reporting_instructions(locale));
    let prompt = format!(
        "{instructions}\n## {description}\n{}\n\n## {criteria}\n{}\n",
        task.description,
        crate::markdown::numbered_criteria(&task.criteria)
    );

    (prompt, format!("{instructions}\n{full_brief}"))
}

#[cfg(any(feature = "desktop", feature = "mcp"))]
pub(crate) fn codex_launch_url(launch: &AgentLaunch, locale: BoardLocale) -> Result<url::Url> {
    let (prompt, short) = draft(launch, locale);
    let repository = launch
        .task
        .project
        .as_ref()
        .and_then(|project| project.repository.as_deref());
    new_draft_url(repository, &prompt, Some(&short))
}

#[cfg(any(feature = "desktop", feature = "mcp"))]
pub(crate) fn new_draft_url(
    repository: Option<&str>,
    prompt: &str,
    short: Option<&str>,
) -> Result<url::Url> {
    let workspace = match repository {
        Some(repository) if Path::new(repository).is_absolute() => {
            if !Path::new(repository).is_dir() {
                return Err(Error::Invalid(
                    "The project’s local repository directory was not found. Update the project before starting Codex.".into(),
                ));
            }
            Some(("path", repository))
        }
        Some(repository) => Some(("originUrl", repository)),
        None => None,
    };
    let with_prompt = |prompt: &str| {
        let mut url = url::Url::parse("codex://new").expect("valid Codex deep link");
        if let Some((key, value)) = workspace {
            url.query_pairs_mut().append_pair(key, value);
        }
        url.query_pairs_mut().append_pair("prompt", prompt);
        url
    };
    let url = with_prompt(prompt);
    // System URL launchers limit argument size. The link tool returns the full task.
    if url.as_str().len() > 24 * 1024 {
        return short.map(with_prompt).ok_or(Error::Conflict(
            "Prompt too long for a Codex draft. Copy it instead.",
        ));
    }
    Ok(url)
}
