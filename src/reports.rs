use crate::{
    Error, ProgressState, Result, Store, Verification, board_ui::BoardLocale, delivery, markdown,
};
use rusqlite::{Row, named_params};
use serde::{Deserialize, Serialize};

mod agents;
mod render;

const PAGE_SIZE: usize = 20;
const RESOURCE_PREFIX: &str = "signoff://";

#[derive(Deserialize, Clone, Copy)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Period {
    Day,
    Week,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ReportQuery {
    /// Local YYYY-MM-DD within the requested day or Monday–Sunday week.
    pub date: String,
    pub period: Period,
    /// Omit for all projects, including unassigned work.
    pub project_id: Option<i64>,
    /// One-based. Totals cover the full period on every page.
    pub page: Option<u32>,
    pub locale: Option<BoardLocale>,
    /// Generate a Markdown draft for manual export.
    #[serde(default)]
    pub include_markdown: bool,
    /// Continue after the last resource_uri for items only. Omit page and include_markdown.
    pub after: Option<String>,
}

#[derive(Default, Serialize)]
struct Durations {
    execution_seconds: i64,
    input_seconds: i64,
    review_seconds: i64,
}

#[derive(Default, Serialize)]
struct Totals {
    completed: usize,
    late: usize,
    returns: usize,
    fixed: usize,
    #[serde(flatten)]
    spans: Durations,
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum ReportOutput {
    Report(WorkReport),
    Continuation(ReportItems),
}

#[derive(Serialize)]
pub struct ReportItems {
    items: Vec<Record>,
}

#[derive(Serialize)]
pub struct WorkReport {
    start_date: String,
    end_date: String,
    totals: Totals,
    agent_performance: Vec<agents::AgentPerformance>,
    items: Vec<Record>,
    page: usize,
    pages: usize,
    #[serde(skip_serializing_if = "String::is_empty")]
    markdown: String,
}

#[derive(Serialize, Default)]
struct Record {
    id: i64,
    title: String,
    kind: &'static str,
    completed: bool,
    late: bool,
    returns: usize,
    #[serde(flatten)]
    spans: Durations,
    last_event: String,
    event_label: &'static str,
    resource_uri: String,
    verification_id: Option<i64>,
    summary: String,
    review_note: String,
    commits: Vec<String>,
    links: Vec<String>,
    truncated: bool,
}

impl Record {
    fn link(&mut self, raw: &str) {
        if let Some(url) = markdown::web_link(raw) {
            if self.links.contains(&url) {
                return;
            }
            if self.links.len() < 4 && url.len() <= 2000 {
                self.links.push(url);
            } else {
                self.truncated = true;
            }
        }
    }

    fn evidence(&mut self, round: Verification) {
        self.summary = markdown::excerpt(&round.summary, 240);
        for commit in round
            .commits
            .iter()
            .chain(round.deliveries.iter().flat_map(|d| {
                d.feature_commits
                    .iter()
                    .chain(std::iter::once(&d.result_sha))
            }))
        {
            if !self.commits.contains(commit) {
                if self.commits.len() == 10 || commit.chars().count() > 160 {
                    self.truncated = true;
                    continue;
                }
                self.commits.push(commit.clone());
            }
        }
        for url in round
            .deliveries
            .iter()
            .filter_map(|d| d.review_url.as_ref())
            .chain(&round.references)
        {
            self.link(url);
        }
    }

