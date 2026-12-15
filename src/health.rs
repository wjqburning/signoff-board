//! On-demand diagnostics. Never use the migration or write/audit connection here.
use crate::{Error, Result, Store, Verification, board_ui::BoardLocale, git_links, project_by_id};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::{fmt::Write, future::Future, path::Path, time::Duration};

pub(crate) const PAGE_SIZE: usize = 30;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HealthQuery {
    #[serde(default)]
    locale: BoardLocale,
    /// One-based. Pages cover findings for the board, or links for a Git scan.
    page: Option<u32>,
    /// Instead of the database scan, inspect this project's local Git metadata with consent.
    git_project_id: Option<i64>,
}

#[derive(Serialize)]
pub struct HealthReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    git_project_id: Option<i64>,
    page: u32,
    has_more: bool,
    findings: Vec<Finding>,
    markdown: String,
}

#[derive(Serialize)]
pub(crate) struct Finding {
    code: Issue,
    severity: &'static str,
    record: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    related_id: Option<i64>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Issue {
    Integrity,
    ForeignKey,
    Claim,
    Activity,
    Failed,
    Quiet,
    Review,
    CanceledDependency,
    DefectTask,
    Attachment,
    RepositoryChanged,
    RepositoryUnavailable,
    WorktreeUnavailable,
    BranchMissing,
    BranchChanged,
}

impl Issue {
    pub(crate) fn finding(
        self,
        record: &str,
        id: impl Into<Option<i64>>,
        related_id: Option<i64>,
    ) -> Finding {
        use Issue::*;
        let severity = match self {
            Integrity | ForeignKey | Claim | Activity | Review | DefectTask | Attachment => "error",
            Failed
            | Quiet
            | CanceledDependency
            | RepositoryChanged
            | RepositoryUnavailable
            | WorktreeUnavailable
            | BranchMissing
            | BranchChanged => "warning",
        };
        Finding {
            code: self,
            severity,
            record: record.into(),
            id: id.into(),
            related_id,
        }
    }

    fn message(self, locale: BoardLocale) -> &'static str {
        use Issue::*;
        let (en, zh) = match self {
            Integrity => (
                "SQLite integrity check failed. Pause writes and verify a backup before recovery.",
                "SQLite 完整性检查失败。请暂停写入，先验证备份再决定是否恢复。",
            ),
            ForeignKey => (
                "Missing referenced row. Compare the relationship with a backup.",
                "外键指向的记录不存在。请对照备份核实关联。",
            ),
            Claim => (
                "Claim and event history disagree. Verify ownership before handoff.",
                "当前领取与事件记录不符。请核实实际执行人再决定是否接管。",
            ),
            Activity => (
                "Unreadable Agent activity. Compare this event with the original progress or verification record.",
                "Agent 活动数据损坏。请对照原始进度或验收记录核实该事件。",
            ),
            Failed => (
                "Agent reported failure and still holds the task. Check progress before handoff.",
                "Agent 报告失败后仍持有任务。请核实进度再决定是否接管。",
            ),
            Quiet => (
                "No running update for an hour. Ask the Agent whether work continues.",
                "运行中已一小时未更新。请向 Agent 核实是否仍在执行。",
            ),
            Review => (
                "No valid passing verification for this claim. Check the round and request fresh evidence.",
                "待人工验收，但本次领取缺少有效的通过记录。请核对轮次并要求重新提交证据。",
            ),
            CanceledDependency => (
                "Canceled prerequisite blocks this task. Review or replace the dependency.",
                "前置任务已取消，仍在阻塞当前任务。请核实是否需要替换依赖。",
            ),
            DefectTask => (
                "Repair task missing or inconsistent with the defect. Check the repair and closure history.",
                "修复任务缺失或与缺陷状态不符。请核对修复任务和关闭记录。",
            ),
            Attachment => (
                "Invalid attachment owner. Check the task, defect or comment against a backup.",
                "附件归属缺失或不一致。请对照备份核实所属任务、缺陷或评论。",
            ),
            RepositoryChanged => (
                "Link no longer matches the project repository. Check for a move or historical link.",
                "关联与当前项目仓库不符。请确认项目是否迁移或需保留历史关联。",
            ),
            RepositoryUnavailable => (
                "Cannot read the repository. Check the local root and access before retrying.",
                "无法读取仓库。请核实本地根目录和权限后重试。",
            ),
            WorktreeUnavailable => (
                "Worktree missing or unverifiable. Check registration and whether it was retired.",
                "工作树缺失或无法核实。请检查注册信息，确认是否已清理。",
            ),
            BranchMissing => (
                "Local branch missing. Check for a merge or rename.",
                "本地分支不存在。请确认是否已合并或改名。",
            ),
            BranchChanged => (
                "Checkout is on another branch or detached. Verify the recorded link.",
                "工作树已切换分支或处于分离状态。请核对原关联。",
            ),
        };
        match locale {
            BoardLocale::English => en,
            BoardLocale::Chinese => zh,
        }
    }
}

