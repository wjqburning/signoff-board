//! Stored templates are text, never commands or grants of authority.
mod render;
use crate::{Editor, Error, NOW, Result, Store, ensure_project_exists, required, tags};
pub use render::{RenderRequest, Rendered};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

const LIMIT: u32 = 24;
const STALE: Error = Error::Conflict("Prompt changed. Refresh and try again.");

#[derive(Default, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields, default)]
pub struct PromptQuery {
    /// Omit for all scopes. Zero selects global prompts. A project also includes globals.
    project_id: Option<i64>,
    query: String,
    category: String,
    tag: String,
    favorites_only: bool,
    archived: bool,
    page: Option<u32>,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ReadPrompt {
    prompt_id: i64,
    /// Omit for the current version.
    version: Option<u32>,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct HistoryQuery {
    prompt_id: i64,
    page: Option<u32>,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Draft {
    /// Null for global. Supply explicitly even when editing.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    project_id: Option<i64>,
    name: String,
    category: String,
    tags: Vec<String>,
    body: String,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PromptAction {
    Create {
        draft: Draft,
    },
    Edit {
        prompt_id: i64,
        revision: String,
        draft: Draft,
    },
    Restore {
        prompt_id: i64,
        revision: String,
        version: u32,
    },
    Favorite {
        prompt_id: i64,
        revision: String,
        favorite: bool,
    },
    Archive {
        prompt_id: i64,
        revision: String,
        archived: bool,
    },
}

#[derive(Serialize)]
pub struct Summary {
    id: i64,
    project_id: Option<i64>,
    name: String,
    category: String,
    tags: Vec<String>,
    favorite: bool,
    archived: bool,
    version: u32,
    revision: String,
    author: String,
    updated_at: String,
}

#[derive(Serialize)]
pub struct Prompt {
    #[serde(flatten)]
    summary: Summary,
    body: String,
    variables: Vec<String>,
}

#[derive(Serialize)]
pub struct PromptPage {
    items: Vec<Summary>,
    has_more: bool,
}

fn summary(row: &Row<'_>) -> rusqlite::Result<Summary> {
    let index = row.as_ref().column_index("tags_json")?;
    Ok(Summary {
        id: row.get("id")?,
        project_id: row.get("project_id")?,
        name: row.get("name")?,
        category: row.get("category")?,
        tags: tags::read(row, index)?,
        favorite: row.get("favorite")?,
        archived: row.get("archived")?,
        version: row.get("version")?,
        revision: row.get("revision")?,
        author: row.get("author")?,
        updated_at: row.get("updated_at")?,
    })
}

fn page(mut items: Vec<Summary>) -> PromptPage {
    let has_more = items.len() > LIMIT as usize;
    items.truncate(LIMIT as usize);
    PromptPage { items, has_more }
}

fn offset(number: Option<u32>) -> Result<i64> {
    let page = number.unwrap_or(1);
    if page == 0 {
        return Err(Error::Invalid("Page numbers start at 1.".into()));
    }
    Ok(i64::from(page - 1) * i64::from(LIMIT))
}

const VERSION_FIELDS: &str = "p.id,p.project_id,p.favorite,p.archived,p.revision,
    v.name,v.category,v.tags_json,v.author,v.updated_at,v.version";

fn read(db: &Connection, id: i64, version: Option<u32>) -> Result<Prompt> {
    let (summary, body): (Summary, String) = db
        .query_row(
            &format!(
                "SELECT {VERSION_FIELDS},v.body FROM prompts p JOIN prompt_versions v ON v.prompt_id=p.id
                 WHERE p.id=?1 AND v.version=coalesce(?2,p.version)"
            ),
            params![id, version],
            |r| Ok((summary(r)?, r.get("body")?)),
        )
        .optional()?
        .ok_or(Error::Conflict("Prompt or version not found."))?;
    let variables = render::variables(&body)?;
    Ok(Prompt {
        summary,
        body,
        variables,
    })
}

impl Store {
    pub fn list_prompts(&self, q: PromptQuery) -> Result<PromptPage> {
        let db = self.connect()?;
        let search = crate::optional(q.query.trim(), "Search", 200)?;
        let mut stmt = db.prepare(&format!(
            "SELECT id,project_id,name,category,tags_json,favorite,archived,version,revision,author,updated_at
             FROM prompts WHERE archived=?1 AND (?2 IS NULL OR project_id IS NULL OR project_id=?2)
               AND (?3=0 OR favorite=1) AND (?4='' OR category=?4 COLLATE NOCASE)
               AND (?5='' OR EXISTS (SELECT 1 FROM json_each(tags_json) WHERE value=?5 COLLATE NOCASE))
               AND (?6='' OR instr(lower(name),lower(?6)) OR instr(lower(category),lower(?6))
                    OR instr(lower(tags_json),lower(?6)) OR instr(lower(body),lower(?6)))
             ORDER BY favorite DESC,updated_at DESC,id DESC LIMIT {LIMIT}+1 OFFSET ?7"))?;
        let rows = stmt.query_map(
            params![
                q.archived,
                q.project_id,
                q.favorites_only,
                q.category.trim(),
                q.tag.trim(),
                search,
                offset(q.page)?
            ],
            summary,
        )?;
        Ok(page(rows.collect::<rusqlite::Result<_>>()?))
    }

    pub fn get_prompt(&self, q: ReadPrompt) -> Result<Prompt> {
        read(&self.connect()?, q.prompt_id, q.version)
    }

    pub fn prompt_history(&self, q: HistoryQuery) -> Result<PromptPage> {
        let db = self.connect()?;
        let mut stmt = db.prepare(&format!(
            "SELECT {VERSION_FIELDS} FROM prompts p JOIN prompt_versions v ON p.id=v.prompt_id
             WHERE p.id=?1 ORDER BY v.version DESC LIMIT {LIMIT}+1 OFFSET ?2"
        ))?;
        let rows = stmt.query_map(params![q.prompt_id, offset(q.page)?], summary)?;
        Ok(page(rows.collect::<rusqlite::Result<_>>()?))
    }

    pub fn manage_prompt(&self, action: PromptAction, editor: Editor) -> Result<Summary> {
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id = match action {
            PromptAction::Create { draft } => draft.save(&tx, None, editor)?,
            PromptAction::Edit {
                prompt_id,
                revision,
                draft,
            } => draft.save(&tx, Some((prompt_id, revision)), editor)?,
            PromptAction::Restore {
                prompt_id,
                revision,
                version,
            } => {
                let old = read(&tx, prompt_id, Some(version))?;
                Draft {
                    project_id: old.summary.project_id,
                    name: old.summary.name,
                    category: old.summary.category,
                    tags: old.summary.tags,
                    body: old.body,
                }
                .save(&tx, Some((prompt_id, revision)), editor)?
            }
            PromptAction::Favorite {
                prompt_id,
                revision,
                favorite,
            } => {
                if tx.execute(
                    "UPDATE prompts SET favorite=?3,revision=lower(hex(randomblob(16)))
                   WHERE id=?1 AND revision=?2 AND archived=0 AND favorite<>?3",
                    params![prompt_id, revision, favorite],
                )? != 1
                {
                    return Err(STALE);
                }
                prompt_id
            }
            PromptAction::Archive {
                prompt_id,
                revision,
                archived,
            } => {
                if tx.execute(
                    "UPDATE prompts SET archived=?3,revision=lower(hex(randomblob(16)))
                   WHERE id=?1 AND revision=?2 AND archived<>?3",
                    params![prompt_id, revision, archived],
                )? != 1
                {
                    return Err(STALE);
                }
                prompt_id
            }
        };
        let result = tx.query_row("SELECT * FROM prompts WHERE id=?1", [id], summary)?;
        tx.commit()?;
        Ok(result)
    }
}

impl Draft {
    fn save(self, db: &Connection, current: Option<(i64, String)>, editor: Editor) -> Result<i64> {
        let name = required(self.name.trim(), "Prompt name", 120)?;
        let category = required(self.category.trim(), "Prompt category", 48)?;
        let body = required(&self.body, "Prompt body", 16000)?;
        render::variables(&body)?;
        let tags = serde_json::to_string(&tags::normalize(self.tags)?)?;
        if let Some(id) = self.project_id {
            ensure_project_exists(db, id)?;
        }
        let author = editor.name();
        let id = current.as_ref().map(|(id, _)| *id);
        if db.prepare(
            "SELECT 1 FROM prompts WHERE project_id IS ?1 AND name=?2 COLLATE NOCASE AND id IS NOT ?3",
        )?.exists(params![self.project_id, name, id])? {
            return Err(Error::Conflict("Prompt name already exists in this scope. Check archived prompts too."));
        }
        if let Some((id, revision)) = current {
            let changed = db.execute(
                &format!(
                    "UPDATE prompts SET name=?3,category=?4,tags_json=?5,body=?6,project_id=?7,
               author=?8,updated_at={NOW},version=version+1,revision=lower(hex(randomblob(16)))
               WHERE id=?1 AND revision=?2 AND archived=0 AND
               (name<>?3 OR category<>?4 OR tags_json<>?5 OR body<>?6 OR project_id IS NOT ?7)"
                ),
                params![
                    id,
                    revision,
                    name,
                    category,
                    tags,
                    body,
                    self.project_id,
                    author
                ],
            )?;
            if changed == 0
                && !db
                    .prepare("SELECT 1 FROM prompts WHERE id=?1 AND revision=?2 AND archived=0")?
                    .exists(params![id, revision])?
            {
                return Err(STALE);
            }
            Ok(id)
        } else {
            db.execute(
                "INSERT INTO prompts(name,category,tags_json,body,project_id,author) VALUES(?1,?2,?3,?4,?5,?6)",
                params![name, category, tags, body, self.project_id, author],
            )?;
            Ok(db.last_insert_rowid())
        }
    }
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub action: PromptAction,
}

#[cfg(any(feature = "desktop", feature = "mcp"))]
#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct OpenDraft {
    request: RenderRequest,
    preview: String,
}

#[cfg(any(feature = "desktop", feature = "mcp"))]
impl Store {
    pub fn open_prompt_draft(
        &self,
        input: OpenDraft,
    ) -> Result<crate::agents::codex::CodexDraftOpened> {
        let (rendered, repository) = self.render_with_repository(input.request)?;
        if rendered.text.as_ref() != Some(&input.preview) {
            return Err(STALE);
        }
        let url = crate::agents::codex::new_draft_url(repository.as_deref(), &input.preview, None)?;
        crate::agents::codex::open_draft_url(&url)
    }
}

#[cfg(any(feature = "desktop", feature = "mcp", test))]
pub(crate) fn validate_snapshot(db: &Connection) -> Result<()> {
    let mut stmt = db.prepare(
        "SELECT v.tags_json,v.body,v.name,v.category,v.version,
                row_number() OVER (PARTITION BY v.prompt_id ORDER BY v.version),p.version
         FROM incoming.prompt_versions v JOIN incoming.prompts p ON p.id=v.prompt_id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let tags = tags::read(row, 0)?;
        let body = required(&row.get::<_, String>(1)?, "Prompt body", 16000)?;
        required(&row.get::<_, String>(2)?, "Prompt name", 120)?;
        required(&row.get::<_, String>(3)?, "Prompt category", 48)?;
        render::variables(&body)?;
        let version: u32 = row.get(4)?;
        if tags::normalize(tags.clone())? != tags
            || version != row.get::<_, u32>(5)?
            || version > row.get::<_, u32>(6)?
        {
            return Err(Error::Conflict("The backup failed its integrity check."));
        }
    }
    Ok(())
}
