#[cfg(any(feature = "desktop", feature = "mcp"))]
use crate::{Error, Result, agents::AgentLaunch, board_ui::BoardLocale};
#[cfg(feature = "mcp")]
use crate::{Store, Task};
#[cfg(any(feature = "desktop", feature = "mcp"))]
use std::{fmt::Write, path::Path};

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
                    "Read this chat’s UUID from CODEX_THREAD_ID in your command environment. ",
                    "Call the Signoff Board MCP tool link_codex_session with task_id {}, launch_id {}, and thread_id set to that UUID. ",
                    "Stop if linking fails. Use the task returned by the tool as the current brief. ",
                    "Then call claim_task with the same launch_id and a fresh claim_id (UUID v4) and record progress and verification there. Before verifying, refresh get_task and check for requirements_change. Include observed files, commits and tests in verification.\n"
                ),
                task.id, task.title, task.id, launch_id
            ),
            "Task description",
            "Acceptance criteria",
            "Use the full description and acceptance criteria from the MCP tool result.",
        ),
        BoardLocale::Chinese => (
            format!(
                concat!(
                    "处理 Signoff Board 任务 #{}：{}\n\n",
                    "从命令环境中的 CODEX_THREAD_ID 读取当前会话的 UUID。",
                    "调用 Signoff Board MCP 工具 link_codex_session，传入 task_id {}、launch_id {}，并将 thread_id 设为这个 UUID。",
                    "如果关联失败，请停止。以工具返回的任务内容为准。",
                    "然后调用 claim_task，传入同一个 launch_id 和新生成的 UUID v4 作为 claim_id，记录进度并提交验收。验收前重新调用 get_task，核对 requirements_change。提交验收时用 files、commits 和 tests 记录实际改动和测试结果。\n"
                ),
                task.id, task.title, task.id, launch_id
            ),
            "任务描述",
            "验收条件",
            "请从 MCP 工具的返回结果读取完整任务描述和验收条件。",
        ),
    };
    let instructions = format!("{instructions}{}\n", super::reporting_instructions(locale));
    let mut prompt = format!(
        "{instructions}\n## {description}\n{}\n\n## {criteria}\n",
        task.description
    );
    for (index, criterion) in task.criteria.iter().enumerate() {
        writeln!(prompt, "{}. {criterion}", index + 1).expect("writing to String is infallible");
    }

    (prompt, format!("{instructions}\n{full_brief}"))
}

#[cfg(any(feature = "desktop", feature = "mcp"))]
pub(crate) fn codex_launch_url(launch: &AgentLaunch, locale: BoardLocale) -> Result<url::Url> {
    let (prompt, short) = draft(launch, locale);
    let workspace = match launch
        .task
        .project
        .as_ref()
        .and_then(|project| project.repository.as_deref())
    {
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
    let url = with_prompt(&prompt);
    // System URL launchers limit argument size. The link tool returns the full task.
    if url.as_str().len() > 24 * 1024 {
        return Ok(with_prompt(&short));
    }
    Ok(url)
}
