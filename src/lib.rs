pub mod agents;
mod attachments;
#[cfg(feature = "mcp")]
pub use attachments::evidence::{Evidence, EvidenceRequest};
#[cfg(any(feature = "desktop", feature = "mcp", test))]
pub mod backups;
mod claims;
mod dependencies;
mod projects;
mod reviews;
mod task_details;
mod task_lifecycle;
mod task_writes;
use claims::{active_claim_event_id, insert_event, replayed_event, require_claim};
use dependencies::{ensure_unblocked, read_task_reference, task_relations};
use projects::{
    PROJECT_FIELDS, PROJECT_TASK_COUNT, ensure_project_exists, project_by_id, project_overviews,
    read_project,
};
use reviews::{apply_review, detach_defect, eligible_retest};
use task_details::{EVENT_COLUMNS, latest_event_of_kind, read_event, task_by_id};
mod batch;
mod board_queries;
#[cfg(any(feature = "desktop", feature = "mcp"))]
pub mod board_ui;
mod comments;
mod comparison;
#[cfg(any(feature = "desktop", feature = "mcp"))]
pub mod reports;
pub use comparison::{EvidenceChange, PreviousEvidence, RoundComparison};
mod dashboard;
mod defects;
mod delivery;
pub use delivery::environments::{
    DeploymentStatus, EnvironmentRecord, EnvironmentState, EnvironmentUpdate, MergeStatus,
};
pub use delivery::reports::{DeliveryReport, ReportKind, ReportRecord, ReportReminder};
pub use delivery::updates::{EnvironmentBatch, EnvironmentObservation, EnvironmentResult};
pub use delivery::{CiRun, CiStatus, GitDelivery, PushStatus};
#[cfg(any(feature = "mcp", test))]
pub mod follow_up;
mod git_links;
#[cfg(feature = "mcp")]
pub use git_links::agent::{GitResult, GitSession, TaskGit};
#[cfg(feature = "mcp")]
pub use git_links::document::{ProjectDocument, ProjectDocumentRequest};
pub use git_links::status::WorktreePage;
pub use git_links::{GitDeliveryCheck, GitLink, GitSummary, GitWorktree, GitWorktrees, RoundAudit};
#[cfg(feature = "mcp")]
pub mod health;
mod history;
mod management;
pub mod markdown;
pub mod mcp_audit;
#[cfg(all(test, feature = "mcp"))]
mod mcp_performance;
#[cfg(any(feature = "desktop", feature = "mcp"))]
pub mod mcp_sessions;
mod migrations;
#[cfg(any(test, all(feature = "desktop", target_os = "macos")))]
pub mod notifications;
mod planning;
mod preparation;
mod project_setup;
mod requirements;
pub use preparation::PrepareTask;
pub use requirements::AgentTaskEdit;
pub mod prompts;
mod search;
mod source;
mod tags;
pub mod task_graph;
#[cfg(any(feature = "desktop", feature = "mcp"))]
pub mod transfer;
mod verification;
pub mod watchlist;
pub use verification::{
    CheckOutcome, CriterionResult, DefectRetest, FeedbackResponse, Verification,
};

pub use attachments::{Attachment, AttachmentChanges, AttachmentContent, SavedAttachment, Upload};
pub use batch::{BatchAction, BatchResult, BatchTasks, TaskVersion};
pub use comments::{
    CommentDraft, CommentReceipt, CommentReference, HandoffStamp, HandoffSummary, TaskComment,
};
pub use dashboard::{
    AgentActivity, AgentState, AgentStatus, DashboardGroup, DashboardPages, DashboardSnapshot,
    DashboardView, PendingCounts, QueueItem, QueueKey, QueueKind, QueueQuery, RecentTaskEvent,
    ReviewQueue,
};
pub use defects::matching::{DuplicateCandidate, MatchReason};
pub use defects::{
    Defect, DefectAction, DefectDraft, DefectQuery, DefectStatus, DefectSummary, Severity,
};
pub use history::{Change, Edit, EditTarget, Field, RequirementsChange};
pub use management::{DefectPatch, Editor, ProjectPatch, TaskPatch};
pub use planning::batches::{TaskBatch, TaskBatchInput};
pub use planning::{
    Cadence, PlanningAction, Proposal, ProposalInput, ProposedTask, Recurrence, RepositoryApp,
    TaskTemplate, TemplateAction, TemplateList,
};
pub use search::{SearchHit, SearchResults};
pub use source::{SourceKind, TaskSource};

