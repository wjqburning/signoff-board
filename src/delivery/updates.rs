use super::{
    GitDelivery, PushStatus, Reporter, check_links, environments, find_delivery, owned_round,
};
use crate::{
    DeploymentStatus, EnvironmentRecord, EnvironmentState, Error, MergeStatus, Project, Result,
    Store, identifier, management::nullable, required, task_by_id,
};
use rusqlite::TransactionBehavior;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;

const MAX_OBSERVATIONS: usize = 256;

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct EnvironmentBatch {
    task_id: i64,
    claim_id: String,
    verification_id: i64,
    link_id: i64,
    /// A UUID v4 shared by this batch. Retry failed environments with the same ID.
    request_id: String,
    /// One entry per environment, up to 32. Omitted fields stay unchanged.
    #[cfg_attr(feature = "mcp", schemars(with = "Vec<Update>"))]
    updates: Vec<Item>,
}

// Keep the published schema strict, but isolate malformed rows at the MCP boundary.
struct Item {
    environment: Option<String>,
    parsed: std::result::Result<Update, String>,
}

impl<'de> Deserialize<'de> for Item {
    fn deserialize<D: Deserializer<'de>>(de: D) -> std::result::Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(de)?;
        let environment = value
            .get("environment")
            .and_then(|s| s.as_str())
            .map(String::from);
        Ok(Self {
            environment,
            parsed: serde_json::from_value(value).map_err(|e| e.to_string()),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub(crate) struct Update {
    environment: String,
    /// Current revision from get_task. Zero for a new environment.
    expected_revision: i64,
    changes: Changes,
    /// Markdown observation or evidence link, up to 2,000 characters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) evidence: Option<String>,
}

fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    de: D,
) -> std::result::Result<Option<T>, D::Error> {
    T::deserialize(de).map(Some)
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct Changes {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    source_branch: Option<String>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Option::is_none"
    )]
    target_branch: Option<Option<String>>,
    /// Actual baseline. Null explicitly marks it unknown.
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Option::is_none"
    )]
    target_base_sha: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Option::is_none"
    )]
    review_url: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Option::is_none"
    )]
    merge_sha: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    push_status: Option<PushStatus>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    merge_status: Option<MergeStatus>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    deployment_status: Option<DeploymentStatus>,
}

