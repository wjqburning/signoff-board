#[cfg(feature = "mcp")]
pub(crate) mod agent;
pub(crate) mod commits;
mod detection;
#[cfg(feature = "mcp")]
pub(crate) mod document;
#[cfg(feature = "mcp")]
pub(crate) mod health;
pub(crate) mod status;
pub use detection::{GitDeliveryCheck, RoundAudit};

use crate::{Error, Result, Store, Task, required, task_by_id};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::Read,
    path::Path,
    process::{Command, Stdio},
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitLink {
    pub id: i64,
    pub repository: String,
    pub worktree: String,
    pub branch: String,
    pub base_sha: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commits: Option<commits::Snapshot>,
}

#[derive(Serialize)]
pub struct GitWorktrees {
    pub items: Vec<GitWorktree>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct GitWorktree {
    pub path: String,
    pub branch: String,
    pub head: String,
}

pub(super) fn branch_name(value: &str) -> Result<String> {
    let name = required(value.trim(), "Branch", 1024)?;
    if name.starts_with('-')
        || name == "HEAD"
        || name.ends_with('.')
        || name.contains("..")
        || name.contains("@{")
        || name
            .split('/')
            .any(|part| part.is_empty() || part.starts_with('.') || part.ends_with(".lock"))
        || name
            .chars()
            .any(|c| c.is_control() || " ~^:?*[\\".contains(c))
    {
        return Err(Error::Conflict("Enter a valid Git branch name."));
    }
    Ok(name)
}

pub(super) fn validate_environment_name(name: &str) -> Result<()> {
    if name.trim() != name
        || name.is_empty()
        || name.chars().count() > 64
        || name.chars().any(char::is_control)
    {
        return Err(Error::Conflict(
            "Use 1–64 characters per environment without control characters.",
        ));
    }
    Ok(())
}

pub(super) fn validate_environments(
    names: &mut [String],
    branches: &mut BTreeMap<String, String>,
) -> Result<()> {
    let mut seen = std::collections::HashSet::new();
    if names.len() > 32 {
        return Err(Error::Conflict(
            "A project can have up to 32 target environments.",
        ));
    }
    for name in names.iter_mut() {
        *name = name.trim().to_owned();
        validate_environment_name(name)?;
        if !seen.insert(name.to_lowercase()) {
            return Err(Error::Conflict("Target environments must be unique."));
        }
    }
    for (name, branch) in branches {
        if !names.contains(name) {
            return Err(Error::Conflict("Choose a configured target environment."));
        }
        *branch = branch_name(branch)?;
    }
    Ok(())
}

fn read_link(row: &rusqlite::Row<'_>) -> rusqlite::Result<GitLink> {
    Ok(GitLink {
        id: row.get(0)?,
        repository: row.get(1)?,
        worktree: row.get(2)?,
        branch: row.get(3)?,
        base_sha: row.get(4)?,
        commits: row
            .get::<_, Option<String>>(5)?
            .map(|json| serde_json::from_str(&json))
            .transpose()
            .map_err(|err| crate::column_error(5, err))?,
    })
}

pub(super) fn list(db: &Connection, task_id: i64) -> Result<Vec<GitLink>> {
    let mut stmt = db.prepare("SELECT id, repository, worktree, branch, base_sha, commits_json FROM task_git_links WHERE task_id=? ORDER BY id")?;
    let links = stmt.query_map([task_id], read_link)?;
    Ok(links.collect::<rusqlite::Result<_>>()?)
}

// Only use the configured repository or a checkout verified against its
// worktree list. Never use a client-supplied path as a command directory.
fn run_git(repo: &str, args: &[&str]) -> Result<(std::process::ExitStatus, Vec<u8>)> {
    let mut cmd = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
        {
            cmd.env_remove(name);
        }
    }
    let mut child = cmd
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("LC_ALL", "C")
        .args([
            "--no-pager",
            "--no-optional-locks",
            "--no-replace-objects",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "log.showSignature=false",
            "-C",
            repo,
        ])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Error::Conflict("Could not start Git. Check the local Git installation."))?;
    // A large checkout can produce an arbitrarily long list of paths.
    const LIMIT: u64 = 8 * 1024 * 1024;
    let mut output = Vec::new();
    let read = child
        .stdout
        .take()
        .expect("piped stdout")
        .take(LIMIT + 1)
        .read_to_end(&mut output);
    if read.is_err() || output.len() as u64 > LIMIT {
        let _ = child.kill();
    }
    let status = child.wait()?;
    read?;
    if output.len() as u64 > LIMIT {
        return Err(Error::Conflict("Git output exceeded the 8 MiB limit."));
    }
    Ok((status, output))
}

