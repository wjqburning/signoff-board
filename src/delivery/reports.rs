use super::{Reporter, check_links, find_delivery, owned_round};
use crate::{
    Error, Result, Store, Task, TaskEvent, Verification, git_links, identifier, required,
    task_by_id,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const MAX_REPORTS: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ReportKind {
    Rollback,
    Dependencies,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct DeliveryReport {
    /// Fresh UUID v4 per report. Only reuse for an identical retry in the same round.
    pub request_id: String,
    pub link_id: i64,
    pub kind: ReportKind,
    /// Omit for a branch-wide report.
    pub environment: Option<String>,
    /// Environment revision from get_task. Use 0 if no environment record exists.
    #[serde(default)]
    pub expected_revision: i64,
    /// Full SHA only when an actual revert commit was observed.
    pub rollback_sha: Option<String>,
    /// Observed outcome, reason, impact, evidence, checks, risks and unknowns.
    pub markdown: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportRecord {
    pub report: DeliveryReport,
    pub actor: String,
    pub created_at: String,
    pub target_branch: Option<String>,
    pub target_base_sha: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReportReminder {
    pub link_id: i64,
    pub kind: ReportKind,
    pub environment: Option<String>,
    pub verification_id: i64,
}

impl DeliveryReport {
    fn validate<'a>(&self, verification: &'a Verification) -> Result<&'a crate::GitDelivery> {
        let delivery = find_delivery(verification, self.link_id)?;
        required(&self.markdown, "Delivery report", 8_000)?;
        if let Some(name) = &self.environment {
            git_links::validate_environment_name(name)?;
        }
        if self.expected_revision < 0 || (self.environment.is_none() && self.expected_revision != 0)
        {
            return Err(Error::Conflict("Invalid environment revision."));
        }
        if let Some(sha) = &self.rollback_sha
            && (self.kind != ReportKind::Rollback
                || !git_links::valid_sha(sha)
                || sha.len() != delivery.result_sha.len()
                || sha.eq_ignore_ascii_case(&delivery.result_sha))
        {
            return Err(Error::Conflict(
                "Provide a distinct full revert SHA only on a rollback report.",
            ));
        }
        Ok(delivery)
    }
}

#[cfg(any(feature = "desktop", feature = "mcp", test))]
pub(crate) fn validate_records(
    records: &[ReportRecord],
    verification: &Verification,
    actor: &str,
) -> Result<()> {
    let mut ids = HashSet::new();
    if records.len() > MAX_REPORTS {
        return Err(Error::Conflict("Too many reports in this round."));
    }
    for entry in records {
        let report = &entry.report;
        let delivery = report.validate(verification)?;
        if let Some(branch) = &entry.target_branch {
            git_links::branch_name(branch)?;
        }
        if identifier(&report.request_id)? != report.request_id
            || !ids.insert(&report.request_id)
            || entry.actor != actor
            || entry.created_at.trim().is_empty()
            || (report.environment.is_none() && entry.target_branch.is_some())
            || (entry.target_base_sha.is_some() && report.expected_revision == 0)
            || entry.target_base_sha.as_ref().is_some_and(|sha| {
                !git_links::valid_sha(sha) || sha.len() != delivery.result_sha.len()
            })
        {
            return Err(Error::Conflict("Invalid delivery report in backup."));
        }
    }
    Ok(())
}

fn target<'a>(
    task: &'a Task,
    event: &'a TaskEvent,
    report: &DeliveryReport,
) -> (i64, Option<&'a str>, Option<&'a str>) {
    let Some(name) = &report.environment else {
        return (0, None, None);
    };
    if let Some(saved) = event
        .delivery_environments
        .iter()
        .find(|r| r.link_id == report.link_id && r.environment == *name)
    {
        return (
            saved.revision,
            saved.state.target_branch.as_deref(),
            saved.state.target_base_sha.as_deref(),
        );
    }
    let branch = task
        .project
        .as_ref()
        .and_then(|p| p.environment_branches.get(name));
    (0, branch.map(String::as_str), None)
}

impl Store {
    pub fn record_delivery_report(
        &self,
        task_id: i64,
        claim_id: &str,
        verification_id: i64,
        mut report: DeliveryReport,
    ) -> Result<ReportRecord> {
        let claim = identifier(claim_id)?;
        report.request_id = identifier(&report.request_id)?;
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = task_by_id(&tx, task_id)?;
        let (mut event, actor, now) =
            owned_round(&tx, &task, verification_id, Reporter::Agent(&claim))?;
        let verification = event
            .verification
            .as_ref()
            .ok_or(Error::Conflict("Missing verification."))?;
        let delivery = report.validate(verification)?;
        check_links(&tx, &task, std::slice::from_ref(delivery))?;
        if let Some(saved) = event
            .delivery_reports
            .iter()
            .find(|r| r.report.request_id == report.request_id)
        {
            if saved.report != report {
                return Err(Error::Conflict(
                    "Request ID already used for a different report.",
                ));
            }
            return Ok(saved.clone());
        }
        if event.delivery_reports.len() >= MAX_REPORTS {
            return Err(Error::Conflict("Use at most 64 reports per round."));
        }
        if let Some(name) = &report.environment
            && !task
                .project
                .as_ref()
                .is_some_and(|p| p.target_environments.contains(name))
        {
            return Err(Error::Conflict("Choose a configured target environment."));
        }
        let (revision, branch, base) = target(&task, &event, &report);
        if report.expected_revision != revision {
            return Err(Error::Conflict(
                "Environment delivery changed. Refresh before reporting.",
            ));
        }
        let record = ReportRecord {
            report,
            actor: actor.into(),
            created_at: now,
            target_branch: branch.map(String::from),
            target_base_sha: base.map(String::from),
        };
        event.delivery_reports.push(record.clone());
        tx.execute(
            "UPDATE task_events SET delivery_reports_json=? WHERE id=?",
            params![
                serde_json::to_string(&event.delivery_reports)?,
                verification_id
            ],
        )?;
        tx.execute(
            "UPDATE tasks SET updated_at=? WHERE id=?",
            params![record.created_at, task_id],
        )?;
        tx.commit()?;
        Ok(record)
    }
}

// Only the latest observation in each scope can speak for its original baseline.
// A new round may change feature commits and dependencies, even on the same branch.
pub(crate) fn reminders(
    db: &Connection,
    task: &Task,
    event: &TaskEvent,
) -> Result<Vec<ReportReminder>> {
    let Some(verification) = &event.verification else {
        return Ok(vec![]);
    };
    if verification.deliveries.is_empty() {
        return Ok(vec![]);
    }
    let previous = db
        .query_row(
            "SELECT id, delivery_reports_json FROM task_events
         WHERE task_id=? AND id<? AND delivery_reports_json IS NOT NULL ORDER BY id DESC LIMIT 1",
            params![task.id, event.id],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()?;
    let mut seen = HashSet::new();
    let mut reminders = Vec::new();
    let mut inspect = |id, records: &[ReportRecord]| {
        for saved in records.iter().rev() {
            let report = &saved.report;
            if !verification
                .deliveries
                .iter()
                .any(|d| d.link_id == report.link_id)
                || !seen.insert((report.link_id, report.kind, report.environment.clone()))
            {
                continue;
            }
            let (_, branch, base) = target(task, event, report);
            if id != event.id
                || saved.target_branch.as_deref() != branch
                || saved.target_base_sha.as_deref() != base
            {
                reminders.push(ReportReminder {
                    verification_id: id,
                    link_id: report.link_id,
                    kind: report.kind,
                    environment: report.environment.clone(),
                });
            }
        }
    };
    inspect(event.id, &event.delivery_reports);
    if let Some((id, json)) = previous {
        inspect(id, &serde_json::from_str::<Vec<ReportRecord>>(&json)?);
    }
    Ok(reminders)
}
