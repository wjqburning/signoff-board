use super::{
    GIT_READ_ERROR, STALE_LINK, branch_name, checkout_head, count, git, is_ancestor, linked_branch,
    require_ancestor, valid_sha, verify_checkout,
};
use crate::{EVENT_COLUMNS, Error, Result, Store, delivery, read_event, task_by_id};
use rusqlite::params;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Serialize)]
pub struct GitDeliveryCheck {
    source_branch: String,
    head: String,
    base_sha: String,
    files: usize,
    commits: usize,
    targets: Vec<Target>,
}

#[derive(Serialize)]
struct Target {
    environment: String,
    branch: Option<String>,
    #[serde(flatten)]
    result: Observation,
}

#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Observation {
    Unavailable {
        reason: String,
    },
    Compared {
        target_sha: String,
        contains_head: bool,
        included: usize,
        equivalent: usize,
        differing_files: usize,
    },
}

const HISTORY_LIMIT: Error =
    Error::Conflict("Too many commits for a local comparison. Check the branch and baseline.");
const INVALID_REPORT: Error =
    Error::Conflict("The reported feature commits do not match the local non-merge history.");

struct Source<'a> {
    repo: &'a str,
    base: &'a str,
    head: &'a str,
    commits: HashSet<String>,
    files: HashSet<Vec<u8>>,
}

fn changed_paths(repo: &str, from: &str, to: &str) -> Result<HashSet<Vec<u8>>> {
    let bytes = git(
        repo,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--ignore-submodules=none",
            "--name-only",
            "-z",
            from,
            to,
            "--",
        ],
    )?;
    Ok(bytes
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(<[u8]>::to_vec)
        .collect())
}

impl<'a> Source<'a> {
    fn new(repo: &'a str, base: &'a str, head: &'a str, reported: &[String]) -> Result<Self> {
        if !valid_sha(head)
            || base.len() != head.len()
            || git(repo, &["cat-file", "-t", head])? != b"commit\n"
        {
            return Err(GIT_READ_ERROR);
        }
        if git(repo, &["rev-parse", "--is-shallow-repository"])? != b"false\n" {
            return Err(Error::Conflict(
                "A shallow repository cannot verify complete Git history.",
            ));
        }
        require_ancestor(repo, base, head)?;
        if base == head {
            return Err(Error::Conflict(
                "There are no commits after the linked baseline.",
            ));
        }
        let range = format!("{base}..{head}");
        let raw = git(
            repo,
            &["rev-list", "--no-merges", "--max-count=2001", &range, "--"],
        )?;
        let mut commits: HashSet<_> = std::str::from_utf8(&raw)
            .map_err(|_| GIT_READ_ERROR)?
            .lines()
            .map(str::to_owned)
            .collect();
        if commits.len() > 2000 {
            return Err(HISTORY_LIMIT);
        }
        if !reported.is_empty() {
            if reported.iter().any(|sha| !commits.contains(sha)) {
                return Err(INVALID_REPORT);
            }
            commits = reported.iter().cloned().collect();
        }
        Ok(Self {
            repo,
            base,
            head,
            commits,
            files: changed_paths(repo, base, head)?,
        })
    }

    fn compare(&self, target: &str) -> Result<Observation> {
        let contains_head = is_ancestor(self.repo, self.head, target)?;
        let (included, equivalent) = if contains_head {
            (self.commits.len(), 0)
        } else {
            // Bound the patch-id walk on both sides, even after a long-lived fork.
            git(self.repo, &["merge-base", target, self.head])
                .map_err(|_| Error::Conflict("Cannot verify a shared Git history."))?;
            let range = format!("{target}...{}", self.head);
            if count(&git(
                self.repo,
                &["rev-list", "--count", "--max-count=2001", &range, "--"],
            )?)? > 2000
            {
                return Err(HISTORY_LIMIT);
            }
            let abbrev = format!("--abbrev={}", self.head.len());
            let output = git(
                self.repo,
                &["cherry", &abbrev, target, self.head, self.base],
            )?;
            cherry_counts(&self.commits, &output)?
        };
        // Compare only paths changed in the source range. Unrelated target changes
        // must not count against this delivery, even when the target is newer.
        let differing_files = if target == self.head {
            0
        } else {
            let changed = changed_paths(self.repo, self.head, target)?;
            self.files.intersection(&changed).count()
        };
        Ok(Observation::Compared {
            target_sha: target.to_owned(),
            contains_head,
            included,
            equivalent,
            differing_files,
        })
    }
}