impl HealthQuery {
    fn report(&self, page: u32, findings: Vec<Finding>, has_more: bool) -> HealthReport {
        let zh = matches!(self.locale, BoardLocale::Chinese);
        let mut markdown = match (self.git_project_id, zh) {
            (Some(id), true) => format!("### 项目 #{id} · 本地 Git 检查（只读）"),
            (Some(id), false) => format!("### Project #{id} · local Git check (read-only)"),
            (None, true) => "### 看板数据健康检查（只读）\nSQLite 完整性、外键和业务关联。未访问本地 Git。".into(),
            (None, false) => "### Board health (read-only)\nSQLite integrity, foreign keys and board relationships. Local Git was not accessed.".into(),
        };
        markdown.push_str("\n\n");
        if findings.is_empty() {
            markdown.push_str(if zh {
                "本页未发现异常。"
            } else {
                "No issues on this page."
            });
        }
        for item in &findings {
            let label = match (zh, item.severity) {
                (true, "error") => "错误",
                (true, _) => "提醒",
                _ => item.severity,
            };
            let record = match (zh, item.record.as_str()) {
                (true, "tasks") => "任务",
                (true, "task_git_links") => "Git 关联",
                (true, "attachments") => "附件",
                (true, "defects") => "缺陷",
                (true, "projects") => "项目",
                (_, name) => name,
            };
            write!(markdown, "- **{label}** {record}").unwrap();
            if let Some(id) = item.id {
                write!(markdown, " #{id}").unwrap();
            }
            if let Some(id) = item.related_id {
                write!(markdown, " → #{id}").unwrap();
            }
            writeln!(markdown, " · {}", item.code.message(self.locale)).unwrap();
        }
        if has_more {
            markdown.push_str(if zh {
                "\n还有下一页，请继续检查。"
            } else {
                "\nContinue to the next page."
            });
        }
        HealthReport {
            git_project_id: self.git_project_id,
            page,
            has_more,
            findings,
            markdown,
        }
    }
}

