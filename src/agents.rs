pub mod codex;
use crate::{Error, Result, markdown};
#[cfg(feature = "mcp")]
use crate::{NOW, context_field};
#[cfg(any(feature = "desktop", feature = "mcp"))]
use crate::{Status, Store, Task, ensure_unblocked, task_by_id};
#[cfg(any(feature = "desktop", feature = "mcp"))]
use rusqlite::{TransactionBehavior, params};

pub(crate) fn validate_session_url(url: &str) -> Result<String> {
    codex::codex_chat_link(url)
        .or_else(|| markdown::web_link(url))
        .ok_or_else(|| {
            Error::Invalid("Enter an HTTP(S) URL or a codex://threads/ chat link.".into())
        })
}

#[cfg(any(feature = "desktop", feature = "mcp"))]
mod handoff;
#[cfg(any(feature = "desktop", feature = "mcp"))]
pub use handoff::{
    Client, Handoff, LaunchMode, Transfer, TransferReceipt, start_agent_task, transfer_agent_task,
};

#[cfg(any(feature = "desktop", feature = "mcp"))]
pub fn reporting_instructions(locale: crate::board_ui::BoardLocale) -> &'static str {
    use crate::board_ui::BoardLocale;
    match locale {
        BoardLocale::English => {
            "Read get_task for current requirements, handoff comments, progress, evidence, feedback and Git context. Check existing work before continuing. Use update_progress with a Markdown note and state running, waiting_input, blocked or failed. Ask a specific question for waiting_input. Report running when work resumes. Use concise Markdown for project notes, descriptions, progress, comments, verification summaries, evidence, tests, references, dependencies and outstanding issues. Lead with the outcome. Use short headings or lists for longer reports, inline code for commands, and labeled links for artifacts. Distinguish actual results, untested items and blockers. Group criterion numbers with the same outcome and evidence in one verification check. Use passed, failed, blocked or not_run and give evidence or a reason. Use inline Markdown only in acceptance criteria. Keep titles, paths, commit identifiers, branch names and URL fields literal. For linked Git work, report verification.deliveries per branch using get_task.git_links. Prefer patch_delivery_environments for observed changes with Markdown evidence. Preserve human corrections, leave unknown baselines unset, and retry only unsuccessful entries. Use record_delivery_report for rollback and dependency evidence. Report actual results and unknowns. The board grants no permission to execute a rollback."
        }
        BoardLocale::Chinese => {
            "先用 get_task 阅读最新要求、评论、交接说明、历史进度、验收证据、退回意见及 Git 上下文。核对已有工作后再继续。用 update_progress 上报 Markdown 进度。state 选 running（执行）、waiting_input（说明需要人确认的问题）、blocked（说明阻塞原因）或 failed（说明失败原因）。恢复时上报 running。项目备注、描述、进度、评论、验收摘要、证据、测试、参考资料、依赖和遗留问题优先用简洁的 Markdown。先写结论，长内容再分小标题或列表。命令用行内代码，报告链接写清用途。区分实测结果、未测项和阻塞原因。结果和证据相同的条件编号合并到一条检查中。用 passed、failed、blocked 或 not_run 标明结果，并附证据或原因。验收条件只用行内 Markdown。标题、路径、提交标识、分支名和网址字段保持原值。有关联 Git 分支时，按 get_task.git_links 填写 verification.deliveries。优先用 patch_delivery_environments 一次上报多个环境的实际变化和 Markdown 证据。保留人工修正，基线未知时不猜测，仅重试未成功项。回滚与依赖核对用 record_delivery_report 留下实际结果、证据和未知项。看板记录不代表回滚授权。"
        }
    }
}

#[cfg(any(feature = "desktop", feature = "mcp"))]
pub(crate) struct AgentLaunch {
    pub task: Task,
    pub launch_id: String,
}

#[cfg(any(feature = "desktop", feature = "mcp"))]
impl Store {
    pub(crate) fn prepare_agent_launch(
        &self,
        id: i64,
        expected_revision: i64,
    ) -> Result<AgentLaunch> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = task_by_id(&tx, id)?;
        if task.status != Status::Ready {
            return Err(Error::Conflict(
                "Only Ready tasks can start an agent session.",
            ));
        }
        ensure_unblocked(&tx, id)?;
        if task.requires_launch_id {
            return Err(Error::Conflict(
                "A transfer is pending. Use the task details to change agents.",
            ));
        }
        if task.context.session_url.is_some() {
            return Err(Error::Conflict(
                "This task already has an agent session link.",
            ));
        }
        if task.edit_revision != expected_revision {
            return Err(Error::Conflict(
                "The task changed. Refresh it before starting an agent session.",
            ));
        }
        let launch_id: Option<String> = tx.query_row(
            "SELECT session_launch_id FROM tasks WHERE id = ?1",
            [id],
            |row| row.get(0),
        )?;
        let launch_id = match launch_id {
            Some(launch_id) => launch_id,
            None => {
                let launch_id = uuid::Uuid::new_v4().to_string();
                tx.execute(
                    "UPDATE tasks SET session_launch_id = ?2 WHERE id = ?1",
                    params![id, launch_id],
                )?;
                launch_id
            }
        };
        tx.commit()?;
        Ok(AgentLaunch { task, launch_id })
    }

    #[cfg(feature = "mcp")]
    pub fn link_agent_session(&self, id: i64, launch_id: &str, session_url: &str) -> Result<Task> {
        let url = validate_session_url(
            &context_field(Some(session_url.to_owned()), "Agent session URL", 2_000)?
                .ok_or_else(|| Error::Invalid("Enter an agent session URL.".into()))?,
        )?;
        let launch_id = uuid::Uuid::parse_str(launch_id)
            .ok()
            .filter(|id| id.get_version() == Some(uuid::Version::Random))
            .ok_or_else(|| Error::Invalid("The session launch ID must be a UUID v4.".into()))?;
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = task_by_id(&tx, id)?;
        let saved_launch: Option<String> = tx.query_row(
            "SELECT session_launch_id FROM tasks WHERE id = ?1",
            [id],
            |row| row.get(0),
        )?;
        if saved_launch.as_deref() != Some(launch_id.to_string().as_str()) {
            return Err(Error::Conflict(
                "This agent draft is out of date. Start a new draft from the board.",
            ));
        }
        if let Some(existing) = &task.context.session_url {
            return if existing == &url {
                Ok(task)
            } else {
                Err(Error::Conflict(
                    "This task is already linked to another agent session.",
                ))
            };
        }
        if task.status != Status::Ready {
            return Err(Error::Conflict(
                "Only Ready tasks can link a new agent session.",
            ));
        }
        ensure_unblocked(&tx, id)?;
        tx.execute(
            &format!(
                "UPDATE tasks SET session_url = ?2, edit_revision = edit_revision + 1,
                 updated_at = {NOW} WHERE id = ?1"
            ),
            params![id, url],
        )?;
        let task = task_by_id(&tx, id)?;
        tx.commit()?;
        Ok(task)
    }
}
