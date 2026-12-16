//! Agent observations never edit the personal fields or their concurrency token.
use super::{
    PER_PAGE, Priority, Provider, Relation, Stage, WatchCheck, WatchFields, WatchKey,
    checks::RemoteChecks,
    snapshots::{LATEST, RemoteState, read_state},
};
use crate::{Error, Page, Result, Store, context_field, optional, read_enum, required};
use rusqlite::{Connection, TransactionBehavior, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentQuery {
    /// Exact repository path (owner/repository or Codeup group path including the repository). Omit to list all repositories.
    repository: Option<String>,
    #[serde(default)]
    archived: bool,
    before_id: Option<i64>,
}

#[derive(Serialize)]
pub struct AgentWatchItem {
    id: i64,
    url: String,
    title: String,
    latest: Option<WatchCheck>,
    remote_updated_at: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SyncBatch {
    agent: String,
    /// One row per GitHub issue, PR or Codeup MR. Omitted remote fields keep their previous values.
    items: Vec<Observation>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Observation {
    url: String,
    /// Actual check time in UTC (YYYY-MM-DDTHH:MM:SSZ). Reuse on retry. Clock skew up to 5 minutes ahead.
    checked_at: String,
    /// Remote title, required on the first observation.
    title: Option<String>,
    state: Option<RemoteState>,
    /// Omit unchanged fields. Use unknown for unavailable evidence.
    #[serde(default)]
    checks: RemoteChecks,
    /// Plain question for a human (max 500 characters). Omit to keep, repeat verbatim to deduplicate, empty to withdraw.
    decision: Option<String>,
    /// Short Markdown, up to 4000 characters. An empty string clears it.
    summary: Option<String>,
    /// Upstream update time in the same UTC format, if known.
    remote_updated_at: Option<String>,
}

#[derive(Serialize)]
pub struct SyncResult {
    results: Vec<Receipt>,
}

#[derive(Serialize)]
struct Receipt {
    watch_id: i64,
    snapshot_id: Option<i64>,
    status: &'static str,
}

#[derive(PartialEq)]
struct Content {
    question: String,
    checks: RemoteChecks,
    title: String,
    state: Option<RemoteState>,
    summary: String,
    remote_updated_at: Option<String>,
}

struct Existing {
    id: i64,
    is_pr: bool,
    archived: bool,
    latest: Option<Previous>,
}

struct Previous {
    decision_id: Option<i64>,
    id: i64,
    checked_at: String,
    content: Content,
}

impl Store {
    pub fn watch_contributions(&self, repository: Option<String>) -> Result<super::Contributions> {
        let repository = context_field(repository, "Repository", 2000)?;
        super::contributions::totals(&self.connect()?, repository.as_deref())
    }

    pub fn agent_watch_items(&self, query: AgentQuery) -> Result<Page<AgentWatchItem>> {
        if query.before_id.is_some_and(|id| id <= 0) {
            return Err(Error::Invalid("Invalid watchlist cursor.".into()));
        }
        let repo = context_field(query.repository, "Repository", 2000)?;
        let db = self.connect()?;
        // Page on stable IDs. Favoriting or refreshing a row must not move it across the cursor.
        let mut stmt = db.prepare(&format!(
            "SELECT w.id,w.repository,w.number,w.is_pr,coalesce(s.title,w.title),
                    s.id,s.state,s.checked_at,s.checks,s.remote_updated_at,w.provider,s.decision_id,d.question,d.acknowledged_at
             FROM watch_items w {LATEST}
             WHERE w.id<?1 AND w.archived=?2 AND (?3 IS NULL OR w.repository=?3)
             ORDER BY w.id DESC LIMIT ?4"
        ))?;
        let rows = stmt.query_map(
            params![
                query.before_id.unwrap_or(i64::MAX),
                query.archived,
                repo,
                PER_PAGE + 1
            ],
            |row| {
                Ok(AgentWatchItem {
                    id: row.get(0)?,
                    url: read_enum::<Provider>(row, 10)?.url(
                        &row.get::<_, String>(1)?,
                        row.get(2)?,
                        row.get(3)?,
                    ),
                    title: row.get(4)?,
                    latest: WatchCheck::read(row, 5)?,
                    remote_updated_at: row.get(9)?,
                })
            },
        )?;
        Ok(Page::from_rows(
            rows.collect::<rusqlite::Result<_>>()?,
            PER_PAGE as usize,
            |item| item.id,
        ))
    }

    pub fn sync_watch_items(&self, batch: SyncBatch) -> Result<SyncResult> {
        let agent = required(batch.agent.trim(), "Agent name", 120)?;
        if batch.items.is_empty() || batch.items.len() > PER_PAGE as usize {
            return Err(Error::Invalid(format!("Send 1 to {PER_PAGE} watch items.")));
        }
        let mut seen = HashSet::new();
        let mut entries = Vec::with_capacity(batch.items.len());
        for mut obs in batch.items {
            let key = WatchKey::parse(&obs.url)?;
            if !seen.insert((
                key.provider,
                key.repository.to_ascii_lowercase(),
                key.number,
            )) {
                return Err(Error::Invalid("Duplicate watch item in batch.".into()));
            }
            obs.checks.validate(key.is_pr, obs.state)?;
            if let Some(title) = &mut obs.title {
                *title = required(title.trim(), "Remote title", 300)?;
            }
            if let Some(question) = &mut obs.decision {
                *question = optional(question.trim(), "Watch decision", 500)?;
            }
            if let Some(summary) = &mut obs.summary {
                *summary = optional(summary.trim(), "Watch summary", 4000)?;
            }
            entries.push((key, obs));
        }
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current = lookup(&tx, &entries)?;
        let mut results = Vec::with_capacity(entries.len());
        for ((key, obs), existing) in entries.into_iter().zip(current) {
            results.push(obs.record(&tx, &agent, key, existing)?);
        }
        tx.commit()?;
        Ok(SyncResult { results })
    }
}

// Read all candidate keys and validate UTC times against the same clock in one query.
fn lookup(db: &Connection, entries: &[(WatchKey, Observation)]) -> Result<Vec<Option<Existing>>> {
    let keys: Vec<_> = entries
        .iter()
        .map(|(key, obs)| {
            (
                &key.repository,
                key.number,
                &obs.checked_at,
                &obs.remote_updated_at,
                key.provider.key(),
            )
        })
        .collect();
    let mut stmt = db.prepare(&format!(
        "WITH inputs AS (
            SELECT key AS pos,value->>0 AS repo,value->>1 AS num,value->>2 AS checked,value->>3 AS updated,value->>4 AS host
            FROM json_each(?1)
         )
         SELECT w.id,w.is_pr,w.archived,s.id,s.checked_at,s.title,s.state,s.summary,s.remote_updated_at,
                strftime('%Y-%m-%dT%H:%M:%SZ',checked,'+0 seconds') IS checked
                AND checked <= strftime('%Y-%m-%dT%H:%M:%SZ','now','+5 minutes')
                AND (updated IS NULL OR (strftime('%Y-%m-%dT%H:%M:%SZ',updated,'+0 seconds') IS updated
                     AND updated<=checked)), s.checks,s.decision_id,coalesce(d.question,'')
         FROM inputs LEFT JOIN watch_items w ON w.provider=host AND w.repository=repo AND w.number=num
         {LATEST} ORDER BY pos"
    ))?;
    let mut rows = stmt.query([serde_json::to_string(&keys)?])?;
    let mut found = Vec::with_capacity(entries.len());
    while let Some(row) = rows.next()? {
        if !row.get::<_, bool>(9)? {
            return Err(Error::Invalid(format!(
                "Item {}: use UTC YYYY-MM-DDTHH:MM:SSZ, remote_updated_at <= checked_at, clock skew at most 5 minutes ahead.",
                found.len() + 1
            )));
        }
        let Some(id) = row.get(0)? else {
            found.push(None);
            continue;
        };
        let latest = if let Some(snapshot_id) = row.get(3)? {
            Some(Previous {
                id: snapshot_id,
                decision_id: row.get(11)?,
                checked_at: row.get(4)?,
                content: Content {
                    checks: RemoteChecks::read(row, 10)?,
                    question: row.get(12)?,
                    title: row.get(5)?,
                    state: read_state(row, 6)?,
                    summary: row.get(7)?,
                    remote_updated_at: row.get(8)?,
                },
            })
        } else {
            None
        };
        found.push(Some(Existing {
            id,
            is_pr: row.get(1)?,
            archived: row.get(2)?,
            latest,
        }));
    }
    Ok(found)
}

impl Observation {
    fn record(
        self,
        db: &Connection,
        agent: &str,
        key: WatchKey,
        existing: Option<Existing>,
    ) -> Result<Receipt> {
        let previous = existing.as_ref().and_then(|item| item.latest.as_ref());
        let prior = previous.map(|s| &s.content);
        if let Some(item) = &existing {
            if item.is_pr != key.is_pr {
                return Err(Error::Conflict(
                    "Issue and PR types disagree for this repository and number.",
                ));
            }
            if item.archived {
                return Ok(Receipt {
                    watch_id: item.id,
                    snapshot_id: previous.map(|p| p.id),
                    status: "archived",
                });
            }
            if let Some(old) = previous
                && (self.checked_at < old.checked_at
                    || self
                        .remote_updated_at
                        .as_ref()
                        .zip(old.content.remote_updated_at.as_ref())
                        .is_some_and(|(new, old)| new < old))
            {
                return Ok(Receipt {
                    watch_id: item.id,
                    snapshot_id: Some(old.id),
                    status: "stale",
                });
            }
        }
        let state = self.state.or_else(|| prior.and_then(|p| p.state));
        let content = Content {
            question: self
                .decision
                .or_else(|| prior.map(|p| p.question.clone()))
                .unwrap_or_default(),
            checks: self.checks.merge(prior.map(|p| &p.checks), state)?,
            title: self
                .title
                .or_else(|| prior.map(|p| p.title.clone()))
                .ok_or(Error::Conflict(
                    "Supply the remote title for the first check.",
                ))?,
            state,
            summary: self
                .summary
                .or_else(|| prior.map(|p| p.summary.clone()))
                .unwrap_or_default(),
            remote_updated_at: self
                .remote_updated_at
                .or_else(|| prior.and_then(|p| p.remote_updated_at.clone())),
        };
        let (watch_id, status) = match &existing {
            Some(item) => (item.id, "updated"),
            None => (
                key.insert(
                    db,
                    &WatchFields {
                        title: content.title.clone(),
                        stage: Stage::Watching,
                        relation: Relation::Following,
                        priority: Priority::Normal,
                        reason: String::new(),
                    },
                )?,
                "created",
            ),
        };
        if let Some(old) = previous {
            if old.content == content {
                let changed = self.checked_at != old.checked_at;
                if changed {
                    db.execute(
                        "UPDATE watch_snapshots SET checked_at=?2,checked_by=?3 WHERE id=?1",
                        params![old.id, self.checked_at, agent],
                    )?;
                }
                return Ok(Receipt {
                    watch_id,
                    snapshot_id: Some(old.id),
                    status: if changed { "checked" } else { "unchanged" },
                });
            }
            if self.checked_at == old.checked_at {
                return Err(Error::Conflict(
                    "Different results for the same check time. Recheck before retrying.",
                ));
            }
        }
        // Rechecking the same question preserves its identity and the human acknowledgement.
        let decision_id = if content.question.is_empty() {
            None
        } else if let Some(old) = previous
            && old.content.question == content.question
        {
            old.decision_id
        } else {
            db.execute(
                "INSERT INTO watch_decisions(watch_id,question) VALUES(?1,?2)",
                params![watch_id, content.question],
            )?;
            Some(db.last_insert_rowid())
        };
        let state = content.state.map(|value| match value {
            RemoteState::Open => "open",
            RemoteState::Draft => "draft",
            RemoteState::Merged => "merged",
            RemoteState::Closed => "closed",
            RemoteState::Unknown => "unknown",
        });
        db.execute(
            "INSERT INTO watch_snapshots(watch_id,title,state,summary,remote_updated_at,observed_at,agent,checked_at,checked_by,checks,decision_id)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?6,?7,?8,?9)",
            params![
                watch_id, content.title, state, content.summary, content.remote_updated_at,
                self.checked_at, agent, serde_json::to_string(&content.checks)?, decision_id,
            ],
        )?;
        Ok(Receipt {
            watch_id,
            snapshot_id: Some(db.last_insert_rowid()),
            status,
        })
    }
}
