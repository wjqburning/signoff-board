#[path = "desktop/agent_setup.rs"]
mod agent_setup;
use signoff_board::agents::{self, codex};
use signoff_board::backups::{BackupAction, BackupReply, Backups};
use signoff_board::{
    AttachmentChanges, AttachmentContent, BoardScope, BoardSnapshot, CalendarSnapshot, CardChanges,
    DashboardPages, DashboardSnapshot, DeadlineSnapshot, Decision, DefectAction, DefectDraft,
    DefectQuery, DefectSummary, DependencyAction, DueLane, DuePeriod, Page, Project, ProjectDraft,
    ProjectFilters, SavedAttachment, SearchResults, Status, Store, Task, TaskAction, TaskFilters,
    TaskRelations, TaskSummary, WeekLane, board_ui, markdown,
};
use std::collections::HashMap;
use tauri::{State, Theme, WebviewWindow, WebviewWindowBuilder};

// Both hosts submit the same flat JSON object.
fn parse_request<T: serde::de::DeserializeOwned>(
    request: &tauri::ipc::Request<'_>,
) -> Result<T, String> {
    let tauri::ipc::InvokeBody::Json(body) = request.body() else {
        return Err("Expected a JSON request body.".into());
    };
    T::deserialize(body).map_err(|error| error.to_string())
}

#[cfg(target_os = "macos")]
#[path = "mac_notifications.rs"]
mod mac_notifications;

#[cfg(target_os = "macos")]
#[tauri::command]
async fn ui_notifications(
    store: State<'_, Store>,
    service: State<'_, std::sync::Arc<mac_notifications::Notifications>>,
    enabled: Option<bool>,
    locale: String,
) -> Result<Option<&'static str>, String> {
    let store = store.inner().clone();
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.configure(&store, enabled, &locale))
        .await
        .map_err(|error| error.to_string())?
        .map(Some)
        .map_err(|error| error.to_string())
}

#[cfg(not(target_os = "macos"))]
#[tauri::command]
fn ui_notifications() -> Option<&'static str> {
    None
}

#[tauri::command]
fn ui_set_window_theme(window: WebviewWindow, theme: Option<Theme>) -> Result<(), String> {
    window.set_theme(theme).map_err(|error| error.to_string())
}

#[tauri::command(async)]
fn ui_board_source() -> Result<board_ui::Source, String> {
    board_ui::source().map_err(|error| error.to_string())
}

#[tauri::command(async)]
fn ui_preview_markdown(source: String) -> Result<board_ui::Source, String> {
    board_ui::preview_markdown(&source).map_err(|error| error.to_string())
}

