use crate::{Error, GitDelivery, Result, delivery, required};
use serde::{Deserialize, Serialize};

// Ordered by severity for the round summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum CheckOutcome {
    Passed,
    NotRun,
    Blocked,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(untagged, deny_unknown_fields)]
pub enum CriterionResult {
    /// One Markdown observation can support several 1-based criterion numbers.
    Group {
        criteria: Vec<usize>,
        outcome: CheckOutcome,
        /// Actual observation, or why the check could not run.
        #[serde(default)]
        #[cfg_attr(feature = "mcp", schemars(!default, length(min = 1)))]
        evidence: String,
    },
    /// Individual pass/fail result. Prefer criteria with one number for new reports.
    Individual {
        criterion: usize,
        passed: bool,
        #[serde(default)]
        #[cfg_attr(feature = "mcp", schemars(!default, length(min = 1)))]
        evidence: String,
    },
}

impl CriterionResult {
    pub(crate) fn evidence(&self) -> &str {
        match self {
            Self::Group { evidence, .. } | Self::Individual { evidence, .. } => evidence,
        }
    }

    pub(crate) fn criteria(&self) -> &[usize] {
        match self {
            Self::Group { criteria, .. } => criteria,
            Self::Individual { criterion, .. } => std::slice::from_ref(criterion),
        }
    }

    pub(crate) fn outcome(&self) -> CheckOutcome {
        match self {
            Self::Group { outcome, .. } => *outcome,
            Self::Individual { passed: true, .. } => CheckOutcome::Passed,
            Self::Individual { passed: false, .. } => CheckOutcome::Failed,
        }
    }