const GIT_READ_ERROR: Error = Error::Conflict("Git could not read the local repository or commit.");

fn git(repo: &str, args: &[&str]) -> Result<Vec<u8>> {
    let (status, output) = run_git(repo, args)?;
    if !status.success() {
        return Err(GIT_READ_ERROR);
    }
    Ok(output)
}

fn is_ancestor(repo: &str, base: &str, head: &str) -> Result<bool> {
    match run_git(repo, &["merge-base", "--is-ancestor", base, head])?
        .0
        .code()
    {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(GIT_READ_ERROR),
    }
}

fn require_ancestor(repo: &str, base: &str, head: &str) -> Result<()> {
    if !is_ancestor(repo, base, head)? {
        return Err(Error::Conflict(
            "The base commit is not in this branch’s history.",
        ));
    }
    Ok(())
}

pub(super) fn valid_sha(sha: &str) -> bool {
    matches!(sha.len(), 40 | 64)
        && sha.bytes().all(|c| c.is_ascii_hexdigit())
        && sha.bytes().any(|c| c != b'0')
}

fn local_worktree(repo: &str) -> bool {
    let root = Path::new(repo);
    root.is_absolute() && root.join(".git").exists()
}

struct Checkout {
    path: String,
    head: String,
    branch: Option<String>,
    main: bool,
    locked: bool,
}

impl Checkout {
    // A stale registration can now be an ordinary subdirectory. Git would
    // otherwise walk up to an enclosing repository and report its identity.
    fn verify(&self, common: &[u8]) -> Result<bool> {
        let root = Path::new(&self.path);
        if !root.is_absolute() || !root.join(".git").try_exists()? {
            return Ok(false);
        }
        verify_identity(common, &self.path, self.branch.as_deref(), &self.head)?;
        Ok(true)
    }
}

fn worktrees(repo: &str) -> Result<Vec<GitWorktree>> {
    Ok(registered_worktrees(repo)?
        .into_iter()
        .filter_map(|tree| {
            let branch = tree.branch?;
            if !local_worktree(&tree.path) {
                return None;
            }
            Some(GitWorktree {
                path: tree.path,
                head: tree.head,
                branch,
            })
        })
        .collect())
}

fn registered_worktrees(repo: &str) -> Result<Vec<Checkout>> {
    if !local_worktree(repo) {
        return Err(Error::Conflict(
            "Set the project repository to a local Git worktree root.",
        ));
    }
    let bytes = git(repo, &["worktree", "list", "--porcelain", "-z"])?;
    let raw = std::str::from_utf8(&bytes)
        .map_err(|_| Error::Conflict("Git returned a non-UTF-8 worktree path or branch."))?;
    let mut result = Vec::new();
    for (index, entry) in raw.split("\0\0").enumerate() {
        let mut parts = entry.split('\0');
        let Some(path) = parts.next().and_then(|v| v.strip_prefix("worktree ")) else {
            continue;
        };
        let Some(head) = parts.next().and_then(|v| v.strip_prefix("HEAD ")) else {
            continue;
        };
        let branch = match parts.next() {
            Some("detached") => None,
            Some(name) => {
                let Some(branch) = name.strip_prefix("branch refs/heads/") else {
                    continue;
                };
                Some(branch.to_owned())
            }
            None => continue,
        };
        if valid_sha(head) && !parts.clone().any(|p| p.starts_with("prunable")) {
            result.push(Checkout {
                path: path.into(),
                head: head.into(),
                branch,
                main: index == 0,
                locked: parts.any(|p| p.starts_with("locked")),
            });
        }
    }
    Ok(result)
}