    fn event(&mut self, row: &Row<'_>, summary: Option<&mut Summary>) -> Result<()> {
        let kind: String = row.get("kind")?;
        let current = row.get::<_, bool>("in_period")?;
        let seconds: i64 = row.get("seconds")?;
        let mut label = kind.as_str();
        match kind.as_str() {
            "claimed" | "manual_started" => self.spans.execution_seconds += seconds,
            "progress" => {
                let state = crate::task_details::progress_state(row.get("payload")?)?;
                match state {
                    ProgressState::Running => self.spans.execution_seconds += seconds,
                    ProgressState::WaitingInput => {
                        self.spans.input_seconds += seconds;
                        label = "waiting_input";
                    }
                    ProgressState::Blocked => label = "blocked",
                    ProgressState::Failed => label = "failed",
                }
                if current {
                    self.summary = markdown::excerpt(&row.get::<_, String>("note")?, 240);
                }
            }
            "agent_verification" => {
                let mut round: Verification =
                    serde_json::from_str(&row.get::<_, String>("payload")?)?;
                if round.passed() {
                    self.spans.review_seconds += seconds;
                    label = "in_review";
                } else {
                    label = "checks_incomplete";
                }
                if current {
                    if let Some(json) = row.get::<_, Option<String>>("delivery_reviews_json")? {
                        delivery::apply_reviews(&mut round, &json)?;
                    }
                    self.verification_id = Some(row.get("event_id")?);
                    self.evidence(round);
                }
            }
            "approved" | "manual_completed" => {
                self.completed = true;
                self.late |= row.get::<_, Option<bool>>("late")? == Some(true);
            }
            "returned" => self.returns += 1,
            _ => {}
        }
        if matches!(kind.as_str(), "approved" | "returned") {
            if let Some(summary) = summary {
                summary.agents.record(row, self.id, kind == "approved")?;
            }
            self.review_note = markdown::excerpt(&row.get::<_, String>("note")?, 240);
        }
        // A paused interval alone is not activity on every subsequent day.
        if current
            || self.spans.execution_seconds + self.spans.input_seconds + self.spans.review_seconds
                > 0
        {
            self.last_event = label.to_owned();
        }
        Ok(())
    }
}

#[derive(Default)]
struct Summary {
    totals: Totals,
    count: usize,
    agents: agents::Reviews,
}

impl Summary {
    fn add(&mut self, record: &Record) {
        self.totals.completed += usize::from(record.completed);
        self.totals.late += usize::from(record.late);
        self.totals.fixed += usize::from(record.kind == "defect");
        self.totals.returns += record.returns;
        self.totals.spans.execution_seconds += record.spans.execution_seconds;
        self.totals.spans.input_seconds += record.spans.input_seconds;
        self.totals.spans.review_seconds += record.spans.review_seconds;
        self.count += 1;
    }
}

struct ReportPage {
    summary: Option<Summary>,
    offset: usize,
    items: Vec<Record>,
}

impl ReportPage {
    fn add(&mut self, record: Record) {
        if record.last_event.is_empty() {
            return;
        }
        if let Some(summary) = &mut self.summary {
            summary.add(&record);
            if summary.count <= self.offset {
                return;
            }
        }
        if self.items.len() < PAGE_SIZE {
            self.items.push(record);
        }
    }

    // Numbered pages still need the entire period for totals.
    fn finished(&self) -> bool {
        self.summary.is_none() && self.items.len() == PAGE_SIZE
    }
}

fn record_key(uri: &str) -> Result<(&str, i64)> {
    let missing = || Error::Conflict("Unknown report record.");
    let (kind, key) = uri
        .strip_prefix(RESOURCE_PREFIX)
        .and_then(|path| path.split_once('/'))
        .ok_or_else(missing)?;
    let id = key.parse::<i64>().map_err(|_| missing())?;
    if !matches!(kind, "task" | "defect") || id <= 0 || key != id.to_string() {
        return Err(missing());
    }
    Ok((kind, id))
}

impl Store {
    /// Report citations have the same read scope as get_task and get_defect.
    #[cfg(feature = "mcp")]
    pub fn report_source(&self, uri: &str) -> Result<String> {
        let (kind, id) = record_key(uri)?;
        match kind {
            "task" => Ok(serde_json::to_string(
                &self.detail(id, None)?.deduplicate_events(),
            )?),
            "defect" => Ok(serde_json::to_string(&self.get_defect(id)?)?),
            _ => Err(Error::Conflict("Unknown report record.")),
        }
    }

