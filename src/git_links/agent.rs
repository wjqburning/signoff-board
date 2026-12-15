use super::{
    GitDeliveryCheck, GitSummary, GitWorktree, GitWorktrees, base_commit, branch_name, check_task,
    insert_link, linked_branch, verify_tree, worktrees,
};
use crate::{Error, Result, Status, Store, Task, identifier, require_claim, task_by_id};
use rusqlite::{Connection, TransactionBehavior};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, path::Path, sync::Mutex};

#[derive(Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskGit {
    task_id: i64,
    /// Current claim UUID. The repository always comes from the task's project.
    claim_id: String,
    action: Action,
}

#[derive(Clone, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    /// List existing local checkouts. Never create a worktree.
    Worktrees {},
    /// Check linked directories for active tasks, changed branches and local changes. Pages start at zero.
    WorktreeStatus {
        #[serde(default)]
        page: u32,
    },
    /// Propose an exact branch and head from worktrees. Omit base_sha to use the creation reflog.
    Link {
        expected_revision: i64,
        branch: String,
        expected_head: String,
        /// Only when the actual creation SHA is independently known. Requires human approval.
        base_sha: Option<String>,
    },
    /// Sync task commits from the linked branch while In Progress. Leave pending matches for human review.
    SyncCommits {
        link_id: i64,
        expected_revision: i64,
    },
    /// Committed change statistics and a separate dirty flag.
    Summary { link_id: i64 },
    /// Check any recorded round against the current checkout and reported CI job SHAs.
    Audit { link_id: i64, verification_id: i64 },
    /// Compare HEAD, or the latest verification if specified, to local environment refs.
    Compare {
        link_id: i64,
        verification_id: Option<i64>,
    },
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GitResult {
    Skipped {
        reason: &'static str,
    },
    Worktrees(GitWorktrees),
    WorktreeStatus(super::status::WorktreePage),
    Linked {
        link_id: i64,
        branch: String,
        base_sha: String,
    },
    Summary(GitSummary),
    Commits(super::commits::Snapshot),
    Comparison(GitDeliveryCheck),
    Audit(super::RoundAudit),
}

// A configured path alone cannot grant access: agents can also edit project settings.
// Keep approvals local to this stdio connection and never store a claim token on disk.
#[derive(Default)]
pub struct GitSession {
    grants: Mutex<VecDeque<Access>>,
}

#[derive(Clone, PartialEq, Eq)]
struct Access {
    task_id: i64,
    claim_id: String,
    agent: String,
    project_id: i64,
    project_version: String,
    repo: String,
    branch: Option<String>,
}

const STALE: Error =
    Error::Conflict("Git access changed. Read the current task and project again.");

impl Access {
    fn read(db: &Connection, task: &Task, claim_id: &str) -> Result<Option<Self>> {
        if task.archived_at.is_some()
            || !matches!(task.status, Status::InProgress | Status::InReview)
        {
            return Err(Error::Conflict(
                "Git access requires an active task assignment.",
            ));
        }
        let agent = require_claim(db, task, claim_id)?;
        let Some(project) = &task.project else {
            return Ok(None);
        };
        let Some(repo) = project
            .repository
            .as_deref()
            .filter(|r| Path::new(r).is_absolute())
        else {
            return Ok(None);
        };
        Ok(Some(Self {
            task_id: task.id,
            claim_id: claim_id.to_owned(),
            agent: agent.to_owned(),
            project_id: project.id,
            project_version: project.updated_at.clone(),
            repo: repo.to_owned(),
            branch: task.context.branch.clone(),
        }))
    }

    fn check(&self, db: &Connection) -> Result<Task> {
        let task = task_by_id(db, self.task_id)?;
        if Self::read(db, &task, &self.claim_id)?.as_ref() != Some(self) {
            return Err(STALE);
        }
        Ok(task)
    }

    fn prompt(&self) -> String {
        let branch = self.branch.as_deref().unwrap_or("—");
        format!(
            "Allow local Git inspection for task #{} during this claim? / 允许本次领取期间核对任务 #{} 的本地 Git 信息？\nAgent {:?}\nProject / 项目 #{} · {:?}\nTask branch / 任务分支 {:?}\nShare checkout paths, branch names, commit IDs and subjects, linked tasks and agents, worktree status, change statistics and environment comparisons. An exact unique feature branch with a verified creation baseline can be linked on the board. Commit sync saves titles and IDs to this task. Ambiguous commits need human review. No Git writes.\n允许读取工作树路径、分支、提交编号、关联任务和 Agent、工作树状态、变更统计和环境差异。唯一匹配任务分支且创建基线可核实时可自动登记关联。同步提交会在任务中保存提交标题和编号，归属不明确时由人确认。不修改 Git。",
            self.task_id, self.task_id, self.agent, self.project_id, self.repo, branch
        )
    }
}

#[derive(PartialEq)]
struct Candidate {
    tree: GitWorktree,
    base: String,
}

impl Candidate {
    fn prompt(&self, task_id: i64) -> String {
        format!(
            "Link this checkout to task #{task_id}? / 确认将此工作树关联到任务 #{task_id}？\nBranch / 分支 {:?}\nWorktree / 工作树 {:?}\nHEAD {}\nBase / 基线 {}\nCheck the branch and creation SHA. Decline to choose another checkout.\n请核对分支和创建时的 SHA。如需选择其他工作树，请拒绝。",
            self.tree.branch, self.tree.path, self.tree.head, self.base
        )
    }
}

enum Outcome {
    Done(GitResult),
    Choose(Candidate),
}

