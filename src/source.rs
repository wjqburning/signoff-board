use crate::{Error, Result, agents::codex::codex_chat_link};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    CodexChat,
    GithubIssue,
    GithubPullRequest,
    CodeupMergeRequest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSource {
    pub kind: SourceKind,
    pub url: String,
}

pub(crate) enum SourceLink {
    Codex(String),
    Codeup {
        repository: String,
        number: u64,
    },
    Github {
        owner: String,
        repo: String,
        number: u64,
        pull_request: bool,
    },
}

impl SourceLink {
    pub(crate) fn parse(input: &str) -> Result<Self> {
        let invalid =
            || Error::Invalid("Enter a Codex chat, GitHub issue or PR, or Codeup MR URL.".into());
        let input = input.trim();
        if input.len() > 2000 {
            return Err(invalid());
        }
        if let Some(url) = codex_chat_link(input) {
            return Ok(Self::Codex(url));
        }
        let url = url::Url::parse(input).map_err(|_| invalid())?;
        if url.scheme() != "https"
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(invalid());
        }
        let path = url
            .path()
            .trim_end_matches('/')
            .strip_prefix('/')
            .ok_or_else(invalid)?;
        if url.host_str() == Some("codeup.aliyun.com") {
            let (repository, number) = path.rsplit_once("/merge_requests/").ok_or_else(invalid)?;
            if !repository.contains('/') || !repository.split('/').all(repo_segment) {
                return Err(invalid());
            }
            return Ok(Self::Codeup {
                repository: repository.into(),
                number: item_number(number).ok_or_else(invalid)?,
            });
        }
        if url.host_str() != Some("github.com") {
            return Err(invalid());
        }
        let mut path = path.split('/');
        let owner = path
            .next()
            .filter(|owner| repo_segment(owner))
            .ok_or_else(invalid)?;
        let repo = path
            .next()
            .filter(|repo| repo_segment(repo))
            .ok_or_else(invalid)?;
        let pull_request = match path.next() {
            Some("issues") => false,
            Some("pull") => true,
            _ => return Err(invalid()),
        };
        let number = path.next().and_then(item_number).ok_or_else(invalid)?;
        match path.next() {
            Some("files" | "commits" | "checks" | "changes")
                if pull_request && path.next().is_none() => {}
            None => (),
            _ => return Err(invalid()),
        }
        Ok(Self::Github {
            owner: owner.into(),
            repo: repo.into(),
            number,
            pull_request,
        })
    }

    pub(crate) fn source(&self) -> TaskSource {
        match self {
            Self::Codeup { repository, number } => TaskSource {
                kind: SourceKind::CodeupMergeRequest,
                url: codeup_mr_url(repository, *number),
            },
            Self::Codex(url) => TaskSource {
                kind: SourceKind::CodexChat,
                url: url.clone(),
            },
            Self::Github {
                owner,
                repo,
                number,
                pull_request,
            } => TaskSource {
                kind: if *pull_request {
                    SourceKind::GithubPullRequest
                } else {
                    SourceKind::GithubIssue
                },
                url: github_item_url(&format!("{owner}/{repo}"), *number, *pull_request),
            },
        }
    }
}

pub(crate) fn github_item_url(repository: &str, number: u64, is_pr: bool) -> String {
    let path = if is_pr { "pull" } else { "issues" };
    format!("https://github.com/{repository}/{path}/{number}")
}

pub(crate) fn codeup_mr_url(repository: &str, number: u64) -> String {
    format!("https://codeup.aliyun.com/{repository}/merge_requests/{number}")
}

fn item_number(value: &str) -> Option<u64> {
    if !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok().filter(|n| *n > 0)
}

fn repo_segment(value: &str) -> bool {
    !matches!(value, "" | "." | "..")
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}
