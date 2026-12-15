use super::{common_dir, detection::read_refs, registered_worktrees};
use crate::{
    Result,
    health::{Finding, Issue, PAGE_SIZE},
};
use rusqlite::Connection;
use std::collections::HashMap;

pub(crate) struct Link {
    id: i64,
    task_id: i64,
    worktree: String,
    branch: String,
}

pub(crate) fn links(db: &Connection, project: i64, repo: &str, offset: i64) -> Result<Vec<Link>> {
    let mut stmt = db.prepare(
        "SELECT l.id,l.task_id,l.worktree,l.branch
         FROM task_git_links l JOIN tasks t ON t.id=l.task_id
         WHERE t.project_id=? AND l.repository=? ORDER BY l.id LIMIT ? OFFSET ?",
    )?;
    let rows = stmt.query_map(
        rusqlite::params![project, repo, PAGE_SIZE as i64 + 1, offset],
        |r| {
            Ok(Link {
                id: r.get(0)?,
                task_id: r.get(1)?,
                worktree: r.get(2)?,
                branch: r.get(3)?,
            })
        },
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn inspect(
    project: i64,
    repo: &str,
    mut links: Vec<Link>,
) -> Result<(Vec<Finding>, bool)> {
    let has_more = links.len() > PAGE_SIZE;
    links.truncate(PAGE_SIZE);
    let Ok(trees) = registered_worktrees(repo) else {
        return Ok((
            vec![Issue::RepositoryUnavailable.finding("projects", project, None)],
            false,
        ));
    };
    let common = common_dir(repo)?;
    let trees: HashMap<_, _> = trees.iter().map(|t| (t.path.as_str(), t)).collect();
    let refs: Vec<_> = links
        .iter()
        .map(|link| format!("refs/heads/{}", link.branch))
        .collect();
    let heads = read_refs(repo, refs.iter().map(String::as_str))?;
    let mut identities = HashMap::new();
    let mut findings = Vec::new();
    for (link, reference) in links.iter().zip(&refs) {
        let mut warn = |code: Issue| {
            findings.push(code.finding("task_git_links", link.id, Some(link.task_id)))
        };
        let exists = heads.contains_key(reference);
        if !exists {
            warn(Issue::BranchMissing);
        }
        // Only Git's live registry supplies working directories, never old link paths.
        let Some(tree) = trees.get(link.worktree.as_str()) else {
            warn(Issue::WorktreeUnavailable);
            continue;
        };
        let valid = identities
            .entry(&tree.path)
            .or_insert_with(|| matches!(tree.verify(&common), Ok(true)));
        if !*valid {
            warn(Issue::WorktreeUnavailable);
        } else if exists && tree.branch.as_ref() != Some(&link.branch) {
            warn(Issue::BranchChanged);
        }
    }
    Ok((findings, has_more))
}