    #[cfg(any(feature = "desktop", feature = "mcp"))]
    pub(crate) fn evidence_mut(&mut self) -> &mut String {
        match self {
            Self::Group { evidence, .. } | Self::Individual { evidence, .. } => evidence,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Verification {
    /// Per-item replies to the latest return. Omitted items remain unconfirmed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub responses: Vec<FeedbackResponse>,
    /// Only report a successful reproduction retest of the linked defect, never infer it from task completion.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub defect_retest: Option<DefectRetest>,
    /// Optional Git deliveries, one per task link. Checks and tests below apply to this round.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deliveries: Vec<GitDelivery>,
    /// Report only observed changes and actual test outcomes for this round.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commits: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    /// One Markdown entry per test or test suite, with its observed outcome.
    pub tests: Vec<String>,
    /// Concise Markdown conclusion, including limitations or untested work.
    pub summary: String,
    #[serde(default)]
    #[cfg_attr(feature = "mcp", schemars(!default, length(min = 1)))]
    pub checks: Vec<CriterionResult>,
    /// Optional commit, PR, branch, report, or artifact references.
    #[serde(default)]
    pub references: Vec<String>,
}

impl Verification {
    pub fn outcome(&self) -> CheckOutcome {
        self.checks
            .iter()
            .map(CriterionResult::outcome)
            .chain(
                self.deliveries
                    .iter()
                    .flat_map(|d| d.ci.iter().map(|run| run.outcome(&d.result_sha))),
            )
            .max()
            .unwrap_or(CheckOutcome::NotRun)
    }

    pub fn passed(&self) -> bool {
        !self.checks.is_empty() && self.outcome() == CheckOutcome::Passed
    }

    pub(super) fn validate_criteria(&self, criterion_count: usize) -> Result<()> {
        if criterion_count == 0 {
            return Err(Error::Conflict(
                "Add acceptance criteria before verifying this task.",
            ));
        }
        let mut covered = vec![false; criterion_count];
        for check in &self.checks {
            let numbers = check.criteria();
            if numbers.is_empty() {
                return Err(Error::Conflict(
                    "Each evidence group needs at least one criterion number.",
                ));
            }
            for &number in numbers {
                if number == 0 || number > criterion_count {
                    return Err(Error::Invalid(format!(
                        "Criterion #{number} is outside 1..={criterion_count}. Read get_task again."
                    )));
                }
                if std::mem::replace(&mut covered[number - 1], true) {
                    return Err(Error::Invalid(format!(
                        "Criterion #{number} appears more than once. Give it one outcome."
                    )));
                }
            }
        }
        let missing = covered
            .iter()
            .enumerate()
            .filter(|(_, present)| !**present)
            .map(|(i, _)| format!("#{}", i + 1))
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            return Err(Error::Invalid(format!(
                "Missing checks for {}. Add evidence or report not_run or blocked with a reason.",
                missing.join(", ")
            )));
        }
        Ok(())
    }

    pub(super) fn normalize(&mut self) -> Result<()> {
        if self.responses.len() > 100
            || self
                .responses
                .iter()
                .map(|r| r.note.chars().count())
                .sum::<usize>()
                > 16_000
        {
            return Err(Error::Conflict(
                "Use at most 100 responses and 16000 characters per round.",
            ));
        }
        delivery::normalize(&mut self.deliveries)?;
        for entries in [&mut self.files, &mut self.commits, &mut self.tests] {
            if entries.len() > 200 {
                return Err(Error::Invalid(
                    "Use at most 200 entries per change section.".into(),
                ));
            }
            for entry in entries {
                *entry = required(entry, "Change summary entry", 2000)?;
            }
        }
        self.summary = required(&self.summary, "Verification summary", 8_000)?;
        if self.checks.len() > crate::MAX_CRITERIA
            || self
                .checks
                .iter()
                .any(|check| check.criteria().len() > crate::MAX_CRITERIA)
        {
            return Err(Error::Conflict(
                "Report at most 20 criteria, each exactly once.",
            ));
        }
        // Existing request IDs fingerprint individual checks in criterion order.
        // Preserve the agent's grouping and Markdown for grouped reports.
        if self
            .checks
            .iter()
            .all(|check| matches!(check, CriterionResult::Individual { .. }))
        {
            self.checks.sort_by_key(|check| check.criteria()[0]);
        }
        for check in &self.checks {
            let label = format!("Evidence or reason for criteria {:?}", check.criteria());
            required(check.evidence(), &label, 16_000)?;
        }
        self.validate_references()?;
        if self.references.len() > 20 {
            return Err(Error::Invalid(
                "Use at most 20 verification references.".into(),
            ));
        }
        for reference in &mut self.references {
            *reference = required(reference, "Reference", 2_000)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct FeedbackResponse {
    /// latest_return.id from get_task.
    pub return_id: i64,
    /// 1-based position in get_task.return_items.
    pub item: usize,
    /// Describe the change or remaining gap in Markdown.
    pub note: String,
    /// Only true when supported by a passing check this round.
    pub addressed: bool,
    /// 1-based current criterion supplying the evidence. Required when addressed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub criterion: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct DefectRetest {
    pub defect_id: i64,
    /// edit_revision from get_defect at retest time.
    pub expected_revision: i64,
    /// Passing check documenting the actual reproduction steps, environment and observed fix.
    pub criterion: usize,
}

impl DefectRetest {
    pub(crate) fn is_current(&self, db: &rusqlite::Connection, task_id: i64) -> Result<bool> {
        Ok(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM defects WHERE id=?1 AND task_id=?2 AND edit_revision=?3 AND resolution IS NULL)",
            rusqlite::params![self.defect_id, task_id, self.expected_revision], |row| row.get(0),
        )?)
    }
}

impl Verification {
    pub(super) fn validate_references(&self) -> Result<()> {
        let check = |n| {
            self.checks
                .iter()
                .find(|c| c.criteria().contains(&n))
                .map(CriterionResult::outcome)
        };
        let mut items = std::collections::HashSet::new();
        for response in &self.responses {
            required(&response.note, "Feedback response", 4000)?;
            if response.item == 0
                || response.return_id <= 0
                || !items.insert(response.item)
                || response.return_id != self.responses[0].return_id
            {
                return Err(Error::Conflict(
                    "Respond once per item of the latest return.",
                ));
            }
            let outcome = response.criterion.and_then(check);
            if (response.criterion.is_some() && outcome.is_none())
                || (response.addressed && outcome != Some(CheckOutcome::Passed))
            {
                return Err(Error::Conflict(
                    "Reference a current criterion and provide passing evidence for addressed feedback.",
                ));
            }
        }
        if let Some(retest) = &self.defect_retest
            && (retest.defect_id <= 0
                || retest.expected_revision < 0
                || check(retest.criterion) != Some(CheckOutcome::Passed))
        {
            return Err(Error::Conflict(
                "Defect retesting requires a passing criterion in this round.",
            ));
        }
        Ok(())
    }

    pub(super) fn unanswered_items(
        &self,
        db: &rusqlite::Connection,
        task_id: i64,
    ) -> Result<Vec<usize>> {
        let feedback = crate::latest_event_of_kind(db, task_id, "returned")?;
        let item_count = return_items(db, task_id, feedback.as_ref())?.len();
        let return_id = feedback.map(|event| event.id);
        let mut answered = vec![false; item_count];
        for response in &self.responses {
            if Some(response.return_id) != return_id || !(1..=item_count).contains(&response.item) {
                return Err(Error::Conflict(
                    "Read get_task and respond to the current return_items.",
                ));
            }
            answered[response.item - 1] = true;
        }
        Ok(answered
            .into_iter()
            .enumerate()
            .filter_map(|(index, replied)| (!replied).then_some(index + 1))
            .collect())
    }

    pub(super) fn validate_defect_retest(
        &self,
        db: &rusqlite::Connection,
        task_id: i64,
    ) -> Result<()> {
        if let Some(retest) = &self.defect_retest
            && !retest.is_current(db, task_id)?
        {
            return Err(Error::Conflict(
                "The linked defect changed. Read it and retest again.",
            ));
        }
        Ok(())
    }
}

pub(super) fn return_items(
    db: &rusqlite::Connection,
    task_id: i64,
    feedback: Option<&crate::TaskEvent>,
) -> Result<Vec<String>> {
    let Some(event) = feedback else {
        return Ok(Vec::new());
    };
    if db.query_row(
        "SELECT EXISTS(SELECT 1 FROM task_events WHERE task_id=?1 AND id>?2 AND kind='reopened')",
        rusqlite::params![task_id, event.id],
        |row| row.get::<_, bool>(0),
    )? {
        return Ok(Vec::new());
    }
    Ok(feedback_items(&event.note))
}

// One line per point for plain notes. Keep list continuations, code and tables
// intact so numbered replies never target a fence or an individual table row.
fn feedback_items(note: &str) -> Vec<String> {
    use pulldown_cmark::{Event, Options, Parser, Tag};
    let mut items = Vec::new();
    let mut start = 0;
    let lines = |s: &str, items: &mut Vec<String>| {
        items.extend(
            s.lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_owned),
        );
    };
    for (event, range) in Parser::new_ext(note, Options::ENABLE_TABLES).into_offset_iter() {
        if range.start >= start
            && matches!(
                event,
                Event::Start(Tag::Item | Tag::CodeBlock(_) | Tag::Table(_) | Tag::BlockQuote(_))
            )
        {
            lines(&note[start..range.start], &mut items);
            start = range.end;
            items.push(note[range].trim().to_owned());
        }
    }
    lines(&note[start..], &mut items);
    items
}

#[cfg(test)]
mod tests {
    use super::feedback_items;

    #[test]
    fn feedback_keeps_multiline_markdown_together() {
        assert_eq!(
            feedback_items("Fix **A**\nTest B\n\n- Retry\n  twice\n- Report\n\n```text\nlog\n```"),
            [
                "Fix **A**",
                "Test B",
                "- Retry\n  twice",
                "- Report",
                "```text\nlog\n```"
            ]
        );
    }
}
