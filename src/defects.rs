pub(crate) mod matching;

use super::{
    Attachment, AttachmentChanges, DefectPatch, Editor, Error, NOW, PAGE_SIZE, PROJECT_PAGE_SIZE,
    Page, ProjectFilters, Result, Store, Task, TaskContext, TaskDraft, TaskPlacement, attachments,
    ensure_project_exists, identifier, optional, required, task_by_id,
};
use matching::DuplicateCandidate;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[repr(i64)]
pub enum Severity {
    Minor = 1,
    Normal = 2,
    Major = 3,
    Critical = 4,
}

impl Severity {
    fn read(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<Option<Self>> {
        Ok(match row.get::<_, Option<i64>>(index)? {
            None => None,
            Some(1) => Some(Self::Minor),
            Some(2) => Some(Self::Normal),
            Some(3) => Some(Self::Major),
            Some(4) => Some(Self::Critical),
            Some(value) => return Err(rusqlite::Error::IntegralValueOutOfRange(index, value)),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum DefectStatus {
    NeedsReview,
    Converted,
    AwaitingVerification,
    Closed,
    Ignored,
    FalsePositive,
    Duplicate,
    Deferred,
}

impl DefectStatus {
    fn key(self) -> &'static str {
        match self {
            Self::NeedsReview => "needs_review",
            Self::Converted => "converted",
            Self::AwaitingVerification => "awaiting_verification",
            Self::Closed => "closed",
            Self::Ignored => "ignored",
            Self::FalsePositive => "false_positive",
            Self::Duplicate => "duplicate",
            Self::Deferred => "deferred",
        }
    }

    pub(super) fn read(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<Self> {
        let status: String = row.get(index)?;
        let value = serde::de::value::StrDeserializer::<serde::de::value::Error>::new(&status);
        Self::deserialize(value).map_err(|error| super::column_error(index, error))
    }
}

#[derive(Default, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct DefectQuery {
    /// Only reports merged into this original defect.
    pub duplicate_of: Option<i64>,
    pub status: Option<DefectStatus>,
    pub severity: Option<Severity>,
    pub before_id: Option<i64>,
    pub query: Option<String>,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DefectAction {
    Ignore,
    FalsePositive,
    Defer,
    Duplicate {
        original_id: i64,
        original_revision: i64,
    },
    Restore,
    Verify,
    Return {
        reason: String,
    },
    Reopen {
        reason: String,
    },
    SetSeverity {
        severity: Severity,
    },
}

#[derive(Deserialize, Serialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct DefectDraft {
    pub title: String,
    // Omitting this field preserves the request hash of existing Agent reports.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
    pub description: String,
    pub project_id: Option<i64>,
}

impl DefectDraft {
    fn validated(self) -> Result<Self> {
        let title = required(self.title.trim(), "Title", 160)?;
        let description = optional(&self.description, "Description", 16_000)?;
        Ok(Self {
            title,
            description,
            ..self
        })
    }
}

#[derive(Serialize)]
pub struct DefectSummary {
    pub status: DefectStatus,
    pub severity: Option<Severity>,
    pub duplicate_of: Option<i64>,
    pub id: i64,
    pub title: String,
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub reporting_agent: Option<String>,
    pub created_at: String,
}

#[derive(Serialize)]
pub struct Defect {
    pub possible_duplicates: Vec<DuplicateCandidate>,
    pub merged_count: i64,
    pub attachments: Vec<Attachment>,
    #[serde(flatten)]
    pub summary: DefectSummary,
    pub description: String,
    pub edit_revision: i64,
}

impl Defect {
    fn check_revision(&self, expected_revision: i64) -> Result<()> {
        if self.edit_revision != expected_revision {
            return Err(Error::Conflict(
                "The defect changed. Reopen it before continuing.",
            ));
        }
        Ok(())
    }
}

impl Store {
    pub fn list_defects(&self, filters: DefectQuery) -> Result<Page<DefectSummary>> {
        let (query, defect_id) = super::title_search(filters.query.as_deref(), "Defect search")?;
        let connection = self.connect()?;
        // A plain equality lets SQLite use the partial defects_by_original index.
        let original_filter = if filters.duplicate_of.is_some() {
            "duplicate_of = :original"
        } else {
            ":original IS NULL"
        };
        let mut statement = connection.prepare(&format!(
            "SELECT {SUMMARY_COLUMNS} FROM defect_overview
             WHERE id < coalesce(:before, 9223372036854775807)
               AND {original_filter}
               AND (:status IS NULL OR status = :status)
               AND (:severity IS NULL OR severity = :severity)
               AND (:query IS NULL OR instr(lower(title), lower(:query)) > 0 OR id = :number)
             ORDER BY id DESC LIMIT :limit"
        ))?;
        let items = statement
            .query_map(
                rusqlite::named_params! {
                    ":before": filters.before_id,
                    ":original": filters.duplicate_of,
                    ":status": filters.status.map(DefectStatus::key),
                    ":severity": filters.severity.map(|value| value as i64),
                    ":query": query,
                    ":number": defect_id,
                    ":limit": (PAGE_SIZE + 1) as i64,
                },
                read_summary,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Page::from_rows(items, PAGE_SIZE, |defect| defect.id))
    }

    pub fn get_defect(&self, id: i64) -> Result<Defect> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        defect_by_id(&tx, id)
    }

    pub fn create_defect(
        &self,
        draft: DefectDraft,
        attachments: AttachmentChanges,
    ) -> Result<Defect> {
        self.insert_defect(draft, None, attachments)
    }

    pub fn report_defect(
        &self,
        draft: DefectDraft,
        agent: &str,
        request_id: &str,
    ) -> Result<Defect> {
        let agent = required(agent.trim(), "Agent name", 120)?;
        let request_id = identifier(request_id)?;
        self.insert_defect(
            draft,
            Some((&agent, &request_id)),
            AttachmentChanges::default(),
        )
    }

    fn insert_defect(
        &self,
        draft: DefectDraft,
        report: Option<(&str, &str)>,
        attachments: AttachmentChanges,
    ) -> Result<Defect> {
        let draft = draft.validated()?;
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (agent, request_id, hash) = if let Some((agent, request_id)) = report {
            let hash = Sha256::digest(serde_json::to_vec(&(agent, &draft))?);
            let prior = tx
                .query_row(
                    "SELECT id, request_hash FROM defects WHERE request_id = ?1",
                    [request_id],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?)),
                )
                .optional()?;
            if let Some((id, prior_hash)) = prior {
                if prior_hash != hash[..] {
                    return Err(Error::Conflict(
                        "This request ID was already used for a different defect report.",
                    ));
                }
                return defect_by_id(&tx, id);
            }
            (Some(agent), Some(request_id), Some(hash.to_vec()))
        } else {
            (None, None, None)
        };
        if let Some(project_id) = draft.project_id {
            ensure_project_exists(&tx, project_id)?;
        }
        let id = tx.query_row(
            &format!(
                "INSERT INTO defects (title, description, project_id, reporting_agent, request_id, request_hash, created_at, severity)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, {NOW}, ?7) RETURNING id"
            ),
            params![draft.title, draft.description, draft.project_id, agent, request_id, hash, draft.severity.map(|value| value as i64)],
            |row| row.get(0),
        )?;
        matching::index(&tx, id, &draft.title, &draft.description)?;
        attachments.apply(&tx, attachments::Owner::Defect(id))?;
        let defect = defect_by_id(&tx, id)?;
        tx.commit()?;
        Ok(defect)
    }

    pub fn edit_defect(
        &self,
        id: i64,
        expected_revision: i64,
        draft: DefectDraft,
        attachments: AttachmentChanges,
    ) -> Result<Defect> {
        self.patch_defect(
            id,
            expected_revision,
            DefectPatch {
                title: Some(draft.title),
                description: Some(draft.description),
                project_id: Some(draft.project_id),
                severity: Some(draft.severity),
            },
            attachments,
            Editor::Human,
        )
    }

    pub fn patch_defect(
        &self,
        id: i64,
        expected_revision: i64,
        patch: DefectPatch,
        attachments: AttachmentChanges,
        editor: Editor,
    ) -> Result<Defect> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let defect = defect_record(&tx, id)?;
        defect.check_revision(expected_revision)?;
        let draft = DefectDraft {
            title: patch.title.unwrap_or_else(|| defect.summary.title.clone()),
            description: patch
                .description
                .unwrap_or_else(|| defect.description.clone()),
            project_id: patch.project_id.unwrap_or(defect.summary.project_id),
            severity: patch.severity.unwrap_or(defect.summary.severity),
        }
        .validated()?;
        if let Some(project_id) = draft.project_id {
            ensure_project_exists(&tx, project_id)?;
        }
        tx.execute(
            "UPDATE defects SET title = ?2, description = ?3, project_id = ?4, severity = ?5,
             edit_revision = edit_revision + 1 WHERE id = ?1",
            params![
                id,
                draft.title,
                draft.description,
                draft.project_id,
                draft.severity.map(|value| value as i64)
            ],
        )?;
        if draft.title != defect.summary.title || draft.description != defect.description {
            matching::index(&tx, id, &draft.title, &draft.description)?;
        }
        attachments.apply(&tx, attachments::Owner::Defect(id))?;
        let updated = defect_by_id(&tx, id)?;
        crate::history::defect_edit(&tx, &defect, &updated, editor)?;
        tx.commit()?;
        Ok(updated)
    }