// Git cherry emits only source-only non-merge commits. The other commits in
// this verified range already belong to the target's ancestry.
fn cherry_counts(commits: &HashSet<String>, output: &[u8]) -> Result<(usize, usize)> {
    let mut included = commits.len();
    let mut equivalent = 0;
    for line in std::str::from_utf8(output)
        .map_err(|_| GIT_READ_ERROR)?
        .lines()
    {
        let (sign, sha) = line.split_once(' ').ok_or(GIT_READ_ERROR)?;
        if !matches!(sign, "+" | "-") || !valid_sha(sha) {
            return Err(GIT_READ_ERROR);
        }
        if commits.contains(sha) {
            included = included.checked_sub(1).ok_or(GIT_READ_ERROR)?;
            equivalent += usize::from(sign == "-");
        }
    }
    Ok((included, equivalent))
}

fn candidates(branch: &str) -> Vec<String> {
    if branch.starts_with("refs/heads/") || branch.starts_with("refs/remotes/") {
        vec![branch.to_owned()]
    } else {
        vec![
            format!("refs/heads/{branch}"),
            format!("refs/remotes/{branch}"),
        ]
    }
}

// Resolve all targets together, then compare immutable object IDs. Never let
// Git guess between a remote-tracking ref, a same-named local branch or a tag.
pub(super) fn read_refs<'a>(
    repo: &str,
    branches: impl IntoIterator<Item = &'a str>,
) -> Result<HashMap<String, String>> {
    let refs: HashSet<_> = branches.into_iter().flat_map(candidates).collect();
    let mut result = HashMap::new();
    if refs.is_empty() {
        return Ok(result);
    }
    let mut args = vec![
        "for-each-ref",
        "--format=%(refname)%09%(objectname)%09%(objecttype)",
        "--",
    ];
    args.extend(refs.iter().map(String::as_str));
    let bytes = git(repo, &args)?;
    for line in std::str::from_utf8(&bytes)
        .map_err(|_| GIT_READ_ERROR)?
        .lines()
    {
        let mut parts = line.split('\t');
        let name = parts.next().ok_or(GIT_READ_ERROR)?;
        let sha = parts.next().ok_or(GIT_READ_ERROR)?;
        if refs.contains(name) && valid_sha(sha) && parts.next() == Some("commit") {
            result.insert(name.to_owned(), sha.to_owned());
        }
    }
    Ok(result)
}

fn resolve<'a>(branch: Option<&str>, refs: &'a HashMap<String, String>) -> Result<&'a str> {
    let branch = branch.ok_or(Error::Conflict("No target branch configured."))?;
    let names = candidates(branch);
    let mut matches = names.iter().filter_map(|name| refs.get(name));
    let sha = matches.next().ok_or(Error::Conflict(
        "Branch not found locally. Check the name or fetch in your Git client.",
    ))?;
    if matches.next().is_some() {
        return Err(Error::Conflict(
            "Ambiguous branch. Use refs/heads/ or refs/remotes/.",
        ));
    }
    Ok(sha)
}

fn round_delivery(
    tx: &rusqlite::Transaction<'_>,
    task_id: i64,
    link: &super::GitLink,
    verification_id: i64,
) -> Result<(crate::GitDelivery, Vec<crate::EnvironmentRecord>)> {
    use rusqlite::OptionalExtension;
    let event = tx.query_row(
        &format!("SELECT {EVENT_COLUMNS} FROM task_events WHERE id=? AND task_id=? AND kind='agent_verification'"),
        params![verification_id, task_id], read_event,
    ).optional()?.ok_or(STALE_LINK)?;
    let report = event.verification.ok_or(STALE_LINK)?;
    let delivery = delivery::find_delivery(&report, link.id)?;
    if delivery.source_branch != link.branch || delivery.base_sha != link.base_sha {
        return Err(STALE_LINK);
    }
    Ok((delivery.clone(), event.delivery_environments))
}

#[derive(Serialize)]
pub struct RoundAudit {
    verification_id: i64,
    result_sha: String,
    verified_commits: usize,
    head: String,
    includes_result: bool,
    changed_paths: usize,
    dirty: bool,
    reported_ci_runs: usize,
    ci_matching_result: usize,
    ci_passing_on_result: usize,
}

impl Store {
    pub fn audit_verification(
        &self,
        task_id: i64,
        link_id: i64,
        verification_id: i64,
    ) -> Result<RoundAudit> {
        let mut db = self.connect()?;
        Self::audit_in(db.transaction()?, task_id, link_id, verification_id)
    }