// An unqualified target like origin/dev can name either a local branch or a
// remote-tracking ref. Ask even if only the local name without the remote matches.
fn matches_target(target: &str, branch: &str) -> bool {
    if let Some(local) = target.strip_prefix("refs/heads/") {
        return local == branch;
    }
    let name = target.strip_prefix("refs/remotes/").unwrap_or(target);
    name == branch
        || name
            .split_once('/')
            .is_some_and(|(_, local)| local == branch)
}

fn is_target(project: &crate::Project, branch: &str) -> bool {
    project
        .default_branch
        .iter()
        .chain(project.environment_branches.values())
        .any(|target| matches_target(target, branch))
}

fn branch_reflog(repo: &str, branch: &str) -> Result<Vec<u8>> {
    git(
        repo,
        &[
            "reflog",
            "show",
            "-n",
            "256",
            "--format=%H %gs",
            &format!("refs/heads/{branch}"),
            "--",
        ],
    )
}

fn creation_sha(log: &str) -> Option<&str> {
    log.lines().rev().find_map(|line| {
        line.split_once(' ')
            .filter(|(_, message)| message.starts_with("branch: Created from "))
            .map(|(id, _)| id)
    })
}

fn base_commit(repo: &str, tree: &GitWorktree, manual: Option<String>) -> Result<String> {
    // A current merge base can move after a release sync. Only the creation
    // entry in the branch reflog supplies an automatic creation baseline.
    let sha = if let Some(sha) = manual {
        sha.trim().to_ascii_lowercase()
    } else {
        let log = branch_reflog(repo, &tree.branch)?;
        creation_sha(&String::from_utf8_lossy(&log))
            .map(str::to_owned)
            .ok_or(Error::Conflict(
                "No branch creation record found. Enter the full base SHA.",
            ))?
    };
    if !valid_sha(&sha) || sha.len() != tree.head.len() {
        return Err(Error::Conflict("Enter a full Git commit SHA."));
    }
    if git(repo, &["cat-file", "-t", &sha])? != b"commit\n" {
        return Err(Error::Conflict("The base must be a Git commit."));
    }
    require_ancestor(repo, &sha, &tree.head)?;
    Ok(sha)
}

fn repository(task: &Task) -> Result<&str> {
    task.project
        .as_ref()
        .and_then(|p| p.repository.as_deref())
        .ok_or(Error::Conflict("Set a local repository first."))
}

fn check_task(task: &Task, expected: i64) -> Result<()> {
    if task.edit_revision != expected {
        return Err(Error::Conflict(
            "The task changed. Refresh it before linking a branch.",
        ));
    }
    if task.archived_at.is_some() {
        return Err(Error::Conflict("This task is archived."));
    }
    Ok(())
}

#[derive(Debug, Default, Serialize, PartialEq, Eq)]
struct DiffStats {
    files: u64,
    insertions: u64,
    deletions: u64,
    binary_files: u64,
}

#[derive(Serialize)]
pub struct GitSummary {
    head: String,
    commits: u64,
    #[serde(flatten)]
    stats: DiffStats,
    dirty: bool,
    diff_command: String,
}

const INVALID_STATS: Error = Error::Conflict("Could not parse Git change statistics.");
const STALE_LINK: Error =
    Error::Conflict("The repository, worktree or branch changed. Check the task link.");
const MOVED_HEAD: Error = Error::Conflict("HEAD changed. Refresh the change summary.");

fn count(bytes: &[u8]) -> Result<u64> {
    std::str::from_utf8(bytes)
        .ok()
        .and_then(|n| n.trim().parse().ok())
        .ok_or(INVALID_STATS)
}

