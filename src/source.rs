use crate::{Error, Result, agents::codex::codex_chat_link};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    CodexChat,
    GithubIssue,
    GithubPullRequest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSource {
    pub kind: SourceKind,
    pub url: String,
}

pub(crate) enum SourceLink {
    Codex(String),
    Github {
        owner: String,
        repo: String,
        number: u64,
        pull_request: bool,
    },
}

impl SourceLink {
    pub(crate) fn parse(input: &str) -> Result<Self> {
        let invalid = || {
            Error::Invalid("Enter a Codex chat link or a GitHub Issue or pull request URL.".into())
        };
        let input = input.trim();
        if input.len() > 2000 {
            return Err(invalid());
        }
        if let Some(url) = codex_chat_link(input) {
            return Ok(Self::Codex(url));
        }
        let url = url::Url::parse(input).map_err(|_| invalid())?;
        if url.scheme() != "https"
            || url.host_str() != Some("github.com")
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(invalid());
        }
        let mut path = url.path().trim_end_matches('/').split('/').skip(1);
        let owner = path
            .next()
            .filter(|owner| github_segment(owner))
            .ok_or_else(invalid)?;
        let repo = path
            .next()
            .filter(|repo| github_segment(repo))
            .ok_or_else(invalid)?;
        let pull_request = match path.next() {
            Some("issues") => false,
            Some("pull") => true,
            _ => return Err(invalid()),
        };
        let number = path
            .next()
            .filter(|value| value.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|value| value.parse().ok())
            .filter(|number| *number > 0)
            .ok_or_else(invalid)?;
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
            Self::Codex(url) => TaskSource {
                kind: SourceKind::CodexChat,
                url: url.clone(),
            },
            Self::Github {
                owner,
                repo,
                number,
                pull_request,
            } => {
                let (kind, path) = if *pull_request {
                    (SourceKind::GithubPullRequest, "pull")
                } else {
                    (SourceKind::GithubIssue, "issues")
                };
                TaskSource {
                    kind,
                    url: format!("https://github.com/{owner}/{repo}/{path}/{number}"),
                }
            }
        }
    }
}

fn github_segment(value: &str) -> bool {
    !matches!(value, "" | "." | "..")
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}
