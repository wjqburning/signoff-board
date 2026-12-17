mod task_actions;
use crate::{
    AttachmentChanges, BoardScope, BoardSnapshot, Defect, Error, Page, Priority, Result, Status,
    Store, Task, TaskContext, TaskDetail, TaskDraft, TaskEditOptions, TaskEvent, TaskFilters,
    TaskPlacement, TaskReference, TaskRelations, TaskSchedule, TaskSource, markdown,
    source::SourceLink,
};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    env,
    fs::File,
    io::Read,
    path::Path,
    process::Stdio,
    sync::{LazyLock, Mutex},
    time::Duration,
};
pub use task_actions::{AdvanceTask, EditCard, ReleaseClaim, Review, TodayPlan};

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct UpdateProject {
    pub project_id: i64,
    pub expected_updated_at: String,
    #[serde(flatten)]
    pub draft: crate::ProjectDraft,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ProjectVersion {
    pub project_id: i64,
    pub expected_updated_at: String,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct WorktreeQuery {
    pub project_id: i64,
    pub task_id: Option<i64>,
    pub page: u32,
}

impl WorktreeQuery {
    pub async fn check(self, store: Store) -> Result<crate::WorktreePage> {
        tokio::task::spawn_blocking(move || {
            store.worktree_status(self.project_id, self.task_id, self.page)
        })
        .await
        .map_err(|error| Error::Invalid(error.to_string()))?
    }
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct GitDeliveryQuery {
    pub task_id: i64,
    pub link_id: i64,
    pub verification_id: Option<i64>,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct AuditQuery {
    pub task_id: i64,
    pub link_id: i64,
    pub verification_id: i64,
}

impl AuditQuery {
    pub async fn check(self, store: Store) -> Result<crate::RoundAudit> {
        tokio::task::spawn_blocking(move || {
            store.audit_verification(self.task_id, self.link_id, self.verification_id)
        })
        .await
        .map_err(|error| Error::Invalid(error.to_string()))?
    }
}

impl GitDeliveryQuery {
    pub async fn check(self, store: Store) -> Result<crate::GitDeliveryCheck> {
        tokio::task::spawn_blocking(move || {
            store.check_git_delivery(self.task_id, self.link_id, self.verification_id)
        })
        .await
        .map_err(|error| Error::Invalid(error.to_string()))?
    }
}

const BOARD_HTML: &str = include_str!("../frontend/dist/board.html");
const MAX_UI_SOURCE_BYTES: u64 = 1024 * 1024;

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct CreateTask {
    card_request_id: Option<String>,
    attachments: Option<AttachmentChanges>,
    title: String,
    description: String,
    criteria: Vec<String>,
    project_id: Option<i64>,
    context: Option<TaskContext>,
    source_url: Option<String>,
    placement: Option<TaskPlacement>,
}

#[cfg(feature = "mcp")]
pub fn card_task(store: &Store, request_id: &str) -> Result<Option<i64>> {
    Ok(store.connect()?.query_row(
        "SELECT task_id FROM task_events WHERE request_id=?1 AND kind='created' AND actor='Human'",
        [crate::identifier(request_id)?], |row| row.get(0)
    ).optional()?)
}

impl CreateTask {
    pub fn save(self, store: &Store) -> Result<Task> {
        let draft = TaskDraft {
            title: self.title,
            description: self.description,
            criteria: self.criteria,
        };
        let attachments = self.attachments.unwrap_or_default();
        if let Some(id) = self.card_request_id {
            let placement = self.placement.unwrap_or_default();
            if matches!(placement.status, crate::InitialStatus::Ready) {
                return Err(Error::Invalid(
                    "Quick task cards can only save to Planning or the inbox.".into(),
                ));
            }
            if self.source_url.is_some()
                || !attachments.add.is_empty()
                || !attachments.remove.is_empty()
            {
                return Err(Error::Invalid(
                    "Quick task cards cannot include a source or attachments.".into(),
                ));
            }
            let id = crate::identifier(&id)?;
            return store.insert_task(
                draft,
                self.project_id,
                self.context.unwrap_or_default(),
                (None, Some((&id, crate::Editor::Human))),
                placement,
                attachments,
            );
        }
        store.create_task(
            draft,
            self.project_id,
            self.context.unwrap_or_default(),
            self.source_url.as_deref(),
            self.placement.unwrap_or_default(),
            attachments,
        )
    }
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct EditTask {
    tags: Option<Vec<String>>,
    attachments: Option<AttachmentChanges>,
    task_id: i64,
    expected_revision: i64,
    draft: Option<TaskDraft>,
    project_id: Option<i64>,
    context: TaskContext,
    priority: Option<Priority>,
    schedule: Option<TaskSchedule>,
}

impl EditTask {
    pub fn save(self, store: &Store) -> Result<Task> {
        store.edit_task(
            self.task_id,
            self.expected_revision,
            self.draft,
            self.project_id,
            self.context,
            TaskEditOptions {
                tags: self.tags,
                priority: self.priority,
                schedule: self.schedule,
                attachments: self.attachments.unwrap_or_default(),
            },
        )
    }
}

#[derive(Serialize)]
pub struct BoardDefect {
    #[serde(flatten)]
    pub defect: Defect,
    pub description_html: String,
}

impl From<Defect> for BoardDefect {
    fn from(defect: Defect) -> Self {
        let description_html = markdown::to_html(&defect.description);
        Self {
            defect,
            description_html,
        }
    }
}

#[derive(Serialize)]
pub struct BoardProjectSnapshot {
    #[serde(flatten)]
    snapshot: crate::ProjectSnapshot,
    notes_html: String,
}

impl From<crate::ProjectSnapshot> for BoardProjectSnapshot {
    fn from(snapshot: crate::ProjectSnapshot) -> Self {
        let notes_html = markdown::to_html(&snapshot.project.notes);
        Self {
            snapshot,
            notes_html,
        }
    }
}

#[derive(Serialize)]
struct ProposalText {
    description: String,
    criteria: Vec<String>,
}

impl From<&TaskDraft> for ProposalText {
    fn from(draft: &TaskDraft) -> Self {
        Self {
            description: markdown::to_html(&draft.description),
            criteria: render_criteria(&draft.criteria),
        }
    }
}

#[derive(Serialize)]
pub struct BoardTaskBatch {
    #[serde(flatten)]
    batch: crate::TaskBatch,
    proposal_html: Vec<ProposalText>,
}

impl From<crate::TaskBatch> for BoardTaskBatch {
    fn from(batch: crate::TaskBatch) -> Self {
        let proposal_html = batch
            .tasks
            .iter()
            .map(|task| ProposalText::from(&task.draft))
            .collect();
        Self {
            batch,
            proposal_html,
        }
    }
}

#[derive(Serialize)]
struct DeliveryNotes {
    dependencies: Vec<String>,
    outstanding_issues: Vec<String>,
}

#[derive(Serialize)]
pub struct BoardTaskDetail {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff_summary: Option<crate::HandoffSummary>,
    pub agent_activity: Option<crate::AgentActivity>,
    pub worktree_shortcuts: bool,
    pub git_links: Vec<crate::GitLink>,
    pub comments: Page<crate::TaskComment>,
    pub comments_since_verification: Option<usize>,
    pub recurrence: Option<crate::Recurrence>,
    pub proposal: Option<crate::Proposal>,
    proposal_html: Vec<ProposalText>,
    project_notes_html: String,
    pub attachments: Vec<crate::Attachment>,
    pub task: Task,
    pub relations: TaskRelations,
    pub raw_description: String,
    pub criteria_html: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub event_order: Vec<i64>,
    pub events: Page<BoardEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earlier_progress: Option<BoardEvent>,
    pub latest_verification: Option<BoardEvent>,
    pub return_items: Vec<String>,
    pub comparison: Option<crate::RoundComparison>,
    pub can_close_defect: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_return: Option<BoardEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_release: Option<BoardEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_claim_event_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requirements_change: Option<crate::RequirementsChange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earlier_verifications: Option<Page<BoardEvent>>,
}

#[derive(Serialize)]
pub struct BoardEvent {
    #[serde(skip_serializing_if = "Option::is_none")]
    checklist: Option<markdown::ProgressChecklist>,
    #[serde(skip_serializing_if = "Option::is_none")]
    verification_outcome: Option<crate::CheckOutcome>,
    #[serde(flatten)]
    event: TaskEvent,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tests_html: Vec<String>,
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    delivery_notes_html: HashMap<i64, DeliveryNotes>,
    #[serde(skip_serializing_if = "Option::is_none")]
    verification_criteria_html: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    verification_description_html: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    execution_description_html: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    execution_criteria_html: Option<Vec<String>>,
}

#[derive(Serialize)]
pub struct Source {
    pub html: String,
}

#[derive(Serialize)]
pub struct PrerequisiteChoices {
    pub items: Vec<TaskReference>,
}

#[derive(Serialize)]
pub struct RecordLabel {
    label: Option<String>,
}

pub fn record_label(store: &Store, target: &str) -> Result<RecordLabel> {
    let (kind, id) = markdown::record_link(target)
        .ok_or_else(|| Error::Invalid("Invalid record reference.".into()))?;
    let sql = match kind {
        markdown::Record::Task => "SELECT title FROM tasks WHERE id=?1",
        markdown::Record::Defect => "SELECT title FROM defects WHERE id=?1",
        markdown::Record::Attachment => "SELECT name FROM attachments WHERE id=?1",
    };
    Ok(RecordLabel {
        label: store
            .connect()?
            .query_row(sql, [id], |row| row.get(0))
            .optional()?,
    })
}

#[derive(Serialize)]
pub struct DiagramChunk {
    script: &'static str,
    next_offset: Option<usize>,
}

// Keep the renderer out of normal board loads and below host response limits.
pub fn diagram_source(offset: usize) -> Result<DiagramChunk> {
    static SCRIPT: &str = include_str!("../frontend/dist/mermaid.min.js");
    if offset >= SCRIPT.len() || !SCRIPT.is_char_boundary(offset) {
        return Err(Error::Invalid("Invalid diagram offset.".into()));
    }
    let end = SCRIPT.floor_char_boundary(offset + 192 * 1024);
    Ok(DiagramChunk {
        script: &SCRIPT[offset..end],
        next_offset: (end < SCRIPT.len()).then_some(end),
    })
}

pub fn preview_markdown(source: &str) -> Result<markdown::DraftPreview> {
    let source = crate::optional(source, "Markdown preview", 16_000)?;
    Ok(markdown::draft_preview(&source))
}

#[derive(Serialize)]
pub struct SourcePreview {
    source: TaskSource,
    repository: Option<String>,
    title: Option<String>,
    description: Option<String>,
    notice: Option<&'static str>,
}

#[derive(Deserialize)]
struct GithubItem {
    title: String,
    body: Option<String>,
    html_url: String,
}

static GITHUB: LazyLock<std::result::Result<reqwest::Client, reqwest::Error>> =
    LazyLock::new(|| {
        reqwest::Client::builder()
            .user_agent("Signoff-Board")
            .timeout(Duration::from_secs(4))
            .redirect(reqwest::redirect::Policy::none())
            .build()
    });

async fn github_item(endpoint: &str) -> std::result::Result<GithubItem, &'static str> {
    let mut response = GITHUB
        .as_ref()
        .map_err(|_| "GitHub preview is unavailable.")?
        .get(endpoint)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2026-03-10")
        .send()
        .await
        .map_err(|_| "Could not reach GitHub. You can still fill in the task.")?;
    if !response.status().is_success() {
        return Err("GitHub did not provide a public preview. You can still fill in the task.");
    }
    const MAX_PREVIEW: usize = 512 * 1024;
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Could not read the GitHub preview.")?
    {
        if chunk.len() > MAX_PREVIEW - bytes.len() {
            return Err("The GitHub response is too large to preview.");
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| "GitHub returned an unreadable preview.")
}

async fn github_item_with_cli(api_path: &str) -> Option<GithubItem> {
    // Use the user's existing gh session. Keep credentials inside gh and pin the host.
    let mut candidates = vec!["gh"];
    if cfg!(target_os = "macos") {
        candidates.extend(["/opt/homebrew/bin/gh", "/usr/local/bin/gh"]);
    }
    for executable in candidates {
        let request = tokio::process::Command::new(executable)
            .args([
                "api",
                "--hostname",
                "github.com",
                "--method",
                "GET",
                api_path,
                "--jq",
                "{title, body: ((.body // \"\")[:16001]), html_url}",
            ])
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .output();
        match tokio::time::timeout(Duration::from_secs(4), request).await {
            Ok(Err(error)) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Ok(Ok(output)) if output.status.success() => {
                return serde_json::from_slice(&output.stdout).ok();
            }
            _ => return None,
        }
    }
    None
}

pub async fn preview_task_source(url: &str) -> Result<SourcePreview> {
    let link = SourceLink::parse(url)?;
    let mut preview = SourcePreview {
        source: link.source(),
        repository: None,
        title: None,
        description: None,
        notice: None,
    };
    if let SourceLink::Github {
        owner,
        repo,
        number,
        pull_request,
    } = link
    {
        preview.repository = Some(format!("https://github.com/{owner}/{repo}"));
        let resource = if pull_request { "pulls" } else { "issues" };
        let api_path = format!("repos/{owner}/{repo}/{resource}/{number}");
        let item = match github_item(&format!("https://api.github.com/{api_path}")).await {
            Ok(item) => Ok(item),
            Err(notice) => github_item_with_cli(&api_path).await.ok_or(notice),
        };
        match item {
            Ok(item) => {
                // An Issue endpoint can return a PR. Prefer its canonical web URL.
                if let Ok(canonical @ SourceLink::Github { .. }) = SourceLink::parse(&item.html_url)
                {
                    preview.source = canonical.source();
                }
                preview.title = Some(item.title.trim().chars().take(160).collect());
                if let Some(body) = item.body {
                    if body.chars().count() > 16_000 {
                        preview.notice = Some(
                            "The preview includes the first 16,000 characters of the GitHub description.",
                        );
                    }
                    preview.description = Some(body.chars().take(16_000).collect());
                }
            }
            Err(notice) => preview.notice = Some(notice),
        }
    }
    Ok(preview)
}

#[derive(Clone, Copy, Default, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub enum BoardLocale {
    #[default]
    #[serde(rename = "en")]
    English,
    #[serde(rename = "zh-CN")]
    Chinese,
}

pub struct BoardRevision {
    store: Store,
    connection: Mutex<Connection>,
    draft_scope: String,
}

#[derive(Serialize)]
pub struct Revision {
    revision: i64,
    draft_scope: String,
}

impl BoardRevision {
    pub fn new(store: &Store) -> Result<Self> {
        Ok(Self {
            store: store.clone(),
            connection: Mutex::new(store.connect()?),
            draft_scope: crate::sha256_hex(store.board_scope_hash()?),
        })
    }

    // Cards need the draft namespace without triggering recurring task generation.
    pub fn draft_scope(&self) -> &str {
        &self.draft_scope
    }

    // SQLite's data_version is comparable only on the same connection.
    fn connection(&self) -> Result<std::sync::MutexGuard<'_, Connection>> {
        self.connection
            .lock()
            .map_err(|_| Error::Conflict("Could not check for board updates."))
    }

    pub fn read(&self) -> Result<Revision> {
        let due = self
            .connection()?
            .query_row(
                "SELECT date('now','localtime') WHERE EXISTS
              (SELECT 1 FROM recurrences WHERE next_on <= date('now','localtime'))",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        if let Some(today) = due {
            self.store.generate_due(&today)?;
        }
        self.read_only()
    }

    // A visible conversation card must not schedule recurring tasks.
    pub fn read_only(&self) -> Result<Revision> {
        let revision = self
            .connection()?
            .pragma_query_value(None, "data_version", |row| row.get(0))?;
        Ok(Revision {
            revision,
            draft_scope: self.draft_scope.clone(),
        })
    }
}

pub fn source() -> Result<Source> {
    let Some(path) = env::var_os("SIGNOFF_BOARD_UI_SOURCE") else {
        return Ok(Source {
            html: BOARD_HTML.to_owned(),
        });
    };
    let path = Path::new(&path);
    if !path.is_absolute() {
        return Err(Error::Invalid(
            "SIGNOFF_BOARD_UI_SOURCE must be an absolute path.".into(),
        ));
    }
    let mut html = String::new();
    File::open(path)
        .and_then(|file| file.take(MAX_UI_SOURCE_BYTES + 1).read_to_string(&mut html))
        .map_err(|error| {
            Error::Invalid(format!(
                "Could not read board UI {}: {error}",
                path.display()
            ))
        })?;
    if html.len() as u64 > MAX_UI_SOURCE_BYTES {
        return Err(Error::Invalid("Board UI source exceeds 1 MiB.".into()));
    }
    Ok(Source { html })
}

pub fn snapshot(
    store: &Store,
    status: Option<Status>,
    filters: Option<TaskFilters>,
    lane_pages: Option<HashMap<Status, u16>>,
    scope: Option<BoardScope>,
) -> Result<BoardSnapshot> {
    store.board_snapshot(
        status,
        &filters.unwrap_or_default(),
        &lane_pages.unwrap_or_default(),
        scope.unwrap_or_default(),
    )
}

pub fn task_detail(
    store: &Store,
    task_id: i64,
    before_event_id: Option<i64>,
    activity_pages: Option<u16>,
    verification_pages: Option<u16>,
) -> Result<BoardTaskDetail> {
    let TaskDetail {
        mut handoff_summary,
        agent_activity,
        git_links,
        comments,
        comments_since_verification,
        recurrence,
        proposal,
        attachments,
        mut task,
        relations,
        event_order,
        events,
        earlier_progress,
        latest_verification,
        return_items,
        mut comparison,
        can_close_defect,
        latest_return,
        latest_release,
        requirements_change,
        active_claim_event_id,
        earlier_verifications,
    } = store
        .detail_at_depth(
            task_id,
            before_event_id,
            activity_pages.unwrap_or(1),
            verification_pages.unwrap_or(0),
        )?
        .deduplicate_events();
    if let Some(delta) = &mut comparison {
        for entry in &mut delta.previous_evidence {
            entry.evidence = markdown::to_html(&entry.evidence);
        }
    }
    let raw_description = std::mem::take(&mut task.description);
    task.description = markdown::to_html(&raw_description);
    let criteria_html = render_criteria(&task.criteria);
    let project_notes_html = task
        .project
        .as_ref()
        .map(|p| markdown::to_html(&p.notes))
        .unwrap_or_default();
    let proposal_html = proposal
        .iter()
        .flat_map(|p| &p.children)
        .map(|child| ProposalText::from(&child.draft))
        .collect();
    // Only the first page knows which progress update is current. A later
    // verification may have pushed that update out of the visible timeline.
    let mut claim = active_claim_event_id.filter(|_| before_event_id.is_none());
    let mut activity = |event: TaskEvent| {
        if event.kind == "progress" && claim.take().is_some_and(|id| event.id > id) {
            let (note, checklist) = markdown::progress_html(&event.note);
            render_with_note(event, note, checklist)
        } else {
            render_event(event)
        }
    };
    let events = Page {
        items: events.items.into_iter().map(&mut activity).collect(),
        next_before_id: events.next_before_id,
    };
    let comments = render_comments(comments);
    if let Some(summary) = &mut handoff_summary {
        summary.body = comments
            .items
            .iter()
            .find(|comment| comment.id == summary.comment_id)
            .map_or_else(
                || markdown::to_html(&summary.body),
                |comment| comment.body.clone(),
            );
    }
    Ok(BoardTaskDetail {
        handoff_summary,
        agent_activity,
        project_notes_html,
        proposal_html,
        worktree_shortcuts: cfg!(target_os = "macos"),
        git_links,
        comments,
        comments_since_verification,
        recurrence,
        proposal,
        attachments,
        task,
        relations,
        raw_description,
        criteria_html,
        event_order,
        events,
        earlier_progress: earlier_progress.map(activity),
        latest_verification: latest_verification.map(render_event),
        return_items: render_entries(&return_items),
        comparison,
        can_close_defect,
        latest_return: latest_return.map(render_event),
        latest_release: latest_release.map(render_event),
        requirements_change,
        active_claim_event_id,
        earlier_verifications: earlier_verifications.map(render_event_page),
    })
}

pub fn render_comments(mut page: Page<crate::TaskComment>) -> Page<crate::TaskComment> {
    for comment in &mut page.items {
        comment.body = markdown::to_html(&comment.body);
        if let Some(quote) = &mut comment.reference {
            quote.excerpt = markdown::excerpt(&quote.excerpt, 240);
        }
    }
    page
}

pub fn verification_history(
    store: &Store,
    task_id: i64,
    before_event_id: i64,
) -> Result<Page<BoardEvent>> {
    store
        .verification_history(task_id, before_event_id)
        .map(render_event_page)
}

fn render_event_page(page: Page<TaskEvent>) -> Page<BoardEvent> {
    Page {
        items: page.items.into_iter().map(render_event).collect(),
        next_before_id: page.next_before_id,
    }
}

fn render_criteria(criteria: &[String]) -> Vec<String> {
    criteria
        .iter()
        .map(|text| {
            if text.contains(['\n', '\r']) {
                markdown::to_html(text)
            } else {
                markdown::to_inline_html(text)
            }
        })
        .collect()
}

fn render_entries(entries: &[String]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| markdown::to_html(entry))
        .collect()
}

fn render_event(event: TaskEvent) -> BoardEvent {
    let note = markdown::to_html(&event.note);
    render_with_note(event, note, None)
}

fn render_with_note(
    mut event: TaskEvent,
    note: String,
    checklist: Option<markdown::ProgressChecklist>,
) -> BoardEvent {
    let verification_description_html = event
        .verification_brief
        .as_ref()
        .map(|brief| markdown::to_html(&brief.description));
    event.note = note;
    for observation in &mut event.environment_observations {
        if let Some(evidence) = &mut observation.update.evidence {
            *evidence = markdown::to_html(evidence);
        }
    }
    for entry in &mut event.delivery_reports {
        entry.report.markdown = markdown::to_html(&entry.report.markdown);
    }
    let mut tests_html = Vec::new();
    let mut delivery_notes_html = HashMap::new();
    if let Some(result) = &mut event.verification {
        for response in &mut result.responses {
            response.note = markdown::to_html(&response.note);
        }
        tests_html = render_entries(&result.tests);
        for item in &result.deliveries {
            delivery_notes_html.insert(
                item.link_id,
                DeliveryNotes {
                    dependencies: render_entries(&item.dependencies),
                    outstanding_issues: render_entries(&item.outstanding_issues),
                },
            );
        }
        for check in &mut result.checks {
            let evidence = check.evidence_mut();
            *evidence = markdown::to_html(evidence);
        }
        result.references = render_entries(&result.references);
    }
    let verification_criteria_html = event.verification_criteria.as_deref().map(render_criteria);
    BoardEvent {
        checklist,
        verification_outcome: event
            .verification
            .as_ref()
            .map(crate::Verification::outcome),
        execution_description_html: event
            .execution_snapshot
            .as_ref()
            .map(|s| markdown::to_html(&s.description)),
        execution_criteria_html: event
            .execution_snapshot
            .as_ref()
            .map(|s| render_criteria(&s.criteria)),
        event,
        tests_html,
        delivery_notes_html,
        verification_criteria_html,
        verification_description_html,
    }
}

#[cfg(all(test, feature = "mcp"))]
mod tests {
    use super::{BoardLocale, github_item};
    use crate::agents::codex::{codex_chat_url, codex_launch_url};
    use crate::{Error, ProjectDraft, Store, TaskContext, TaskDraft};
    use std::{
        collections::HashMap,
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };

    #[test]
    fn polling_two_views_generates_one_copy_and_updates_both_revisions() {
        use crate::{Cadence, PlanningAction, Recurrence, Status};
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("scheduled.sqlite3")).unwrap();
        let seed = store.create("daily", "", vec!["check".into()]).unwrap();
        let a = super::BoardRevision::new(&store).unwrap();
        let b = super::BoardRevision::new(&store).unwrap();
        let old_a = a.read().unwrap().revision;
        let old_b = b.read().unwrap().revision;
        let today = store
            .connect()
            .unwrap()
            .query_row("SELECT date('now','localtime')", [], |r| r.get(0))
            .unwrap();
        store
            .plan(PlanningAction::Repeat {
                task_id: seed.id,
                expected_revision: seed.edit_revision,
                rule: Some(Recurrence {
                    cadence: Cadence::Daily,
                    next_on: today,
                }),
            })
            .unwrap();
        let card_revision = a.read_only().unwrap().revision;
        assert_ne!(card_revision, old_a);
        assert!(store.list(Status::Planned, None).unwrap().items.is_empty());
        std::thread::scope(|scope| {
            scope.spawn(|| assert_ne!(a.read().unwrap().revision, card_revision));
            scope.spawn(|| assert_ne!(b.read().unwrap().revision, old_b));
        });
        a.read().unwrap();
        assert_eq!(store.list(Status::Planned, None).unwrap().items.len(), 1);
    }

    #[test]
    fn draft_scope_is_stable_per_board_and_does_not_expose_its_path() {
        let directory = tempfile::tempdir().unwrap();
        let scope = |name: &str| {
            let store = Store::open(directory.path().join(name)).unwrap();
            super::BoardRevision::new(&store)
                .unwrap()
                .read()
                .unwrap()
                .draft_scope
        };
        let first = scope("first.sqlite3");
        assert_eq!(first, scope("first.sqlite3"));
        assert_ne!(first, scope("second.sqlite3"));
        assert_eq!(first.len(), 64);
        assert!(first.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }

    #[test]
    fn retry_draft_keeps_the_original_chat_and_encodes_only_the_prompt() {
        let chat = "codex://threads/0193bc53-78d1-7e9b-81dd-8628596d1e1b";
        let prompt = "继续修正 #4\n\nRead latest_return.note & verify.";
        let draft = codex_chat_url(chat, Some(prompt)).unwrap();
        let mut target = draft.clone();
        target.set_query(None);
        assert_eq!(target.as_str(), chat);
        let fields: Vec<_> = draft.query_pairs().collect();
        assert_eq!(fields, [("prompt".into(), prompt.into())]);
        assert_eq!(codex_chat_url(chat, None).unwrap().as_str(), chat);
        assert!(codex_chat_url(chat, Some(" ")).is_err());
        assert!(codex_chat_url("codex://new", Some(prompt)).is_err());
        assert!(codex_chat_url(&format!("{chat}?prompt=other"), Some(prompt)).is_err());
    }

    #[test]
    fn multiline_criteria_keep_one_number_and_safe_markdown() {
        let items = vec![
            "**first**\n\n- test\n- <script>bad()</script>".into(),
            "next".into(),
        ];
        let html = super::render_criteria(&items);
        assert_eq!(html.len(), 2);
        assert!(html[0].contains("<ul>"));
        assert!(!html[0].contains("<script>"));
        assert_eq!(
            crate::markdown::numbered_criteria(&items),
            "1. **first**\n    \n    - test\n    - <script>bad()</script>\n2. next"
        );
    }

    #[test]
    fn codex_draft_prefills_the_task_and_links_the_chat_once() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("board.sqlite3");
        let store = Store::open(&database).unwrap();
        let draft = TaskDraft {
            title: "Review & test".into(),
            description: "说明\n\n   ```sh\n cargo test\n   ```\n".into(),
            criteria: vec!["检查 ✅".into(), "Check every result".into()],
        };
        let project = store
            .create_project(ProjectDraft {
                name: "Local workspace".into(),
                repository: Some(directory.path().to_string_lossy().into_owned()),
                ..ProjectDraft::default()
            })
            .unwrap();
        let source = "https://github.com/example/board/issues/42";
        let task = store
            .create_task(
                draft.clone(),
                Some(project.id),
                TaskContext::default(),
                Some(source),
                Default::default(),
                Default::default(),
            )
            .unwrap();
        let prepare = || {
            store
                .prepare_agent_launch(task.id, task.edit_revision)
                .unwrap()
        };
        let launch = prepare();
        assert_eq!(prepare().launch_id, launch.launch_id);
        let url = codex_launch_url(&launch, BoardLocale::English).unwrap();
        assert_eq!(url.scheme(), "codex");
        assert_eq!(url.host_str(), Some("new"));
        let query: HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(query["path"], directory.path().to_str().unwrap());
        assert!(query["prompt"].contains(&draft.description));
        assert!(query["prompt"].contains("1. 检查 ✅\n2. Check every result"));
        let prompt = &query["prompt"];
        assert!(prompt.contains(&format!("edit_revision is {}", task.edit_revision)));
        assert!(prompt.find("get_task").unwrap() < prompt.find("link_codex_session").unwrap());
        assert!(!prompt.contains("patch_delivery_environments"));
        assert_eq!(prompt.matches("requirements_change").count(), 1);
        assert!(prompt.contains(&format!("get_task with task_id {}.", task.id)));
        assert!(prompt.contains("changes.has_more"));
        assert!(query["prompt"].contains(&launch.launch_id));
        let chinese = codex_launch_url(&launch, BoardLocale::Chinese).unwrap();
        let chinese: HashMap<_, _> = chinese.query_pairs().collect();
        assert!(chinese["prompt"].contains(&format!("task_id {} 调用 get_task", task.id)));
        assert!(chinese["prompt"].contains("## 任务描述"));
        assert!(chinese["prompt"].contains("## 验收条件\n1. 检查 ✅"));
        assert!(chinese["prompt"].contains(&draft.description));
        assert!(chinese["prompt"].contains(&launch.launch_id));

        let reopened = Store::open(database).unwrap();
        let thread_id = "0193bc53-78d1-7e9b-81dd-8628596d1e1b";
        let linked = reopened
            .link_codex_session(task.id, &launch.launch_id, thread_id)
            .unwrap();
        assert_eq!(
            linked.context.session_url,
            Some(format!("codex://threads/{thread_id}"))
        );
        assert_eq!(linked.source.unwrap().url, source);
        assert!(matches!(
            store.prepare_agent_launch(task.id, linked.edit_revision),
            Err(Error::Conflict(_))
        ));
        let claimed = store
            .claim(task.id, "Codex", &uuid::Uuid::new_v4().to_string())
            .unwrap();
        assert!(
            store
                .link_codex_session(task.id, &launch.launch_id, thread_id)
                .is_ok()
        );
        assert!(
            store
                .link_codex_session(
                    task.id,
                    &launch.launch_id,
                    &uuid::Uuid::new_v4().to_string()
                )
                .is_err()
        );
        assert_eq!(claimed.context.session_url, linked.context.session_url);
    }

    #[test]
    fn pending_codex_draft_expires_when_the_workspace_changes() {
        use crate::{BatchAction, BatchTasks, TaskVersion};

        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("board.sqlite3")).unwrap();
        let task = store.create("Workspace", "", vec!["Check".into()]).unwrap();
        let mut draft = ProjectDraft {
            name: "Board".into(),
            repository: Some("https://github.com/example/board".into()),
            ..ProjectDraft::default()
        };
        let project = store.create_project(draft.clone()).unwrap();
        let prepare = || {
            let revision = store.detail(task.id, None).unwrap().task.edit_revision;
            store
                .prepare_agent_launch(task.id, revision)
                .unwrap()
                .launch_id
        };
        let assert_expired = |id: &str| {
            let thread = uuid::Uuid::new_v4().to_string();
            assert!(matches!(
                store.link_codex_session(task.id, id, &thread),
                Err(Error::Conflict(_))
            ));
        };
        let original = prepare();
        store
            .batch_tasks(BatchTasks {
                tasks: vec![TaskVersion {
                    task_id: task.id,
                    expected_revision: task.edit_revision,
                }],
                action: BatchAction::SetProject {
                    project_id: project.id,
                },
            })
            .unwrap();
        assert_expired(&original);
        let assigned = prepare();
        draft.notes = "Notes only".into();
        let project = store
            .update_project(project.id, &project.updated_at, draft.clone())
            .unwrap();
        assert_eq!(prepare(), assigned);
        draft.repository = Some("https://github.com/example/other".into());
        let project = store
            .update_project(project.id, &project.updated_at, draft)
            .unwrap();
        assert_expired(&assigned);
        let moved = prepare();
        store
            .delete_project(project.id, &project.updated_at)
            .unwrap();
        assert_expired(&moved);
    }

    #[test]
    fn old_codex_drafts_cannot_link_after_edits_or_claims() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("board.sqlite3")).unwrap();
        let draft = TaskDraft {
            title: "Long description".into(),
            description: "检查".repeat(8_000),
            criteria: vec!["Check the full brief.".into()],
        };
        let project = store
            .create_project(ProjectDraft {
                name: "Board".into(),
                repository: Some("https://github.com/example/board".into()),
                ..ProjectDraft::default()
            })
            .unwrap();
        let context = TaskContext::default();
        let task = store
            .create_task(
                draft.clone(),
                Some(project.id),
                context.clone(),
                None,
                Default::default(),
                Default::default(),
            )
            .unwrap();
        let first = store
            .prepare_agent_launch(task.id, task.edit_revision)
            .unwrap();
        let url = codex_launch_url(&first, BoardLocale::English).unwrap();
        let query: HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(query["originUrl"], "https://github.com/example/board");
        assert!(query["prompt"].contains(
            "Use the full description and acceptance criteria from the MCP tool result."
        ));
        let edited = store
            .edit_task(
                task.id,
                task.edit_revision,
                Some(draft),
                Some(project.id),
                context,
                Default::default(),
            )
            .unwrap();
        let thread_id = uuid::Uuid::new_v4().to_string();
        assert!(
            store
                .link_codex_session(task.id, &first.launch_id, &thread_id)
                .is_err()
        );
        assert!(
            store
                .prepare_agent_launch(task.id, task.edit_revision)
                .is_err()
        );
        let second = store
            .prepare_agent_launch(task.id, edited.edit_revision)
            .unwrap();
        assert_ne!(first.launch_id, second.launch_id);
        store
            .claim(task.id, "Other Agent", &uuid::Uuid::new_v4().to_string())
            .unwrap();
        assert!(
            store
                .prepare_agent_launch(task.id, edited.edit_revision)
                .is_err()
        );
        assert!(
            store
                .link_codex_session(task.id, &second.launch_id, &thread_id)
                .is_err()
        );
    }

    #[tokio::test]
    async fn github_preview_reads_the_title_and_raw_markdown() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&socket);
            let mut line = String::new();
            loop {
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
                line.clear();
            }
            let body = r#"{"title":"Preview request","body":"- **Check** output","html_url":"https://github.com/example/board/pull/42"}"#;
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let data = github_item(&format!("http://{address}/repos/example/board/pulls/42"))
            .await
            .unwrap();
        assert_eq!(data.title, "Preview request");
        assert_eq!(data.body.as_deref(), Some("- **Check** output"));
        assert_eq!(data.html_url, "https://github.com/example/board/pull/42");
        server.join().unwrap();
    }
}