#[tauri::command(async)]
fn ui_board_revision(
    revision: State<'_, board_ui::BoardRevision>,
) -> Result<board_ui::Revision, String> {
    revision.read().map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_board_snapshot(
    store: State<'_, Store>,
    status: Option<Status>,
    filters: Option<TaskFilters>,
    lane_pages: Option<HashMap<Status, u16>>,
    scope: Option<BoardScope>,
) -> Result<BoardSnapshot, String> {
    board_ui::snapshot(&store, status, filters, lane_pages, scope)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_project_snapshot(
    store: State<'_, Store>,
    project_id: i64,
    before_task: Option<i64>,
    before_defect: Option<i64>,
    filters: Option<ProjectFilters>,
) -> Result<signoff_board::ProjectSnapshot, String> {
    store
        .project_snapshot(
            project_id,
            before_task,
            before_defect,
            &filters.unwrap_or_default(),
        )
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_dashboard_snapshot(
    store: State<'_, Store>,
    date: String,
    pages: Option<DashboardPages>,
) -> Result<DashboardSnapshot, String> {
    store
        .dashboard_snapshot(&date, &pages.unwrap_or_default())
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_today_snapshot(
    store: State<'_, Store>,
    date: String,
    filters: Option<TaskFilters>,
    pages: Option<HashMap<DuePeriod, u16>>,
) -> Result<DeadlineSnapshot<DueLane>, String> {
    store
        .today_snapshot(
            &date,
            &filters.unwrap_or_default(),
            &pages.unwrap_or_default(),
        )
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_week_snapshot(
    store: State<'_, Store>,
    date: String,
    filters: Option<TaskFilters>,
    pages: Option<HashMap<String, u16>>,
) -> Result<DeadlineSnapshot<WeekLane>, String> {
    store
        .week_snapshot(
            &date,
            &filters.unwrap_or_default(),
            &pages.unwrap_or_default(),
        )
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_calendar_snapshot(
    store: State<'_, Store>,
    date: String,
    filters: Option<TaskFilters>,
    pages: Option<u16>,
) -> Result<CalendarSnapshot, String> {
    store
        .calendar_snapshot(&date, &filters.unwrap_or_default(), pages.unwrap_or(1))
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_list_defects(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<Page<DefectSummary>, String> {
    let query: DefectQuery = parse_request(&request)?;
    store.list_defects(query).map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_read_attachment(
    store: State<'_, Store>,
    attachment_id: i64,
    limit: usize,
) -> Result<AttachmentContent, String> {
    store
        .read_attachment(attachment_id, limit)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_export_attachment(
    store: State<'_, Store>,
    attachment_id: i64,
) -> Result<SavedAttachment, String> {
    store
        .export_attachment(attachment_id)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_get_defect(store: State<'_, Store>, defect_id: i64) -> Result<board_ui::BoardDefect, String> {
    store
        .get_defect(defect_id)
        .map(board_ui::BoardDefect::from)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_create_defect(
    store: State<'_, Store>,
    draft: DefectDraft,
    attachments: Option<AttachmentChanges>,
) -> Result<board_ui::BoardDefect, String> {
    store
        .create_defect(draft, attachments.unwrap_or_default())
        .map(board_ui::BoardDefect::from)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_edit_defect(
    store: State<'_, Store>,
    defect_id: i64,
    expected_revision: i64,
    draft: DefectDraft,
    attachments: Option<AttachmentChanges>,
) -> Result<board_ui::BoardDefect, String> {
    store
        .edit_defect(
            defect_id,
            expected_revision,
            draft,
            attachments.unwrap_or_default(),
        )
        .map(board_ui::BoardDefect::from)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_defect_action(
    store: State<'_, Store>,
    defect_id: i64,
    expected_revision: i64,
    action: DefectAction,
) -> Result<board_ui::BoardDefect, String> {
    store
        .act_on_defect(defect_id, expected_revision, action)
        .map(board_ui::BoardDefect::from)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_convert_defect(
    store: State<'_, Store>,
    defect_id: i64,
    expected_revision: i64,
) -> Result<Task, String> {
    store
        .convert_defect(defect_id, expected_revision)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_list_due_tasks(
    store: State<'_, Store>,
    date: String,
    period: DuePeriod,
    before_id: Option<i64>,
    filters: Option<TaskFilters>,
) -> Result<Page<TaskSummary>, String> {
    store
        .list_due_tasks(&date, period, before_id, &filters.unwrap_or_default())
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_list_archived(
    store: State<'_, Store>,
    before_id: Option<i64>,
    filters: Option<TaskFilters>,
) -> Result<Page<TaskSummary>, String> {
    store
        .list_archived(before_id, &filters.unwrap_or_default())
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_archive_task(store: State<'_, Store>, task_id: i64) -> Result<Task, String> {
    store
        .archive_task(task_id)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_unarchive_task(
    store: State<'_, Store>,
    task_id: i64,
    expected_revision: i64,
) -> Result<Task, String> {
    store
        .unarchive_task(task_id, expected_revision)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_delete_archived_task(
    store: State<'_, Store>,
    task_id: i64,
    expected_revision: i64,
) -> Result<serde_json::Value, String> {
    store
        .delete_archived_task(task_id, expected_revision)
        .map(|()| serde_json::json!({ "deleted": true }))
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_start_agent_task(
    store: State<'_, Store>,
    task_id: i64,
    expected_revision: i64,
    locale: Option<board_ui::BoardLocale>,
    mode: agents::LaunchMode,
) -> Result<agents::Handoff, String> {
    agents::start_agent_task(
        &store,
        task_id,
        expected_revision,
        locale.unwrap_or_default(),
        mode,
    )
    .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn list_tasks(
    store: State<'_, Store>,
    status: Status,
    before_id: Option<i64>,
    filters: Option<TaskFilters>,
    include_blocked: Option<bool>,
) -> Result<Page<TaskSummary>, String> {
    store
        .list_board_tasks(
            status,
            before_id,
            &filters.unwrap_or_default(),
            include_blocked.unwrap_or(true),
        )
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_search_prerequisites(
    store: State<'_, Store>,
    task_id: i64,
    query: String,
) -> Result<board_ui::PrerequisiteChoices, String> {
    store
        .search_prerequisites(task_id, &query)
        .map(|items| board_ui::PrerequisiteChoices { items })
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_update_dependency(
    store: State<'_, Store>,
    task_id: i64,
    blocker_id: i64,
    action: DependencyAction,
) -> Result<TaskRelations, String> {
    store
        .update_dependency(task_id, blocker_id, action)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_get_task(
    store: State<'_, Store>,
    task_id: i64,
    before_event_id: Option<i64>,
    activity_pages: Option<u16>,
    verification_pages: Option<u16>,
) -> Result<board_ui::BoardTaskDetail, String> {
    board_ui::task_detail(
        &store,
        task_id,
        before_event_id,
        activity_pages,
        verification_pages,
    )
    .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_edit_history(
    store: State<'_, Store>,
    target: signoff_board::EditTarget,
    before_id: Option<i64>,
) -> Result<Page<signoff_board::Edit>, String> {
    store
        .edit_history(target, before_id)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_verification_history(
    store: State<'_, Store>,
    task_id: i64,
    before_event_id: i64,
) -> Result<Page<board_ui::BoardEvent>, String> {
    board_ui::verification_history(&store, task_id, before_event_id)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_create_project(
    store: State<'_, Store>,
    name: String,
    repository: Option<String>,
    default_branch: Option<String>,
    notes: Option<String>,
) -> Result<Project, String> {
    store
        .create_project(ProjectDraft {
            name,
            repository,
            default_branch,
            notes: notes.unwrap_or_default(),
        })
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_update_project(
    store: State<'_, Store>,
    project_id: i64,
    name: String,
    repository: Option<String>,
    default_branch: Option<String>,
    notes: Option<String>,
) -> Result<Project, String> {
    store
        .update_project(
            project_id,
            ProjectDraft {
                name,
                repository,
                default_branch,
                notes: notes.unwrap_or_default(),
            },
        )
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_delete_project(
    store: State<'_, Store>,
    project_id: i64,
) -> Result<serde_json::Value, String> {
    store
        .delete_project(project_id)
        .map(|()| serde_json::json!({ "deleted": true }))
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_create_task(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<Task, String> {
    parse_request::<board_ui::CreateTask>(&request)?
        .save(&store)
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ui_preview_task_source(url: String) -> Result<board_ui::SourcePreview, String> {
    board_ui::preview_task_source(&url)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_global_search(
    store: State<'_, Store>,
    query: String,
    page: u32,
) -> Result<SearchResults, String> {
    store
        .global_search(&query, page)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_task_templates(
    store: State<'_, Store>,
    action: signoff_board::TemplateAction,
) -> Result<signoff_board::TemplateList, String> {
    store.templates(action).map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_plan(
    store: State<'_, Store>,
    action: signoff_board::PlanningAction,
) -> Result<serde_json::Value, String> {
    store
        .plan(action)
        .map(|()| serde_json::json!({"ok":true}))
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_batch_tasks(
    store: State<'_, Store>,
    batch: signoff_board::BatchTasks,
) -> Result<signoff_board::BatchResult, String> {
    store.batch_tasks(batch).map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_edit_task_card(
    store: State<'_, Store>,
    task_id: i64,
    expected_revision: i64,
    changes: CardChanges,
) -> Result<Task, String> {
    store
        .edit_task_card(task_id, expected_revision, changes)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_set_today_plan(
    store: State<'_, Store>,
    task_id: i64,
    expected_revision: i64,
    date: String,
    planned: bool,
) -> Result<Task, String> {
    store
        .set_today_plan(task_id, expected_revision, &date, planned)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_edit_task(store: State<'_, Store>, request: tauri::ipc::Request<'_>) -> Result<Task, String> {
    parse_request::<board_ui::EditTask>(&request)?
        .save(&store)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_advance_task(
    store: State<'_, Store>,
    task_id: i64,
    expected_revision: i64,
    action: TaskAction,
) -> Result<Task, String> {
    store
        .advance_task(task_id, expected_revision, action)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_review_task(
    store: State<'_, Store>,
    task_id: i64,
    verification_id: i64,
    decision: Decision,
    note: String,
) -> Result<Task, String> {
    store
        .review(task_id, verification_id, decision, &note)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_release_claim(
    store: State<'_, Store>,
    task_id: i64,
    claim_event_id: i64,
    reason: String,
) -> Result<Task, String> {
    store
        .release_claim(task_id, claim_event_id, &reason)
        .map_err(|error| error.to_string())
}

#[tauri::command(async)]
fn ui_open_codex_draft(url: String, prompt: String) -> Result<codex::CodexDraftOpened, String> {
    codex::open_codex_chat(&url, Some(&prompt)).map_err(|error| error.to_string())
}

#[tauri::command(async)]
fn open_link(url: String) -> Result<(), String> {
    if url.starts_with("codex:") {
        return codex::open_codex_chat(&url, None)
            .map(|_| ())
            .map_err(|error| error.to_string());
    }
    let url = markdown::web_link(&url).ok_or("Only web and Codex chat links can be opened.")?;
    open::that(url).map_err(|error| format!("Could not open the link: {error}"))
}

#[tauri::command]
async fn ui_backup(
    service: State<'_, std::sync::Arc<Backups>>,
    action: BackupAction,
) -> Result<BackupReply, String> {
    service
        .inner()
        .clone()
        .execute(action)
        .await
        .map_err(|error| error.to_string())
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let store = Store::local()?;
    tauri::Builder::default()
        .manage(board_ui::BoardRevision::new(&store)?)
        .manage(Backups::start(store.clone())?)
        .manage(store)
        .setup(|app| {
            #[cfg(target_os = "macos")]
            {
                use tauri::Manager;
                let store = app.state::<Store>().inner().clone();
                app.manage(std::sync::Arc::new(
                    mac_notifications::Notifications::start(store)?,
                ));
            }
            let main = app
                .config()
                .app
                .windows
                .iter()
                .find(|window| window.label == "main")
                .ok_or("Missing main window configuration")?;
            WebviewWindowBuilder::from_config(app, main)?
                .on_document_title_changed(|window, title| {
                    if let Err(error) = window.set_title(&title) {
                        eprintln!("Could not set the board's window title: {error}");
                    }
                })
                .build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ui_backup,
            ui_set_window_theme,
            ui_notifications,
            ui_board_source,
            ui_preview_markdown,
            ui_board_revision,
            ui_board_snapshot,
            ui_project_snapshot,
            ui_dashboard_snapshot,
            ui_today_snapshot,
            ui_week_snapshot,
            ui_calendar_snapshot,
            ui_list_defects,
            ui_get_defect,
            ui_read_attachment,
            ui_export_attachment,
            ui_create_defect,
            ui_edit_defect,
            ui_defect_action,
            ui_convert_defect,
            ui_list_due_tasks,
            ui_list_archived,
            ui_archive_task,
            ui_unarchive_task,
            ui_delete_archived_task,
            ui_start_agent_task,
            agent_setup::ui_agent_setup,
            list_tasks,
            ui_get_task,
            ui_edit_history,
            ui_verification_history,
            ui_create_project,
            ui_update_project,
            ui_delete_project,
            ui_create_task,
            ui_preview_task_source,
            ui_edit_task,
            ui_global_search,
            ui_batch_tasks,
            ui_task_templates,
            ui_plan,
            ui_edit_task_card,
            ui_set_today_plan,
            ui_advance_task,
            ui_search_prerequisites,
            ui_update_dependency,
            ui_review_task,
            ui_release_claim,
            ui_open_codex_draft,
            open_link
        ])
        .run(tauri::generate_context!())?;
    Ok(())
}
