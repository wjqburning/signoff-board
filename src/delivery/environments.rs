use super::{GitDelivery, PushStatus, Reporter, review_url};
use crate::{Error, Result, Store, git_links, identifier, task_by_id};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum MergeStatus {
    Unknown,
    NotMerged,
    Merged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum DeploymentStatus {
    Unknown,
    NotDeployed,
    Deployed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct EnvironmentState {
    /// The actual feature or adaptation branch used for this environment.
    pub source_branch: String,
    /// Defaults to the configured project branch on first report. Later updates use the supplied value.
    pub target_branch: Option<String>,
    /// Observed full baseline SHA, or null when the baseline is unknown.
    pub target_base_sha: Option<String>,
    pub review_url: Option<String>,
    pub merge_sha: Option<String>,
    pub push_status: PushStatus,
    pub merge_status: MergeStatus,
    pub deployment_status: DeploymentStatus,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct EnvironmentUpdate {
    pub task_id: i64,
    pub verification_id: i64,
    /// The Git delivery in this verification, even when using an adaptation branch.
    pub link_id: i64,
    /// Exact name from the project's target_environments.
    pub environment: String,
    /// Zero for a new record. Otherwise use this environment's current revision.
    pub expected_revision: i64,
    /// Full replacement. Preserve other known fields when updating one status.
    pub state: EnvironmentState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentRecord {
    pub link_id: i64,
    pub environment: String,
    pub state: EnvironmentState,
    pub revision: i64,
    pub actor: String,
    pub updated_at: String,
}

impl EnvironmentState {
    pub(super) fn normalize(&mut self, delivery: &GitDelivery) -> Result<()> {
        self.source_branch = git_links::branch_name(&self.source_branch)?;
        self.target_branch = self
            .target_branch
            .as_deref()
            .map(git_links::branch_name)
            .transpose()?;
        self.review_url = self.review_url.as_deref().map(review_url).transpose()?;
        if self.merge_sha.is_some() && self.merge_status != MergeStatus::Merged {
            return Err(Error::Conflict("A merge SHA requires a confirmed merge."));
        }
        for sha in self.target_base_sha.iter_mut().chain(&mut self.merge_sha) {
            if !git_links::valid_sha(sha) || sha.len() != delivery.result_sha.len() {
                return Err(Error::Conflict(
                    "Use full Git SHAs matching the delivery's hash length.",
                ));
            }
            sha.make_ascii_lowercase();
        }
        Ok(())
    }
}

#[cfg(any(feature = "desktop", feature = "mcp", test))]
pub(crate) fn validate_records(
    records: &mut [EnvironmentRecord],
    verification: &crate::Verification,
) -> Result<()> {
    let mut keys = std::collections::HashSet::new();
    for record in records {
        git_links::validate_environment_name(&record.environment)?;
        if record.revision < 1
            || record.actor.trim().is_empty()
            || record.updated_at.trim().is_empty()
            || !keys.insert((record.link_id, record.environment.as_str()))
        {
            return Err(Error::Conflict("Invalid environment delivery record."));
        }
        record
            .state
            .normalize(super::find_delivery(verification, record.link_id)?)?;
    }
    Ok(())
}

impl Store {
    pub fn set_delivery_environment(
        &self,
        claim_id: &str,
        update: EnvironmentUpdate,
    ) -> Result<EnvironmentRecord> {
        let claim = identifier(claim_id)?;
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let saved = save(&tx, update, Reporter::Agent(&claim))?;
        tx.commit()?;
        Ok(saved)
    }
}

// Callers hold an IMMEDIATE transaction. Each environment has its own revision,
// so concurrent updates to different targets preserve one another.
pub(crate) fn save(
    db: &Connection,
    update: EnvironmentUpdate,
    reporter: Reporter<'_>,
) -> Result<EnvironmentRecord> {
    let EnvironmentUpdate {
        task_id,
        verification_id,
        link_id,
        environment,
        expected_revision,
        mut state,
    } = update;
    let task = task_by_id(db, task_id)?;
    let (event, actor, now) = super::owned_round(db, &task, verification_id, reporter)?;
    let verification = event
        .verification
        .ok_or(Error::Conflict("Missing verification."))?;
    let delivery = super::find_delivery(&verification, link_id)?;
    super::check_links(db, &task, std::slice::from_ref(delivery))?;
    let project = task
        .project
        .as_ref()
        .filter(|p| p.target_environments.contains(&environment))
        .ok_or(Error::Conflict("Choose a configured target environment."))?;
    if matches!(reporter, Reporter::Agent(_))
        && expected_revision == 0
        && state.target_branch.is_none()
    {
        state.target_branch = project.environment_branches.get(&environment).cloned();
    }
    state.normalize(delivery)?;
    let mut records = event.delivery_environments;
    let (saved, changed) = replace(
        &mut records,
        link_id,
        environment,
        expected_revision,
        state,
        actor,
        &now,
    )?;
    if changed {
        persist(db, task_id, verification_id, &now, &records, None)?;
    }
    Ok(saved)
}

pub(super) fn replace(
    records: &mut Vec<EnvironmentRecord>,
    link_id: i64,
    environment: String,
    expected_revision: i64,
    state: EnvironmentState,
    actor: &str,
    now: &str,
) -> Result<(EnvironmentRecord, bool)> {
    let index = records
        .iter()
        .position(|r| r.link_id == link_id && r.environment == environment);
    let revision = if let Some(i) = index {
        let previous = &records[i];
        if previous.state == state {
            return Ok((previous.clone(), false));
        }
        previous.revision
    } else {
        0
    };
    if revision != expected_revision {
        return Err(Error::Conflict(
            "Environment delivery changed. Refresh before saving.",
        ));
    }
    let saved = EnvironmentRecord {
        link_id,
        environment,
        state,
        revision: revision
            .checked_add(1)
            .ok_or(Error::Conflict("Invalid environment delivery record."))?,
        actor: actor.into(),
        updated_at: now.into(),
    };
    if let Some(i) = index {
        records[i] = saved.clone();
    } else {
        records.push(saved.clone());
    }
    Ok((saved, true))
}

pub(super) fn persist(
    db: &Connection,
    task_id: i64,
    verification_id: i64,
    now: &str,
    records: &[EnvironmentRecord],
    observations: Option<&[crate::EnvironmentObservation]>,
) -> Result<()> {
    db.execute(
        "UPDATE task_events SET delivery_environments_json=?,
           environment_observations_json=coalesce(?,environment_observations_json) WHERE id=?",
        params![
            serde_json::to_string(records)?,
            observations.map(serde_json::to_string).transpose()?,
            verification_id
        ],
    )?;
    db.execute(
        "UPDATE tasks SET updated_at=? WHERE id=?",
        params![now, task_id],
    )?;
    Ok(())
}