    pub fn act_on_defect(
        &self,
        id: i64,
        expected_revision: i64,
        action: DefectAction,
    ) -> Result<Defect> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let updated = Self::act_on_defect_in(&tx, id, expected_revision, action)?;
        tx.commit()?;
        Ok(updated)
    }

    pub(super) fn act_on_defect_in(
        tx: &rusqlite::Transaction<'_>,
        id: i64,
        expected_revision: i64,
        action: DefectAction,
    ) -> Result<Defect> {
        let defect = defect_record(tx, id)?;
        defect.check_revision(expected_revision)?;
        let status = defect.summary.status;
        if let DefectAction::SetSeverity { severity } = action {
            tx.execute(
                "UPDATE defects SET severity = ?2, edit_revision = edit_revision + 1 WHERE id = ?1",
                params![id, severity as i64],
            )?;
        } else {
            let mut duplicate_of = None;
            let resolution = match (status, action) {
                (DefectStatus::NeedsReview, DefectAction::Ignore) => Some(DefectStatus::Ignored),
                (DefectStatus::NeedsReview, DefectAction::FalsePositive) => {
                    Some(DefectStatus::FalsePositive)
                }
                (DefectStatus::NeedsReview, DefectAction::Defer) => Some(DefectStatus::Deferred),
                (
                    DefectStatus::NeedsReview,
                    DefectAction::Duplicate {
                        original_id,
                        original_revision,
                    },
                ) => {
                    let valid: bool = tx.query_row(
                        "SELECT ?1 <> ?2
                           AND EXISTS (SELECT 1 FROM defects WHERE id = ?2 AND duplicate_of IS NULL AND edit_revision = ?3)
                           AND NOT EXISTS (SELECT 1 FROM defects WHERE duplicate_of = ?1)",
                        params![id, original_id, original_revision],
                        |row| row.get(0),
                    )?;
                    if !valid {
                        return Err(Error::Conflict(
                            "Check the original defect again. It may have changed, or the merge would create a duplicate chain.",
                        ));
                    }
                    duplicate_of = Some(original_id);
                    Some(DefectStatus::Duplicate)
                }
                (
                    DefectStatus::Ignored
                    | DefectStatus::FalsePositive
                    | DefectStatus::Deferred
                    | DefectStatus::Duplicate,
                    DefectAction::Restore,
                ) => None,
                (DefectStatus::AwaitingVerification, DefectAction::Verify) => {
                    Some(DefectStatus::Closed)
                }
                (DefectStatus::Closed, DefectAction::Reopen { reason })
                | (DefectStatus::AwaitingVerification, DefectAction::Return { reason }) => {
                    let reason = required(reason.trim(), "Return reason", 8_000)?;
                    let task_id = defect
                        .summary
                        .task_id
                        .ok_or(Error::Conflict("No linked task."))?;
                    // Keep the task and its evidence. Personal work may have no acceptance criteria.
                    tx.execute(&format!(
                        "UPDATE tasks SET status = CASE WHEN agent IS NULL THEN 'planned' ELSE 'ready' END,
                         agent = NULL, claim_id = NULL, session_launch_id = NULL, archived_at = NULL,
                         edit_revision = edit_revision + 1, updated_at = {NOW} WHERE id = ?1 AND status = 'done'"
                    ), [task_id])?;
                    super::insert_event(
                        tx,
                        task_id,
                        super::Entry {
                            kind: "returned",
                            actor: "Human",
                            note: &reason,
                            data: None,
                            request_id: None,
                            claim_id: None,
                        },
                    )?;
                    None
                }
                _ => {
                    return Err(Error::Conflict(
                        "This action is unavailable for the current defect status.",
                    ));
                }
            };
            tx.execute(
                "UPDATE defects SET resolution = ?2, duplicate_of = ?3, edit_revision = edit_revision + 1 WHERE id = ?1",
                params![id, resolution.map(DefectStatus::key), duplicate_of],
            )?;
        }
        let updated = defect_by_id(tx, id)?;
        crate::history::defect_edit(tx, &defect, &updated, Editor::Human)?;
        Ok(updated)
    }

    pub fn convert_defect(&self, id: i64, expected_revision: i64) -> Result<Task> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task_id = Self::convert_defect_in(&tx, id, expected_revision)?;
        let task = task_by_id(&tx, task_id)?;
        tx.commit()?;
        Ok(task)
    }

    pub(super) fn convert_defect_in(
        tx: &rusqlite::Transaction<'_>,
        id: i64,
        expected_revision: i64,
    ) -> Result<i64> {
        let defect = defect_record(tx, id)?;
        // A retry, including a simultaneous conversion from the other UI, returns the same task.
        if let Some(task_id) = defect.summary.task_id {
            return Ok(task_id);
        }
        defect.check_revision(expected_revision)?;
        if defect.summary.status != DefectStatus::NeedsReview {
            return Err(Error::Conflict(
                "Restore this defect to Needs review before converting it.",
            ));
        }
        let task_id = Self::insert_task_in(
            tx,
            TaskDraft {
                title: defect.summary.title,
                description: defect.description,
                criteria: Vec::new(),
            },
            defect.summary.project_id,
            TaskContext::default(),
            None,
            None,
            TaskPlacement {
                status: super::InitialStatus::Planned,
                ..TaskPlacement::default()
            },
        )?;
        tx.execute(
            "UPDATE defects SET task_id = ?2, edit_revision = edit_revision + 1 WHERE id = ?1",
            params![id, task_id],
        )?;
        Ok(task_id)
    }
}

