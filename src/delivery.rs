pub(crate) mod environments;
pub(crate) mod reports;
pub(crate) mod updates;

use crate::{
    Error, NOW, Result, Store, Verification, git_links, identifier, markdown, require_claim,
    required, task_by_id,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum PushStatus {
    NotPushed,
    Partial,
    Pushed,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum CiStatus {
    Passed,
    Failed,
    Pending,
    Cancelled,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CiRun {
    pub name: String,
    /// Full SHA tested by the CI job.
    pub commit: String,
    pub status: CiStatus,
    /// HTTP(S) link to the observed job.
    pub url: String,
}

impl CiRun {
    pub(crate) fn outcome(&self, result_sha: &str) -> crate::CheckOutcome {
        use crate::CheckOutcome;
        if self.commit != result_sha {
            return CheckOutcome::Blocked;
        }
        match self.status {
            CiStatus::Passed => CheckOutcome::Passed,
            CiStatus::Failed => CheckOutcome::Failed,
            CiStatus::Pending | CiStatus::Cancelled | CiStatus::Unknown => CheckOutcome::Blocked,
        }
    }
}

/// Agent observations at verification time. No network or checkout access is required.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct GitDelivery {
    /// ID from get_task.git_links, not the task ID.
    pub link_id: i64,
    /// Copy branch and base_sha exactly from the selected task link.
    pub source_branch: String,
    pub base_sha: String,
    /// Full commit SHA of the result reviewed in this round.
    pub result_sha: String,
    /// Proposed target branch, if known. This does not establish a merge.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggested_target: Option<String>,
    /// Full SHAs of feature commits only, excluding unrelated release syncs.
    pub feature_commits: Vec<String>,
    /// Observed CI jobs for this result. Omit if no CI information is available.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ci: Vec<CiRun>,
    pub push_status: PushStatus,
    #[serde(default)]
    pub dependencies: Vec<String>,
    #[serde(default)]
    pub outstanding_issues: Vec<String>,
    /// Optional HTTP(S) Codeup MR or GitHub PR. May be attached later.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_url: Option<String>,
}

fn review_url(value: &str) -> Result<String> {
    let url = required(value.trim(), "MR / PR URL", 2000)?;
    markdown::web_link(&url)
        .filter(|s| s.len() <= 2000)
        .ok_or(Error::Conflict(
            "Enter an HTTP(S) MR or PR URL of at most 2000 bytes.",
        ))
}

pub(super) fn normalize(deliveries: &mut [GitDelivery]) -> Result<()> {
    if deliveries.len() > 32 {
        return Err(Error::Conflict(
            "Use at most 32 deliveries per verification.",
        ));
    }
    let mut links = HashSet::new();
    for item in deliveries {
        if item.link_id <= 0 || !links.insert(item.link_id) {
            return Err(Error::Conflict("Provide one delivery per linked branch."));
        }
        item.source_branch = required(item.source_branch.trim(), "Source branch", 1024)?;
        if let Some(target) = &mut item.suggested_target {
            *target = required(target.trim(), "Suggested target", 1024)?;
        }
        if item.feature_commits.len() > 200 {
            return Err(Error::Conflict(
                "Use at most 200 feature commits per delivery.",
            ));
        }
        if item.ci.len() > 20 {
            return Err(Error::Conflict("Use at most 20 CI runs per delivery."));
        }
        for run in &mut item.ci {
            run.name = required(run.name.trim(), "CI job", 160)?;
            run.url = markdown::web_link(run.url.trim())
                .filter(|url| url.len() <= 2000)
                .ok_or(Error::Conflict("Provide an HTTP(S) link to the CI run."))?;
        }
        let length = item.base_sha.len();
        for sha in [&mut item.base_sha, &mut item.result_sha]
            .into_iter()
            .chain(&mut item.feature_commits)
            .chain(item.ci.iter_mut().map(|run| &mut run.commit))
        {
            if !git_links::valid_sha(sha) || sha.len() != length {
                return Err(Error::Conflict(
                    "Use full Git SHAs of the same length for each delivery.",
                ));
            }
            sha.make_ascii_lowercase();
        }
        let mut seen = HashSet::new();
        if item
            .feature_commits
            .iter()
            .any(|sha| sha == &item.base_sha || !seen.insert(sha))
        {
            return Err(Error::Conflict(
                "List feature commits once and exclude the base SHA.",
            ));
        }
        for notes in [&mut item.dependencies, &mut item.outstanding_issues] {
            if notes.len() > 20 {
                return Err(Error::Conflict(
                    "Use at most 20 dependencies and 20 outstanding issues per delivery.",
                ));
            }
            for note in notes {
                *note = required(note.trim(), "Delivery note", 1000)?;
            }
        }
        item.review_url = item.review_url.as_deref().map(review_url).transpose()?;
    }
    Ok(())
}

pub(super) fn check_links(
    db: &Connection,
    task: &crate::Task,
    deliveries: &[GitDelivery],
) -> Result<()> {
    if deliveries.is_empty() {
        return Ok(());
    }
    let repo = task.project.as_ref().and_then(|p| p.repository.as_deref());
    let links = git_links::list(db, task.id)?;
    for item in deliveries {
        if !links.iter().any(|link| {
            link.id == item.link_id
                && Some(link.repository.as_str()) == repo
                && link.branch == item.source_branch
                && link.base_sha == item.base_sha
        }) {
            return Err(Error::Conflict(
                "Delivery does not match the task's repository, branch and base. Refresh get_task.",
            ));
        }
    }
    Ok(())
}

// Late links never modify data_json, which is also the original request fingerprint.
type Reviews = BTreeMap<i64, String>;

pub(super) fn apply_reviews(verification: &mut Verification, json: &str) -> Result<()> {
    let mut reviews: Reviews = serde_json::from_str(json)?;
    for item in &mut verification.deliveries {
        if let Some(url) = reviews.remove(&item.link_id) {
            if item.review_url.is_some() {
                return Err(Error::Conflict("This delivery already has a review link."));
            }
            item.review_url = Some(review_url(&url)?);
        }
    }
    if !reviews.is_empty() {
        return Err(Error::Conflict("Review link has no matching delivery."));
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(crate) enum Reporter<'a> {
    Human,
    Agent(&'a str),
}

fn owned_round<'a>(
    db: &Connection,
    task: &'a crate::Task,
    verification_id: i64,
    reporter: Reporter<'_>,
) -> Result<(crate::TaskEvent, &'a str, String)> {
    check_round(task, verification_id)?;
    let (actor, claim) = match reporter {
        Reporter::Human => ("Human", None),
        Reporter::Agent(claim) => (require_claim(db, task, claim)?, Some(claim)),
    };
    let (event, now) = db
        .query_row(
            &format!(
                "SELECT {}, {NOW} AS recorded_at FROM task_events WHERE id=?1 AND task_id=?2
                  AND kind='agent_verification' AND (?3 IS NULL OR claim_id=?3)
                  AND claim_id=(SELECT claim_id FROM tasks WHERE id=?2)",
                crate::EVENT_COLUMNS
            ),
            params![verification_id, task.id, claim],
            |row| {
                Ok((
                    crate::read_event(row)?,
                    row.get::<_, String>("recorded_at")?,
                ))
            },
        )
        .map_err(|error| match error {
            rusqlite::Error::QueryReturnedNoRows => {
                Error::Conflict("Verification does not belong to this claim.")
            }
            other => other.into(),
        })?;
    Ok((event, actor, now))
}

fn check_round(task: &crate::Task, verification_id: i64) -> Result<()> {
    if task.latest_verification_id != Some(verification_id) || task.archived_at.is_some() {
        return Err(Error::Conflict(
            "Choose the latest verification of an unarchived task.",
        ));
    }
    Ok(())
}

pub(super) fn find_delivery(verification: &Verification, link_id: i64) -> Result<&GitDelivery> {
    verification
        .deliveries
        .iter()
        .find(|item| item.link_id == link_id)
        .ok_or(Error::Conflict(
            "No delivery for this branch in the specified verification.",
        ))
}

impl Store {
    /// Attach one immutable link under the original claim. Retrying the same URL is a no-op.
    pub fn link_delivery_review(
        &self,
        task_id: i64,
        claim_id: &str,
        verification_id: i64,
        link_id: i64,
        url: &str,
    ) -> Result<String> {
        let claim = identifier(claim_id)?;
        let url = review_url(url)?;
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = task_by_id(&tx, task_id)?;
        require_claim(&tx, &task, &claim)?;
        check_round(&task, verification_id)?;
        let (data, late): (String, Option<String>) = tx
            .query_row(
                "SELECT data_json, delivery_reviews_json FROM task_events
                 WHERE task_id=? AND id=? AND kind='agent_verification' AND claim_id=?",
                params![task_id, verification_id, claim],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or(Error::Conflict(
                "Verification does not belong to this claim.",
            ))?;
        let verification: Verification = serde_json::from_str(&data)?;
        let delivery = find_delivery(&verification, link_id)?;
        let mut reviews: Reviews = late
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?
            .unwrap_or_default();
        if let Some(previous) = delivery
            .review_url
            .as_ref()
            .or_else(|| reviews.get(&link_id))
        {
            if previous == &url {
                return Ok(url);
            }
            return Err(Error::Conflict("This delivery already has a review link."));
        }
        reviews.insert(link_id, url.clone());
        tx.execute(
            "UPDATE task_events SET delivery_reviews_json=? WHERE id=?",
            params![serde_json::to_string(&reviews)?, verification_id],
        )?;
        tx.execute(
            &format!("UPDATE tasks SET updated_at={} WHERE id=?", crate::NOW),
            [task_id],
        )?;
        tx.commit()?;
        Ok(url)
    }
}