    pub(super) fn audit_in(
        tx: rusqlite::Transaction<'_>,
        task_id: i64,
        link_id: i64,
        verification_id: i64,
    ) -> Result<RoundAudit> {
        let link = linked_branch(&tx, task_id, link_id)?;
        let (delivery, _) = round_delivery(&tx, task_id, &link, verification_id)?;
        tx.commit()?;
        let repo = &link.repository;
        let result = &delivery.result_sha;
        let source = Source::new(repo, &link.base_sha, result, &delivery.feature_commits)?;
        let head = checkout_head(&link)?;
        let includes_result = head == *result || is_ancestor(repo, result, &head)?;
        let changed_paths = if head == *result {
            0
        } else {
            changed_paths(repo, result, &head)?.len()
        };
        verify_checkout(&link, &head)?;
        let dirty = super::worktree_dirty(&link.worktree)?;
        let matching = delivery.ci.iter().filter(|run| run.commit == *result);
        Ok(RoundAudit {
            verification_id,
            verified_commits: source.commits.len(),
            head,
            includes_result,
            changed_paths,
            dirty,
            reported_ci_runs: delivery.ci.len(),
            ci_matching_result: matching.clone().count(),
            ci_passing_on_result: matching
                .filter(|run| run.status == crate::CiStatus::Passed)
                .count(),
            result_sha: delivery.result_sha,
        })
    }

    pub fn check_git_delivery(
        &self,
        task_id: i64,
        link_id: i64,
        verification_id: Option<i64>,
    ) -> Result<GitDeliveryCheck> {
        let mut db = self.connect()?;
        let tx = db.transaction()?;
        let task = task_by_id(&tx, task_id)?;
        Self::check_delivery_in(tx, task, link_id, verification_id)
    }

    pub(super) fn check_delivery_in(
        tx: rusqlite::Transaction<'_>,
        task: crate::Task,
        link_id: i64,
        verification_id: Option<i64>,
    ) -> Result<GitDeliveryCheck> {
        let task_id = task.id;
        let link = linked_branch(&tx, task_id, link_id)?;
        let project = task.project.ok_or(STALE_LINK)?;
        let mut branches = project.environment_branches;
        let snapshot = if let Some(id) = verification_id {
            if task.latest_verification_id != Some(id) {
                return Err(Error::Conflict(
                    "Refresh the task to check the latest verification.",
                ));
            }
            let (delivery, environments) = round_delivery(&tx, task_id, &link, id)?;
            for record in environments {
                if record.link_id != link_id {
                    continue;
                }
                // A saved record can explicitly clear its target. Only new rows inherit defaults.
                if let Some(branch) = record.state.target_branch {
                    branches.insert(record.environment, branch);
                } else {
                    branches.remove(&record.environment);
                }
            }
            Some((delivery.result_sha, delivery.feature_commits))
        } else {
            None
        };
        tx.commit()?;
        let (head, reported) = match snapshot {
            Some(pair) => pair,
            None => {
                let head = checkout_head(&link)?;
                verify_checkout(&link, &head)?;
                (head, Vec::new())
            }
        };
        let repo = &link.repository;
        let source = Source::new(repo, &link.base_sha, &head, &reported)?;
        let names = project.target_environments;
        let configured = names
            .iter()
            .map(|name| branches.get(name).map(|b| branch_name(b)).transpose())
            .collect::<Result<Vec<_>>>()?;
        let refs = read_refs(repo, configured.iter().filter_map(Option::as_deref))?;
        let mut cache = HashMap::new();
        let mut targets = Vec::new();
        for (environment, branch) in names.into_iter().zip(configured) {
            let result = match resolve(branch.as_deref(), &refs) {
                Ok(sha) => cache
                    .entry(sha)
                    .or_insert_with(|| {
                        source
                            .compare(sha)
                            .unwrap_or_else(|e| Observation::Unavailable {
                                reason: e.to_string(),
                            })
                    })
                    .clone(),
                Err(e) => Observation::Unavailable {
                    reason: e.to_string(),
                },
            };
            targets.push(Target {
                environment,
                branch,
                result,
            });
        }
        Ok(GitDeliveryCheck {
            source_branch: link.branch,
            head: head.clone(),
            base_sha: link.base_sha.clone(),
            files: source.files.len(),
            commits: source.commits.len(),
            targets,
        })
    }
}