impl Store {
    fn health_connection(&self) -> Result<Connection> {
        let db = Connection::open_with_flags(&self.path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.busy_timeout(Duration::from_secs(3))?;
        Ok(db)
    }

    pub async fn check_board_health<F>(
        &self,
        query: HealthQuery,
        confirm: impl FnOnce(String) -> F,
    ) -> Result<HealthReport>
    where
        F: Future<Output = Result<()>>,
    {
        let page = query.page.unwrap_or(1);
        if page == 0 {
            return Err(Error::Invalid("Page must start at 1.".into()));
        }
        let offset = i64::from(page - 1) * PAGE_SIZE as i64;
        let store = self.clone();
        let project = if let Some(id) = query.git_project_id {
            let project = project_by_id(&self.health_connection()?, id)?;
            let repo = project
                .repository
                .filter(|v| Path::new(v).is_absolute())
                .ok_or(Error::Conflict(
                    "Git checks require a configured local repository.",
                ))?;
            confirm(format!(
                "Check local Git metadata for project #{id}, page {page}? / 允许本次检查项目 #{id} 的本地 Git 元数据（第 {page} 页）？\nRepository / 仓库 {repo:?}\nRead local branches and registered worktrees only. No file contents, network or changes.\n仅读取本地分支和已注册工作树信息，不读文件正文、不联网、不修改。"
            )).await?;
            Some((id, repo, project.updated_at))
        } else {
            None
        };
        tokio::task::spawn_blocking(move || {
            let mut db = store.health_connection()?;
            let (findings, has_more) = if let Some((id, repo, version)) = project {
                let verify = |db: &Connection| -> Result<()> {
                    let project = project_by_id(db, id)?;
                    project.check_version(&version)?;
                    if project.repository.as_ref() != Some(&repo) {
                        return Err(Error::Conflict("Project repository changed."));
                    }
                    Ok(())
                };
                let tx = db.transaction()?;
                verify(&tx)?;
                let links = git_links::health::links(&tx, id, &repo, offset)?;
                tx.commit()?;
                let result = git_links::health::inspect(id, &repo, links)?;
                verify(&db)?;
                result
            } else {
                let tx = db.transaction()?;
                let mut findings = scan(&tx, offset)?;
                let more = findings.len() > PAGE_SIZE;
                findings.truncate(PAGE_SIZE);
                (findings, more)
            };
            Ok(query.report(page, findings, has_more))
        })
        .await
        .map_err(|e| Error::Invalid(e.to_string()))?
    }
}

// Stream the snapshot in stable order. A malformed verification is a finding,
// not a reason to discard all other diagnostics or echo the evidence.
fn scan(db: &Connection, mut offset: i64) -> Result<Vec<Finding>> {
    use Issue::*;
    let mut findings = Vec::new();
    let mut add = |item| {
        if offset > 0 {
            offset -= 1;
        } else {
            findings.push(item);
        }
        findings.len() > PAGE_SIZE
    };
    let integrity: String = db.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
    if integrity != "ok" && add(Integrity.finding("SQLite", None, None)) {
        return Ok(findings);
    }
    // The owner checks below also catch cross-task references with valid FKs.
    let mut stmt = db.prepare(
        "SELECT \"table\",rowid,parent FROM pragma_foreign_key_check
         WHERE \"table\" <> 'attachments' AND NOT (\"table\"='defects' AND parent='tasks')
         ORDER BY 1,2,3,fkid",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let table: String = row.get(0)?;
        let parent: String = row.get(2)?;
        let record = format!("{table} (FK → {parent})");
        if add(ForeignKey.finding(&record, row.get::<_, Option<i64>>(1)?, None)) {
            return Ok(findings);
        }
    }

    let mut stmt = db.prepare(
        "SELECT t.id,t.status,t.latest_verification_id,
                c.kind='claimed' AND c.actor=t.agent AND c.request_id=t.claim_id AND c.claim_id=t.claim_id,
                v.id=t.latest_verification_id AND v.claim_id=t.claim_id AND v.actor=t.agent AND v.id>c.id,
                v.data_json,v.verification_criteria_json
         FROM tasks t
         LEFT JOIN task_events c ON c.id=(SELECT max(id) FROM task_events
             WHERE task_id=t.id AND kind IN ('claimed','released','returned','approved'))
         LEFT JOIN task_events v ON t.status='in_review' AND v.id=(SELECT max(id) FROM task_events
             WHERE task_id=t.id AND kind='agent_verification')
         WHERE t.status='in_review' OR (t.status='in_progress' AND (t.agent IS NOT NULL OR t.claim_id IS NOT NULL))
         ORDER BY t.id"
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        if row.get::<_, Option<bool>>(3)? != Some(true) && add(Claim.finding("tasks", id, None)) {
            return Ok(findings);
        }
        if row.get::<_, String>(1)? == "in_review"
            && (row.get::<_, Option<bool>>(4)? != Some(true)
                || !valid_review(row.get(5)?, row.get(6)?))
            && add(Review.finding("tasks", id, row.get(2)?))
        {
            return Ok(findings);
        }
    }

    for (code, record, sql) in [
        (DefectTask, "defects",
         "SELECT d.id,d.task_id FROM defects d LEFT JOIN tasks t ON d.task_id=t.id
          WHERE (d.task_id IS NOT NULL AND (t.id IS NULL OR t.status='canceled' OR
                 (d.resolution IS NOT NULL AND d.resolution<>'closed')))
             OR (d.resolution='closed' AND t.status IS NOT 'done') ORDER BY d.id"),
        (Attachment, "attachments",
         "SELECT a.id,coalesce(a.comment_id,a.task_id,a.defect_id) FROM attachments a
          LEFT JOIN tasks t ON t.id=a.task_id LEFT JOIN defects d ON d.id=a.defect_id
          LEFT JOIN task_comments c ON c.id=a.comment_id
          WHERE (a.task_id IS NULL)=(a.defect_id IS NULL)
             OR (a.task_id IS NOT NULL AND t.id IS NULL) OR (a.defect_id IS NOT NULL AND d.id IS NULL)
             OR (a.comment_id IS NOT NULL AND (c.id IS NULL OR c.task_id IS NOT a.task_id)) ORDER BY a.id"),
        (CanceledDependency, "tasks",
         "SELECT d.task_id,d.id FROM unfinished_task_dependencies d JOIN tasks t ON t.id=d.task_id
          WHERE d.status='canceled' AND t.status IN ('ready','planned') ORDER BY d.task_id,d.id"),
        (RepositoryChanged, "task_git_links",
         "SELECT l.id,l.task_id FROM task_git_links l JOIN tasks t ON t.id=l.task_id
          LEFT JOIN projects p ON p.id=t.project_id WHERE l.repository IS NOT p.repository ORDER BY l.id"),
    ] {
        let mut stmt = db.prepare(sql)?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            if add(code.finding(record, row.get::<_, i64>(0)?, row.get(1)?)) { return Ok(findings); }
        }
    }
    // The activity view extracts JSON. Guard its state expression so a damaged
    // payload affects only this task. Filter by task status since the view's
    // section also extracts JSON. Running progress normally has NULL data.
    let mut stmt = db.prepare(
        "SELECT a.task_id,e.id,
                CASE WHEN e.kind='progress' AND e.data_json IS NOT NULL AND NOT json_valid(e.data_json)
                         THEN 'invalid'
                     WHEN e.kind='agent_verification' AND NOT coalesce(json_valid(e.data_json),0)
                         THEN 'invalid'
                     WHEN e.kind='agent_verification' AND EXISTS(
                         SELECT 1 FROM json_each(e.data_json,'$.checks') WHERE type<>'object')
                         THEN 'invalid'
                     ELSE a.state END, e.kind, e.data_json
         FROM current_agent_activity a JOIN task_events e ON e.id=a.event_id
         JOIN tasks t ON t.id=a.task_id WHERE t.status='in_progress' ORDER BY a.task_id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        // Valid JSON can still have the wrong type or an unknown progress state.
        let invalid = match row.get::<_, String>(3)?.as_str() {
            "progress" => crate::task_details::progress_state(row.get(4)?).is_err(),
            "agent_verification" => row
                .get::<_, Option<String>>(4)?
                .is_none_or(|data| serde_json::from_str::<Verification>(&data).is_err()),
            _ => false,
        };
        let code = if invalid {
            Activity
        } else {
            match row.get::<_, String>(2)?.as_str() {
                "failed" => Failed,
                "unknown" => Quiet,
                "invalid" => Activity,
                _ => continue,
            }
        };
        if add(code.finding("tasks", row.get::<_, i64>(0)?, Some(row.get(1)?))) {
            return Ok(findings);
        }
    }
    Ok(findings)
}

fn valid_review(data: Option<String>, snapshot: Option<String>) -> bool {
    let (Some(data), Some(snapshot)) = (data, snapshot) else {
        return false;
    };
    let (Ok(mut verification), Ok(criteria)) = (
        serde_json::from_str::<Verification>(&data),
        serde_json::from_str::<Vec<String>>(&snapshot),
    ) else {
        return false;
    };
    verification.normalize().is_ok()
        && verification.passed()
        && verification.validate_criteria(criteria.len()).is_ok()
}
