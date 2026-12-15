use crate::{Error, Result, Store, TaskDraft, column_error};
use rusqlite::{TransactionBehavior, params};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TemplateAction {
    List,
    Save { draft: TaskDraft },
    Delete { id: i64 },
}

#[derive(Serialize)]
pub struct TemplateList {
    pub items: Vec<TaskTemplate>,
}

#[derive(Serialize)]
pub struct TaskTemplate {
    pub id: i64,
    pub draft: TaskDraft,
}

impl Store {
    pub fn templates(&self, action: TemplateAction) -> Result<TemplateList> {
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(if matches!(action, TemplateAction::List) {
            TransactionBehavior::Deferred
        } else {
            TransactionBehavior::Immediate
        })?;
        match action {
            TemplateAction::List => {}
            TemplateAction::Save { draft } => {
                let draft = draft.validated(false)?;
                if draft.criteria.is_empty() && draft.description.trim().is_empty() {
                    return Err(Error::Conflict("Add a description or acceptance criteria."));
                }
                let inserted = tx.execute(
                    "INSERT INTO task_templates(name, description, criteria_json)
                     SELECT ?, ?, ? WHERE (SELECT count(*) FROM task_templates) < 50
                     ON CONFLICT(name) DO NOTHING",
                    params![
                        draft.title,
                        draft.description,
                        serde_json::to_string(&draft.criteria)?
                    ],
                )?;
                if inserted == 0 {
                    return Err(Error::Conflict(
                        "Use a unique template name and keep at most 50 templates.",
                    ));
                }
            }
            TemplateAction::Delete { id } => {
                tx.execute("DELETE FROM task_templates WHERE id=?", [id])?;
            }
        }
        let items = tx
            .prepare(
                "SELECT id, name, description, criteria_json FROM task_templates
             ORDER BY name COLLATE NOCASE",
            )?
            .query_map([], |r| {
                let criteria = r.get::<_, String>(3)?;
                Ok(TaskTemplate {
                    id: r.get(0)?,
                    draft: TaskDraft {
                        title: r.get(1)?,
                        description: r.get(2)?,
                        criteria: serde_json::from_str(&criteria)
                            .map_err(|err| column_error(3, err))?,
                    },
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        tx.commit()?;
        Ok(TemplateList { items })
    }
}
