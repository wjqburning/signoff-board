//! Portable task content. Import creates new Planning cards, never lifecycle events from a file.
use crate::{
    Error, InitialStatus, Priority, Result, Status, Store, TaskDraft, TaskPlacement, tags,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

mod formats;
#[cfg(test)]
mod tests;

const MISSING_PROJECT: &str =
    "Project not found or archived. Choose a destination project or import without a project.";
const MAX_ROWS: usize = 1000;
const MAX_BYTES: usize = 5 * 1024 * 1024;
const TOO_LARGE: &str = "Use a smaller selection or split the file (1,000 tasks and 5 MB maximum).";

#[derive(Clone, Copy, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Json,
    Csv,
    Markdown,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Export {
        format: Format,
        project_id: Option<i64>,
        include_archived: bool,
        after_id: Option<i64>,
    },
    Preview {
        file: ImportFile,
    },
    Import {
        file: ImportFile,
        token: String,
    },
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ImportFile {
    format: Format,
    text: String,
    destination: Destination,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
enum Destination {
    Match,
    Unassigned,
    Project(i64),
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reply {
    Exported {
        name: String,
        count: usize,
        next_after_id: Option<i64>,
    },
    Preview {
        rows: Vec<PreviewRow>,
        token: String,
    },
    Imported {
        count: usize,
        skipped: usize,
    },
}

#[derive(Serialize)]
pub struct PreviewRow {
    title: String,
    project: Option<String>,
    duplicate: bool,
    priority: Priority,
    due_date: Option<String>,
    planned_date: Option<String>,
}

#[derive(Default, Deserialize, Serialize, Debug, PartialEq)]
#[serde(default, deny_unknown_fields)]
struct PortableTask {
    title: String,
    description: String,
    criteria: Vec<String>,
    tags: Vec<String>,
    priority: Priority,
    planned_date: Option<String>,
    due_date: Option<String>,
    project: Option<String>,
    status: Option<Status>,
    archived: bool,
    in_inbox: bool,
}

#[derive(Serialize)]
struct Candidate {
    draft: TaskDraft,
    project_id: Option<i64>,
    placement: TaskPlacement,
}

// Resolve names only against active projects. Never create project configuration from a file.
fn prepare(
    db: &Connection,
    file: &ImportFile,
) -> Result<(Vec<Candidate>, Vec<PreviewRow>, String)> {
    let tasks = formats::parse(file.format, &file.text)?;
    let mut projects = HashMap::new();
    let mut selected = None;
    match file.destination {
        Destination::Match => {
            let names: HashSet<_> = tasks
                .iter()
                .filter_map(|t| t.project.as_deref().map(str::trim))
                .collect();
            let mut stmt = db.prepare(
                "SELECT id, name FROM projects WHERE archived=0
                 AND name COLLATE NOCASE IN (SELECT value FROM json_each(?1))",
            )?;
            let mut rows = stmt.query([serde_json::to_string(&names)?])?;
            while let Some(row) = rows.next()? {
                let name: String = row.get(1)?;
                projects.insert(name.to_ascii_lowercase(), (row.get::<_, i64>(0)?, name));
            }
        }
        Destination::Project(id) => {
            use rusqlite::OptionalExtension;
            selected = db
                .query_row(
                    "SELECT name FROM projects WHERE id=?1 AND archived=0",
                    [id],
                    |row| Ok((id, row.get::<_, String>(0)?)),
                )
                .optional()?;
            if selected.is_none() {
                return Err(Error::Conflict(MISSING_PROJECT));
            }
        }
        Destination::Unassigned => (),
    }
    let mut candidates = Vec::with_capacity(tasks.len());
    let mut preview = Vec::with_capacity(tasks.len());
    let mut keys = HashSet::new();
    for (index, task) in tasks.into_iter().enumerate() {
        let context = |error| Error::Invalid(format!("Task {}: {error}", index + 1));
        let project = match file.destination {
            Destination::Match => task
                .project
                .as_deref()
                .map(|name| {
                    projects
                        .get(&name.trim().to_ascii_lowercase())
                        .ok_or(Error::Conflict(MISSING_PROJECT))
                })
                .transpose()
                .map_err(context)?,
            Destination::Project(_) => selected.as_ref(),
            Destination::Unassigned => None,
        };
        let project_id = project.map(|p| p.0);
        let draft = TaskDraft {
            title: task.title,
            description: task.description,
            criteria: task.criteria,
        }
        .validated(false)
        .map_err(context)?;
        for date in task.planned_date.iter().chain(&task.due_date) {
            crate::validate_calendar_date(db, date).map_err(context)?;
        }
        let placement = TaskPlacement {
            status: InitialStatus::Planned,
            tags: tags::normalize(task.tags).map_err(context)?,
            priority: task.priority,
            planned_date: task.planned_date,
            due_date: task.due_date,
            parent_task_id: None,
        };
        preview.push(PreviewRow {
            duplicate: !keys.insert((project_id, draft.title.to_ascii_lowercase())),
            title: draft.title.clone(),
            project: project.map(|p| p.1.clone()),
            priority: placement.priority,
            planned_date: placement.planned_date.clone(),
            due_date: placement.due_date.clone(),
        });
        candidates.push(Candidate {
            draft,
            project_id,
            placement,
        });
    }

    // Check the entire batch in one statement, including archived cards.
    let pairs: Vec<_> = candidates
        .iter()
        .map(|c| (c.project_id, &c.draft.title))
        .collect();
    let mut stmt = db.prepare(
        "WITH incoming AS MATERIALIZED (
             SELECT key AS idx, json_extract(value,'$[0]') AS project_id,
                    json_extract(value,'$[1]') AS title FROM json_each(?1)
         )
         SELECT DISTINCT i.idx FROM tasks t JOIN incoming i
         ON i.project_id IS t.project_id AND i.title=t.title COLLATE NOCASE",
    )?;
    for index in stmt.query_map([serde_json::to_string(&pairs)?], |r| r.get::<_, u32>(0))? {
        preview[index? as usize].duplicate = true;
    }
    // Recompute under the write lock. Changed destinations or duplicates invalidate confirmation.
    let fingerprint = Sha256::digest(serde_json::to_vec(&(&candidates, &preview))?);
    Ok((candidates, preview, STANDARD.encode(fingerprint)))
}

struct ExportBatch {
    bytes: Vec<u8>,
    count: usize,
    next_after_id: Option<i64>,
}

fn export(
    db: &Connection,
    format: Format,
    project_id: Option<i64>,
    include_archived: bool,
    after_id: Option<i64>,
) -> Result<ExportBatch> {
    let mut stmt = db.prepare(
        "SELECT t.title,t.description,t.criteria_json,
                (SELECT json_group_array(name ORDER BY name) FROM task_tags WHERE task_id=t.id),
                t.priority,t.planned_date,t.due_date,p.name,t.status,t.archived_at IS NOT NULL,
                t.id IN (SELECT task_id FROM task_inbox), t.id
         FROM tasks t LEFT JOIN projects p ON p.id=t.project_id
         WHERE (?1 IS NULL OR t.project_id=?1) AND (?2 OR t.archived_at IS NULL)
           AND t.id > coalesce(?4, 0)
         ORDER BY t.id LIMIT ?3",
    )?;
    let mut rows = stmt.query((
        project_id,
        include_archived,
        (MAX_ROWS + 1) as i64,
        after_id,
    ))?;
    let mut tasks = Vec::new();
    let mut size = 0;
    let mut ids = Vec::new();
    let mut more = false;
    while let Some(row) = rows.next()? {
        let task = PortableTask {
            title: row.get(0)?,
            description: row.get(1)?,
            criteria: serde_json::from_str(&row.get::<_, String>(2)?)?,
            tags: tags::read(row, 3)?,
            priority: Priority::read(row, 4)?,
            planned_date: row.get(5)?,
            due_date: row.get(6)?,
            project: row.get(7)?,
            status: Some(row.get::<_, String>(8)?.parse()?),
            archived: row.get(9)?,
            in_inbox: row.get(10)?,
        };
        size += task.title.len()
            + task.description.len()
            + task.criteria.iter().map(String::len).sum::<usize>();
        if tasks.len() == MAX_ROWS || size > MAX_BYTES {
            more = true;
            break;
        }
        ids.push(row.get::<_, i64>(11)?);
        tasks.push(task);
    }
    if tasks.is_empty() {
        return Err(Error::Conflict("No tasks to export in this selection."));
    }
    // Escaping and metadata can make the encoded document larger than the input.
    // Keep every output file importable and resume after the last exported ID.
    let mut count = tasks.len();
    loop {
        let bytes = formats::encode(format, &tasks[..count])?;
        if bytes.len() <= MAX_BYTES {
            return Ok(ExportBatch {
                bytes,
                count,
                next_after_id: more.then(|| ids[count - 1]),
            });
        }
        if count == 1 {
            return Err(Error::Conflict(TOO_LARGE));
        }
        more = true;
        count /= 2;
    }
}

impl Store {
    fn transfer_tasks(&self, action: Action) -> Result<Reply> {
        let mut db = self.connect()?;
        match action {
            Action::Export {
                format,
                project_id,
                include_archived,
                after_id,
            } => {
                let ExportBatch {
                    bytes,
                    count,
                    next_after_id,
                } = export(&db, format, project_id, include_archived, after_id)?;
                let directory =
                    dirs::download_dir().ok_or(Error::Conflict("Downloads folder unavailable."))?;
                let name = match format {
                    Format::Json => "signoff-tasks.json",
                    Format::Csv => "signoff-tasks.csv",
                    Format::Markdown => "signoff-tasks.md",
                };
                let saved = crate::attachments::save_copy(&directory, name, &bytes)?;
                Ok(Reply::Exported {
                    name: saved.name,
                    count,
                    next_after_id,
                })
            }
            Action::Preview { file } => {
                let tx = db.transaction()?;
                let (_, rows, token) = prepare(&tx, &file)?;
                Ok(Reply::Preview { rows, token })
            }
            Action::Import { file, token } => {
                let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
                let (candidates, rows, fingerprint) = prepare(&tx, &file)?;
                if fingerprint != token {
                    return Err(Error::Conflict(
                        "The import preview changed. Preview the file again.",
                    ));
                }
                let total = rows.len();
                let mut count = 0;
                for (candidate, row) in candidates.into_iter().zip(rows) {
                    if row.duplicate {
                        continue;
                    }
                    Self::insert_task_in(
                        &tx,
                        candidate.draft,
                        candidate.project_id,
                        Default::default(),
                        None,
                        None,
                        candidate.placement,
                    )?;
                    count += 1;
                }
                tx.commit()?;
                Ok(Reply::Imported {
                    count,
                    skipped: total - count,
                })
            }
        }
    }

    pub async fn task_transfer(&self, action: Action) -> Result<Reply> {
        let store = self.clone();
        tokio::task::spawn_blocking(move || store.transfer_tasks(action))
            .await
            .map_err(|err| Error::Invalid(err.to_string()))?
    }
}