use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    str::FromStr,
    time::Duration,
};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

const MAX_CRITERIA: usize = 20;
const PAGE_SIZE: usize = 50;
const PROJECT_PAGE_SIZE: usize = 12;
const EVENT_PAGE_SIZE: usize = 50;
const VERIFICATION_PAGE_SIZE: usize = 10;
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";
// Project timestamps are also concurrency tokens. Consecutive writes can share a clock tick.
const NEXT_PROJECT_UPDATE: &str = "max(strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), strftime('%Y-%m-%dT%H:%M:%fZ',updated_at,'+0.001 seconds'))";
const OPEN_DEADLINES: &str =
    "t.archived_at IS NULL AND t.status <> 'done' AND t.due_date IS NOT NULL";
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
    Canceled,
}

impl Status {
    pub const ALL: [Self; 6] = [
        Self::Planned,
        Self::Ready,
        Self::InProgress,
        Self::InReview,
        Self::Done,
        Self::Canceled,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Ready => "ready",
            Self::InProgress => "in_progress",
            Self::InReview => "in_review",
            Self::Done => "done",
            Self::Canceled => "canceled",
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
    Inbox,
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
    #[serde(default)]
    pub priority: Priority,
    pub parent_task_id: Option<i64>,
    pub due_date: Option<String>,
    pub planned_date: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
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

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum TaskAction {
    Plan,
    MarkReady,
    Start,
    Complete,
    Cancel {
        reason: String,
        expected_event_id: Option<i64>,
    },
    Reopen,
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
    #[serde(default)]
    pub target_environments: Vec<String>,
    /// Default Git target branch keyed by exact target environment name.
    #[serde(default)]
    pub environment_branches: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    #[serde(default)]
    pub task_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ProjectDraft {
    pub name: String,
    pub repository: Option<String>,
    pub default_branch: Option<String>,
    #[serde(default)]
    pub target_environments: Vec<String>,
    /// Default Git target branch keyed by exact target environment name.
    #[serde(default)]
    pub environment_branches: BTreeMap<String, String>,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub in_inbox: bool,
    pub requires_launch_id: bool,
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
    pub notes_excerpt: String,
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
    Inbox,
    Archive,
}

impl BoardScope {
    fn lane_filter(self) -> &'static str {
        match self {
            Self::Board => "archived_at IS NULL AND t.id NOT IN (SELECT task_id FROM task_inbox)",
            Self::Inbox => "t.id IN (SELECT task_id FROM task_inbox)",
            Self::Archive => "archived_at IS NOT NULL",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskSummary {
    pub in_inbox: bool,
    pub requires_launch_id: bool,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

pub struct VerificationReceipt {
    pub task: Task,
    pub verification_id: i64,
    pub unanswered_items: Vec<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerificationBrief {
    #[serde(skip_serializing)]
    pub(crate) last_comment_id: Option<i64>,
    pub title: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskEvent {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress_state: Option<ProgressState>,
    pub id: i64,
    pub kind: String,
    pub actor: String,
    pub note: String,
    pub verification: Option<Verification>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_snapshot: Option<TaskDraft>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub delivery_environments: Vec<EnvironmentRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub delivery_reports: Vec<ReportRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub environment_observations: Vec<EnvironmentObservation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub delivery_reminders: Vec<ReportReminder>,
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

impl<T> Page<T> {
    // Queries fetch one extra row. The cursor must refer to the last visible row.
    fn from_rows(mut items: Vec<T>, limit: usize, id: impl FnOnce(&T) -> i64) -> Self {
        let next_before_id = if items.len() > limit {
            items.truncate(limit);
            items.last().map(id)
        } else {
            None
        };
        Self {
            items,
            next_before_id,
        }
    }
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
    pub planned: Option<CalendarMarker>,
    pub due: Option<CalendarMarker>,
}

/// First task by priority for one date field, plus the full filtered count.
#[derive(Serialize)]
pub struct CalendarMarker {
    pub id: i64,
    pub title: String,
    pub edit_revision: i64,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff_summary: Option<HandoffSummary>,
    pub agent_activity: Option<AgentActivity>,
    pub git_links: Vec<GitLink>,
    pub comments: Page<TaskComment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comments_since_verification: Option<usize>,
    pub recurrence: Option<Recurrence>,
    pub proposal: Option<Proposal>,
    pub attachments: Vec<Attachment>,
    pub task: Task,
    #[serde(default)]
    pub relations: TaskRelations,
    /// Event IDs in timeline order when entries are shared with the review or return panels.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub event_order: Vec<i64>,
    pub events: Page<TaskEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earlier_progress: Option<TaskEvent>,
    pub latest_verification: Option<TaskEvent>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub return_items: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparison: Option<RoundComparison>,
    #[serde(default)]
    pub can_close_defect: bool,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Approve,
    ApproveAndClose,
    Return,
}

#[derive(Clone, Debug)]
pub struct Store {
    path: PathBuf,
    #[cfg(feature = "mcp")]
    audit: Option<std::sync::Arc<mcp_audit::Operation>>,
}

struct Entry<'a> {
    kind: &'a str,
    actor: &'a str,
    note: &'a str,
    data: Option<&'a str>,
    request_id: Option<&'a str>,
    claim_id: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ProgressState {
    #[default]
    Running,
    WaitingInput,
    Blocked,
    Failed,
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
            #[cfg(feature = "mcp")]
            audit: None,
        };
        let mut connection = store.connect()?;
        migrations::apply(&mut connection)?;
        // Independent desktop and MCP processes read committed changes while another writer is active.
        connection.pragma_update(None, "journal_mode", "WAL")?;
        Ok(store)
    }

    // Drafts and agent checkpoints can outlive a process or move between hosts.
    // Keep them scoped to the same local board without exposing its path.
    fn board_scope_hash(&self) -> Result<Sha256> {
        let path = self.path.canonicalize()?;
        Ok(Sha256::new().chain_update(path.as_os_str().as_encoded_bytes()))
    }

    fn connect(&self) -> Result<Connection> {
        let connection = Connection::open(&self.path)?;
        connection.busy_timeout(Duration::from_secs(3))?;
        connection.pragma_update(None, "foreign_keys", true)?;
        #[cfg(all(test, feature = "mcp"))]
        let connection = mcp_performance::observe(connection)?;
        #[cfg(feature = "mcp")]
        if let Some(operation) = &self.audit {
            operation.attach(&connection)?;
        }
        Ok(connection)
    }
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

impl TaskDraft {
    fn validated(mut self, requires_criteria: bool) -> Result<Self> {
        self.title = required(self.title.trim(), "Title", 160)?;
        self.description = optional(&self.description, "Description", 16_000)?;
        if requires_criteria && self.criteria.is_empty() {
            return Err(Error::Invalid(
                "Add an acceptance criterion before making the task Ready.".into(),
            ));
        }
        if self.criteria.len() > MAX_CRITERIA {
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

fn read_enum<T: serde::de::DeserializeOwned>(
    row: &rusqlite::Row<'_>,
    index: usize,
) -> rusqlite::Result<T> {
    let text: String = row.get(index)?;
    let value = serde::de::value::StrDeserializer::<serde::de::value::Error>::new(&text);
    T::deserialize(value).map_err(|error| column_error(index, error))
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

fn sha256_hex(digest: Sha256) -> String {
    use std::fmt::Write as _;
    let mut hash = String::with_capacity(64);
    for byte in digest.finalize().iter() {
        write!(hash, "{byte:02x}").expect("formatting a string is infallible");
    }
    hash
}
