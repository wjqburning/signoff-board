use super::checks::RemoteChecks;
use crate::{Error, Page, Result, Store, read_enum};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

pub(super) const LATEST: &str =
    "LEFT JOIN watch_snapshots s ON s.id=(SELECT id FROM watch_snapshots
        WHERE watch_id=w.id ORDER BY id DESC LIMIT 1)
        LEFT JOIN watch_decisions d ON d.id=s.decision_id AND d.watch_id=w.id";

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub(super) enum RemoteState {
    Open,
    Draft,
    Closed,
    Merged,
    Unknown,
}

#[derive(Serialize)]
struct Decision {
    id: i64,
    question: String,
    acknowledged_at: Option<String>,
}

impl Decision {
    fn read(row: &Row<'_>) -> rusqlite::Result<Option<Self>> {
        let Some(id) = row.get("decision_id")? else {
            return Ok(None);
        };
        Ok(Some(Self {
            id,
            question: row.get("question")?,
            acknowledged_at: row.get("acknowledged_at")?,
        }))
    }
}

#[derive(Serialize)]
pub struct WatchCheck {
    decision: Option<Decision>,
    checks: RemoteChecks,
    id: i64,
    state: Option<RemoteState>,
    checked_at: String,
}

impl WatchCheck {
    pub(super) fn read(row: &Row<'_>, start: usize) -> rusqlite::Result<Option<Self>> {
        let Some(id) = row.get(start)? else {
            return Ok(None);
        };
        Ok(Some(Self {
            id,
            state: read_state(row, start + 1)?,
            checked_at: row.get(start + 2)?,
            checks: RemoteChecks::read(row, start + 3)?,
            decision: Decision::read(row)?,
        }))
    }
}