    pub fn work_report(&self, query: &ReportQuery) -> Result<ReportOutput> {
        let after = query.after.as_deref().map(record_key).transpose()?;
        if after.is_some() && (query.include_markdown || query.page.is_some()) {
            return Err(Error::Invalid(
                "Use after without page or Markdown export.".into(),
            ));
        }
        let page = query.page.unwrap_or(1) as usize;
        if page == 0 {
            return Err(Error::Invalid("Page numbers start at 1.".into()));
        }
        let mut db = self.connect()?;
        let tx = db.transaction()?;
        crate::validate_calendar_date(&tx, &query.date)?;
        let project = query
            .project_id
            .map(|id| crate::project_by_id(&tx, id))
            .transpose()?;
        let (start_date, end_date, start, end, now): (String, String, String, String, i64) = tx
            .query_row(
                include_str!("reports/window.sql"),
                (&query.date, matches!(query.period, Period::Week)),
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )?;
        // Tasks precede defects, each in descending ID order. Never scan tasks again
        // after the first defect. The project and date constraints apply on every page.
        let (task_before, defect_before) = match after {
            Some(("task", id)) => (Some(id), None),
            Some((_, id)) => (None, Some(id)),
            None => (None, None),
        };
        let mut output = ReportPage {
            summary: after.is_none().then(Summary::default),
            offset: (page - 1).saturating_mul(PAGE_SIZE),
            items: Vec::with_capacity(PAGE_SIZE),
        };
        if defect_before.is_none() {
            let mut stmt = tx.prepare(include_str!("reports/activity.sql"))?;
            let mut rows = stmt.query(named_params! {
                ":project": query.project_id, ":start": start, ":end": end, ":now": now,
                ":before": task_before,
            })?;
            let mut task = Record::default();
            while let Some(row) = rows.next()? {
                let id = row.get::<_, i64>("id")?;
                if task.id != id {
                    output.add(std::mem::take(&mut task));
                    if output.finished() {
                        break;
                    }
                    task = Record {
                        id,
                        kind: "task",
                        title: row.get("title")?,
                        ..Default::default()
                    };
                    for field in ["source_url", "pr_url"] {
                        if let Some(url) = row.get::<_, Option<String>>(field)? {
                            task.link(&url);
                        }
                    }
                }
                task.event(row, output.summary.as_mut())?;
            }
            output.add(task);
        }
        if !output.finished() {
            let mut fixes = tx.prepare(include_str!("reports/fixes.sql"))?;
            let mut rows = fixes.query(named_params! {
                ":project": query.project_id, ":start": start, ":end": end, ":now": now,
                ":before": defect_before,
            })?;
            while let Some(row) = rows.next()? {
                output.add(Record {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    kind: "defect",
                    last_event: "closed".into(),
                    ..Default::default()
                });
                if output.finished() {
                    break;
                }
            }
        }
        for item in &mut output.items {
            item.resource_uri = format!("{RESOURCE_PREFIX}{}/{}", item.kind, item.id);
            item.event_label = render::event_label(
                &item.last_event,
                matches!(query.locale, Some(BoardLocale::Chinese)),
            );
        }
        let items = output.items;
        let Some(summary) = output.summary else {
            return Ok(ReportOutput::Continuation(ReportItems { items }));
        };
        let mut report = WorkReport {
            agent_performance: summary.agents.finish(),
            start_date,
            end_date,
            totals: summary.totals,
            items,
            page,
            pages: summary.count.div_ceil(PAGE_SIZE).max(1),
            markdown: String::new(),
        };
        if query.include_markdown {
            report.markdown = render::markdown(&report, query, project.as_ref());
        }
        Ok(ReportOutput::Report(report))
    }
}

#[cfg(test)]
mod tests;