fn diff_stats(output: &[u8]) -> Result<DiffStats> {
    let mut totals = DiffStats::default();
    if output.is_empty() {
        return Ok(totals);
    }
    let mut records = output
        .strip_suffix(b"\0")
        .ok_or(INVALID_STATS)?
        .split(|b| *b == 0);
    while let Some(record) = records.next() {
        let mut fields = record.splitn(3, |b| *b == b'\t');
        let added = fields.next().ok_or(INVALID_STATS)?;
        let deleted = fields.next().ok_or(INVALID_STATS)?;
        // With -z, a rename has an empty path field, then two NUL-terminated
        // paths. Names may contain tabs, newlines or non-UTF-8 bytes.
        if fields.next().ok_or(INVALID_STATS)?.is_empty() {
            for _ in 0..2 {
                records
                    .next()
                    .filter(|p| !p.is_empty())
                    .ok_or(INVALID_STATS)?;
            }
        }
        totals.files += 1;
        if added == b"-" && deleted == b"-" {
            totals.binary_files += 1;
        } else {
            totals.insertions = totals
                .insertions
                .checked_add(count(added)?)
                .ok_or(INVALID_STATS)?;
            totals.deletions = totals
                .deletions
                .checked_add(count(deleted)?)
                .ok_or(INVALID_STATS)?;
        }
    }
    Ok(totals)
}

fn linked_branch(db: &Connection, task_id: i64, link_id: i64) -> Result<GitLink> {
    let link = db
        .query_row(
            "SELECT l.id, l.repository, l.worktree, l.branch, l.base_sha, l.commits_json FROM task_git_links l
             JOIN tasks t ON t.id=l.task_id JOIN projects p ON p.id=t.project_id
             WHERE l.task_id=? AND l.id=? AND p.repository=l.repository",
            params![task_id, link_id],
            read_link,
        )
        .optional()?
        .ok_or(STALE_LINK)?;
    if !local_worktree(&link.repository) || !valid_sha(&link.base_sha) {
        return Err(STALE_LINK);
    }
    Ok(link)
}

fn checkout_head(link: &GitLink) -> Result<String> {
    let tree = worktrees(&link.repository)?
        .into_iter()
        .find(|tree| tree.path == link.worktree && tree.branch == link.branch)
        .ok_or(STALE_LINK)?;
    Ok(tree.head)
}

fn verify_checkout(link: &GitLink, head: &str) -> Result<()> {
    verify_tree(&link.repository, &link.worktree, &link.branch, head)
}

fn verify_tree(repo: &str, path: &str, branch: &str, head: &str) -> Result<()> {
    verify_identity(&common_dir(repo)?, path, Some(branch), head)
}

fn common_dir(repo: &str) -> Result<Vec<u8>> {
    git(
        repo,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
}

fn verify_identity(common: &[u8], path: &str, branch: Option<&str>, head: &str) -> Result<()> {
    // A registered path may have been replaced with an unrelated checkout.
    let mut expected = common.to_vec();
    let reference = branch.map_or_else(|| "HEAD".into(), |name| format!("refs/heads/{name}"));
    expected.extend_from_slice(format!("{head}\n{reference}\n").as_bytes());
    let actual = git(
        path,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-common-dir",
            "HEAD",
            "--symbolic-full-name",
            "HEAD",
        ],
    )?;
    if actual != expected {
        return Err(STALE_LINK);
    }
    Ok(())
}

fn worktree_dirty(path: &str) -> Result<bool> {
    Ok(!git(
        path,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=normal",
            "--no-renames",
            "--ignore-submodules=none",
        ],
    )?
    .is_empty())
}

impl Store {
    pub fn git_summary(&self, task_id: i64, link_id: i64) -> Result<GitSummary> {
        Self::summary_for(linked_branch(&self.connect()?, task_id, link_id)?)
    }

    fn summary_for(link: GitLink) -> Result<GitSummary> {
        let head = checkout_head(&link)?;
        let repo = &link.repository;
        let base = &link.base_sha;
        require_ancestor(repo, base, &head)?;
        let commits = count(&git(
            repo,
            &["rev-list", "--count", &format!("{base}..{head}"), "--"],
        )?)?;
        let diff = [
            "--no-ext-diff",
            "--no-textconv",
            "--find-renames",
            base,
            &head,
            "--",
        ];
        let mut args = vec!["diff", "--numstat", "-z"];
        args.extend(diff);
        let stats = diff_stats(&git(repo, &args)?)?;
        verify_checkout(&link, &head)?;
        let dirty = worktree_dirty(&link.worktree)?;
        Ok(GitSummary {
            diff_command: format!("git diff {}", diff.join(" ")),
            head,
            commits,
            stats,
            dirty,
        })
    }

