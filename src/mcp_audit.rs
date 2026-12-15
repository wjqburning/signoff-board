//! Board-local metadata for MCP agent writes. No joins to live records are
//! needed to inspect an archived or permanently deleted task.
use crate::{Error, Page, Result, Store};
use serde::Serialize;

#[cfg(feature = "mcp")]
mod write;
#[cfg(feature = "mcp")]
pub use write::{Operation, Target};

#[derive(Serialize)]
pub struct Record {
    id: i64,
    operation: String,
    created_at: String,
    client: String,
    agent: Option<String>,
    tool: String,
    task_id: Option<i64>,
    resource: String,
    resource_id: Option<i64>,
    outcome: String,
    fields: Vec<String>,
}

impl Store {
    pub fn list_mcp_audit(
        &self,
        task_id: Option<i64>,
        before_id: Option<i64>,
    ) -> Result<Page<Record>> {
        const LIMIT: usize = 20;
        if task_id.is_some_and(|id| id <= 0) || before_id.is_some_and(|id| id <= 0) {
            return Err(Error::Invalid("Use positive task and audit IDs.".into()));
        }
        let db = self.connect()?;
        let filter = if task_id.is_some() {
            "AND task_id=?2"
        } else {
            ""
        };
        let mut query = db.prepare(&format!(
            "SELECT id,operation,created_at,client,agent,tool,task_id,resource,resource_id,outcome,fields
             FROM mcp_audit WHERE id<=?1 {filter} ORDER BY id DESC LIMIT {}", LIMIT+1))?;
        let upper = before_id.map_or(i64::MAX, |id| id - 1);
        let mut rows = match task_id {
            Some(id) => query.query([upper, id])?,
            None => query.query([upper])?,
        };
        let mut entries = Vec::new();
        while let Some(row) = rows.next()? {
            entries.push(Record {
                id: row.get(0)?,
                operation: row.get(1)?,
                created_at: row.get(2)?,
                client: row.get(3)?,
                agent: row.get(4)?,
                tool: row.get(5)?,
                task_id: row.get(6)?,
                resource: row.get(7)?,
                resource_id: row.get(8)?,
                outcome: row.get(9)?,
                fields: row
                    .get::<_, String>(10)?
                    .split_terminator(',')
                    .map(str::to_owned)
                    .collect(),
            });
        }
        Ok(Page::from_rows(entries, LIMIT, |record| record.id))
    }
}
