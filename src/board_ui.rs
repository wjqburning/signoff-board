use crate::{
    AttachmentChanges, BoardScope, BoardSnapshot, CodexLaunch, Defect, Error, Page, Priority,
    Result, Status, Store, Task, TaskContext, TaskDetail, TaskDraft, TaskEditOptions, TaskEvent,
    TaskFilters, TaskPlacement, TaskReference, TaskRelations, TaskSchedule, TaskSource,
    codex_chat_link, markdown, source::SourceLink,
};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    env,
    fmt::Write,
    fs::File,
    io::Read,
    path::Path,
    process::Stdio,
    sync::{LazyLock, Mutex},
    time::Duration,
};

const BOARD_HTML: &str = include_str!("../frontend/dist/board.html");
const MAX_UI_SOURCE_BYTES: u64 = 1024 * 1024;

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct CreateTask {
    attachments: Option<AttachmentChanges>,
    title: String,
    description: String,
    criteria: Vec<String>,
    project_id: Option<i64>,
    context: Option<TaskContext>,
    source_url: Option<String>,
    placement: Option<TaskPlacement>,
}

impl CreateTask {
    pub fn save(self, store: &Store) -> Result<Task> {
        store.create_task(
            TaskDraft {
                title: self.title,
                description: self.description,
                criteria: self.criteria,
            },
            self.project_id,
            self.context.unwrap_or_default(),
            self.source_url.as_deref(),
            self.placement.unwrap_or_default(),
            self.attachments.unwrap_or_default(),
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
pub struct BoardTaskDetail {
    pub recurrence: Option<crate::Recurrence>,
    pub proposal: Option<crate::Proposal>,
    pub attachments: Vec<crate::Attachment>,
    pub task: Task,
    pub relations: TaskRelations,
    pub raw_description: String,
    pub criteria_html: Vec<String>,
    pub events: Page<BoardEvent>,
    pub latest_verification: Option<BoardEvent>,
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
    #[serde(flatten)]
    event: TaskEvent,
    #[serde(skip_serializing_if = "Option::is_none")]
    verification_criteria_html: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    verification_description_html: Option<String>,
}

#[derive(Serialize)]
pub struct Source {
    pub html: String,
}

#[derive(Serialize)]
pub struct PrerequisiteChoices {
    pub items: Vec<TaskReference>,
}

pub fn preview_markdown(source: &str) -> Result<Source> {
    let source = crate::optional(source, "Markdown preview", 16_000)?;
    Ok(Source {
        html: markdown::to_html(&source),
    })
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

fn codex_chat_url(url: &str, prompt: Option<&str>) -> Result<url::Url> {
    let canonical = codex_chat_link(url)
        .ok_or_else(|| Error::Invalid("Enter a codex://threads/ chat link.".into()))?;
    let mut url = url::Url::parse(&canonical).expect("canonical Codex chat link");
    if let Some(prompt) = prompt {
        if prompt.trim().is_empty() {
            return Err(Error::Invalid("Enter a Codex draft prompt.".into()));
        }
        url.query_pairs_mut().append_pair("prompt", prompt);
    }
    Ok(url)
}

pub fn open_codex_chat(url: &str, prompt: Option<&str>) -> Result<CodexDraftOpened> {
    let url = codex_chat_url(url, prompt)?;
    open::that(url.as_str())
        .map_err(|error| Error::Invalid(format!("Could not open the Codex chat: {error}")))
        .map(|()| CodexDraftOpened { opened: true })
}

#[derive(Serialize)]
pub struct CodexDraftOpened {
    opened: bool,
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

pub fn start_codex_task(
    store: &Store,
    task_id: i64,
    expected_revision: i64,
    locale: BoardLocale,
) -> Result<CodexDraftOpened> {
    let launch = store.prepare_codex_launch(task_id, expected_revision)?;
    let url = codex_launch_url(&launch, locale)?;
    open::that(url.as_str())
        .map_err(|error| Error::Invalid(format!("Could not open a new Codex draft: {error}")))?;
    Ok(CodexDraftOpened { opened: true })
}

fn codex_launch_url(launch: &CodexLaunch, locale: BoardLocale) -> Result<url::Url> {
    let CodexLaunch { task, launch_id } = launch;
    let (instructions, description, criteria, full_brief) = match locale {
        BoardLocale::English => (
            format!(
                concat!(
                    "Work on Signoff Board task #{} — {}\n\n",
                    "Read this chat’s UUID from CODEX_THREAD_ID in your command environment. ",
                    "Call the Signoff Board MCP tool link_codex_session with task_id {}, launch_id {}, and thread_id set to that UUID. ",
                    "Stop if linking fails. Use the task returned by the tool as the current brief. ",
                    "Then claim the task through Signoff Board and record progress and verification there. Before verifying, refresh get_task and check for requirements_change. Include observed files, commits and tests in verification.\n"
                ),
                task.id, task.title, task.id, launch_id
            ),
            "Task description",
            "Acceptance criteria",
            "Use the full description and acceptance criteria from the MCP tool result.",
        ),
        BoardLocale::Chinese => (
            format!(
                concat!(
                    "处理 Signoff Board 任务 #{}：{}\n\n",
                    "从命令环境中的 CODEX_THREAD_ID 读取当前会话的 UUID。",
                    "调用 Signoff Board MCP 工具 link_codex_session，传入 task_id {}、launch_id {}，并将 thread_id 设为这个 UUID。",
                    "如果关联失败，请停止。以工具返回的任务内容为准。",
                    "然后通过 Signoff Board 领取任务、记录进度并提交验收。验收前重新调用 get_task，核对 requirements_change。提交验收时用 files、commits 和 tests 记录实际改动和测试结果。\n"
                ),
                task.id, task.title, task.id, launch_id
            ),
            "任务描述",
            "验收条件",
            "请从 MCP 工具的返回结果读取完整任务描述和验收条件。",
        ),
    };
    let mut prompt = format!(
        "{instructions}\n## {description}\n{}\n\n## {criteria}\n",
        task.description
    );
    for (index, criterion) in task.criteria.iter().enumerate() {
        writeln!(prompt, "{}. {criterion}", index + 1).expect("writing to String is infallible");
    }

    let workspace = match task
        .project
        .as_ref()
        .and_then(|project| project.repository.as_deref())
    {
        Some(repository) if Path::new(repository).is_absolute() => {
            if !Path::new(repository).is_dir() {
                return Err(Error::Invalid(
                    "The project’s local repository directory was not found. Update the project before starting Codex.".into(),
                ));
            }
            Some(("path", repository))
        }
        Some(repository) => Some(("originUrl", repository)),
        None => None,
    };
    let with_prompt = |prompt: &str| {
        let mut url = url::Url::parse("codex://new").expect("valid Codex deep link");
        if let Some((key, value)) = workspace {
            url.query_pairs_mut().append_pair(key, value);
        }
        url.query_pairs_mut().append_pair("prompt", prompt);
        url
    };
    let url = with_prompt(&prompt);
    // System URL launchers limit argument size. The link tool returns the full task.
    if url.as_str().len() > 24 * 1024 {
        return Ok(with_prompt(&format!("{instructions}\n{full_brief}")));
    }
    Ok(url)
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
        // WebViews share an origin even when they open different local boards.
        let path = store.path.canonicalize()?;
        let mut draft_scope = String::with_capacity(64);
        for byte in Sha256::digest(path.as_os_str().as_encoded_bytes()) {
            write!(draft_scope, "{byte:02x}").expect("formatting a string is infallible");
        }
        Ok(Self {
            store: store.clone(),
            connection: Mutex::new(store.connect()?),
            draft_scope,
        })
    }

    pub fn read(&self) -> Result<Revision> {
        // SQLite's data_version is comparable only on the same connection.
        let connection = self
            .connection
            .lock()
            .map_err(|_| Error::Conflict("Could not check for board updates."))?;
        let due = connection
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
        let revision = connection.pragma_query_value(None, "data_version", |row| row.get(0))?;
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
        recurrence,
        proposal,
        attachments,
        mut task,
        relations,
        events,
        latest_verification,
        latest_return,
        latest_release,
        requirements_change,
        active_claim_event_id,
        earlier_verifications,
    } = store.detail_at_depth(
        task_id,
        before_event_id,
        activity_pages.unwrap_or(1),
        verification_pages.unwrap_or(0),
    )?;
    let raw_description = std::mem::take(&mut task.description);
    task.description = markdown::to_html(&raw_description);
    let criteria_html = render_criteria(&task.criteria);
    Ok(BoardTaskDetail {
        recurrence,
        proposal,
        attachments,
        task,
        relations,
        raw_description,
        criteria_html,
        events: render_event_page(events),
        latest_verification: latest_verification.map(render_event),
        latest_return: latest_return.map(render_event),
        latest_release: latest_release.map(render_event),
        requirements_change,
        active_claim_event_id,
        earlier_verifications: earlier_verifications.map(render_event_page),
    })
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
        .map(|text| markdown::to_inline_html(text))
        .collect()
}

fn render_event(mut event: TaskEvent) -> BoardEvent {
    let verification_description_html = event
        .verification_brief
        .as_ref()
        .map(|brief| markdown::to_html(&brief.description));
    event.note = markdown::to_html(&event.note);
    if let Some(result) = &mut event.verification {
        for check in &mut result.checks {
            check.evidence = markdown::to_html(&check.evidence);
        }
        for reference in &mut result.references {
            *reference = markdown::to_html(reference);
        }
    }
    let verification_criteria_html = event.verification_criteria.as_deref().map(render_criteria);
    BoardEvent {
        event,
        verification_criteria_html,
        verification_description_html,
    }
}

#[cfg(all(test, feature = "mcp"))]
mod tests {
    use super::{BoardLocale, codex_chat_url, codex_launch_url, github_item};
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
        std::thread::scope(|scope| {
            scope.spawn(|| assert_ne!(a.read().unwrap().revision, old_a));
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
                .prepare_codex_launch(task.id, task.edit_revision)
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
        assert!(query["prompt"].contains(&launch.launch_id));
        let chinese = codex_launch_url(&launch, BoardLocale::Chinese).unwrap();
        let chinese: HashMap<_, _> = chinese.query_pairs().collect();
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
            linked.context.codex_url,
            Some(format!("codex://threads/{thread_id}"))
        );
        assert_eq!(linked.source.unwrap().url, source);
        assert!(matches!(
            store.prepare_codex_launch(task.id, linked.edit_revision),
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
        assert_eq!(claimed.context.codex_url, linked.context.codex_url);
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
                .prepare_codex_launch(task.id, revision)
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
        store.update_project(project.id, draft.clone()).unwrap();
        assert_eq!(prepare(), assigned);
        draft.repository = Some("https://github.com/example/other".into());
        store.update_project(project.id, draft).unwrap();
        assert_expired(&assigned);
        let moved = prepare();
        store.delete_project(project.id).unwrap();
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
            .prepare_codex_launch(task.id, task.edit_revision)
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
                .prepare_codex_launch(task.id, task.edit_revision)
                .is_err()
        );
        let second = store
            .prepare_codex_launch(task.id, edited.edit_revision)
            .unwrap();
        assert_ne!(first.launch_id, second.launch_id);
        store
            .claim(task.id, "Other Agent", &uuid::Uuid::new_v4().to_string())
            .unwrap();
        assert!(
            store
                .prepare_codex_launch(task.id, edited.edit_revision)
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