pub(super) fn read_state(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<RemoteState>> {
    if row.get_ref(index)? == rusqlite::types::ValueRef::Null {
        Ok(None)
    } else {
        read_enum(row, index).map(Some)
    }
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct HistoryQuery {
    pub watch_id: i64,
    pub before_id: Option<i64>,
    /// Only snapshots newer than this previously seen snapshot ID.
    pub since_id: Option<i64>,
}

#[derive(Serialize)]
pub struct Snapshot {
    decision: Option<Decision>,
    checks: RemoteChecks,
    changes: Vec<&'static str>,
    pub id: i64,
    pub title: String,
    pub(super) state: Option<RemoteState>,
    pub summary: String,
    pub remote_updated_at: Option<String>,
    pub agent: String,
    pub observed_at: String,
    pub checked_by: String,
    pub checked_at: String,
}

impl Snapshot {
    fn compare(&mut self, old: &Self) {
        for (field, changed) in [
            (
                "decision",
                self.decision.as_ref().map(|d| d.id) != old.decision.as_ref().map(|d| d.id),
            ),
            ("title", self.title != old.title),
            ("state", self.state != old.state),
            ("summary", self.summary != old.summary),
            (
                "remote_updated_at",
                self.remote_updated_at != old.remote_updated_at,
            ),
        ] {
            if changed {
                self.changes.push(field);
            }
        }
        self.checks.changes(&old.checks, &mut self.changes);
    }
}

impl Store {
    pub fn watch_history(&self, query: HistoryQuery) -> Result<Page<Snapshot>> {
        history(&self.connect()?, query, 8)
    }

    pub fn watch_summary<T: From<Snapshot>>(&self, id: i64) -> Result<WatchSummary<T>> {
        let mut db = self.connect()?;
        let tx = db.transaction()?;
        let mut summary = tx.query_row(
            "SELECT title,repository,number,is_pr,provider,archived,revision FROM watch_items WHERE id=?1",
            [id],
            |r| {
                let provider = read_enum::<super::Provider>(r, 4)?;
                let is_pr = r.get(3)?;
                Ok(WatchSummary {
                    id,
                    title: r.get(0)?,
                    provider,
                    is_pr,
                    url: provider.url(&r.get::<_, String>(1)?, r.get(2)?, is_pr),
                    archived: r.get(5)?,
                    revision: r.get(6)?,
                    latest: None,
                    decision_key: None,
                })
            },
        ).optional()?.ok_or(Error::Conflict("Watch item not found."))?;
        let latest = history(
            &tx,
            HistoryQuery {
                watch_id: id,
                before_id: None,
                since_id: None,
            },
            1,
        )?
        .items
        .pop();
        if !summary.archived
            && let Some(decision) = latest.as_ref().and_then(|s| s.decision.as_ref())
            && decision.acknowledged_at.is_none()
        {
            summary.decision_key = Some(crate::QueueKind::Watch.decision_key(id, decision.id));
        }
        summary.latest = latest.map(T::from);
        Ok(summary)
    }
}

#[derive(Serialize)]
pub struct WatchSummary<T> {
    id: i64,
    title: String,
    url: String,
    provider: super::Provider,
    is_pr: bool,
    archived: bool,
    revision: String,
    latest: Option<T>,
    decision_key: Option<String>,
}

fn history(db: &Connection, query: HistoryQuery, limit: usize) -> Result<Page<Snapshot>> {
    if query.watch_id <= 0
        || query.before_id.is_some_and(|n| n <= 0)
        || query.since_id.is_some_and(|n| n < 0)
    {
        return Err(Error::Invalid(
            "Invalid watch item or history cursor.".into(),
        ));
    }
    let mut stmt = db.prepare(
            "SELECT s.id,s.title,s.state,s.summary,s.remote_updated_at,s.agent,s.observed_at,s.checked_by,s.checked_at,s.checks,
                    s.decision_id,d.question,d.acknowledged_at
             FROM watch_snapshots s LEFT JOIN watch_decisions d ON d.id=s.decision_id AND d.watch_id=s.watch_id
             WHERE s.watch_id=?1 AND s.id<?2 ORDER BY s.id DESC LIMIT ?3"
        )?;
    let rows = stmt.query_map(
        params![
            query.watch_id,
            query.before_id.unwrap_or(i64::MAX),
            limit + 1
        ],
        |row| {
            Ok(Snapshot {
                id: row.get(0)?,
                title: row.get(1)?,
                state: read_state(row, 2)?,
                summary: row.get(3)?,
                remote_updated_at: row.get(4)?,
                agent: row.get(5)?,
                observed_at: row.get(6)?,
                checked_by: row.get(7)?,
                checked_at: row.get(8)?,
                checks: RemoteChecks::read(row, 9)?,
                changes: Vec::new(),
                decision: Decision::read(row)?,
            })
        },
    )?;
    // The extra row is also the comparison baseline at a page or since_id boundary.
    let since = query.since_id.unwrap_or(0);
    let mut items: Vec<Snapshot> = Vec::with_capacity(limit + 1);
    for row in rows {
        let item = row?;
        if let Some(newer) = items.last_mut() {
            newer.compare(&item);
        }
        if item.id <= since {
            break;
        }
        items.push(item);
    }
    Ok(Page::from_rows(items, limit, |row| row.id))
}

// The app only receives server-rendered Markdown. The agent reads the source.
#[derive(Serialize)]
pub struct HistoryEntry {
    decision: Option<Decision>,
    checked_at: String,
    checks: RemoteChecks,
    changes: Vec<&'static str>,
    id: i64,
    title: String,
    state: Option<RemoteState>,
    summary_html: String,
    agent: String,
    observed_at: String,
    remote_updated_at: Option<String>,
}

impl From<Snapshot> for HistoryEntry {
    fn from(s: Snapshot) -> Self {
        Self {
            decision: s.decision,
            checked_at: s.checked_at,
            id: s.id,
            changes: s.changes,
            checks: s.checks,
            title: s.title,
            state: s.state,
            summary_html: crate::markdown::to_html(&s.summary),
            agent: s.agent,
            observed_at: s.observed_at,
            remote_updated_at: s.remote_updated_at,
        }
    }
}

pub fn ui_watch_history(store: &Store, query: HistoryQuery) -> Result<Page<HistoryEntry>> {
    let page = store.watch_history(query)?;
    Ok(Page {
        next_before_id: page.next_before_id,
        items: page.items.into_iter().map(HistoryEntry::from).collect(),
    })
}
