use super::{GIT_READ_ERROR, git, local_worktree, valid_sha};
use crate::{Error, Project, Result, Store};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectDocumentRequest {
    project_id: i64,
    expected_updated_at: String,
    /// Exact repository-relative path, for example docs/testing.md.
    path: String,
}

#[derive(Serialize)]
pub struct ProjectDocument {
    project_id: i64,
    path: String,
    commit: String,
    untrusted_text: String,
}

const INVALID_PATH: Error =
    Error::Conflict("Choose a relative .md, .markdown, .txt or .rst document path.");
const INVALID_FILE: Error =
    Error::Conflict("Choose a regular UTF-8 document at HEAD, up to 64 KiB.");

fn validate_path(path: &str) -> Result<()> {
    if path.len() > 1024
        || path
            .chars()
            .any(|c| c.is_control() || matches!(c, ':' | '\\'))
        || path
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == ".." || p.eq_ignore_ascii_case(".git"))
        || !Path::new(path)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                ["md", "markdown", "txt", "rst"]
                    .iter()
                    .any(|s| ext.eq_ignore_ascii_case(s))
            })
    {
        return Err(INVALID_PATH);
    }
    Ok(())
}

fn read_document(repo: &str, project_id: i64, path: String) -> Result<ProjectDocument> {
    if !local_worktree(repo) {
        return Err(Error::Conflict("Set a local Git worktree root first."));
    }
    // Pin the tree and blob. Never open a path from a project document or
    // dereference a symlink in the working copy.
    let commit = String::from_utf8(git(repo, &["rev-parse", "--verify", "HEAD^{commit}"])?)
        .map_err(|_| GIT_READ_ERROR)?
        .trim()
        .to_owned();
    if !valid_sha(&commit) {
        return Err(GIT_READ_ERROR);
    }
    let entry = git(
        repo,
        &[
            "--literal-pathspecs",
            "ls-tree",
            "--full-tree",
            "--long",
            "-z",
            &commit,
            "--",
            &path,
        ],
    )?;
    let (meta, name) = std::str::from_utf8(&entry)
        .map_err(|_| INVALID_FILE)?
        .strip_suffix('\0')
        .and_then(|s| s.split_once('\t'))
        .ok_or(INVALID_FILE)?;
    let mut fields = meta.split_ascii_whitespace();
    let (Some("100644" | "100755"), Some("blob"), Some(blob), Some(size), None) = (
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    ) else {
        return Err(INVALID_FILE);
    };
    let size = size.parse::<usize>().map_err(|_| INVALID_FILE)?;
    if name != path || !valid_sha(blob) || size > 64 * 1024 {
        return Err(INVALID_FILE);
    }
    let data = git(repo, &["cat-file", "blob", blob])?;
    if data.len() != size || data.contains(&0) {
        return Err(INVALID_FILE);
    }
    Ok(ProjectDocument {
        project_id,
        path,
        commit,
        untrusted_text: String::from_utf8(data).map_err(|_| INVALID_FILE)?,
    })
}

impl Store {
    pub async fn read_project_document<F>(
        &self,
        request: ProjectDocumentRequest,
        confirm: impl FnOnce(String) -> F,
    ) -> Result<ProjectDocument>
    where
        F: Future<Output = Result<()>>,
    {
        let ProjectDocumentRequest {
            project_id,
            expected_updated_at,
            path,
        } = request;
        validate_path(&path)?;
        let read = || -> Result<Project> {
            let project = self.get_project(project_id)?;
            project.check_version(Some(&expected_updated_at))?;
            Ok(project)
        };
        let project = read()?;
        let repo = project
            .repository
            .filter(|value| Path::new(value).is_absolute())
            .ok_or(Error::Conflict(
                "Project document reads require a local repository.",
            ))?;
        confirm(format!(
            "Share one committed document with the agent? / 允许 Agent 读取一份已提交的项目文档？\nProject / 项目 #{project_id} {:?}\nRepository / 仓库 {repo:?}\nHEAD · {path:?}\nOne read only. No permissions to execute commands or change settings.\n仅本次读取，不授权执行命令或修改配置。",
            project.name
        )).await?;
        let verify = || -> Result<()> {
            if read()?.repository.as_ref() != Some(&repo) {
                return Err(Error::Conflict(
                    "Repository changed. Read the project again.",
                ));
            }
            Ok(())
        };
        verify()?;
        let root = repo.clone();
        let doc = tokio::task::spawn_blocking(move || read_document(&root, project_id, path))
            .await
            .map_err(|e| Error::Invalid(e.to_string()))??;
        verify()?;
        Ok(doc)
    }
}
