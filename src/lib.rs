pub mod agents;
mod attachments;
#[cfg(any(feature = "desktop", feature = "mcp", test))]
pub mod backups;
mod batch;
#[cfg(any(feature = "desktop", feature = "mcp"))]
pub mod board_ui;
mod dashboard;
mod defects;
mod history;
mod management;
pub mod markdown;
mod migrations;
#[cfg(any(test, all(feature = "desktop", target_os = "macos")))]
pub mod notifications;
mod planning;
mod search;
mod source;
mod tags;

pub use attachments::{Attachment, AttachmentChanges, AttachmentContent, SavedAttachment, Upload};
pub use batch::{BatchAction, BatchResult, BatchTasks, TaskVersion};
pub use dashboard::{
    AgentActivity, DashboardGroup, DashboardPages, DashboardSnapshot, PendingCounts,
};
pub use defects::{
    Defect, DefectAction, DefectDraft, DefectQuery, DefectStatus, DefectSummary, Severity,
};
pub use history::{Change, Edit, EditTarget, Field, RequirementsChange};
pub use management::{DefectPatch, Editor, ProjectPatch, TaskPatch};
pub use planning::{
    Cadence, PlanningAction, Proposal, ProposalInput, ProposedTask, Recurrence, RepositoryApp,
    TaskTemplate, TemplateAction, TemplateList,
};
pub use search::{SearchHit, SearchResults};
pub use source::{SourceKind, TaskSource};

use std::{
    collections::HashMap,
    env, fs,
    path::{Path, PathBuf},
    str::FromStr,
    time::Duration,
};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, named_params, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

const PAGE_SIZE: usize = 50;
const PROJECT_PAGE_SIZE: usize = 12;
const EVENT_PAGE_SIZE: usize = 50;
const VERIFICATION_PAGE_SIZE: usize = 10;
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";
// Project timestamps are also concurrency tokens. Consecutive writes can share a clock tick.
const NEXT_PROJECT_UPDATE: &str = "max(strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), strftime('%Y-%m-%dT%H:%M:%fZ',updated_at,'+0.001 seconds'))";
const OPEN_DEADLINES: &str =
    "t.archived_at IS NULL AND t.status <> 'done' AND t.due_date IS NOT NULL";
const TASK_FILTERS_SQL: &str = "
    (:query IS NULL OR instr(lower(t.title), lower(:query)) > 0)
    AND (:project_id IS NULL OR t.project_id = :project_id)
    AND (:agent IS NULL OR t.agent = :agent)
    AND (:tag IS NULL OR t.id IN (SELECT task_id FROM task_tags WHERE name = :tag))";

#[derive(Debug, Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("Task {0} does not exist.")]
    NotFound(i64),
    #[error("Project {0} does not exist.")]
    ProjectNotFound(i64),
    #[error("Defect {0} does not exist.")]
    DefectNotFound(i64),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Planned,
    Ready,
    InProgress,
    InReview,
    Done,
}