pub(super) const SUMMARY_COLUMNS: &str =
    "id, title, project_id, task_id, reporting_agent, created_at, status, severity, duplicate_of";

pub(super) fn project_page(
    connection: &Connection,
    project_id: i64,
    before_id: Option<i64>,
    filters: &ProjectFilters,
) -> Result<(Page<DefectSummary>, i64)> {
    const MATCH: &str = "project_id = ?1 AND (?2 IS NULL OR status = ?2)
        AND (?3 IS NULL OR instr(lower(title), lower(?3)) > 0 OR id = ?4)";
    let (query, number) = super::title_search(filters.defect_query.as_deref(), "Defect search")?;
    let status = filters.defect_status.map(DefectStatus::key);
    let count = connection.query_row(
        &format!("SELECT COUNT(*) FROM defect_overview WHERE {MATCH}"),
        params![project_id, status, query, number],
        |row| row.get(0),
    )?;
    let mut statement = connection.prepare(&format!(
        "SELECT {SUMMARY_COLUMNS} FROM defect_overview
         WHERE {MATCH} AND id < coalesce(?5, 9223372036854775807)
         ORDER BY id DESC LIMIT ?6"
    ))?;
    let items = statement
        .query_map(
            params![
                project_id,
                status,
                query,
                number,
                before_id,
                (PROJECT_PAGE_SIZE + 1) as i64
            ],
            read_summary,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok((
        Page::from_rows(items, PROJECT_PAGE_SIZE, |defect| defect.id),
        count,
    ))
}

fn defect_by_id(connection: &Connection, id: i64) -> Result<Defect> {
    let mut defect = defect_record(connection, id)?;
    if defect.summary.status == DefectStatus::NeedsReview && defect.merged_count == 0 {
        defect.possible_duplicates = matching::candidates(connection, &defect.summary)?;
    }
    Ok(defect)
}

pub(super) fn defect_record(connection: &Connection, id: i64) -> Result<Defect> {
    let (summary, description, edit_revision) = connection
        .query_row(
            &format!(
                "SELECT {SUMMARY_COLUMNS}, description, edit_revision
             FROM defect_overview WHERE id = ?1"
            ),
            [id],
            |row| Ok((read_summary(row)?, row.get(9)?, row.get(10)?)),
        )
        .optional()?
        .ok_or(Error::DefectNotFound(id))?;
    Ok(Defect {
        possible_duplicates: Vec::new(),
        merged_count: connection.query_row(
            "SELECT count(*) FROM defects WHERE duplicate_of=?1",
            [id],
            |row| row.get(0),
        )?,
        summary,
        description,
        edit_revision,
        attachments: attachments::list(connection, None, Some(id))?,
    })
}

pub(super) fn read_summary(row: &rusqlite::Row<'_>) -> rusqlite::Result<DefectSummary> {
    Ok(DefectSummary {
        id: row.get(0)?,
        title: row.get(1)?,
        project_id: row.get(2)?,
        task_id: row.get(3)?,
        reporting_agent: row.get(4)?,
        created_at: row.get(5)?,
        status: DefectStatus::read(row, 6)?,
        severity: Severity::read(row, 7)?,
        duplicate_of: row.get(8)?,
    })
}
