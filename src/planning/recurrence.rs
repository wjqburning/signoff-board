use crate::{
    InitialStatus, Result, Store, TaskContext, TaskDraft, TaskPlacement, task_by_id,
    validate_calendar_date,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Cadence {
    Daily,
    Weekly,
    Monthly,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct Recurrence {
    pub cadence: Cadence,
    pub next_on: String,
}

pub(crate) fn for_task(db: &Connection, id: i64) -> Result<Option<Recurrence>> {
    let row = db
        .query_row(
            "SELECT cadence,next_on FROM recurrences WHERE task_id=?",
            [id],
            |r| Ok((r.get::<_, String>(0)?, r.get(1)?)),
        )
        .optional()?;
    row.map(|(value, next_on)| {
        Ok(Recurrence {
            cadence: serde_json::from_value(value.into())?,
            next_on,
        })
    })
    .transpose()
}

impl Store {
    // The schedule and generated rows commit together. Concurrent UI instances serialize here.
    pub fn generate_due(&self, today: &str) -> Result<usize> {
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        validate_calendar_date(&tx, today)?;
        let mut count = 0;
        while count < 50 {
            let due = tx
                .query_row(
                    "SELECT task_id, next_on FROM recurrences WHERE next_on<=?
                 ORDER BY next_on, task_id LIMIT 1",
                    [today],
                    |r| Ok((r.get(0)?, r.get::<_, String>(1)?)),
                )
                .optional()?;
            let Some((id, date)) = due else { break };
            let task = task_by_id(&tx, id)?;
            Self::insert_task_in(
                &tx,
                TaskDraft {
                    title: task.title,
                    description: task.description,
                    criteria: task.criteria,
                },
                task.project.map(|p| p.id),
                TaskContext::default(),
                None,
                None,
                TaskPlacement {
                    tags: task.tags,
                    priority: task.priority,
                    status: InitialStatus::Planned,
                    planned_date: Some(date),
                    ..Default::default()
                },
            )?;
            tx.execute(
                "UPDATE recurrences SET next_on=CASE cadence
                WHEN 'daily' THEN date(next_on,'+1 day')
                WHEN 'weekly' THEN date(next_on,'+7 days')
                ELSE min(date(next_on,'start of month','+1 month',printf('+%d days',anchor_day-1)),
                         date(next_on,'start of month','+2 months','-1 day')) END WHERE task_id=?",
                [id],
            )?;
            tx.execute(
                "UPDATE tasks SET edit_revision=edit_revision+1 WHERE id=?",
                [id],
            )?;
            count += 1;
        }
        tx.commit()?;
        Ok(count)
    }
}