impl TaskGit {
    fn execute(
        &self,
        store: &Store,
        access: &Access,
        choice: Option<Candidate>,
    ) -> Result<Outcome> {
        let mut db = store.connect()?;
        let tx = db.transaction()?;
        let task = access.check(&tx)?;
        let revision = task.edit_revision;
        let repo = &access.repo;
        let result = match &self.action {
            Action::Worktrees {} => {
                tx.commit()?;
                GitResult::Worktrees(GitWorktrees {
                    items: worktrees(repo)?,
                })
            }
            Action::WorktreeStatus { page } => {
                tx.commit()?;
                GitResult::WorktreeStatus(super::status::snapshot(
                    &db,
                    repo,
                    access.project_id,
                    Some(task.id),
                    *page,
                )?)
            }
            Action::SyncCommits {
                link_id,
                expected_revision,
            } => {
                tx.commit()?;
                let snapshot = super::commits::sync(
                    &mut db,
                    task.id,
                    *link_id,
                    *expected_revision,
                    None,
                    |db| {
                        let task = access.check(db)?;
                        if task.status != Status::InProgress {
                            return Err(Error::Conflict(
                                "Only sync commits while the task is In Progress.",
                            ));
                        }
                        Ok(task)
                    },
                )?;
                return Ok(Outcome::Done(GitResult::Commits(snapshot)));
            }
            Action::Summary { link_id } => {
                let link = linked_branch(&tx, task.id, *link_id)?;
                tx.commit()?;
                GitResult::Summary(Store::summary_for(link)?)
            }
            Action::Audit {
                link_id,
                verification_id,
            } => GitResult::Audit(Store::audit_in(tx, task.id, *link_id, *verification_id)?),
            Action::Compare {
                link_id,
                verification_id,
            } => GitResult::Comparison(Store::check_delivery_in(
                tx,
                task,
                *link_id,
                *verification_id,
            )?),
            Action::Link {
                expected_revision,
                branch,
                expected_head,
                base_sha,
            } => {
                check_task(&task, *expected_revision)?;
                if task.status != Status::InProgress {
                    return Err(Error::Conflict(
                        "Only link a branch while the task is In Progress.",
                    ));
                }
                tx.commit()?;
                let name = branch_name(branch)?;
                let mut matches = worktrees(repo)?.into_iter().filter(|t| t.branch == name);
                let tree = matches.next().ok_or(super::STALE_LINK)?;
                if matches.next().is_some() {
                    return Err(Error::Conflict(
                        "Multiple checkouts have this branch. Select the path in the board.",
                    ));
                }
                if tree.head != *expected_head {
                    return Err(super::MOVED_HEAD);
                }
                let base = base_commit(repo, &tree, base_sha.clone())?;
                verify_tree(repo, &tree.path, &tree.branch, &tree.head)?;
                let candidate = Candidate { tree, base };
                let project = task.project.as_ref().ok_or(STALE)?;
                let target = super::is_target(project, &name);
                if let Some(approved) = choice {
                    if approved != candidate {
                        return Err(super::STALE_LINK);
                    }
                } else if target || base_sha.is_some() || access.branch.as_ref() != Some(&name) {
                    return Ok(Outcome::Choose(candidate));
                }
                let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
                let current = access.check(&tx)?;
                check_task(&current, *expected_revision)?;
                if current.status != Status::InProgress {
                    return Err(STALE);
                }
                let link_id = insert_link(&tx, task.id, repo, &candidate.tree, &candidate.base)?;
                tx.commit()?;
                return Ok(Outcome::Done(GitResult::Linked {
                    link_id,
                    branch: name,
                    base_sha: candidate.base,
                }));
            }
        };
        // Git may have taken time. Never return results to a released or reassigned claim.
        let tx = db.transaction()?;
        let current = access.check(&tx)?;
        if current.edit_revision != revision {
            return Err(STALE);
        }
        if let Action::Compare {
            verification_id: Some(id),
            ..
        } = self.action
            && current.latest_verification_id != Some(id)
        {
            return Err(STALE);
        }
        Ok(Outcome::Done(result))
    }
}

impl GitSession {
    pub async fn run<F>(
        &self,
        store: Store,
        request: TaskGit,
        confirm: impl Fn(String) -> F,
    ) -> Result<GitResult>
    where
        F: Future<Output = Result<()>>,
    {
        let access = {
            let mut db = store.connect()?;
            let tx = db.transaction()?;
            let task = task_by_id(&tx, request.task_id)?;
            let Some(access) = Access::read(&tx, &task, &identifier(&request.claim_id)?)? else {
                return Ok(GitResult::Skipped {
                    reason: "No local project repository. Skip Git for non-code work.",
                });
            };
            access
        };
        let grants = || {
            self.grants
                .lock()
                .map_err(|_| Error::Conflict("Cannot check Git permission."))
        };
        let authorized = grants()?.contains(&access);
        if !authorized {
            confirm(access.prompt()).await?;
            let mut db = store.connect()?;
            let tx = db.transaction()?;
            access.check(&tx)?;
            let mut cache = grants()?;
            cache.retain(|item| item.task_id != access.task_id);
            cache.push_front(access.clone());
            cache.truncate(32);
        }
        let task_id = request.task_id;
        let run = |choice| {
            let (request, store, access) = (request.clone(), store.clone(), access.clone());
            async move {
                tokio::task::spawn_blocking(move || request.execute(&store, &access, choice))
                    .await
                    .map_err(|e| Error::Invalid(e.to_string()))?
            }
        };
        match run(None).await? {
            Outcome::Done(result) => Ok(result),
            Outcome::Choose(candidate) => {
                confirm(candidate.prompt(task_id)).await?;
                match run(Some(candidate)).await? {
                    Outcome::Done(result) => Ok(result),
                    Outcome::Choose(_) => Err(STALE),
                }
            }
        }
    }
}