    pub(super) fn open_git_worktree(
        &self,
        task_id: i64,
        link_id: i64,
        expected_head: Option<&str>,
        app: crate::RepositoryApp,
    ) -> Result<()> {
        let link = linked_branch(&self.connect()?, task_id, link_id)?;
        let head = checkout_head(&link)?;
        if expected_head.is_some_and(|expected| expected != head) {
            return Err(MOVED_HEAD);
        }
        verify_checkout(&link, &head)?;
        crate::planning::workspace::open_directory(Path::new(&link.worktree), app)
    }

    pub fn git_worktrees(&self, task_id: i64) -> Result<GitWorktrees> {
        let task = task_by_id(&self.connect()?, task_id)?;
        Ok(GitWorktrees {
            items: worktrees(repository(&task)?)?,
        })
    }

    pub(super) fn link_git(
        &self,
        task_id: i64,
        revision: i64,
        repo: &str,
        tree: &GitWorktree,
        base: Option<String>,
    ) -> Result<()> {
        let mut db = self.connect()?;
        let verify = |db: &Connection| -> Result<()> {
            let task = task_by_id(db, task_id)?;
            check_task(&task, revision)?;
            if repository(&task)? != repo {
                return Err(Error::Conflict(
                    "The project repository changed. Refresh the task.",
                ));
            }
            Ok(())
        };
        verify(&db)?;
        if !worktrees(repo)?.contains(tree) {
            return Err(Error::Conflict(
                "The worktree or branch changed. Refresh the worktree list.",
            ));
        }
        let sha = base_commit(repo, tree, base)?;
        // Do not hold a database write lock while running Git.
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        verify(&tx)?;
        insert_link(&tx, task_id, repo, tree, &sha)?;
        tx.commit()?;
        Ok(())
    }
}

fn insert_link(
    tx: &rusqlite::Transaction<'_>,
    task_id: i64,
    repo: &str,
    tree: &GitWorktree,
    sha: &str,
) -> Result<i64> {
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM task_git_links WHERE task_id=?",
        [task_id],
        |r| r.get(0),
    )?;
    if count >= 32 {
        return Err(Error::Conflict("A task can have up to 32 linked branches."));
    }
    let inserted = tx.execute(
        "INSERT INTO task_git_links(task_id, repository, worktree, branch, base_sha)
             VALUES(?,?,?,?,?) ON CONFLICT(task_id, repository, branch) DO NOTHING",
        params![task_id, repo, tree.path, tree.branch, sha],
    )?;
    if inserted == 0 {
        return Err(Error::Conflict(
            "This branch is already linked to the task.",
        ));
    }
    let link_id = tx.last_insert_rowid();
    tx.execute(
        "UPDATE tasks SET edit_revision=edit_revision+1 WHERE id=?",
        [task_id],
    )?;
    Ok(link_id)
}

pub(super) fn unlink(db: &Connection, task_id: i64, revision: i64, link_id: i64) -> Result<()> {
    check_task(&task_by_id(db, task_id)?, revision)?;
    if db.execute(
        "DELETE FROM task_git_links WHERE task_id=? AND id=?",
        params![task_id, link_id],
    )? == 0
    {
        return Err(Error::Conflict("The branch link no longer exists."));
    }
    db.execute(
        "UPDATE tasks SET edit_revision=edit_revision+1 WHERE id=?",
        [task_id],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numstat_counts_renames_once_and_skips_binary_line_counts() {
        let output = b"2\t3\tfile\twith\nnewline\0-\t-\tbin\xff\0\x30\t1\t\0old\0new\0";
        assert_eq!(
            diff_stats(output).unwrap(),
            DiffStats {
                files: 3,
                insertions: 2,
                deletions: 4,
                binary_files: 1,
            }
        );
        assert_eq!(diff_stats(b"").unwrap(), DiffStats::default());
    }

    #[test]
    fn incomplete_or_invalid_stats_are_not_presented_as_zeroes() {
        for malformed in [
            b"0\t0\t\0old\0".as_slice(),
            b"1\t0\tfile\0\0",
            b"-\t2\tfile\0",
            b"1\t0\tfile",
        ] {
            assert!(diff_stats(malformed).is_err());
        }
    }
}