impl Status {
    pub const ALL: [Self; 5] = [
        Self::Planned,
        Self::Ready,
        Self::InProgress,
        Self::InReview,
        Self::Done,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Ready => "ready",
            Self::InProgress => "in_progress",
            Self::InReview => "in_review",
            Self::Done => "done",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[repr(i64)]
pub enum Priority {
    Low = 0,
    #[default]
    Normal = 1,
    High = 2,
}

impl Priority {
    fn read(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<Self> {
        match row.get::<_, i64>(index)? {
            0 => Ok(Self::Low),
            1 => Ok(Self::Normal),
            2 => Ok(Self::High),
            value => Err(rusqlite::Error::IntegralValueOutOfRange(index, value)),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum InitialStatus {
    Planned,
    #[default]
    Ready,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct TaskPlacement {
    #[serde(default)]
    pub tags: Vec<String>,
    pub status: InitialStatus,
    pub priority: Priority,
    pub parent_task_id: Option<i64>,
    pub due_date: Option<String>,
    pub planned_date: Option<String>,
}

#[derive(Debug, Default, PartialEq, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskSchedule {
    /// YYYY-MM-DD, null to clear, or omit to keep the deadline.
    #[serde(default, deserialize_with = "management::nullable")]
    pub due_date: Option<Option<String>>,
    /// YYYY-MM-DD, null to clear, or omit to keep the planned work date.
    #[serde(default, deserialize_with = "management::nullable")]
    pub planned_date: Option<Option<String>>,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CardChanges {
    pub priority: Option<Priority>,
    /// YYYY-MM-DD, null to clear, or omit to keep the deadline.
    #[serde(default, deserialize_with = "management::nullable")]
    pub due_date: Option<Option<String>>,
}

#[derive(Debug, Default)]
pub struct TaskEditOptions {
    /// Omit to keep the existing tags, supply an empty list to clear.
    pub tags: Option<Vec<String>>,
    pub attachments: AttachmentChanges,
    pub priority: Option<Priority>,
    /// Omit the schedule to preserve both dates.
    pub schedule: Option<TaskSchedule>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum TaskAction {
    Plan,
    MarkReady,
    Start,
    Complete,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: i64,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_branch: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    #[serde(default)]
    pub task_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct ProjectDraft {
    pub name: String,
    pub repository: Option<String>,
    pub default_branch: Option<String>,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub tags: Vec<String>,
    pub id: i64,
    pub title: String,
    pub description: String,
    pub criteria: Vec<String>,
    pub status: Status,
    pub priority: Priority,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defect_id: Option<i64>,
    pub agent: Option<String>,
    pub latest_verification_id: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<TaskSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<Project>,
    #[serde(default)]
    pub context: TaskContext,
    #[serde(default)]
    pub edit_revision: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskContext {
    pub branch: Option<String>,
    pub pr_url: Option<String>,
    pub session_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct TaskDraft {
    pub title: String,
    pub description: String,
    pub criteria: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct TaskFilters {
    pub tag: Option<String>,
    pub query: Option<String>,
    pub project_id: Option<i64>,
    pub agent: Option<String>,
}

#[cfg(feature = "mcp")]
#[derive(Serialize)]
pub struct EditorOptions {
    projects: Vec<ProjectOverview>,
    tags: Vec<String>,
}

#[derive(Serialize)]
pub struct BoardSnapshot {
    pub tags: Vec<String>,
    pub pending: PendingCounts,
    pub lanes: Vec<Lane>,
    pub projects: Vec<ProjectOverview>,
    pub agents: Vec<String>,
}

#[derive(Serialize)]
pub struct ProjectOverview {
    pub repository_shortcuts: bool,
    pub favorite: bool,
    pub archived: bool,
    pub completed_count: i64,
    #[serde(flatten)]
    pub project: Project,
    pub unfinished_count: i64,
    pub overdue_count: i64,
    pub pending_defect_count: i64,
}

#[derive(Default, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct ProjectFilters {
    pub tag: Option<String>,
    pub task_query: Option<String>,
    pub task_status: Option<Status>,
    pub priority: Option<Priority>,
    pub defect_query: Option<String>,
    pub defect_status: Option<DefectStatus>,
}

#[derive(Serialize)]
pub struct ProjectSnapshot {
    pub tags: Vec<String>,
    pub task_count: i64,
    pub project: Project,
    pub tasks: Page<TaskSummary>,
    pub defects: Page<DefectSummary>,
    pub defect_count: i64,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum BoardScope {
    #[default]
    Board,
    Archive,
}

impl BoardScope {
    fn archive_filter(self) -> &'static str {
        match self {
            Self::Board => "archived_at IS NULL",
            Self::Archive => "archived_at IS NOT NULL",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskSummary {
    pub session_linked: bool,
    pub has_proposal: bool,
    pub tags: Vec<String>,
    pub id: i64,
    pub title: String,
    pub status: Status,
    pub priority: Priority,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_date: Option<String>,
    pub edit_revision: i64,
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submitted_for_review_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_revision: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waiting_on: Vec<TaskReference>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskReference {
    pub id: i64,
    pub title: String,
    pub status: Status,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TaskRelations {
    pub parent: Option<TaskReference>,
    pub children: Vec<TaskReference>,
    pub prerequisites: Vec<TaskReference>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum DependencyAction {
    Add,
    Remove,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerificationBrief {
    pub title: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskEvent {
    pub id: i64,
    pub kind: String,
    pub actor: String,
    pub note: String,
    pub verification: Option<Verification>,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_criteria: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_brief: Option<VerificationBrief>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum DuePeriod {
    PlannedToday,
    Overdue,
    DueToday,
}

const PRIORITY_SORT: &str = "t.priority DESC, t.id DESC";
const DEADLINE_SORT: &str = "t.due_date, -t.priority, -t.id";

impl DuePeriod {
    fn filter(self) -> String {
        match self {
            Self::PlannedToday => {
                "t.archived_at IS NULL AND t.status <> 'done' AND t.planned_date = :selection"
                    .to_owned()
            }
            Self::Overdue => format!("{OPEN_DEADLINES} AND t.due_date < :selection"),
            Self::DueToday => format!("{OPEN_DEADLINES} AND t.due_date = :selection"),
        }
    }
}

#[derive(Serialize)]
pub struct DueLane {
    pub period: DuePeriod,
    pub page: Page<TaskSummary>,
}

#[derive(Serialize)]
pub struct DeadlineSnapshot<L> {
    pub tags: Vec<String>,
    pub pending: PendingCounts,
    pub lanes: Vec<L>,
    pub projects: Vec<ProjectOverview>,
    pub agents: Vec<String>,
}

#[derive(Serialize)]
pub struct WeekLane {
    pub date: String,
    pub page: Page<TaskSummary>,
}

#[derive(Serialize)]
pub struct CalendarDay {
    pub date: String,
    pub count: i64,
}

#[derive(Serialize)]
pub struct CalendarSnapshot {
    pub tags: Vec<String>,
    pub pending: PendingCounts,
    pub days: Vec<CalendarDay>,
    pub page: Page<TaskSummary>,
    pub projects: Vec<ProjectOverview>,
    pub agents: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskDetail {
    pub recurrence: Option<Recurrence>,
    pub proposal: Option<Proposal>,
    pub attachments: Vec<Attachment>,
    pub task: Task,
    #[serde(default)]
    pub relations: TaskRelations,
    pub events: Page<TaskEvent>,
    pub latest_verification: Option<TaskEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_return: Option<TaskEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_release: Option<TaskEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_claim_event_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requirements_change: Option<RequirementsChange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earlier_verifications: Option<Page<TaskEvent>>,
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
    /// Report only observed changes and actual test outcomes for this round.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commits: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<String>,
    pub summary: String,
    pub checks: Vec<CriterionResult>,
    /// Optional commit, PR, branch, report, or artifact references.
    pub references: Vec<String>,
}

impl Verification {
    pub fn passed(&self) -> bool {
        self.checks.iter().all(|result| result.passed)
    }

    fn validate_criteria(&self, criterion_count: usize) -> Result<()> {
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
        Ok(())
    }

    fn normalize(&mut self) -> Result<()> {
        for entries in [&mut self.files, &mut self.commits, &mut self.tests] {
            if entries.len() > 200 {
                return Err(Error::Invalid(
                    "Use at most 200 entries per change section.".into(),
                ));
            }
            for entry in entries {
                *entry = required(entry, "Change summary entry", 2000)?;
            }
        }
        self.summary = required(&self.summary, "Verification summary", 8_000)?;
        self.checks.sort_by_key(|check| check.criterion);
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
    Verification(Verification, Option<i64>),
}

impl Store {
    pub fn local() -> Result<Self> {
        let path = match env::var_os("SIGNOFF_BOARD_DB") {
            Some(path) => PathBuf::from(path),
            None => {
                let data = dirs::data_local_dir().ok_or_else(|| {
                    Error::Invalid("Set SIGNOFF_BOARD_DB to a local database path.".into())
                })?;
                let app_dir = if cfg!(target_os = "linux") {
                    "signoff-board"
                } else {
                    "Signoff Board"
                };
                data.join(app_dir).join("board.sqlite3")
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
        migrations::apply(&mut connection)?;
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

    pub fn get_project(&self, id: i64) -> Result<Project> {
        project_by_id(&self.connect()?, id)
    }

    #[cfg(feature = "mcp")]
    pub fn project_overview(&self, id: i64) -> Result<ProjectOverview> {
        project_overviews(&self.connect()?, Some(id))?
            .pop()
            .ok_or(Error::ProjectNotFound(id))
    }

    #[cfg(feature = "mcp")]
    pub fn editor_options(&self) -> Result<EditorOptions> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        Ok(EditorOptions {
            projects: list_projects_tx(&tx)?,
            tags: tags::list(&tx, None)?,
        })
    }

    pub fn list_projects(&self) -> Result<Vec<Project>> {
        Ok(list_projects_tx(&self.connect()?)?
            .into_iter()
            .map(|item| item.project)
            .collect())
    }

    pub fn project_snapshot(
        &self,
        project_id: i64,
        before_task: Option<i64>,
        before_defect: Option<i64>,
        filters: &ProjectFilters,
    ) -> Result<ProjectSnapshot> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        let project = project_by_id(&tx, project_id)?;
        let (tasks, task_count) = project_tasks(&tx, &project, before_task, filters)?;
        let (defects, defect_count) =
            defects::project_page(&tx, project_id, before_defect, filters)?;
        Ok(ProjectSnapshot {
            tags: tags::list(&tx, Some(project_id))?,
            project,
            tasks,
            task_count,
            defects,
            defect_count,
        })
    }

    pub fn create_project(&self, draft: ProjectDraft) -> Result<Project> {
        let draft = draft.validated()?;
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure_unique_project_name(&tx, &draft.name, None)?;
        let id: i64 = tx.query_row(
            &format!(
                "INSERT INTO projects (name, repository, default_branch, notes, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, {NOW}, {NOW}) RETURNING id"
            ),
            params![draft.name, draft.repository, draft.default_branch, draft.notes],
            |row| row.get(0),
        )?;
        let project = project_by_id(&tx, id)?;
        tx.commit()?;
        Ok(project)
    }

    pub fn update_project(&self, id: i64, draft: ProjectDraft) -> Result<Project> {
        self.patch_project(
            id,
            None,
            ProjectPatch {
                name: Some(draft.name),
                repository: Some(draft.repository),
                default_branch: Some(draft.default_branch),
                notes: Some(draft.notes),
            },
        )
    }

    pub fn patch_project(
        &self,
        id: i64,
        expected_updated_at: Option<&str>,
        patch: ProjectPatch,
    ) -> Result<Project> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let previous = project_by_id(&tx, id)?;
        previous.check_version(expected_updated_at)?;
        let draft = ProjectDraft {
            name: patch.name.unwrap_or(previous.name),
            repository: patch
                .repository
                .unwrap_or_else(|| previous.repository.clone()),
            default_branch: patch.default_branch.unwrap_or(previous.default_branch),
            notes: patch.notes.unwrap_or(previous.notes),
        }
        .validated()?;
        ensure_unique_project_name(&tx, &draft.name, Some(id))?;
        if previous.repository != draft.repository {
            expire_project_drafts(&tx, id)?;
        }
        tx.execute(
            &format!(
                "UPDATE projects SET name = ?2, repository = ?3, default_branch = ?4, notes = ?5,
                 updated_at = {NEXT_PROJECT_UPDATE} WHERE id = ?1"
            ),
            params![
                id,
                draft.name,
                draft.repository,
                draft.default_branch,
                draft.notes
            ],
        )?;
        let project = project_by_id(&tx, id)?;
        tx.commit()?;
        Ok(project)
    }

    pub fn delete_project(&self, id: i64) -> Result<()> {
        self.delete_project_if_current(id, None)
    }

    pub fn delete_project_if_current(
        &self,
        id: i64,
        expected_updated_at: Option<&str>,
    ) -> Result<()> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if expected_updated_at.is_some() {
            project_by_id(&tx, id)?.check_version(expected_updated_at)?;
        }
        expire_project_drafts(&tx, id)?;
        let deleted = tx.execute("DELETE FROM projects WHERE id = ?1", [id])?;
        if deleted == 0 {
            return Err(Error::ProjectNotFound(id));
        }
        tx.commit()?;
        Ok(())
    }

    pub fn create(&self, title: &str, description: &str, criteria: Vec<String>) -> Result<Task> {
        self.create_task(
            TaskDraft {
                title: title.into(),
                description: description.into(),
                criteria,
            },
            None,
            TaskContext::default(),
            None,
            TaskPlacement::default(),
            AttachmentChanges::default(),
        )
    }

    pub fn create_task(
        &self,
        draft: TaskDraft,
        project_id: Option<i64>,
        context: TaskContext,
        source_url: Option<&str>,
        placement: TaskPlacement,
        attachments: AttachmentChanges,
    ) -> Result<Task> {
        let source = source_url
            .map(source::SourceLink::parse)
            .transpose()?
            .map(|link| link.source());
        self.insert_task(
            draft,
            project_id,
            context,
            (source, None),
            placement,
            attachments,
        )
    }

    pub fn create_from_source(
        &self,
        draft: TaskDraft,
        project_id: Option<i64>,
        context: TaskContext,
        source_url: &str,
        request_id: &str,
    ) -> Result<Task> {
        let source = source::SourceLink::parse(source_url)?.source();
        let request_id = identifier(request_id)?;
        self.insert_task(
            draft,
            project_id,
            context,
            (Some(source), Some(&request_id)),
            TaskPlacement::default(),
            AttachmentChanges::default(),
        )
    }

    pub fn create_agent_task(
        &self,
        draft: TaskDraft,
        project_id: Option<i64>,
        context: TaskContext,
        placement: TaskPlacement,
        request_id: &str,
    ) -> Result<Task> {
        let request_id = identifier(request_id)?;
        self.insert_task(
            draft,
            project_id,
            context,
            (None, Some(&request_id)),
            placement,
            AttachmentChanges::default(),
        )
    }

    fn insert_task(
        &self,
        draft: TaskDraft,
        project_id: Option<i64>,
        context: TaskContext,
        (source, request_id): (Option<TaskSource>, Option<&str>),
        placement: TaskPlacement,
        attachments: AttachmentChanges,
    ) -> Result<Task> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id = Self::insert_task_in(
            &tx, draft, project_id, context, source, request_id, placement,
        )?;
        attachments.apply(&tx, attachments::Owner::Task(id))?;
        let task = task_by_id(&tx, id)?;
        tx.commit()?;
        Ok(task)
    }

    fn insert_task_in(
        tx: &rusqlite::Transaction<'_>,
        draft: TaskDraft,
        project_id: Option<i64>,
        context: TaskContext,
        source: Option<TaskSource>,
        request_id: Option<&str>,
        placement: TaskPlacement,
    ) -> Result<i64> {
        let status = match placement.status {
            InitialStatus::Planned => Status::Planned,
            InitialStatus::Ready => Status::Ready,
        };
        let draft = draft.validated(status == Status::Ready)?;
        let context = context.validated()?;
        // Compare retries against the original input even if the task has since been edited.
        let fingerprint = if request_id.is_some() {
            // Request fingerprints must stay byte-stable across schema upgrades.
            #[derive(Serialize)]
            struct RequestContext<'a> {
                branch: &'a Option<String>,
                pr_url: &'a Option<String>,
                codex_url: &'a Option<String>,
            }
            let context = RequestContext {
                branch: &context.branch,
                pr_url: &context.pr_url,
                codex_url: &context.session_url,
            };
            let input = match &source {
                Some(link) => serde_json::to_vec(&(&draft, project_id, &context, link))?,
                None => serde_json::to_vec(&(&draft, project_id, &context, &placement))?,
            };
            Some(serde_json::to_string(&Sha256::digest(input)[..])?)
        } else {
            None
        };
        let entry = Entry {
            kind: "created",
            actor: if request_id.is_some() {
                "Agent"
            } else {
                "Human"
            },
            note: if source.is_some() {
                "Task created from a source link."
            } else {
                "Task created."
            },
            data: fingerprint.as_deref(),
            request_id,
            claim_id: None,
        };
        let TaskDraft {
            title,
            description,
            criteria,
        } = draft;
        let TaskContext {
            branch,
            pr_url,
            session_url,
        } = context;
        if request_id.is_some()
            && let Some(prior) = replayed_task(tx, None, &entry)?
        {
            return Ok(prior);
        }
        if let Some(pid) = project_id {
            ensure_project_exists(tx, pid)?;
        }
        if let Some(parent_id) = placement.parent_task_id
            && task_by_id(tx, parent_id)?.archived_at.is_some()
        {
            return Err(Error::Conflict(
                "An archived task cannot have new subtasks.",
            ));
        }
        for date in placement.due_date.iter().chain(&placement.planned_date) {
            validate_calendar_date(tx, date)?;
        }
        let id = tx.query_row(
            &format!(
                "INSERT INTO tasks (title, description, criteria_json, project_id, branch, pr_url, session_url,
                    source_url, status, priority, due_date, planned_date, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, {NOW}, {NOW}) RETURNING id"
            ),
            params![title, description, serde_json::to_string(&criteria)?, project_id, branch, pr_url,
                session_url, source.map(|source| source.url), status.key(), placement.priority as i64,
                placement.due_date, placement.planned_date],
            |row| row.get(0),
        )?;
        if !placement.tags.is_empty() {
            tags::replace(tx, id, &tags::normalize(placement.tags)?)?;
        }
        if let Some(parent_id) = placement.parent_task_id {
            tx.execute(
                "INSERT INTO task_parents (child_id, parent_id) VALUES (?1, ?2)",
                params![id, parent_id],
            )?;
        }
        insert_event(tx, id, entry)?;
        Ok(id)
    }

    pub fn edit_task(
        &self,
        id: i64,
        expected_revision: i64,
        draft: Option<TaskDraft>,
        project_id: Option<i64>,
        context: TaskContext,
        options: TaskEditOptions,
    ) -> Result<Task> {
        let (title, description, criteria) = match draft {
            Some(d) => (Some(d.title), Some(d.description), Some(d.criteria)),
            None => (None, None, None),
        };
        self.patch_task(
            id,
            expected_revision,
            TaskPatch {
                title,
                description,
                criteria,
                project_id: Some(project_id),
                branch: Some(context.branch),
                pr_url: Some(context.pr_url),
                session_url: Some(context.session_url),
                tags: options.tags,
                priority: options.priority,
                schedule: options.schedule,
            },
            options.attachments,
            Editor::Human,
        )
    }

    pub fn patch_task(
        &self,
        id: i64,
        expected_revision: i64,
        patch: TaskPatch,
        attachments: AttachmentChanges,
        editor: Editor,
    ) -> Result<Task> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current = task_by_id(&tx, id)?;
        if current.archived_at.is_some() {
            return Err(Error::Conflict("This task is archived."));
        }
        if current.edit_revision != expected_revision {
            return Err(Error::Conflict(
                "The task was edited elsewhere. Reopen it before editing.",
            ));
        }
        let project_id = patch
            .project_id
            .unwrap_or_else(|| current.project.as_ref().map(|p| p.id));
        if let Some(pid) = project_id {
            ensure_project_exists(&tx, pid)?;
        }
        let TaskContext {
            branch,
            pr_url,
            session_url,
        } = TaskContext {
            branch: patch
                .branch
                .unwrap_or_else(|| current.context.branch.clone()),
            pr_url: patch
                .pr_url
                .unwrap_or_else(|| current.context.pr_url.clone()),
            session_url: patch
                .session_url
                .unwrap_or_else(|| current.context.session_url.clone()),
        }
        .validated()?;
        let requires_criteria = current.status == Status::Ready || current.agent.is_some();
        let draft =
            if patch.title.is_some() || patch.description.is_some() || patch.criteria.is_some() {
                Some(
                    TaskDraft {
                        title: patch.title.unwrap_or_else(|| current.title.clone()),
                        description: patch
                            .description
                            .unwrap_or_else(|| current.description.clone()),
                        criteria: patch.criteria.unwrap_or_else(|| current.criteria.clone()),
                    }
                    .validated(requires_criteria)?,
                )
            } else {
                None
            };
        let (title, description, criteria) = match &draft {
            Some(d) => (&d.title, &d.description, &d.criteria),
            None => (&current.title, &current.description, &current.criteria),
        };
        let recheck = current.status == Status::InReview && criteria != &current.criteria;
        let schedule = patch.schedule.unwrap_or_default();
        let due_date = schedule.due_date.unwrap_or(current.due_date.clone());
        let planned_date = schedule
            .planned_date
            .unwrap_or(current.planned_date.clone());
        for date in due_date.iter().chain(&planned_date) {
            validate_calendar_date(&tx, date)?;
        }
        tx.execute(
            &format!(
                "UPDATE tasks SET title = ?2, description = ?3, criteria_json = ?4,
                 project_id = ?5, branch = ?6, pr_url = ?7, session_url = ?8, priority = ?9, due_date = ?10, planned_date = ?11,
                 session_launch_id = CASE WHEN session_url IS NOT NULL AND session_url IS ?8
                                   THEN session_launch_id ELSE NULL END,
                 edit_revision = edit_revision + 1, updated_at = {NOW} WHERE id = ?1"
            ),
            params![
                id,
                title,
                description,
                serde_json::to_string(&criteria)?,
                project_id,
                branch,
                pr_url,
                session_url,
                patch.priority.unwrap_or(current.priority) as i64,
                due_date,
                planned_date,
            ],
        )?;
        if recheck {
            apply_review(
                &tx,
                id,
                Decision::Return,
                "Acceptance criteria changed. Verify the updated requirements again.",
                editor,
            )?;
        }
        if let Some(tags) = patch.tags {
            let names = tags::normalize(tags)?;
            if names != current.tags {
                tags::replace(&tx, id, &names)?;
            }
        }
        let old_files = (!attachments.add.is_empty() || !attachments.remove.is_empty())
            .then(|| attachments::list(&tx, Some(id), None))
            .transpose()?;
        attachments.apply(&tx, attachments::Owner::Task(id))?;
        let task = task_by_id(&tx, id)?;
        history::task_edit(&tx, &current, &task, old_files.as_deref(), editor)?;
        tx.commit()?;
        Ok(task)
    }

    pub fn edit_task_card(
        &self,
        id: i64,
        expected_revision: i64,
        changes: CardChanges,
    ) -> Result<Task> {
        if changes.priority.is_none() && changes.due_date.is_none() {
            return Err(Error::Invalid(
                "Choose a priority or due date to change.".into(),
            ));
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(Some(date)) = &changes.due_date {
            validate_calendar_date(&tx, date)?;
        }
        let current = task_by_id(&tx, id)?;
        let changed = tx.execute(
            &format!("UPDATE tasks SET priority = coalesce(?3, priority),
                      due_date = CASE WHEN ?4 THEN ?5 ELSE due_date END,
                      edit_revision = edit_revision + 1, updated_at = {NOW}
                      WHERE id = ?1 AND edit_revision = ?2 AND archived_at IS NULL AND status <> 'done'"),
            params![id, expected_revision, changes.priority.map(|p| p as i64), changes.due_date.is_some(), changes.due_date.flatten()],
        )?;
        if changed != 1 {
            return Err(Error::Conflict(
                "The task changed. Refresh it before editing.",
            ));
        }
        let task = task_by_id(&tx, id)?;
        history::task_edit(&tx, &current, &task, None, Editor::Human)?;
        tx.commit()?;
        Ok(task)
    }

    pub fn set_today_plan(
        &self,
        id: i64,
        expected_revision: i64,
        date: &str,
        planned: bool,
    ) -> Result<Task> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        validate_calendar_date(&tx, date)?;
        let current = task_by_id(&tx, id)?;
        let changed = tx.execute(
            &format!("UPDATE tasks SET planned_date = ?3, edit_revision = edit_revision + 1, updated_at = {NOW}
                      WHERE id = ?1 AND edit_revision = ?2 AND archived_at IS NULL AND status <> 'done'
                        AND (?3 IS NOT NULL OR planned_date = ?4)"),
            params![id, expected_revision, planned.then_some(date), date],
        )?;
        if changed != 1 {
            return Err(Error::Conflict(
                "The task or its plan changed. Refresh and try again.",
            ));
        }
        let task = task_by_id(&tx, id)?;
        history::task_edit(&tx, &current, &task, None, Editor::Human)?;
        tx.commit()?;
        Ok(task)
    }

    pub fn search_prerequisites(&self, id: i64, query: &str) -> Result<Vec<TaskReference>> {
        let query = optional(query, "Task search", 160)?;
        let number = query.trim_start_matches('#').parse::<i64>().ok();
        let connection = self.connect()?;
        let mut statement = connection.prepare(
            "SELECT t.id, t.title, t.status FROM tasks AS t
             WHERE t.id <> ?1 AND t.archived_at IS NULL
               AND NOT EXISTS (SELECT 1 FROM task_dependencies WHERE task_id = ?1 AND blocker_id = t.id)
               AND (t.id = ?3 OR instr(lower(t.title), lower(?2)) > 0)
             ORDER BY coalesce(t.id = ?3, 0) DESC, (t.status <> 'done') DESC, t.id DESC LIMIT 20",
        )?;
        Ok(statement
            .query_map(params![id, query, number], read_task_reference)?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn update_dependency(
        &self,
        id: i64,
        blocker_id: i64,
        action: DependencyAction,
    ) -> Result<TaskRelations> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = task_by_id(&tx, id)?;
        if !matches!(task.status, Status::Planned | Status::Ready) {
            return Err(Error::Conflict(
                "Prerequisites can only be changed before a task starts.",
            ));
        }
        match action {
            DependencyAction::Add => {
                if id == blocker_id {
                    return Err(Error::Conflict("A task cannot wait for itself."));
                }
                task_by_id(&tx, blocker_id)?;
                let circular = tx.query_row(
                    "WITH RECURSIVE prerequisites(id) AS (
                        SELECT ?2
                        UNION
                        SELECT d.blocker_id FROM task_dependencies AS d
                        JOIN prerequisites AS p ON d.task_id = p.id
                    ) SELECT EXISTS (SELECT 1 FROM prerequisites WHERE id = ?1)",
                    params![id, blocker_id],
                    |row| row.get::<_, bool>(0),
                )?;
                if circular {
                    return Err(Error::Conflict(
                        "This prerequisite would create a dependency cycle.",
                    ));
                }
                tx.execute(
                    "INSERT INTO task_dependencies (task_id, blocker_id) VALUES (?1, ?2)
                     ON CONFLICT (task_id, blocker_id) DO NOTHING",
                    params![id, blocker_id],
                )?;
            }
            DependencyAction::Remove => {
                tx.execute(
                    "DELETE FROM task_dependencies WHERE task_id = ?1 AND blocker_id = ?2",
                    params![id, blocker_id],
                )?;
            }
        }
        let relations = task_relations(&tx, id)?;
        tx.commit()?;
        Ok(relations)
    }

    pub fn advance_task(
        &self,
        id: i64,
        expected_revision: i64,
        action: TaskAction,
    ) -> Result<Task> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        Self::advance_in(&tx, id, expected_revision, action)?;
        let task = task_by_id(&tx, id)?;
        tx.commit()?;
        Ok(task)
    }

    fn advance_in(
        tx: &Connection,
        id: i64,
        expected_revision: i64,
        action: TaskAction,
    ) -> Result<()> {
        let task = task_by_id(tx, id)?;
        if task.archived_at.is_some() || task.edit_revision != expected_revision {
            return Err(Error::Conflict(
                "The task changed. Refresh it before moving it.",
            ));
        }
        let (status, kind) = match (action, task.status) {
            (TaskAction::Plan, Status::Ready) => (Status::Planned, "planned"),
            (TaskAction::MarkReady, Status::Planned) => {
                if task.criteria.is_empty() {
                    return Err(Error::Conflict(
                        "Add an acceptance criterion before making the task Ready.",
                    ));
                }
                (Status::Ready, "marked_ready")
            }
            (TaskAction::Start, Status::Planned | Status::Ready) => {
                ensure_unblocked(tx, id)?;
                (Status::InProgress, "manual_started")
            }
            (TaskAction::Complete, Status::InProgress) if task.agent.is_none() => {
                (Status::Done, "manual_completed")
            }
            _ => {
                return Err(Error::Conflict(
                    "This action is unavailable for the current task status.",
                ));
            }
        };
        tx.execute(
            &format!(
                "UPDATE tasks SET status = ?2, session_launch_id = NULL,
                 edit_revision = edit_revision + 1, updated_at = {NOW} WHERE id = ?1"
            ),
            params![id, status.key()],
        )?;
        insert_event(
            tx,
            id,
            Entry {
                kind,
                actor: "Human",
                note: "",
                data: None,
                request_id: None,
                claim_id: None,
            },
        )?;
        Ok(())
    }

    pub fn board(&self) -> Result<Vec<Lane>> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        board_lanes(
            &tx,
            None,
            &TaskFilters::default(),
            &HashMap::new(),
            BoardScope::Board,
        )
    }

    pub fn board_snapshot(
        &self,
        status: Option<Status>,
        filters: &TaskFilters,
        pages: &HashMap<Status, u16>,
        scope: BoardScope,
    ) -> Result<BoardSnapshot> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        let lanes = board_lanes(&tx, status, filters, pages, scope)?;
        Ok(BoardSnapshot {
            lanes,
            tags: tags::list(&tx, None)?,
            pending: dashboard::pending_counts(&tx)?,
            projects: list_projects_tx(&tx)?,
            agents: list_agents(&tx, scope)?,
        })
    }

    pub fn today_snapshot(
        &self,
        date: &str,
        filters: &TaskFilters,
        pages: &HashMap<DuePeriod, u16>,
    ) -> Result<DeadlineSnapshot<DueLane>> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        validate_calendar_date(&tx, date)?;
        let lanes = [
            DuePeriod::PlannedToday,
            DuePeriod::Overdue,
            DuePeriod::DueToday,
        ]
        .into_iter()
        .map(|period| {
            let count = usize::from(pages.get(&period).copied().unwrap_or(1).max(1));
            task_page(
                &tx,
                TaskSelection::Due { period, date },
                None,
                filters,
                PAGE_SIZE * count,
            )
            .map(|page| DueLane { period, page })
        })
        .collect::<Result<_>>()?;
        Ok(DeadlineSnapshot {
            lanes,
            tags: tags::list(&tx, None)?,
            pending: dashboard::pending_counts(&tx)?,
            projects: list_projects_tx(&tx)?,
            agents: list_agents(&tx, BoardScope::Board)?,
        })
    }

    pub fn week_tasks(&self, date: &str, filters: &TaskFilters) -> Result<Vec<WeekLane>> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        week_lanes(&tx, date, filters, &HashMap::new())
    }

    pub fn week_snapshot(
        &self,
        date: &str,
        filters: &TaskFilters,
        pages: &HashMap<String, u16>,
    ) -> Result<DeadlineSnapshot<WeekLane>> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        let lanes = week_lanes(&tx, date, filters, pages)?;
        Ok(DeadlineSnapshot {
            lanes,
            tags: tags::list(&tx, None)?,
            pending: dashboard::pending_counts(&tx)?,
            projects: list_projects_tx(&tx)?,
            agents: list_agents(&tx, BoardScope::Board)?,
        })
    }

    pub fn calendar_snapshot(
        &self,
        date: &str,
        filters: &TaskFilters,
        pages: u16,
    ) -> Result<CalendarSnapshot> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        validate_calendar_date(&tx, date)?;
        let days = tx
            .prepare(&format!(
                "SELECT t.due_date, count(*) FROM tasks AS t
             WHERE {OPEN_DEADLINES} AND {TASK_FILTERS_SQL}
               AND t.due_date BETWEEN date(:date, 'start of month')
                   AND coalesce(date(:date, 'start of month', '+1 month', '-1 day'), '9999-12-31')
             GROUP BY t.due_date ORDER BY t.due_date",
            ))?
            .query_map(
                named_params! {
                    ":date": date,
                    ":query": filters.query.as_deref().map(str::trim),
                    ":project_id": filters.project_id,
                    ":agent": filters.agent,
                    ":tag": filters.tag.as_deref().map(str::trim),
                },
                |row| {
                    Ok(CalendarDay {
                        date: row.get(0)?,
                        count: row.get(1)?,
                    })
                },
            )?
            .collect::<rusqlite::Result<_>>()?;
        let page = task_page(
            &tx,
            TaskSelection::Due {
                period: DuePeriod::DueToday,
                date,
            },
            None,
            filters,
            PAGE_SIZE * usize::from(pages.max(1)),
        )?;
        Ok(CalendarSnapshot {
            days,
            page,
            tags: tags::list(&tx, None)?,
            pending: dashboard::pending_counts(&tx)?,
            projects: list_projects_tx(&tx)?,
            agents: list_agents(&tx, BoardScope::Board)?,
        })
    }

    pub fn list_due_tasks(
        &self,
        date: &str,
        period: DuePeriod,
        before_id: Option<i64>,
        filters: &TaskFilters,
    ) -> Result<Page<TaskSummary>> {
        let connection = self.connect()?;
        validate_calendar_date(&connection, date)?;
        task_page(
            &connection,
            TaskSelection::Due { period, date },
            before_id,
            filters,
            PAGE_SIZE,
        )
    }

    pub fn list(&self, status: Status, before_id: Option<i64>) -> Result<Page<TaskSummary>> {
        self.list_board_tasks(status, before_id, &TaskFilters::default(), true)
    }

    pub fn list_board_tasks(
        &self,
        status: Status,
        before_id: Option<i64>,
        filters: &TaskFilters,
        include_blocked: bool,
    ) -> Result<Page<TaskSummary>> {
        task_page(
            &self.connect()?,
            TaskSelection::Lane {
                status,
                scope: BoardScope::Board,
                claimable_only: status == Status::Ready && !include_blocked,
            },
            before_id,
            filters,
            PAGE_SIZE,
        )
    }

    pub fn list_archived(
        &self,
        before_id: Option<i64>,
        filters: &TaskFilters,
    ) -> Result<Page<TaskSummary>> {
        task_page(
            &self.connect()?,
            TaskSelection::Lane {
                status: Status::Done,
                scope: BoardScope::Archive,
                claimable_only: false,
            },
            before_id,
            filters,
            PAGE_SIZE,
        )
    }

    pub fn archive_task(&self, id: i64) -> Result<Task> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = task_by_id(&tx, id)?;
        if task.archived_at.is_some() {
            return Ok(task);
        }
        batch::archive_tasks(&tx, &[id])?;
        let archived = task_by_id(&tx, id)?;
        tx.commit()?;
        Ok(archived)
    }

    pub fn archived_task_title(&self, id: i64, expected_revision: i64) -> Result<String> {
        require_archived_revision(&self.connect()?, id, expected_revision)
    }

    pub fn unarchive_task(&self, id: i64, expected_revision: i64) -> Result<Task> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        require_archived_revision(&tx, id, expected_revision)?;
        tx.execute(
            "UPDATE tasks SET archived_at = NULL, edit_revision = edit_revision + 1 WHERE id = ?1",
            [id],
        )?;
        let restored = task_by_id(&tx, id)?;
        tx.commit()?;
        Ok(restored)
    }

    pub fn delete_archived_task(&self, id: i64, expected_revision: i64) -> Result<()> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        require_archived_revision(&tx, id, expected_revision)?;
        // The original report remains available for review and its old revision can no longer convert it.
        tx.execute(
            "UPDATE defects SET task_id = NULL, resolution = NULL, edit_revision = edit_revision + 1 WHERE task_id = ?1",
            [id],
        )?;
        tx.execute("DELETE FROM task_events WHERE task_id = ?1", [id])?;
        tx.execute("DELETE FROM tasks WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn detail(&self, id: i64, before_event_id: Option<i64>) -> Result<TaskDetail> {
        self.detail_at_depth(id, before_event_id, 1, 0)
    }

    pub(crate) fn detail_at_depth(
        &self,
        id: i64,
        before_event_id: Option<i64>,
        activity_pages: u16,
        verification_pages: u16,
    ) -> Result<TaskDetail> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        let task = task_by_id(&tx, id)?;
        let latest_verification = task
            .latest_verification_id
            .map(|event_id| {
                tx.query_row(
                "SELECT id, kind, actor, note, data_json, created_at, verification_criteria_json, verification_brief_json
                 FROM task_events WHERE id = ?1",
                [event_id], read_event,
            )
            })
            .transpose()?;
        let earlier_verifications = latest_verification
            .as_ref()
            .filter(|_| verification_pages > 0)
            .map(|event| {
                event_page(
                    &tx,
                    id,
                    Some(event.id),
                    Some("agent_verification"),
                    VERIFICATION_PAGE_SIZE * usize::from(verification_pages),
                )
            })
            .transpose()?;
        let active_claim_event_id = active_claim_event_id(&tx, id)?;
        Ok(TaskDetail {
            recurrence: planning::recurrence(&tx, id)?,
            proposal: planning::proposal(&tx, id)?,
            attachments: attachments::list(&tx, Some(id), task.defect_id)?,
            active_claim_event_id,
            requirements_change: history::latest_change(&tx, active_claim_event_id)?,
            task,
            relations: task_relations(&tx, id)?,
            events: event_page(
                &tx,
                id,
                before_event_id,
                None,
                EVENT_PAGE_SIZE * usize::from(activity_pages.max(1)),
            )?,
            latest_verification,
            latest_return: latest_event_of_kind(&tx, id, "returned")?,
            latest_release: latest_event_of_kind(&tx, id, "released")?,
            earlier_verifications,
        })
    }

    pub fn verification_history(&self, id: i64, before_event_id: i64) -> Result<Page<TaskEvent>> {
        event_page(
            &self.connect()?,
            id,
            Some(before_event_id),
            Some("agent_verification"),
            VERIFICATION_PAGE_SIZE,
        )
    }

    pub fn claim(&self, id: i64, agent: &str, claim_id: &str) -> Result<Task> {
        let agent = required(agent.trim(), "Agent name", 120)?;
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
        ensure_unblocked(&tx, id)?;
        tx.execute(
            &format!(
                "UPDATE tasks SET status = 'in_progress', agent = ?2, claim_id = ?3,
                 session_launch_id = CASE WHEN session_url IS NOT NULL THEN session_launch_id END,
                 updated_at = {NOW} WHERE id = ?1"
            ),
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

    pub fn release_claim(&self, id: i64, claim_event_id: i64, reason: &str) -> Result<Task> {
        let reason = required(reason, "Release reason", 8_000)?;
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        task_by_id(&tx, id)?;
        if active_claim_event_id(&tx, id)? != Some(claim_event_id) {
            return Err(Error::Conflict(
                "The task or its claim changed. Refresh to see its current status.",
            ));
        }
        tx.execute(
            &format!("UPDATE tasks SET status = 'ready', agent = NULL, claim_id = NULL, updated_at = {NOW} WHERE id = ?1"),
            [id],
        )?;
        insert_event(
            &tx,
            id,
            Entry {
                kind: "released",
                actor: "Human",
                note: &reason,
                data: None,
                request_id: None,
                claim_id: None,
            },
        )?;
        let task = task_by_id(&tx, id)?;
        tx.commit()?;
        Ok(task)
    }

    pub fn verify(
        &self,
        id: i64,
        claim_id: &str,
        request_id: &str,
        verification: Verification,
    ) -> Result<Task> {
        self.verify_current(id, claim_id, request_id, verification, None)
    }

    pub fn verify_current(
        &self,
        id: i64,
        claim_id: &str,
        request_id: &str,
        verification: Verification,
        requirements_change_id: Option<i64>,
    ) -> Result<Task> {
        self.agent_write(
            id,
            claim_id,
            request_id,
            AgentUpdate::Verification(verification, requirements_change_id),
        )
    }

    fn agent_write(
        &self,
        id: i64,
        claim_id: &str,
        request_id: &str,
        mut update: AgentUpdate<'_>,
    ) -> Result<Task> {
        let claim_id = identifier(claim_id)?;
        let request_id = identifier(request_id)?;
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current = task_by_id(&tx, id)?;
        let agent = require_claim(&tx, &current, &claim_id)?;
        if let AgentUpdate::Verification(verification, _) = &mut update {
            verification.normalize()?;
        }
        let (kind, note, data) = match &update {
            AgentUpdate::Progress(note) => ("progress", *note, None),
            AgentUpdate::Verification(verification, _) => (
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
        if let AgentUpdate::Verification(result, change_id) = &update {
            let latest = history::latest_change(&tx, active_claim_event_id(&tx, id)?)?;
            if latest.map(|change| change.id) != *change_id {
                return Err(Error::Conflict(
                    "Requirements changed. Read get_task again, recheck all criteria, and pass requirements_change.id as requirements_change_id.",
                ));
            }
            result.validate_criteria(current.criteria.len())?;
        }
        let event_id = insert_event(&tx, id, entry)?;
        if let AgentUpdate::Verification(result, _) = update {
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
        apply_review(&tx, id, decision, &note, Editor::Human)?;
        let task = task_by_id(&tx, id)?;
        tx.commit()?;
        Ok(task)
    }
}

fn apply_review(
    tx: &Connection,
    id: i64,
    decision: Decision,
    note: &str,
    editor: Editor,
) -> Result<()> {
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
        tx,
        id,
        Entry {
            kind,
            actor: editor.name(),
            note,
            data: None,
            request_id: None,
            claim_id: None,
        },
    )?;
    Ok(())
}

fn read_task_reference(row: &rusqlite::Row<'_>) -> rusqlite::Result<TaskReference> {
    let status: String = row.get(2)?;
    Ok(TaskReference {
        id: row.get(0)?,
        title: row.get(1)?,
        status: status.parse().map_err(|error| column_error(2, error))?,
    })
}

fn task_relations(connection: &Connection, id: i64) -> Result<TaskRelations> {
    let mut statement = connection.prepare(
        "SELECT t.id, t.title, t.status, 0 AS relation
         FROM task_parents AS p JOIN tasks AS t ON t.id = p.parent_id WHERE p.child_id = ?1
         UNION ALL
         SELECT t.id, t.title, t.status, 1
         FROM task_parents AS p JOIN tasks AS t ON t.id = p.child_id WHERE p.parent_id = ?1
         UNION ALL
         SELECT t.id, t.title, t.status, 2
         FROM task_dependencies AS d JOIN tasks AS t ON t.id = d.blocker_id WHERE d.task_id = ?1
         ORDER BY relation, id",
    )?;
    let mut rows = statement.query([id])?;
    let mut relations = TaskRelations::default();
    while let Some(row) = rows.next()? {
        let task = read_task_reference(row)?;
        match row.get::<_, i64>(3)? {
            0 => relations.parent = Some(task),
            1 => relations.children.push(task),
            _ => relations.prerequisites.push(task),
        }
    }
    Ok(relations)
}

fn ensure_unblocked(connection: &Connection, id: i64) -> Result<()> {
    let blocked = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM unfinished_task_dependencies WHERE task_id = ?1)",
        [id],
        |row| row.get::<_, bool>(0),
    )?;
    if blocked {
        return Err(Error::Conflict(
            "Finish the prerequisite tasks before starting this task.",
        ));
    }
    Ok(())
}

fn validate_calendar_date(connection: &Connection, value: &str) -> Result<()> {
    let valid = connection.query_row(
        "SELECT length(?1) = 10 AND ?1 BETWEEN '0001-01-01' AND '9999-12-31' AND date(?1) IS ?1",
        [value],
        |row| row.get::<_, bool>(0),
    )?;
    if !valid {
        return Err(Error::Invalid(
            "Enter a valid date in YYYY-MM-DD format.".into(),
        ));
    }
    Ok(())
}

fn list_agents(connection: &Connection, scope: BoardScope) -> Result<Vec<String>> {
    let scope_filter = scope.archive_filter();
    Ok(connection.prepare(&format!(
        "SELECT DISTINCT agent FROM tasks WHERE {scope_filter} AND agent IS NOT NULL ORDER BY agent COLLATE NOCASE"
    ))?.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?)
}

fn board_lanes(
    connection: &Connection,
    status: Option<Status>,
    filters: &TaskFilters,
    pages: &HashMap<Status, u16>,
    scope: BoardScope,
) -> Result<Vec<Lane>> {
    let status = match scope {
        BoardScope::Board => status,
        BoardScope::Archive => Some(Status::Done),
    };
    Status::ALL
        .into_iter()
        .filter(|lane| status.is_none_or(|filter| filter == *lane))
        .map(|status| {
            let count = usize::from(pages.get(&status).copied().unwrap_or(1).max(1));
            task_page(
                connection,
                TaskSelection::Lane {
                    status,
                    scope,
                    claimable_only: false,
                },
                None,
                filters,
                PAGE_SIZE * count,
            )
            .map(|page| Lane { status, page })
        })
        .collect()
}

enum TaskSelection<'a> {
    Lane {
        status: Status,
        scope: BoardScope,
        claimable_only: bool,
    },
    Due {
        period: DuePeriod,
        date: &'a str,
    },
}

const TASK_SUMMARY_SQL: &str = "SELECT t.id, t.title, t.status, t.agent, verification.created_at, t.project_id, p.name, t.archived_at, t.priority,
             (SELECT json_group_array(json_object('id', blocker.id, 'title', blocker.title, 'status', blocker.status)
                                       ORDER BY blocker.id)
                FROM unfinished_task_dependencies AS blocker WHERE blocker.task_id = t.id), t.due_date,
             t.edit_revision, t.planned_date,
             (SELECT json_group_array(name ORDER BY name) FROM task_tags WHERE task_id = t.id),
             t.session_url IS NOT NULL,
             EXISTS(SELECT 1 FROM subtask_proposals WHERE parent_id=t.id AND decision IS NULL)
         FROM tasks AS t
         LEFT JOIN projects AS p ON p.id = t.project_id
         LEFT JOIN task_events AS verification
           ON t.status = 'in_review' AND verification.id = t.latest_verification_id";

fn read_task_summary(row: &rusqlite::Row<'_>) -> rusqlite::Result<TaskSummary> {
    let status: String = row.get(2)?;
    let waiting_on: String = row.get(9)?;
    let archived_at: Option<String> = row.get(7)?;
    let edit_revision = row.get(11)?;
    Ok(TaskSummary {
        tags: tags::read(row, 13)?,
        session_linked: row.get(14)?,
        has_proposal: row.get(15)?,
        id: row.get(0)?,
        title: row.get(1)?,
        status: status.parse().map_err(|error| column_error(2, error))?,
        agent: row.get(3)?,
        submitted_for_review_at: row.get(4)?,
        project_id: row.get(5)?,
        project: row.get(6)?,
        archived_revision: archived_at.as_ref().map(|_| edit_revision),
        archived_at,
        edit_revision,
        planned_date: row.get(12)?,
        priority: Priority::read(row, 8)?,
        due_date: row.get(10)?,
        waiting_on: serde_json::from_str(&waiting_on).map_err(|error| column_error(9, error))?,
    })
}

fn title_search(query: Option<&str>, label: &str) -> Result<(Option<String>, Option<i64>)> {
    let query = query
        .map(|text| optional(text.trim(), label, 160))
        .transpose()?
        .filter(|text| !text.is_empty());
    let number = query
        .as_deref()
        .and_then(|text| text.strip_prefix('#').unwrap_or(text).parse().ok());
    Ok((query, number))
}

fn project_tasks(
    connection: &Connection,
    project: &Project,
    before: Option<i64>,
    filters: &ProjectFilters,
) -> Result<(Page<TaskSummary>, i64)> {
    const MATCH: &str = "t.project_id = ?1 AND (?2 IS NULL OR t.status = ?2)
        AND (?3 IS NULL OR t.priority = ?3)
        AND (?4 IS NULL OR instr(lower(t.title), lower(?4)) > 0 OR t.id = ?5)
        AND (?6 IS NULL OR t.id IN (SELECT task_id FROM task_tags WHERE name = ?6))";
    let (query, number) = title_search(filters.task_query.as_deref(), "Task search")?;
    let status = filters.task_status.map(Status::key);
    let priority = filters.priority.map(|value| value as i64);
    let project_id = project.id;
    let tag = filters.tag.as_deref().map(str::trim);
    let count = if tag.is_none() && status.is_none() && priority.is_none() && query.is_none() {
        project.task_count
    } else {
        connection.query_row(
            &format!("SELECT COUNT(*) FROM tasks t WHERE {MATCH}"),
            params![project_id, status, priority, query, number, tag],
            |row| row.get(0),
        )?
    };
    let mut statement = connection.prepare(&format!(
        "{TASK_SUMMARY_SQL} WHERE {MATCH} AND t.id < coalesce(?7, 9223372036854775807)
         ORDER BY t.id DESC LIMIT ?8"
    ))?;
    let items = statement
        .query_map(
            params![
                project_id,
                status,
                priority,
                query,
                number,
                tag,
                before,
                (PROJECT_PAGE_SIZE + 1) as i64
            ],
            read_task_summary,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok((task_summary_page(items, PROJECT_PAGE_SIZE), count))
}

fn week_lanes(
    tx: &Connection,
    date: &str,
    filters: &TaskFilters,
    pages: &HashMap<String, u16>,
) -> Result<Vec<WeekLane>> {
    validate_calendar_date(tx, date)?;
    // Start at the previous Monday, including the supplied date if it is a Monday.
    let mut days = tx.prepare(
        "WITH offsets(days) AS (VALUES (0), (1), (2), (3), (4), (5), (6))
             SELECT date(?1, '-6 days', 'weekday 1', printf('+%d days', days))
             FROM offsets ORDER BY days",
    )?;
    let dates = days
        .query_map([date], |row| row.get::<_, Option<String>>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut lanes = Vec::new();
    for date in dates.into_iter().flatten() {
        let count = usize::from(pages.get(&date).copied().unwrap_or(1).max(1));
        let page = task_page(
            tx,
            TaskSelection::Due {
                period: DuePeriod::DueToday,
                date: &date,
            },
            None,
            filters,
            PAGE_SIZE * count,
        )?;
        if !page.items.is_empty() {
            lanes.push(WeekLane { date, page });
        }
    }
    Ok(lanes)
}

fn task_page(
    connection: &Connection,
    selection: TaskSelection<'_>,
    before_id: Option<i64>,
    filters: &TaskFilters,
    page_size: usize,
) -> Result<Page<TaskSummary>> {
    const PRIORITY_ORDER: (&str, &str) = (
        "(:before IS NULL OR (t.priority, t.id) < ((SELECT priority FROM tasks WHERE id = :before), :before))",
        PRIORITY_SORT,
    );
    let (selection_key, selection_filter, cursor_filter, order, claimable_only) = match selection {
        TaskSelection::Lane {
            status,
            scope,
            claimable_only,
        } => {
            let scope_filter = scope.archive_filter();
            let (cursor_filter, order) = match (scope, status) {
                (BoardScope::Board, Status::Ready) => (
                    "(:before IS NULL OR (t.priority,coalesce(t.board_position,t.id),t.id) < (SELECT priority,coalesce(board_position,id),id FROM tasks WHERE id=:before))",
                    "t.priority DESC, coalesce(t.board_position,t.id) DESC, t.id DESC",
                ),
                (BoardScope::Board, _) => (
                    "(:before IS NULL OR (coalesce(t.board_position,t.id),t.id) < (SELECT coalesce(board_position,id),id FROM tasks WHERE id=:before))",
                    "coalesce(t.board_position,t.id) DESC, t.id DESC",
                ),
                (BoardScope::Archive, _) => (
                    "(:before IS NULL OR (t.archived_at, t.id) < ((SELECT archived_at FROM tasks WHERE id = :before), :before))",
                    "t.archived_at DESC, t.id DESC",
                ),
            };
            (
                status.key(),
                format!("t.status = :selection AND {scope_filter}"),
                cursor_filter,
                order,
                claimable_only,
            )
        }
        TaskSelection::Due { period, date } => {
            let (cursor, order) = match period {
                DuePeriod::PlannedToday => PRIORITY_ORDER,
                DuePeriod::Overdue | DuePeriod::DueToday => (
                    "(:before IS NULL OR (t.due_date, -t.priority, -t.id) >
                        (SELECT due_date, -priority, -id FROM tasks WHERE id = :before))",
                    DEADLINE_SORT,
                ),
            };
            (date, period.filter(), cursor, order, false)
        }
    };
    let mut statement = connection.prepare(&format!(
        "{TASK_SUMMARY_SQL}
         WHERE {selection_filter} AND {cursor_filter} AND {TASK_FILTERS_SQL}
           AND (NOT :claimable OR NOT EXISTS (SELECT 1 FROM unfinished_task_dependencies WHERE task_id = t.id))
         ORDER BY {order} LIMIT :limit",
    ))?;
    let items = statement
        .query_map(
            named_params! {
                ":selection": selection_key,
                ":before": before_id,
                ":limit": (page_size + 1) as i64,
                ":query": filters.query.as_deref().map(str::trim),
                ":project_id": filters.project_id,
                ":agent": filters.agent,
                ":tag": filters.tag.as_deref().map(str::trim),
                ":claimable": claimable_only,
            },
            read_task_summary,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(task_summary_page(items, page_size))
}

fn task_summary_page(mut items: Vec<TaskSummary>, page_size: usize) -> Page<TaskSummary> {
    let has_more = items.len() > page_size;
    items.truncate(page_size);
    let next_before_id = if has_more {
        items.last().map(|item| item.id)
    } else {
        None
    };
    Page {
        items,
        next_before_id,
    }
}

fn event_page(
    connection: &Connection,
    task_id: i64,
    before_event_id: Option<i64>,
    kind: Option<&str>,
    page_size: usize,
) -> Result<Page<TaskEvent>> {
    let mut statement = connection.prepare(
        "SELECT id, kind, actor, note, data_json, created_at, verification_criteria_json, verification_brief_json FROM task_events
         WHERE task_id = ?1 AND id < ?2 AND (?3 IS NULL OR kind = ?3)
         ORDER BY id DESC LIMIT ?4",
    )?;
    let mut items = statement
        .query_map(
            params![
                task_id,
                before_event_id.unwrap_or(i64::MAX),
                kind,
                (page_size + 1) as i64
            ],
            read_event,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let has_more = items.len() > page_size;
    items.truncate(page_size);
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

fn latest_event_of_kind(connection: &Connection, id: i64, kind: &str) -> Result<Option<TaskEvent>> {
    Ok(connection.query_row(
        "SELECT id, kind, actor, note, data_json, created_at, verification_criteria_json, verification_brief_json FROM task_events
         WHERE task_id = ?1 AND kind = ?2 ORDER BY id DESC LIMIT 1",
        params![id, kind],
        read_event,
    ).optional()?)
}

fn active_claim_event_id(connection: &Connection, id: i64) -> Result<Option<i64>> {
    // The claim event's numeric ID identifies the assignment without exposing its Agent UUID.
    Ok(connection
        .query_row(
            "SELECT e.id FROM tasks AS t JOIN task_events AS e ON e.request_id = t.claim_id
         WHERE t.id = ?1 AND t.status = 'in_progress' AND e.task_id = t.id AND e.kind = 'claimed'",
            [id],
            |row| row.get(0),
        )
        .optional()?)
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
    Ok(replayed_task(connection, Some(task_id), entry)?.is_some())
}

fn replayed_task(
    connection: &Connection,
    task_id: Option<i64>,
    entry: &Entry<'_>,
) -> Result<Option<i64>> {
    let prior = connection
        .query_row(
            "SELECT task_id, (?2 IS NULL OR task_id = ?2) AND kind = ?3 AND actor = ?4 AND note = ?5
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
            |row| Ok((row.get(0)?, row.get::<_, bool>(1)?)),
        )
        .optional()?;
    match prior {
        None => Ok(None),
        Some((id, true)) => Ok(Some(id)),
        Some((_, false)) => Err(Error::Conflict(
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

// A pending agent draft already points to the old repository. Linked sessions
// keep their token so a retry can still return the original conversation.
fn expire_project_drafts(tx: &Connection, id: i64) -> Result<()> {
    tx.execute(
        "UPDATE tasks SET session_launch_id = NULL
         WHERE project_id = ?1 AND session_url IS NULL AND session_launch_id IS NOT NULL",
        [id],
    )?;
    Ok(())
}

fn ensure_project_exists(connection: &Connection, id: i64) -> Result<()> {
    let exists: Option<i64> = connection
        .query_row("SELECT id FROM projects WHERE id = ?1", [id], |row| {
            row.get(0)
        })
        .optional()?;
    if exists.is_none() {
        return Err(Error::ProjectNotFound(id));
    }
    Ok(())
}

fn ensure_unique_project_name(
    connection: &Connection,
    name: &str,
    exclude_id: Option<i64>,
) -> Result<()> {
    let duplicate: Option<i64> = connection
        .query_row(
            "SELECT id FROM projects WHERE name = ?1 COLLATE NOCASE AND (?2 IS NULL OR id != ?2)",
            params![name, exclude_id],
            |row| row.get(0),
        )
        .optional()?;
    if duplicate.is_some() {
        return Err(Error::Conflict("A project with this name already exists."));
    }
    Ok(())
}

fn list_projects_tx(connection: &Connection) -> Result<Vec<ProjectOverview>> {
    project_overviews(connection, None)
}

fn project_overviews(connection: &Connection, id: Option<i64>) -> Result<Vec<ProjectOverview>> {
    // Aggregate each relationship separately so a project's defects never multiply its tasks.
    let mut statement = connection.prepare(&format!(
        "SELECT p.id, p.name, p.repository, p.default_branch, p.notes, p.created_at, p.updated_at,
                COUNT(t.id), COUNT(*) FILTER (WHERE t.archived_at IS NULL AND t.status <> 'done'),
                COUNT(*) FILTER (WHERE {OPEN_DEADLINES} AND t.due_date < date('now', 'localtime')),
                coalesce(d.pending, 0), p.favorite, p.archived, COUNT(*) FILTER (WHERE t.status = 'done')
         FROM projects AS p
         LEFT JOIN tasks AS t ON t.project_id = p.id
         LEFT JOIN (SELECT project_id, COUNT(*) AS pending FROM defect_overview
                    WHERE project_id IS NOT NULL AND status = 'needs_review'
                      AND (?1 IS NULL OR project_id = ?1) GROUP BY project_id) AS d
           ON d.project_id = p.id
         WHERE ?1 IS NULL OR p.id = ?1
         GROUP BY p.id
         ORDER BY p.archived, p.favorite DESC, p.name COLLATE NOCASE, p.id",
    ))?;
    let items = statement
        .query_map([id], |row| {
            let project = read_project(row)?;
            Ok(ProjectOverview {
                repository_shortcuts: project.repository_shortcut_path().is_ok(),
                project,
                unfinished_count: row.get(8)?,
                overdue_count: row.get(9)?,
                pending_defect_count: row.get(10)?,
                favorite: row.get(11)?,
                archived: row.get(12)?,
                completed_count: row.get(13)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(items)
}

fn project_by_id(connection: &Connection, id: i64) -> Result<Project> {
    connection
        .query_row(
            "SELECT p.id, p.name, p.repository, p.default_branch, p.notes, p.created_at, p.updated_at,
                    (SELECT COUNT(*) FROM tasks AS t WHERE t.project_id = p.id) AS task_count
             FROM projects AS p
             WHERE p.id = ?1",
            [id],
            read_project,
        )
        .optional()?
        .ok_or(Error::ProjectNotFound(id))
}

fn read_project(row: &rusqlite::Row<'_>) -> rusqlite::Result<Project> {
    Ok(Project {
        id: row.get(0)?,
        name: row.get(1)?,
        repository: row.get(2)?,
        default_branch: row.get(3)?,
        notes: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
        task_count: row.get(7)?,
    })
}

fn require_archived_revision(
    connection: &Connection,
    id: i64,
    expected_revision: i64,
) -> Result<String> {
    let (archived, revision, title) = connection
        .query_row(
            "SELECT archived_at IS NOT NULL, edit_revision, title FROM tasks WHERE id = ?1",
            [id],
            |row| Ok((row.get::<_, bool>(0)?, row.get::<_, i64>(1)?, row.get(2)?)),
        )
        .optional()?
        .ok_or(Error::NotFound(id))?;
    if !archived {
        return Err(Error::Conflict(
            "Only archived tasks can be restored or deleted.",
        ));
    }
    if revision != expected_revision {
        return Err(Error::Conflict(
            "The archive record changed. Refresh it before continuing.",
        ));
    }
    Ok(title)
}

fn task_by_id(connection: &Connection, id: i64) -> Result<Task> {
    connection
        .query_row(
            "SELECT t.id, t.title, t.description, t.criteria_json, t.status, t.agent,
                t.latest_verification_id, t.created_at, t.updated_at,
                t.branch, t.pr_url, t.session_url, t.edit_revision, t.archived_at, t.source_url,
                p.id, p.name, p.repository, p.default_branch, p.notes, p.created_at, p.updated_at,
                (SELECT COUNT(*) FROM tasks AS pt WHERE pt.project_id = p.id), t.priority, t.due_date, d.id, t.planned_date,
                (SELECT json_group_array(name ORDER BY name) FROM task_tags WHERE task_id = t.id)
         FROM tasks AS t
         LEFT JOIN projects AS p ON p.id = t.project_id
         LEFT JOIN defects AS d ON d.task_id = t.id
         WHERE t.id = ?1",
            [id],
            read_task,
        )
        .optional()?
        .ok_or(Error::NotFound(id))
}

fn read_task(row: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    let criteria: String = row.get(3)?;
    let status: String = row.get(4)?;
    let source_url: Option<String> = row.get(14)?;
    let project_id: Option<i64> = row.get(15)?;
    let project = match project_id {
        Some(id) => Some(Project {
            id,
            name: row.get(16)?,
            repository: row.get(17)?,
            default_branch: row.get(18)?,
            notes: row.get(19)?,
            created_at: row.get(20)?,
            updated_at: row.get(21)?,
            task_count: row.get(22)?,
        }),
        None => None,
    };
    Ok(Task {
        tags: tags::read(row, 27)?,
        id: row.get(0)?,
        title: row.get(1)?,
        description: row.get(2)?,
        criteria: serde_json::from_str(&criteria).map_err(|error| column_error(3, error))?,
        status: status.parse().map_err(|error| column_error(4, error))?,
        priority: Priority::read(row, 23)?,
        due_date: row.get(24)?,
        planned_date: row.get(26)?,
        defect_id: row.get(25)?,
        agent: row.get(5)?,
        latest_verification_id: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
        context: TaskContext {
            branch: row.get(9)?,
            pr_url: row.get(10)?,
            session_url: row.get(11)?,
        },
        edit_revision: row.get(12)?,
        archived_at: row.get(13)?,
        source: source_url
            .as_deref()
            .map(source::SourceLink::parse)
            .transpose()
            .map_err(|error| column_error(14, error))?
            .map(|link| link.source()),
        project,
    })
}

fn read_event(row: &rusqlite::Row<'_>) -> rusqlite::Result<TaskEvent> {
    let kind: String = row.get(1)?;
    let data: Option<String> = if kind == "agent_verification" {
        row.get(4)?
    } else {
        None
    };
    let criteria: Option<String> = row.get(6)?;
    let brief: Option<String> = row.get(7)?;
    Ok(TaskEvent {
        verification_brief: brief
            .map(|text| serde_json::from_str(&text))
            .transpose()
            .map_err(|error| column_error(7, error))?,
        id: row.get(0)?,
        kind,
        actor: row.get(2)?,
        note: row.get(3)?,
        verification: data
            .map(|data| serde_json::from_str(&data))
            .transpose()
            .map_err(|error| column_error(4, error))?,
        created_at: row.get(5)?,
        verification_criteria: criteria
            .map(|criteria| serde_json::from_str(&criteria))
            .transpose()
            .map_err(|error| column_error(6, error))?,
    })
}

impl TaskDraft {
    fn validated(mut self, requires_criteria: bool) -> Result<Self> {
        self.title = required(self.title.trim(), "Title", 160)?;
        self.description = optional(&self.description, "Description", 16_000)?;
        if requires_criteria && self.criteria.is_empty() {
            return Err(Error::Invalid(
                "Add an acceptance criterion before making the task Ready.".into(),
            ));
        }
        if self.criteria.len() > 20 {
            return Err(Error::Invalid(
                "Enter at most 20 acceptance criteria.".into(),
            ));
        }
        for criterion in &mut self.criteria {
            *criterion = required(criterion.trim(), "Acceptance criterion", 1_000)?;
        }
        Ok(self)
    }
}

impl Project {
    fn check_version(&self, expected: Option<&str>) -> Result<()> {
        if expected.is_some_and(|value| value != self.updated_at) {
            return Err(Error::Conflict(
                "The project changed. Read it again before continuing.",
            ));
        }
        Ok(())
    }
}

impl ProjectDraft {
    fn validated(mut self) -> Result<Self> {
        self.name = required(self.name.trim(), "Project name", 120)?;
        self.repository = context_field(self.repository, "Repository", 2_000)?;
        self.default_branch = context_field(self.default_branch, "Default branch", 255)?;
        self.notes = optional(&self.notes, "Project notes", 4_000)?;
        if let Some(path) = self.repository.take() {
            self.repository = Some(if Path::new(&path).is_absolute() {
                path
            } else {
                markdown::web_link(&path).ok_or_else(|| {
                    Error::Invalid("Enter an absolute repository path or HTTP(S) URL.".into())
                })?
            });
        }
        Ok(self)
    }
}

impl TaskContext {
    fn validated(mut self) -> Result<Self> {
        self.branch = context_field(self.branch, "Branch", 255)?;
        self.pr_url = context_field(self.pr_url, "Pull request URL", 2_000)?;
        self.session_url = context_field(self.session_url, "Agent session URL", 2_000)?;
        if let Some(url) = &mut self.pr_url {
            *url = markdown::web_link(url)
                .ok_or_else(|| Error::Invalid("Enter an HTTP(S) pull request URL.".into()))?;
        }
        if let Some(url) = &mut self.session_url {
            *url = agents::validate_session_url(url)?;
        }
        Ok(self)
    }
}

fn context_field(value: Option<String>, label: &str, max: usize) -> Result<Option<String>> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(|text| required(text, label, max))
        .transpose()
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
    let text = if value.trim().is_empty() { "" } else { value };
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
