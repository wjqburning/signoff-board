//! A local observation, separate from the agent's immutable verification evidence.
use super::{
    GIT_READ_ERROR, GitLink, STALE_LINK, branch_reflog, check_task, checkout_head, creation_sha,
    git, is_target, linked_branch, require_ancestor, valid_sha, verify_checkout,
};
use crate::{Error, Result, Task};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    head: String,
    items: Vec<Commit>,
}

impl Snapshot {
    pub(crate) fn validate(&self, base: &str) -> Result<()> {
        let mut seen = HashSet::new();
        let valid = self.items.first().map_or(base, |item| &item.sha) == self.head
            && valid_sha(base)
            && self.items.len() <= 100
            && self.items.iter().all(|item| {
                item.sha.len() == base.len()
                    && valid_sha(&item.sha)
                    && item.sha != base
                    && seen.insert(&item.sha)
                    && item.subject.chars().count() <= 120
                    && !item.subject.chars().any(char::is_control)
                    && match item.state {
                        State::Pending => item.reason.is_some(),
                        State::Automatic => item.reason.is_none(),
                        State::Confirmed | State::Excluded => true,
                    }
            });
        if !valid {
            return Err(Error::Conflict("Invalid Git commit snapshot."));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Commit {
    sha: String,
    subject: String,
    state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<Reason>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Automatic,
    Pending,
    Confirmed,
    Excluded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Reason {
    TargetBranch,
    BranchMismatch,
    SharedBranch,
    OtherTask,
    UnverifiedBase,
    Merge,
    Imported,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub head: String,
    pub sha: String,
    pub linked: bool,
}

fn scan(link: &GitLink) -> Result<Snapshot> {
    let repo = &link.repository;
    let head = checkout_head(link)?;
    let base = &link.base_sha;
    if git(repo, &["rev-parse", "--is-shallow-repository"])? != b"false\n" {
        return Err(Error::Conflict(
            "A shallow repository cannot verify complete Git history.",
        ));
    }
    require_ancestor(repo, base, &head)?;
    let raw = git(
        repo,
        &[
            "log",
            "--no-color",
            "--encoding=UTF-8",
            "--first-parent",
            "--max-count=101",
            "--no-decorate",
            "--no-notes",
            "--format=%H %P%x09%s",
            &format!("{base}..{head}"),
            "--",
        ],
    )?;
    let history = String::from_utf8_lossy(&raw);
    let reflog = branch_reflog(repo, &link.branch)?;
    let reflog = String::from_utf8_lossy(&reflog);
    let verified = creation_sha(&reflog) == Some(base);
    let local: HashSet<_> = reflog
        .lines()
        .filter_map(|line| {
            let (sha, message) = line.split_once(' ')?;
            (message.starts_with("commit: ") || message.starts_with("commit (amend): "))
                .then_some(sha)
        })
        .collect();
    let mut items = Vec::new();
    let mut expected = head.as_str();
    for line in history.lines() {
        if items.len() == 100 {
            return Err(Error::Conflict(
                "Commit sync supports up to 100 first-parent commits. Check the linked baseline.",
            ));
        }
        let (ids, subject) = line.split_once('\t').ok_or(GIT_READ_ERROR)?;
        let mut ids = ids.split_whitespace();
        let sha = ids.next().ok_or(GIT_READ_ERROR)?;
        if sha != expected || !valid_sha(sha) {
            return Err(GIT_READ_ERROR);
        }
        expected = ids.next().ok_or(GIT_READ_ERROR)?;
        let reason = if ids.next().is_some() {
            Some(Reason::Merge)
        } else if !verified {
            Some(Reason::UnverifiedBase)
        } else if !local.contains(sha) {
            Some(Reason::Imported)
        } else {
            None
        };
        items.push(Commit {
            sha: sha.into(),
            subject: subject
                .chars()
                .filter(|c| !c.is_control())
                .take(120)
                .collect(),
            state: State::Pending,
            reason,
        });
    }
    // A base reachable only through a merge parent would include unrelated history.
    if expected != base {
        return Err(Error::Conflict(
            "The linked baseline is not on the first-parent chain.",
        ));
    }
    verify_checkout(link, &head)?;
    Ok(Snapshot { head, items })
}

fn branch_conflict(db: &Connection, task: &Task, link: &GitLink) -> Result<Option<Reason>> {
    let project = task.project.as_ref().ok_or(STALE_LINK)?;
    let branch = link.branch.as_str();
    if is_target(project, branch) || matches!(branch, "main" | "master" | "develop" | "release") {
        return Ok(Some(Reason::TargetBranch));
    }
    if task.context.branch.as_deref() != Some(branch) {
        return Ok(Some(Reason::BranchMismatch));
    }
    let shared: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM task_git_links WHERE repository=?1 AND branch=?2 AND task_id!=?3)
         OR EXISTS(SELECT 1 FROM tasks t JOIN projects p ON p.id=t.project_id
                   WHERE p.repository=?1 AND t.branch=?2 AND t.id!=?3)",
        params![link.repository, branch, task.id], |r| r.get(0))?;
    Ok(shared.then_some(Reason::SharedBranch))
}

fn linked_elsewhere(
    db: &Connection,
    task_id: i64,
    link: &GitLink,
    snapshot: &Snapshot,
) -> Result<HashSet<String>> {
    let mut query = db.prepare(
        "SELECT DISTINCT c.value->>'sha' FROM task_git_links l, json_each(l.commits_json,'$.items') c
         WHERE l.repository=?1 AND l.task_id!=?2 AND c.value->>'state' IN ('automatic','confirmed')
         AND c.value->>'sha' IN (SELECT value FROM json_each(?3))")?;
    let ids: Vec<_> = snapshot
        .items
        .iter()
        .filter(|c| c.reason.is_none())
        .map(|c| c.sha.as_str())
        .collect();
    if ids.is_empty() {
        return Ok(HashSet::new());
    }
    Ok(query
        .query_map(
            params![link.repository, task_id, serde_json::to_string(&ids)?],
            |r| r.get::<_, String>(0),
        )?
        .collect::<rusqlite::Result<HashSet<_>>>()?)
}

fn classify(db: &Connection, task: &Task, link: &GitLink, snapshot: &mut Snapshot) -> Result<()> {
    let branch = branch_conflict(db, task, link)?;
    let other = if branch.is_none() {
        linked_elsewhere(db, task.id, link, snapshot)?
    } else {
        HashSet::new()
    };
    let decisions: HashMap<_, _> = link
        .commits
        .iter()
        .flat_map(|s| &s.items)
        .filter(|c| matches!(c.state, State::Confirmed | State::Excluded))
        .map(|c| (&c.sha, c.state))
        .collect();
    for commit in &mut snapshot.items {
        commit.reason = branch
            .or(commit.reason)
            .or_else(|| other.contains(&commit.sha).then_some(Reason::OtherTask));
        commit.state = decisions
            .get(&commit.sha)
            .copied()
            .unwrap_or(if commit.reason.is_some() {
                State::Pending
            } else {
                State::Automatic
            });
    }
    Ok(())
}

pub(crate) fn sync(
    db: &mut Connection,
    task_id: i64,
    link_id: i64,
    revision: i64,
    decision: Option<Decision>,
    authorize: impl Fn(&Connection) -> Result<Task>,
) -> Result<Snapshot> {
    let tx = db.transaction()?;
    let task = authorize(&tx)?;
    check_task(&task, revision)?;
    let link = linked_branch(&tx, task_id, link_id)?;
    tx.commit()?;

    // Never hold a write lock while invoking Git.
    let mut snapshot = scan(&link)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current = authorize(&tx)?;
    check_task(&current, revision)?;
    if current.project.as_ref().map(|p| &p.updated_at)
        != task.project.as_ref().map(|p| &p.updated_at)
    {
        return Err(STALE_LINK);
    }
    let current_link = linked_branch(&tx, task_id, link_id)?;
    if current_link != link {
        return Err(STALE_LINK);
    }
    classify(&tx, &current, &link, &mut snapshot)?;
    if let Some(choice) = decision {
        if choice.head != snapshot.head
            || link.commits.as_ref().map(|s| &s.head) != Some(&choice.head)
        {
            return Err(Error::Conflict("HEAD changed. Sync commits again."));
        }
        let commit = snapshot
            .items
            .iter_mut()
            .find(|c| c.sha == choice.sha)
            .ok_or(STALE_LINK)?;
        commit.state = if choice.linked {
            State::Confirmed
        } else {
            State::Excluded
        };
    }
    if link.commits.as_ref() != Some(&snapshot) {
        snapshot.validate(&link.base_sha)?;
        tx.execute(
            "UPDATE task_git_links SET commits_json=?1 WHERE id=?2",
            params![serde_json::to_string(&snapshot)?, link_id],
        )?;
        tx.execute(
            "UPDATE tasks SET edit_revision=edit_revision+1 WHERE id=?1",
            [task_id],
        )?;
    }
    tx.commit()?;
    Ok(snapshot)
}
