//! Observations describe the remote item, never the local acceptance decision.
use crate::{CiStatus, column_error};
use rusqlite::Row;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
enum Review {
    Pending,
    Approved,
    ChangesRequested,
    Unknown,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
enum Conflicts {
    Clear,
    Conflicting,
    Unknown,
}

#[derive(Default, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub(super) struct RemoteChecks {
    /// Latest maintainer reply permalink (HTTPS), "none" if checked and absent, or "unknown".
    #[serde(skip_serializing_if = "Option::is_none")]
    maintainer_reply: Option<String>,
    /// PR/MR only. Full source commit SHA or "unknown". On change recheck review, conflicts and CI.
    #[serde(skip_serializing_if = "Option::is_none")]
    head_sha: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    review: Option<Review>,
    #[serde(skip_serializing_if = "Option::is_none")]
    conflicts: Option<Conflicts>,
    /// CI for this head only. Never use a result from an earlier commit.
    #[serde(skip_serializing_if = "Option::is_none")]
    ci: Option<CiStatus>,
    /// Only for a merged PR/MR. Full merge commit SHA or "unknown".
    #[serde(skip_serializing_if = "Option::is_none")]
    merge_sha: Option<String>,
}

impl RemoteChecks {
    pub(super) fn read(row: &Row<'_>, index: usize) -> rusqlite::Result<Self> {
        serde_json::from_str(&row.get::<_, String>(index)?).map_err(|e| column_error(index, e))
    }

    pub(super) fn changes(&self, old: &Self, fields: &mut Vec<&'static str>) {
        for (field, changed) in [
            (
                "maintainer_reply",
                self.maintainer_reply != old.maintainer_reply,
            ),
            ("head_sha", self.head_sha != old.head_sha),
            ("review", self.review != old.review),
            ("conflicts", self.conflicts != old.conflicts),
            ("ci", self.ci != old.ci),
            ("merge_sha", self.merge_sha != old.merge_sha),
        ] {
            if changed {
                fields.push(field);
            }
        }
    }
}

#[cfg(any(feature = "desktop", feature = "mcp", test))]
use super::snapshots::{RemoteState, read_state};
#[cfg(any(feature = "desktop", feature = "mcp", test))]
use crate::{Error, Result, git_links::valid_sha};

#[cfg(any(feature = "desktop", feature = "mcp", test))]
pub(crate) fn validate_watch_snapshots(db: &rusqlite::Connection) -> Result<()> {
    let mut stmt = db.prepare(
        "SELECT s.checks,w.is_pr,s.state FROM incoming.watch_snapshots s
         JOIN incoming.watch_items w ON w.id=s.watch_id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let mut checks = RemoteChecks::read(row, 0)?;
        let state = read_state(row, 2)?;
        checks.validate(row.get(1)?, state)?;
        checks.merge(None, state)?;
    }
    Ok(())
}

#[cfg(any(feature = "desktop", feature = "mcp", test))]
impl RemoteChecks {
    pub(super) fn validate(&mut self, is_pr: bool, state: Option<RemoteState>) -> Result<()> {
        if !is_pr && matches!(state, Some(RemoteState::Merged | RemoteState::Draft)) {
            return Err(Error::Invalid(
                "Only a PR or MR can be draft or merged.".into(),
            ));
        }
        if let Some(reply) = &mut self.maintainer_reply
            && !matches!(reply.as_str(), "none" | "unknown")
        {
            let invalid =
                || Error::Invalid("Use a maintainer reply HTTPS link, none or unknown.".into());
            let url = url::Url::parse(reply).map_err(|_| invalid())?;
            if url.scheme() != "https"
                || !url.username().is_empty()
                || url.password().is_some()
                || url.as_str().len() > 2000
            {
                return Err(invalid());
            }
            *reply = url.to_string();
        }
        if !is_pr
            && (self.head_sha.is_some()
                || self.review.is_some()
                || self.conflicts.is_some()
                || self.ci.is_some()
                || self.merge_sha.is_some())
        {
            return Err(Error::Invalid(
                "Only a PR or MR can report review, conflicts, CI or commits.".into(),
            ));
        }
        for sha in [&mut self.head_sha, &mut self.merge_sha]
            .into_iter()
            .flatten()
        {
            if sha.as_str() != "unknown" && !valid_sha(sha) {
                return Err(Error::Invalid("Use a full commit SHA or unknown.".into()));
            }
            sha.make_ascii_lowercase();
        }
        Ok(())
    }

    pub(super) fn merge(
        mut self,
        previous: Option<&Self>,
        state: Option<RemoteState>,
    ) -> Result<Self> {
        let merged = state == Some(RemoteState::Merged);
        if !merged && self.merge_sha.is_some() {
            return Err(Error::Invalid(
                "Only a merged PR or MR can report a merge commit.".into(),
            ));
        }
        if let Some(old) = previous {
            self.maintainer_reply = self
                .maintainer_reply
                .or_else(|| old.maintainer_reply.clone());
            self.head_sha = self.head_sha.or_else(|| old.head_sha.clone());
            // An approval or green pipeline for a different head is not current evidence.
            if self.head_sha == old.head_sha {
                self.review = self.review.or(old.review);
                self.conflicts = self.conflicts.or(old.conflicts);
                self.ci = self.ci.or(old.ci);
                if merged {
                    self.merge_sha = self.merge_sha.or_else(|| old.merge_sha.clone());
                }
            }
        }
        Ok(self)
    }
}