impl Changes {
    fn apply(
        self,
        current: Option<EnvironmentState>,
        delivery: &GitDelivery,
        branch: Option<&String>,
    ) -> Result<EnvironmentState> {
        if self == Self::default() {
            return Err(Error::Conflict(
                "Specify at least one observed delivery field.",
            ));
        }
        let old = current.unwrap_or_else(|| EnvironmentState {
            source_branch: delivery.source_branch.clone(),
            target_branch: branch.cloned(),
            target_base_sha: None,
            review_url: None,
            merge_sha: None,
            push_status: PushStatus::Unknown,
            merge_status: MergeStatus::Unknown,
            deployment_status: DeploymentStatus::Unknown,
        });
        let mut state = EnvironmentState {
            source_branch: self.source_branch.unwrap_or(old.source_branch),
            target_branch: self.target_branch.unwrap_or(old.target_branch),
            target_base_sha: self.target_base_sha.unwrap_or(old.target_base_sha),
            review_url: self.review_url.unwrap_or(old.review_url),
            merge_sha: self.merge_sha.unwrap_or(old.merge_sha),
            push_status: self.push_status.unwrap_or(old.push_status),
            merge_status: self.merge_status.unwrap_or(old.merge_status),
            deployment_status: self.deployment_status.unwrap_or(old.deployment_status),
        };
        state.normalize(delivery)?;
        Ok(state)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentObservation {
    request_id: String,
    link_id: i64,
    pub(crate) update: Update,
    revision: i64,
    agent: String,
    created_at: String,
    state: EnvironmentState,
}

#[derive(Serialize)]
pub struct EnvironmentResult {
    index: usize,
    environment: Option<String>,
    #[serde(flatten)]
    outcome: Outcome,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Outcome {
    Applied { revision: i64 },
    Unchanged { revision: i64 },
    Replayed { revision: i64 },
    Conflict { current_revision: i64 },
    Rejected { error: String },
}

struct Round<'a> {
    project: &'a Project,
    delivery: &'a GitDelivery,
    agent: &'a str,
    now: &'a str,
    request_id: &'a str,
    records: &'a mut Vec<EnvironmentRecord>,
    observations: &'a mut Vec<EnvironmentObservation>,
}

impl Round<'_> {
    fn apply(&mut self, update: Update) -> Result<Outcome> {
        let link_id = self.delivery.link_id;
        let environment = &update.environment;
        if let Some(saved) = self.observations.iter().find(|row| {
            row.link_id == link_id
                && row.request_id == self.request_id
                && &row.update.environment == environment
        }) {
            if saved.update != update {
                return Err(Error::Conflict(
                    "This environment already succeeded with different input. Use a new request ID.",
                ));
            }
            return Ok(Outcome::Replayed {
                revision: saved.revision,
            });
        }
        if !self.project.target_environments.contains(environment) {
            return Err(Error::Conflict("Choose a configured target environment."));
        }
        let current = self
            .records
            .iter()
            .find(|row| row.link_id == link_id && &row.environment == environment);
        let current_revision = current.map_or(0, |row| row.revision);
        if update.expected_revision != current_revision {
            return Ok(Outcome::Conflict { current_revision });
        }
        let state = update.changes.clone().apply(
            current.map(|r| r.state.clone()),
            self.delivery,
            self.project.environment_branches.get(environment),
        )?;
        if let Some(value) = &update.evidence {
            required(value, "Environment evidence", 2000)?;
        }
        if self.observations.len() >= MAX_OBSERVATIONS {
            return Err(Error::Conflict(
                "Use at most 256 incremental observations per verification.",
            ));
        }
        let (saved, changed) = environments::replace(
            self.records,
            link_id,
            environment.clone(),
            update.expected_revision,
            state,
            self.agent,
            self.now,
        )?;
        let revision = saved.revision;
        self.observations.push(EnvironmentObservation {
            request_id: self.request_id.into(),
            link_id,
            update,
            revision,
            agent: self.agent.into(),
            created_at: self.now.into(),
            state: saved.state,
        });
        Ok(if changed {
            Outcome::Applied { revision }
        } else {
            Outcome::Unchanged { revision }
        })
    }
}

impl Store {
    pub fn patch_delivery_environments(
        &self,
        batch: EnvironmentBatch,
    ) -> Result<Vec<EnvironmentResult>> {
        if !(1..=32).contains(&batch.updates.len()) {
            return Err(Error::Conflict("Provide 1 to 32 environment updates."));
        }
        let claim = identifier(&batch.claim_id)?;
        let request_id = identifier(&batch.request_id)?;
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = task_by_id(&tx, batch.task_id)?;
        let (mut event, agent, now) =
            owned_round(&tx, &task, batch.verification_id, Reporter::Agent(&claim))?;
        let delivery = find_delivery(
            event
                .verification
                .as_ref()
                .ok_or(Error::Conflict("Missing verification."))?,
            batch.link_id,
        )?;
        check_links(&tx, &task, std::slice::from_ref(delivery))?;
        let previous = event.environment_observations.len();
        let mut round = Round {
            project: task
                .project
                .as_ref()
                .ok_or(Error::Conflict("Missing project."))?,
            delivery,
            agent,
            now: &now,
            request_id: &request_id,
            records: &mut event.delivery_environments,
            observations: &mut event.environment_observations,
        };
        let mut counts = HashMap::new();
        for name in batch
            .updates
            .iter()
            .filter_map(|item| item.environment.as_ref())
        {
            *counts.entry(name.clone()).or_insert(0) += 1;
        }
        let mut results = Vec::new();
        for (index, item) in batch.updates.into_iter().enumerate() {
            let outcome = match item.parsed {
                Err(error) => Outcome::Rejected { error },
                Ok(update) if counts[&update.environment] > 1 => Outcome::Rejected {
                    error: "Provide one update per environment.".into(),
                },
                Ok(update) => match round.apply(update) {
                    Ok(outcome) => outcome,
                    Err(error @ (Error::Invalid(_) | Error::Conflict(_))) => Outcome::Rejected {
                        error: error.to_string(),
                    },
                    Err(error) => return Err(error),
                },
            };
            results.push(EnvironmentResult {
                index,
                environment: item.environment,
                outcome,
            });
        }
        if event.environment_observations.len() != previous {
            environments::persist(
                &tx,
                task.id,
                event.id,
                &now,
                &event.delivery_environments,
                Some(&event.environment_observations),
            )?;
        }
        tx.commit()?;
        Ok(results)
    }
}

#[cfg(any(feature = "desktop", feature = "mcp", test))]
pub(crate) fn validate_observations(
    entries: &mut [EnvironmentObservation],
    verification: &crate::Verification,
    records: &[EnvironmentRecord],
    agent: &str,
) -> Result<()> {
    let mut keys = std::collections::HashSet::new();
    if entries.len() > MAX_OBSERVATIONS {
        return Err(Error::Conflict("Too many environment observations."));
    }
    for entry in entries {
        let current = records
            .iter()
            .find(|r| r.link_id == entry.link_id && r.environment == entry.update.environment)
            .ok_or(Error::Conflict("Missing environment for observation."))?;
        let delivery = find_delivery(verification, entry.link_id)?;
        entry.state.normalize(delivery)?;
        let applied =
            entry
                .update
                .changes
                .clone()
                .apply(Some(entry.state.clone()), delivery, None)?;
        if let Some(value) = &entry.update.evidence {
            required(value, "Environment evidence", 2000)?;
        }
        if entry.agent != agent
            || entry.created_at.trim().is_empty()
            || entry.revision < 1
            || entry.revision > current.revision
            || !(entry.revision - 1..=entry.revision).contains(&entry.update.expected_revision)
            || applied != entry.state
            || (entry.revision == current.revision && entry.state != current.state)
            || identifier(&entry.request_id)? != entry.request_id
            || !keys.insert((entry.link_id, &entry.update.environment, &entry.request_id))
        {
            return Err(Error::Conflict("Invalid environment observation."));
        }
    }
    Ok(())
}
