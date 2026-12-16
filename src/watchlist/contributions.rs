//! Only the latest upstream result counts. Local follow-up and archiving are independent.
use super::{PER_PAGE, snapshots::LATEST};
use crate::{Error, Result};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

const COMPLETED: &str = "w.relation='author' AND (
    (w.is_pr=0 AND s.state='closed') OR (w.is_pr=1 AND s.state='merged'))";
const READY: &str = "w.archived=0 AND w.relation<>'author' AND s.state IN ('closed','merged')
    AND (s.decision_id IS NULL OR d.acknowledged_at IS NOT NULL)";

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum WatchFocus {
    Completed,
    ArchiveReady,
}

impl WatchFocus {
    pub(super) fn condition(&self) -> &'static str {
        match self {
            Self::Completed => COMPLETED,
            Self::ArchiveReady => READY,
        }
    }
}

#[derive(Serialize)]
pub struct Contributions {
    author: u32,
    participant: u32,
    following: u32,
    dependency: u32,
    completed: u32,
    closed_issues: u32,
    merged_prs: u32,
    merged_mrs: u32,
    archive_ready: u32,
}

pub(super) fn totals(db: &Connection, repository: Option<&str>) -> Result<Contributions> {
    Ok(db.query_row(
        &format!(
            "WITH records AS (
            SELECT w.relation,w.is_pr,w.provider,({COMPLETED}) AS completed,({READY}) AS ready
            FROM watch_items w {LATEST} WHERE ?1 IS NULL OR w.repository=?1
        )
        SELECT count(*) FILTER (WHERE relation='author'),
               count(*) FILTER (WHERE relation='participant'),
               count(*) FILTER (WHERE relation='following'),
               count(*) FILTER (WHERE relation='dependency'),
               count(*) FILTER (WHERE completed),
               count(*) FILTER (WHERE completed AND is_pr=0),
               count(*) FILTER (WHERE completed AND is_pr=1 AND provider='github'),
               count(*) FILTER (WHERE completed AND is_pr=1 AND provider='codeup'),
               count(*) FILTER (WHERE ready)
          FROM records"
        ),
        [repository],
        |r| {
            Ok(Contributions {
                author: r.get(0)?,
                participant: r.get(1)?,
                following: r.get(2)?,
                dependency: r.get(3)?,
                completed: r.get(4)?,
                closed_issues: r.get(5)?,
                merged_prs: r.get(6)?,
                merged_mrs: r.get(7)?,
                archive_ready: r.get(8)?,
            })
        },
    )?)
}

#[derive(Deserialize, Serialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ArchiveEntry {
    id: i64,
    revision: String,
    snapshot_id: i64,
}

pub(super) fn archive_page(db: &mut Connection, items: &[ArchiveEntry]) -> Result<()> {
    if items.is_empty() || items.len() > PER_PAGE as usize {
        return Err(Error::Invalid("Select 1–24 watch items to archive.".into()));
    }
    // A remote update can change eligibility without changing the personal revision.
    let tx = db.transaction()?;
    let changed = tx.execute(
        &format!(
            "UPDATE watch_items SET archived=1,revision=lower(hex(randomblob(16)))
            WHERE id IN (
                SELECT w.id FROM json_each(?1) e
                JOIN watch_items w ON w.id=e.value->>'id'
                {LATEST}
                WHERE w.revision=e.value->>'revision' AND s.id=e.value->>'snapshot_id' AND {READY}
            )"
        ),
        [serde_json::to_string(items)?],
    )?;
    if changed != items.len() {
        return Err(Error::Conflict(
            "The selection changed. Nothing was archived. Refresh and try again.",
        ));
    }
    tx.commit()?;
    Ok(())
}
