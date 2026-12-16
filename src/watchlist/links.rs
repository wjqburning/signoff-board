use crate::{
    Editor, Error, InitialStatus, Page, Priority, Result, Store, TaskContext, TaskDraft,
    TaskPlacement, read_enum, source::SourceLink,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum LinkOwner {
    Watch(i64),
    Task(i64),
    Defect(i64),
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct LinkQuery {
    pub owner: LinkOwner,
    pub before_id: Option<i64>,
}

#[derive(Serialize)]
pub struct WatchLinks {
    watch: Option<WatchInfo>,
    #[serde(flatten)]
    page: Page<Link>,
}

#[derive(Serialize)]
struct Link {
    id: i64,
    watch_id: i64,
    watch_title: String,
    url: String,
    archived: bool,
    task_id: Option<i64>,
    defect_id: Option<i64>,
    title: String,
    converted: bool,
}

#[derive(Serialize)]
struct WatchInfo {
    id: i64,
    title: String,
    revision: String,
    priority: Priority,
    archived: bool,
    url: String,
    converted_task_id: Option<i64>,
}

fn watch_info(db: &Connection, id: i64) -> Result<WatchInfo> {
    db.query_row(
        "SELECT title,revision,priority,archived,repository,number,is_pr,
                (SELECT task_id FROM watch_links WHERE watch_id=?1 AND converted=1),provider
         FROM watch_items WHERE id=?1",
        [id],
        |r| {
            Ok(WatchInfo {
                id,
                title: r.get(0)?,
                revision: r.get(1)?,
                priority: Priority::read(r, 2)?,
                archived: r.get(3)?,
                url: read_enum::<super::Provider>(r, 8)?.url(
                    &r.get::<_, String>(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ),
                converted_task_id: r.get(7)?,
            })
        },
    )
    .optional()?
    .ok_or(Error::Conflict("Watch item not found."))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct LinkChange {
    watch_id: i64,
    /// Current watch.revision from list_watch_links.
    revision: String,
    action: LinkAction,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum LinkAction {
    LinkTask {
        task_id: i64,
    },
    LinkDefect {
        defect_id: i64,
    },
    Unlink {
        link_id: i64,
    },
    Convert {
        title: Option<String>,
        project_id: Option<i64>,
    },
}

#[derive(Serialize)]
pub struct LinkResult {
    changed: bool,
    task_id: Option<i64>,
    defect_id: Option<i64>,
}

impl Store {
    pub fn list_watch_links(&self, query: LinkQuery) -> Result<WatchLinks> {
        const LIMIT: usize = 20;
        let (column, id) = match query.owner {
            LinkOwner::Watch(id) => ("watch_id", id),
            LinkOwner::Task(id) => ("task_id", id),
            LinkOwner::Defect(id) => ("defect_id", id),
        };
        if id <= 0 || query.before_id.is_some_and(|id| id <= 0) {
            return Err(Error::Invalid("Invalid watch link or cursor.".into()));
        }
        let mut db = self.connect()?;
        let tx = db.transaction()?;
        let watch = match query.owner {
            LinkOwner::Watch(id) => Some(watch_info(&tx, id)?),
            _ => None,
        };
        let mut stmt = tx.prepare(&format!(
            "SELECT l.id,l.watch_id,w.title,w.repository,w.number,w.is_pr,w.archived,
                    l.task_id,l.defect_id,coalesce(t.title,d.title),l.converted,w.provider
             FROM watch_links l JOIN watch_items w ON w.id=l.watch_id
             LEFT JOIN tasks t ON t.id=l.task_id LEFT JOIN defects d ON d.id=l.defect_id
             WHERE l.{column}=?1 AND l.id<?2 ORDER BY l.id DESC LIMIT ?3"
        ))?;
        let rows = stmt.query_map(
            params![id, query.before_id.unwrap_or(i64::MAX), LIMIT + 1],
            |r| {
                Ok(Link {
                    id: r.get(0)?,
                    watch_id: r.get(1)?,
                    watch_title: r.get(2)?,
                    url: read_enum::<super::Provider>(r, 11)?.url(
                        &r.get::<_, String>(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ),
                    archived: r.get(6)?,
                    task_id: r.get(7)?,
                    defect_id: r.get(8)?,
                    title: r.get(9)?,
                    converted: r.get(10)?,
                })
            },
        )?;
        Ok(WatchLinks {
            watch,
            page: Page::from_rows(rows.collect::<rusqlite::Result<_>>()?, LIMIT, |link| {
                link.id
            }),
        })
    }

    pub fn update_watch_links(&self, change: LinkChange, editor: Editor) -> Result<LinkResult> {
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let watch = watch_info(&tx, change.watch_id)?;
        if watch.archived {
            return Err(Error::Conflict(
                "Restore the watch item before changing links.",
            ));
        }
        let current = || {
            if watch.revision == change.revision {
                Ok(())
            } else {
                Err(Error::Conflict(
                    "Watch item changed. Refresh and try again.",
                ))
            }
        };
        let converted = matches!(change.action, LinkAction::Convert { .. });
        let unlink = matches!(change.action, LinkAction::Unlink { .. });
        let (task_id, defect_id) = match change.action {
            LinkAction::Convert { title, project_id } => {
                // A second click or a retry after a lost reply must reuse the original task.
                if let Some(id) = watch.converted_task_id {
                    return Ok(LinkResult {
                        changed: false,
                        task_id: Some(id),
                        defect_id: None,
                    });
                }
                current()?;
                let source = SourceLink::parse(&watch.url)?.source();
                let request =
                    matches!(editor, Editor::Agent).then(|| uuid::Uuid::new_v4().to_string());
                let id = Self::insert_task_in(
                    &tx,
                    TaskDraft {
                        title: title.unwrap_or(watch.title),
                        description: String::new(),
                        criteria: Vec::new(),
                    },
                    project_id,
                    TaskContext::default(),
                    Some(source),
                    request.as_deref().map(|key| (key, editor)),
                    TaskPlacement {
                        status: InitialStatus::Planned,
                        priority: watch.priority,
                        ..TaskPlacement::default()
                    },
                )?;
                (Some(id), None)
            }
            LinkAction::LinkTask { task_id } => (Some(task_id), None),
            LinkAction::LinkDefect { defect_id } => (None, Some(defect_id)),
            LinkAction::Unlink { link_id } => {
                let target = tx
                    .query_row(
                        "SELECT task_id,defect_id FROM watch_links WHERE watch_id=?1 AND id=?2",
                        params![watch.id, link_id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;
                let Some(ids) = target else {
                    return Ok(LinkResult {
                        changed: false,
                        task_id: None,
                        defect_id: None,
                    });
                };
                current()?;
                tx.execute("DELETE FROM watch_links WHERE id=?1", [link_id])?;
                ids
            }
        };
        if !unlink && !converted {
            let exists = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM watch_links WHERE watch_id=?1 AND (task_id=?2 OR defect_id=?3))",
                params![watch.id, task_id, defect_id], |r| r.get::<_, bool>(0)
            )?;
            if exists {
                return Ok(LinkResult {
                    changed: false,
                    task_id,
                    defect_id,
                });
            }
            current()?;
            if let Some(id) = task_id
                && !tx
                    .prepare("SELECT 1 FROM tasks WHERE id=?1")?
                    .exists([id])?
            {
                return Err(Error::NotFound(id));
            }
            if let Some(id) = defect_id
                && !tx
                    .prepare("SELECT 1 FROM defects WHERE id=?1")?
                    .exists([id])?
            {
                return Err(Error::DefectNotFound(id));
            }
        }
        if !unlink {
            tx.execute(
                "INSERT INTO watch_links(watch_id,task_id,defect_id,converted) VALUES(?1,?2,?3,?4)",
                params![watch.id, task_id, defect_id, converted],
            )?;
        }
        tx.execute(
            "UPDATE watch_items SET revision=lower(hex(randomblob(16))) WHERE id=?1",
            [watch.id],
        )?;
        tx.commit()?;
        Ok(LinkResult {
            changed: true,
            task_id,
            defect_id,
        })
    }
}
