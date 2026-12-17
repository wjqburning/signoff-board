#[path = "desktop/agent_setup.rs"]
mod agent_setup;
use signoff_board::agents::{self, codex};
use signoff_board::backups::{BackupAction, BackupReply, Backups};
use signoff_board::prompts;
use signoff_board::{
    AttachmentChanges, AttachmentContent, BoardScope, BoardSnapshot, CalendarSnapshot,
    DashboardPages, DashboardSnapshot, DeadlineSnapshot, DefectAction, DefectDraft, DefectQuery,
    DefectSummary, DependencyAction, DueLane, DuePeriod, Page, Project, ProjectFilters,
    SavedAttachment, SearchResults, Status, Store, Task, TaskFilters, TaskRelations, TaskSummary,
    WeekLane, board_ui, markdown,
};
use std::collections::HashMap;
use tauri::{Manager, State, Theme, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcut, ShortcutState};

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
fn ui_record_label(
    store: State<'_, Store>,
    target: String,
) -> Result<board_ui::RecordLabel, String> {
    board_ui::record_label(&store, &target).map_err(|error| error.to_string())
}

#[tauri::command(async)]
fn ui_diagram_source(offset: usize) -> Result<board_ui::DiagramChunk, String> {
    board_ui::diagram_source(offset).map_err(|error| error.to_string())
}

#[tauri::command(async)]
fn ui_preview_markdown(source: String) -> Result<markdown::DraftPreview, String> {
    board_ui::preview_markdown(&source).map_err(|error| error.to_string())
}

