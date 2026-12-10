use std::{
    env, fmt, fs,
    path::{Path, PathBuf},
    str::FromStr,
    time::Duration,
};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use thiserror::Error;

const PAGE_SIZE: usize = 50;
const EVENT_PAGE_SIZE: usize = 50;
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

#[derive(Debug, Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("Task {0} does not exist.")]
    NotFound(i64),
    #[error("{0}")]
    Conflict(&'static str),
    #[error("Database schema version {0} is newer than this application.")]
    Schema(i64),
    #[error(transparent)]
    Database(#[from] rusqlite::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ready,
    InProgress,
    InReview,
    Done,
}

impl Status {
    pub const ALL: [Self; 4] = [Self::Ready, Self::InProgress, Self::InReview, Self::Done];

    pub fn label(self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::InProgress => "In Progress",
            Self::InReview => "Human Review",
            Self::Done => "Done",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::InProgress => "in_progress",
            Self::InReview => "in_review",
            Self::Done => "done",
        }
    }
}

impl FromStr for Status {
    type Err = Error;

    fn from_str(key: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|status| status.key() == key)
            .ok_or_else(|| Error::Invalid(format!("Unknown task status {key}.")))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub id: i64,
    pub title: String,
    pub description: String,
    pub criteria: Vec<String>,
    pub status: Status,
    pub agent: Option<String>,
    pub latest_verification_id: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskSummary {
    pub id: i64,
    pub title: String,
    pub status: Status,
    pub agent: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskEvent {
    pub id: i64,
    pub kind: String,
    pub actor: String,
    pub note: String,
    pub verification: Option<Verification>,
    pub created_at: String,
}

impl TaskEvent {
    pub fn label(&self) -> &str {
        match self.kind.as_str() {
            "agent_verification" => "Agent verification",
            "approved" => "Approved",
            "returned" => "Returned",
            "created" => "Created",
            "claimed" => "Claimed",
            "progress" => "Progress",
            _ => &self.kind,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_before_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Lane {
    pub status: Status,
    pub page: Page<TaskSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskDetail {
    pub task: Task,
    pub events: Page<TaskEvent>,
    pub latest_verification: Option<TaskEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct CriterionResult {
    /// The 1-based position of the acceptance criterion on the task.
    pub criterion: usize,
    pub passed: bool,
    /// What was checked and how. Include commands, observations, or references.
    pub evidence: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct Verification {
    pub summary: String,
    pub checks: Vec<CriterionResult>,
    /// Optional commit, PR, branch, report, or artifact references.
    pub references: Vec<String>,
}

impl Verification {
    pub fn passed(&self) -> bool {
        self.checks.iter().all(|result| result.passed)
    }

    fn validate(&mut self, criterion_count: usize) -> Result<()> {
        self.summary = required(&self.summary, "Verification summary", 8_000)?;
        self.checks.sort_by_key(|check| check.criterion);
        if self.checks.len() != criterion_count
            || !self
                .checks
                .iter()
                .map(|check| check.criterion)
                .eq(1..=criterion_count)
        {
            return Err(Error::Invalid(
                "Provide exactly one check for every acceptance criterion, numbered from 1.".into(),
            ));
        }
        for check in &mut self.checks {
            check.evidence = required(&check.evidence, "Check evidence", 16_000)?;
        }
        if self.references.len() > 20 {
            return Err(Error::Invalid(
                "Use at most 20 verification references.".into(),
            ));
        }
        for reference in &mut self.references {
            *reference = required(reference, "Reference", 2_000)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Approve,
    Return,
}

#[derive(Clone, Debug)]
pub struct Store {
    path: PathBuf,
}

struct Entry<'a> {
    kind: &'a str,
    actor: &'a str,
    note: &'a str,
    data: Option<&'a str>,
    request_id: Option<&'a str>,
    claim_id: Option<&'a str>,
}

enum AgentUpdate<'a> {
    Progress(&'a str),
    Verification(&'a Verification),
}

impl Store {
    pub fn local() -> Result<Self> {
        let path = match env::var_os("SIGNOFF_BOARD_DB") {
            Some(path) => PathBuf::from(path),
            None => {
                let home = env::var_os("HOME").ok_or_else(|| {
                    Error::Invalid("Set SIGNOFF_BOARD_DB to a local database path.".into())
                })?;
                PathBuf::from(home).join("Library/Application Support/Signoff Board/board.sqlite3")
            }
        };
        Self::open(path)
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if !path.is_absolute() {
            return Err(Error::Invalid("Use an absolute database path.".into()));
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let store = Self {
            path: path.to_path_buf(),
        };
        let mut connection = store.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 =
            transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
        match version {
            0 => {
                transaction.execute_batch(include_str!("schema.sql"))?;
                transaction.pragma_update(None, "user_version", 1)?;
            }
            1 => {}
            newer => return Err(Error::Schema(newer)),
        }
        transaction.commit()?;
        // Independent desktop and MCP processes read committed changes while another writer is active.
        connection.pragma_update(None, "journal_mode", "WAL")?;
        Ok(store)
    }

    fn connect(&self) -> Result<Connection> {
        let connection = Connection::open(&self.path)?;
        connection.busy_timeout(Duration::from_secs(3))?;
        connection.pragma_update(None, "foreign_keys", true)?;
        Ok(connection)
    }

    pub fn create(&self, title: &str, description: &str, criteria: Vec<String>) -> Result<Task> {
        let title = required(title, "Title", 160)?;
        let description = optional(description, "Description", 16_000)?;
        if !(1..=20).contains(&criteria.len()) {
            return Err(Error::Invalid("Enter 1 to 20 acceptance criteria.".into()));
        }
        let criteria = criteria
            .iter()
            .map(|criterion| required(criterion, "Acceptance criterion", 1_000))
            .collect::<Result<Vec<_>>>()?;
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        let id = tx.query_row(
            &format!(
                "INSERT INTO tasks (title, description, criteria_json, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, {NOW}, {NOW}) RETURNING id"
            ),
            params![title, description, serde_json::to_string(&criteria)?],
            |row| row.get(0),
        )?;
        insert_event(
            &tx,
            id,
            Entry {
                kind: "created",
                actor: "Human",
                note: "Task created.",
                data: None,
                request_id: None,
                claim_id: None,
            },
        )?;
        let task = task_by_id(&tx, id)?;
        tx.commit()?;
        Ok(task)
    }

    pub fn board(&self) -> Result<Vec<Lane>> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        Status::ALL
            .into_iter()
            .map(|status| task_page(&tx, status, None).map(|page| Lane { status, page }))
            .collect()
    }

    pub fn list(&self, status: Status, before_id: Option<i64>) -> Result<Page<TaskSummary>> {
        task_page(&self.connect()?, status, before_id)
    }

    pub fn detail(&self, id: i64, before_event_id: Option<i64>) -> Result<TaskDetail> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        let task = task_by_id(&tx, id)?;
        let latest_verification = task.latest_verification_id
            .map(|event_id| tx.query_row(
                "SELECT id, kind, actor, note, data_json, created_at FROM task_events WHERE id = ?1",
                [event_id], read_event,
            )).transpose()?;
        let mut statement = tx.prepare(
            "SELECT id, kind, actor, note, data_json, created_at FROM task_events
             WHERE task_id = ?1 AND id < ?2 ORDER BY id DESC LIMIT ?3",
        )?;
        let mut items = statement
            .query_map(
                params![
                    id,
                    before_event_id.unwrap_or(i64::MAX),
                    (EVENT_PAGE_SIZE + 1) as i64
                ],
                read_event,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let has_more = items.len() > EVENT_PAGE_SIZE;
        items.truncate(EVENT_PAGE_SIZE);
        let next_before_id = if has_more {
            items.last().map(|item| item.id)
        } else {
            None
        };
        Ok(TaskDetail {
            task,
            events: Page {
                items,
                next_before_id,
            },
            latest_verification,
        })
    }

    pub fn claim(&self, id: i64, agent: &str, claim_id: &str) -> Result<Task> {
        let agent = required(agent, "Agent name", 120)?;
        let claim_id = identifier(claim_id)?;
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current = task_by_id(&tx, id)?;
        let entry = Entry {
            kind: "claimed",
            actor: &agent,
            note: "",
            data: None,
            request_id: Some(&claim_id),
            claim_id: Some(&claim_id),
        };
        if replay(&tx, id, &entry)? {
            require_claim(&tx, &current, &claim_id)?;
            return Ok(current);
        }
        if current.status != Status::Ready {
            return Err(Error::Conflict("This task is already claimed or closed."));
        }
        tx.execute(
            &format!("UPDATE tasks SET status = 'in_progress', agent = ?2, claim_id = ?3, updated_at = {NOW} WHERE id = ?1"),
            params![id, agent, claim_id],
        )?;
        insert_event(&tx, id, entry)?;
        let task = task_by_id(&tx, id)?;
        tx.commit()?;
        Ok(task)
    }

    pub fn progress(&self, id: i64, claim_id: &str, request_id: &str, note: &str) -> Result<Task> {
        let note = required(note, "Progress note", 8_000)?;
        self.agent_write(id, claim_id, request_id, AgentUpdate::Progress(&note))
    }

    pub fn verify(
        &self,
        id: i64,
        claim_id: &str,
        request_id: &str,
        mut verification: Verification,
    ) -> Result<Task> {
        let task = task_by_id(&self.connect()?, id)?;
        verification.validate(task.criteria.len())?;
        self.agent_write(
            id,
            claim_id,
            request_id,
            AgentUpdate::Verification(&verification),
        )
    }

    fn agent_write(
        &self,
        id: i64,
        claim_id: &str,
        request_id: &str,
        update: AgentUpdate<'_>,
    ) -> Result<Task> {
        let claim_id = identifier(claim_id)?;
        let request_id = identifier(request_id)?;
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current = task_by_id(&tx, id)?;
        let agent = require_claim(&tx, &current, &claim_id)?;
        let (kind, note, data) = match update {
            AgentUpdate::Progress(note) => ("progress", note, None),
            AgentUpdate::Verification(verification) => (
                "agent_verification",
                verification.summary.as_str(),
                Some(serde_json::to_string(verification)?),
            ),
        };
        let entry = Entry {
            kind,
            actor: agent,
            note,
            data: data.as_deref(),
            request_id: Some(&request_id),
            claim_id: Some(&claim_id),
        };
        if replay(&tx, id, &entry)? {
            return Ok(current);
        }
        if current.status != Status::InProgress {
            return Err(Error::Conflict("This task is not in progress."));
        }
        let event_id = insert_event(&tx, id, entry)?;
        if let AgentUpdate::Verification(result) = update {
            let status = if result.passed() {
                Status::InReview
            } else {
                Status::InProgress
            };
            tx.execute(
                &format!("UPDATE tasks SET status = ?2, latest_verification_id = ?3, updated_at = {NOW} WHERE id = ?1"),
                params![id, status.key(), event_id],
            )?;
        } else {
            tx.execute(
                &format!("UPDATE tasks SET updated_at = {NOW} WHERE id = ?1"),
                [id],
            )?;
        }
        let task = task_by_id(&tx, id)?;
        tx.commit()?;
        Ok(task)
    }

    pub fn review(
        &self,
        id: i64,
        verification_id: i64,
        decision: Decision,
        note: &str,
    ) -> Result<Task> {
        let note = match decision {
            Decision::Approve => optional(note, "Review note", 8_000)?,
            Decision::Return => required(note, "Return reason", 8_000)?,
        };
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current = task_by_id(&tx, id)?;
        if current.status != Status::InReview
            || current.latest_verification_id != Some(verification_id)
        {
            return Err(Error::Conflict(
                "The task changed since you opened it. Reload the latest verification.",
            ));
        }
        let kind = match decision {
            Decision::Approve => {
                tx.execute(
                    &format!("UPDATE tasks SET status = 'done', updated_at = {NOW} WHERE id = ?1"),
                    [id],
                )?;
                "approved"
            }
            Decision::Return => {
                tx.execute(
                    &format!("UPDATE tasks SET status = 'ready', agent = NULL, claim_id = NULL, updated_at = {NOW} WHERE id = ?1"),
                    [id],
                )?;
                "returned"
            }
        };
        insert_event(
            &tx,
            id,
            Entry {
                kind,
                actor: "Human",
                note: &note,
                data: None,
                request_id: None,
                claim_id: None,
            },
        )?;
        let task = task_by_id(&tx, id)?;
        tx.commit()?;
        Ok(task)
    }
}

fn task_page(
    connection: &Connection,
    status: Status,
    before_id: Option<i64>,
) -> Result<Page<TaskSummary>> {
    let mut statement = connection.prepare(
        "SELECT id, title, status, agent
             FROM tasks WHERE status = ?1 AND id < ?2 ORDER BY id DESC LIMIT ?3",
    )?;
    let mut items = statement
        .query_map(
            params![
                status.key(),
                before_id.unwrap_or(i64::MAX),
                (PAGE_SIZE + 1) as i64
            ],
            |row| {
                let status: String = row.get(2)?;
                Ok(TaskSummary {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    status: status.parse().map_err(|error| column_error(2, error))?,
                    agent: row.get(3)?,
                })
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let has_more = items.len() > PAGE_SIZE;
    items.truncate(PAGE_SIZE);
    let next_before_id = if has_more {
        items.last().map(|item| item.id)
    } else {
        None
    };
    Ok(Page {
        items,
        next_before_id,
    })
}

fn require_claim<'a>(connection: &Connection, task: &'a Task, claim_id: &str) -> Result<&'a str> {
    let actual: Option<String> = connection.query_row(
        "SELECT claim_id FROM tasks WHERE id = ?1",
        [task.id],
        |row| row.get(0),
    )?;
    match (actual.as_deref(), task.agent.as_deref()) {
        (Some(active), Some(agent)) if active == claim_id => Ok(agent),
        _ => Err(Error::Conflict("This claim no longer owns the task.")),
    }
}

fn replay(connection: &Connection, task_id: i64, entry: &Entry<'_>) -> Result<bool> {
    let prior = connection
        .query_row(
            "SELECT task_id = ?2 AND kind = ?3 AND actor = ?4 AND note = ?5
             AND data_json IS ?6 AND claim_id IS ?7
         FROM task_events WHERE request_id = ?1",
            params![
                entry.request_id,
                task_id,
                entry.kind,
                entry.actor,
                entry.note,
                entry.data,
                entry.claim_id
            ],
            |row| row.get::<_, bool>(0),
        )
        .optional()?;
    match prior {
        None => Ok(false),
        Some(true) => Ok(true),
        Some(false) => Err(Error::Conflict(
            "This request ID has already been used for another write.",
        )),
    }
}

fn insert_event(connection: &Connection, id: i64, entry: Entry<'_>) -> Result<i64> {
    let event_id = connection.query_row(
        &format!("INSERT INTO task_events (task_id, kind, actor, note, data_json, request_id, claim_id, created_at)
                  VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, {NOW}) RETURNING id"),
        params![id, entry.kind, entry.actor, entry.note, entry.data, entry.request_id, entry.claim_id],
        |row| row.get(0),
    )?;
    Ok(event_id)
}

fn task_by_id(connection: &Connection, id: i64) -> Result<Task> {
    connection.query_row(
        "SELECT id, title, description, criteria_json, status, agent, latest_verification_id, created_at, updated_at
         FROM tasks WHERE id = ?1",
        [id], read_task,
    ).optional()?.ok_or(Error::NotFound(id))
}

fn read_task(row: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    let criteria: String = row.get(3)?;
    let status: String = row.get(4)?;
    Ok(Task {
        id: row.get(0)?,
        title: row.get(1)?,
        description: row.get(2)?,
        criteria: serde_json::from_str(&criteria).map_err(|error| column_error(3, error))?,
        status: status.parse().map_err(|error| column_error(4, error))?,
        agent: row.get(5)?,
        latest_verification_id: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

fn read_event(row: &rusqlite::Row<'_>) -> rusqlite::Result<TaskEvent> {
    let data: Option<String> = row.get(4)?;
    Ok(TaskEvent {
        id: row.get(0)?,
        kind: row.get(1)?,
        actor: row.get(2)?,
        note: row.get(3)?,
        verification: data
            .map(|data| serde_json::from_str(&data))
            .transpose()
            .map_err(|error| column_error(4, error))?,
        created_at: row.get(5)?,
    })
}

fn column_error(
    index: usize,
    error: impl std::error::Error + Send + Sync + 'static,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, Box::new(error))
}

fn required(value: &str, label: &str, max: usize) -> Result<String> {
    let text = optional(value, label, max)?;
    if text.is_empty() {
        return Err(Error::Invalid(format!("{label} is required.")));
    }
    Ok(text)
}

fn optional(value: &str, label: &str, max: usize) -> Result<String> {
    let text = value.trim();
    if text.chars().count() > max {
        return Err(Error::Invalid(format!(
            "{label} may contain at most {max} characters."
        )));
    }
    Ok(text.to_owned())
}

fn identifier(value: &str) -> Result<String> {
    let id = uuid::Uuid::parse_str(value)
        .map_err(|_| Error::Invalid("Claim and request IDs must be UUID v4 values.".into()))?;
    if id.get_version() != Some(uuid::Version::Random) {
        return Err(Error::Invalid(
            "Claim and request IDs must be UUID v4 values.".into(),
        ));
    }
    Ok(id.to_string())
}

impl fmt::Display for Decision {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Approve => "Approve",
            Self::Return => "Return",
        })
    }
}
