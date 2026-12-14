use crate::{CheckOutcome, Result, TaskEvent, Verification};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoundComparison {
    pub baseline_id: i64,
    pub baseline_at: String,
    pub criteria: Vec<EvidenceChange>,
    pub previous_evidence: Vec<PreviousEvidence>,
    pub expired_criteria: Vec<String>,
    pub expired_results: Vec<String>,
    pub added_files: Vec<usize>,
    pub added_commits: Vec<usize>,
    pub added_tests: Vec<usize>,
    pub added_references: Vec<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviousEvidence {
    pub current_criteria: Vec<usize>,
    pub outcome: CheckOutcome,
    pub evidence: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceChange {
    New,
    Changed,
    Unchanged,
    Ambiguous,
}

// Positions in the current submission, numbered from one like criterion references.
fn added(previous: &[String], current: &[String]) -> Vec<usize> {
    let seen: HashSet<_> = previous.iter().collect();
    current
        .iter()
        .enumerate()
        .filter_map(|(i, s)| (!seen.contains(s)).then_some(i + 1))
        .collect()
}

fn observation(report: &Verification, number: usize) -> Option<(CheckOutcome, &str)> {
    report
        .checks
        .iter()
        .find(|check| check.criteria().contains(&number))
        .map(|check| (check.outcome(), check.evidence()))
}

pub(super) fn compare(
    db: &Connection,
    task_id: i64,
    latest: Option<&TaskEvent>,
    feedback: Option<&TaskEvent>,
) -> Result<Option<RoundComparison>> {
    let Some(event) = latest else { return Ok(None) };
    let (Some(current), Some(criteria)) = (&event.verification, &event.verification_criteria)
    else {
        return Ok(None);
    };
    // Intervening failed attempts and activity pagination must not move the review baseline.
    let before = feedback
        .filter(|r| r.id < event.id)
        .map_or(event.id, |r| r.id);
    let prior = db
        .query_row(
            "SELECT id, created_at, data_json, verification_criteria_json FROM task_events
         WHERE task_id = ?1 AND kind = 'agent_verification' AND id < ?2 ORDER BY id DESC LIMIT 1",
            params![task_id, before],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((baseline_id, baseline_at, json, Some(snapshot))) = prior else {
        return Ok(None);
    };
    let old: Verification = serde_json::from_str(&json)?;
    let previous: Vec<String> = serde_json::from_str(&snapshot)?;
    let mut previous_evidence = Vec::<PreviousEvidence>::new();
    let changes = criteria
        .iter()
        .enumerate()
        .map(|(i, text)| {
            let mut matches = previous.iter().enumerate().filter(|(_, old)| *old == text);
            let Some((j, _)) = matches.next() else {
                return EvidenceChange::New;
            };
            if matches.next().is_some() || criteria.iter().filter(|s| *s == text).count() > 1 {
                return EvidenceChange::Ambiguous;
            }
            match (observation(&old, j + 1), observation(current, i + 1)) {
                (Some(a), Some(b)) if a == b => EvidenceChange::Unchanged,
                (Some((outcome, evidence)), _) => {
                    if let Some(shared) = previous_evidence
                        .iter_mut()
                        .find(|entry| entry.outcome == outcome && entry.evidence == evidence)
                    {
                        shared.current_criteria.push(i + 1);
                    } else {
                        previous_evidence.push(PreviousEvidence {
                            current_criteria: vec![i + 1],
                            outcome,
                            evidence: evidence.to_owned(),
                        });
                    }
                    EvidenceChange::Changed
                }
                (None, _) => EvidenceChange::New,
            }
        })
        .collect();
    Ok(Some(RoundComparison {
        baseline_id,
        baseline_at,
        criteria: changes,
        previous_evidence,
        expired_criteria: previous
            .into_iter()
            .filter(|s| !criteria.contains(s))
            .collect(),
        expired_results: old
            .deliveries
            .iter()
            .filter(|d| {
                !current
                    .deliveries
                    .iter()
                    .any(|c| c.link_id == d.link_id && c.result_sha == d.result_sha)
            })
            .map(|d| d.result_sha.clone())
            .collect(),
        added_files: added(&old.files, &current.files),
        added_commits: added(&old.commits, &current.commits),
        added_tests: added(&old.tests, &current.tests),
        added_references: added(&old.references, &current.references),
    }))
}