#[tauri::command(async)]
fn ui_mcp_diagnostics(
    store: State<'_, Store>,
) -> Result<signoff_board::mcp_sessions::Diagnostics, String> {
    store.mcp_diagnostics().map_err(|error| error.to_string())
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
) -> Result<board_ui::BoardProjectSnapshot, String> {
    store
        .project_snapshot(
            project_id,
            before_task,
            before_defect,
            &filters.unwrap_or_default(),
        )
        .map(board_ui::BoardProjectSnapshot::from)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn get_work_report(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<signoff_board::reports::ReportOutput, String> {
    store
        .work_report(&parse_request(&request)?)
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
fn list_prompts(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<prompts::PromptPage, String> {
    store
        .list_prompts(parse_request(&request)?)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn get_prompt(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<prompts::Prompt, String> {
    store
        .get_prompt(parse_request(&request)?)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn list_prompt_versions(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<prompts::PromptPage, String> {
    store
        .prompt_history(parse_request(&request)?)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn render_prompt(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<prompts::Rendered, String> {
    store
        .render_prompt(parse_request(&request)?)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_manage_prompt(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<prompts::Summary, String> {
    store
        .manage_prompt(
            parse_request::<prompts::Change>(&request)?.action,
            signoff_board::Editor::Human,
        )
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_open_prompt_draft(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<codex::CodexDraftOpened, String> {
    store
        .open_prompt_draft(parse_request(&request)?)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_list_watch_items(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<signoff_board::watchlist::WatchPage, String> {
    store
        .list_watch_items(parse_request(&request)?)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn list_watch_links(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<signoff_board::watchlist::WatchLinks, String> {
    store
        .list_watch_links(parse_request(&request)?)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_update_watch_links(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<signoff_board::watchlist::LinkResult, String> {
    store
        .update_watch_links(parse_request(&request)?, signoff_board::Editor::Human)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_watch_summary(
    store: State<'_, Store>,
    watch_id: i64,
) -> Result<signoff_board::watchlist::WatchSummary<signoff_board::watchlist::HistoryEntry>, String>
{
    store
        .watch_summary(watch_id)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_watch_history(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<Page<signoff_board::watchlist::HistoryEntry>, String> {
    signoff_board::watchlist::ui_watch_history(&store, parse_request(&request)?)
        .map_err(|error| error.to_string())
}

#[tauri::command(async)]
fn ui_update_watchlist(
    store: State<'_, Store>,
    action: signoff_board::watchlist::WatchAction,
) -> Result<serde_json::Value, String> {
    store
        .update_watchlist(action)
        .map(|()| serde_json::json!({"ok":true}))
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
fn list_inbox(
    store: State<'_, Store>,
    before_id: Option<i64>,
    filters: Option<TaskFilters>,
) -> Result<Page<TaskSummary>, String> {
    store
        .list_inbox(before_id, &filters.unwrap_or_default())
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
fn ui_archive_task(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<Task, String> {
    let signoff_board::TaskVersion {
        task_id,
        expected_revision,
    } = parse_request(&request)?;
    store
        .archive_task(task_id, expected_revision)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_unarchive_task(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<Task, String> {
    let signoff_board::TaskVersion {
        task_id,
        expected_revision,
    } = parse_request(&request)?;
    store
        .unarchive_task(task_id, expected_revision)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_delete_archived_task(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<serde_json::Value, String> {
    let signoff_board::TaskVersion {
        task_id,
        expected_revision,
    } = parse_request(&request)?;
    store
        .delete_archived_task(task_id, expected_revision)
        .map(|()| serde_json::json!({ "deleted": true }))
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_transfer_agent_task(
    store: State<'_, Store>,
    transfer: agents::Transfer,
) -> Result<agents::TransferReceipt, String> {
    agents::transfer_agent_task(&store, transfer).map_err(|error| error.to_string())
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
fn list_mcp_audit(
    store: State<'_, Store>,
    task_id: Option<i64>,
    before_id: Option<i64>,
) -> Result<Page<signoff_board::mcp_audit::Record>, String> {
    store
        .list_mcp_audit(task_id, before_id)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn get_task_graph(
    store: State<'_, Store>,
    task_id: i64,
) -> Result<signoff_board::task_graph::TaskGraph, String> {
    store.task_graph(task_id).map_err(|error| error.to_string())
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
fn ui_add_task_comment(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<signoff_board::CommentReceipt, String> {
    store
        .add_task_comment(parse_request(&request)?, None)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_list_task_comments(
    store: State<'_, Store>,
    task_id: i64,
    before_id: Option<i64>,
) -> Result<Page<signoff_board::TaskComment>, String> {
    store
        .list_task_comments(task_id, before_id)
        .map(board_ui::render_comments)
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
    request: tauri::ipc::Request<'_>,
) -> Result<Project, String> {
    store
        .create_project(parse_request(&request)?)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_update_project(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<Project, String> {
    let input: board_ui::UpdateProject = parse_request(&request)?;
    store
        .update_project(input.project_id, &input.expected_updated_at, input.draft)
        .map_err(|error| error.to_string())
}

#[tauri::command(rename_all = "snake_case")]
async fn ui_audit_verification(
    store: State<'_, Store>,
    task_id: i64,
    link_id: i64,
    verification_id: i64,
) -> Result<signoff_board::RoundAudit, String> {
    board_ui::AuditQuery {
        task_id,
        link_id,
        verification_id,
    }
    .check(store.inner().clone())
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
async fn ui_check_git_delivery(
    store: State<'_, Store>,
    task_id: i64,
    link_id: i64,
    verification_id: Option<i64>,
) -> Result<signoff_board::GitDeliveryCheck, String> {
    board_ui::GitDeliveryQuery {
        task_id,
        link_id,
        verification_id,
    }
    .check(store.inner().clone())
    .await
    .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_git_summary(
    store: State<'_, Store>,
    task_id: i64,
    link_id: i64,
) -> Result<signoff_board::GitSummary, String> {
    store
        .git_summary(task_id, link_id)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
async fn ui_worktree_status(
    store: State<'_, Store>,
    project_id: i64,
    task_id: Option<i64>,
    page: u32,
) -> Result<signoff_board::WorktreePage, String> {
    board_ui::WorktreeQuery {
        project_id,
        task_id,
        page,
    }
    .check(store.inner().clone())
    .await
    .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_git_worktrees(
    store: State<'_, Store>,
    task_id: i64,
) -> Result<signoff_board::GitWorktrees, String> {
    store
        .git_worktrees(task_id)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_delete_project(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<serde_json::Value, String> {
    let input: board_ui::ProjectVersion = parse_request(&request)?;
    store
        .delete_project(input.project_id, &input.expected_updated_at)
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
fn ui_get_task_batch(
    store: State<'_, Store>,
    proposal_id: i64,
) -> Result<signoff_board::board_ui::BoardTaskBatch, String> {
    store
        .task_batch(proposal_id)
        .map(Into::into)
        .map_err(|error| error.to_string())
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
    request: tauri::ipc::Request<'_>,
) -> Result<Task, String> {
    parse_request::<board_ui::EditCard>(&request)?
        .save(&store)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_set_today_plan(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<Task, String> {
    parse_request::<board_ui::TodayPlan>(&request)?
        .save(&store)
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
    request: tauri::ipc::Request<'_>,
) -> Result<Task, String> {
    parse_request::<board_ui::AdvanceTask>(&request)?
        .save(&store)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_review_task(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<Task, String> {
    parse_request::<board_ui::Review>(&request)?
        .save(&store)
        .map_err(|error| error.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn ui_release_claim(
    store: State<'_, Store>,
    request: tauri::ipc::Request<'_>,
) -> Result<Task, String> {
    parse_request::<board_ui::ReleaseClaim>(&request)?
        .save(&store)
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
async fn ui_task_transfer(
    store: State<'_, Store>,
    action: signoff_board::transfer::Action,
) -> Result<signoff_board::transfer::Reply, String> {
    store
        .task_transfer(action)
        .await
        .map_err(|error| error.to_string())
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

#[tauri::command(async)]
fn ui_register_quick_task(
    app: tauri::AppHandle,
    channel: tauri::ipc::Channel<()>,
) -> Result<(), String> {
    const SHORTCUT: &str = "CmdOrCtrl+Alt+N";
    let shortcuts = app
        .try_state::<GlobalShortcut<tauri::Wry>>()
        .ok_or("Global shortcuts are unavailable on this desktop.")?;
    // A WebView reload replaces the channel, even when the native app stays alive.
    if shortcuts.is_registered(SHORTCUT) {
        shortcuts.unregister(SHORTCUT).map_err(|e| e.to_string())?;
    }
    shortcuts
        .on_shortcut(SHORTCUT, move |app, _, event| {
            if event.state != ShortcutState::Pressed {
                return;
            }
            let Some(window) = app.get_webview_window("main") else {
                return;
            };
            #[cfg(target_os = "macos")]
            if let Err(error) = app.show() {
                eprintln!("Could not unhide the application: {error}");
            }
            if let Err(error) = window
                .show()
                .and_then(|_| window.unminimize())
                .and_then(|_| window.set_focus())
            {
                eprintln!("Could not focus the board: {error}");
            }
            if let Err(error) = channel.send(()) {
                eprintln!("Could not open quick task entry: {error}");
            }
        })
        .map_err(|error| error.to_string())
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let store = Store::local()?;
    tauri::Builder::default()
        .manage(board_ui::BoardRevision::new(&store)?)
        .manage(Backups::start(store.clone())?)
        .manage(store)
        .setup(|app| {
            // A desktop without global shortcut support must still open the board.
            if let Err(error) = app
                .handle()
                .plugin(tauri_plugin_global_shortcut::Builder::new().build())
            {
                eprintln!("Could not initialize global shortcuts: {error}");
            }
            #[cfg(target_os = "macos")]
            {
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
            ui_register_quick_task,
            ui_backup,
            ui_task_transfer,
            ui_set_window_theme,
            ui_notifications,
            ui_board_source,
            ui_record_label,
            ui_diagram_source,
            ui_preview_markdown,
            ui_board_revision,
            ui_board_snapshot,
            ui_project_snapshot,
            get_work_report,
            ui_dashboard_snapshot,
            ui_today_snapshot,
            ui_week_snapshot,
            ui_calendar_snapshot,
            list_prompts,
            get_prompt,
            list_prompt_versions,
            render_prompt,
            ui_manage_prompt,
            ui_open_prompt_draft,
            ui_list_watch_items,
            ui_watch_summary,
            ui_watch_history,
            list_watch_links,
            ui_update_watch_links,
            ui_update_watchlist,
            ui_list_defects,
            ui_get_defect,
            ui_read_attachment,
            ui_export_attachment,
            ui_create_defect,
            ui_edit_defect,
            ui_defect_action,
            ui_convert_defect,
            ui_list_due_tasks,
            list_inbox,
            ui_list_archived,
            ui_archive_task,
            ui_unarchive_task,
            ui_delete_archived_task,
            ui_start_agent_task,
            ui_transfer_agent_task,
            agent_setup::ui_agent_setup,
            ui_mcp_diagnostics,
            list_tasks,
            ui_get_task,
            ui_add_task_comment,
            ui_list_task_comments,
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
            ui_git_worktrees,
            ui_worktree_status,
            ui_audit_verification,
            ui_check_git_delivery,
            ui_git_summary,
            ui_get_task_batch,
            ui_plan,
            ui_edit_task_card,
            ui_set_today_plan,
            ui_advance_task,
            get_task_graph,
            list_mcp_audit,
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
