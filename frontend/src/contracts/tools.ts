import type { RenderedHtml } from "./tasks";
import type { Prompt, PromptAction, PromptQuery, PromptPage, PromptSummary, RenderRequest, Rendered } from "./prompts";
import type { WatchAction, WatchPage, WatchQuery, WatchSummary, WatchHistoryEntry, WatchOwner, WatchInfo, WatchLink, LinkAction } from "./watchlist";
import type { LanguagePreference } from "../i18n";
import type {
  TaskContext, SourcePreview, Draft, Task, TaskVersion, SearchView, SearchHit, CardChanges, TaskReference,
  TaskGraph, TaskRelations, TaskSummary, Page, BatchProposal, PlanningAction, CommentReference,
  TaskComment, TaskDetail,
} from "./tasks";
import type { Project, ProjectOverview, ProjectDraft, ProjectSnapshot, ProjectFilters } from "./projects";
import type { DefectAction, DefectDraft, DefectSummary, Defect } from "./defects";
import type {
  ReportView, WorkReport, DashboardSnapshot, PageDepths, DashboardPages, TaskBatch, BoardMetadata,
  BoardSnapshot, TodaySnapshot, WeekSnapshot, CalendarSnapshot,
} from "./dashboard";
import type { RoundAudit, GitDeliveryCheck, GitSummary, WorktreePage, GitWorktree } from "./delivery";
import type { Event, EditTarget, McpAuditRecord, Edit } from "./history";
import type {
  Status, InitialStatus, BoardScope, DuePeriod, Decision, TaskAction, Priority, Severity,
  DefectStatus, AttachmentChanges, Filters,
} from "../contract";

export type TransferFormat = "json" | "markdown" | "csv";
export interface TaskImportFile {
  format: TransferFormat;
  text: string;
  destination: "match" | "unassigned" | { project: number };
}
export type TransferAction =
  | { kind: "export"; format: TransferFormat; project_id: number | null; include_archived: boolean; after_id?: number }
  | { kind: "preview"; file: TaskImportFile }
  | { kind: "import"; file: TaskImportFile; token: string };

export interface ImportPreview {
  kind: "preview";
  token: string;
  rows: Array<{
    title: string; project: string | null; duplicate: boolean; priority: Priority;
    planned_date: string | null; due_date: string | null;
  }>;
}
type TransferReply = ImportPreview
  | { kind: "exported"; name: string; count: number; next_after_id: number | null }
  | { kind: "imported"; count: number; skipped: number };

export type BackupAction =
  | { kind: "list"; page?: number }
  | { kind: "create" }
  | { kind: "automatic"; enabled: boolean }
  | { kind: "export"; id?: string }
  | { kind: "import"; token?: string; offset: number; data: string; last: boolean; checksum?: string }
  | { kind: "preview"; id: string }
  | { kind: "restore"; token: string };

interface BackupInfo {
  id: string;
  kind: "auto" | "manual" | "import" | "safety";
  timestamp: number;
  bytes: number;
  fingerprint: string;
}

export type BackupReply =
  | { kind: "list"; items: BackupInfo[]; page: number; more: boolean; automatic: boolean; error: string | null }
  | { kind: "saved"; id: string }
  | { kind: "exported"; name: string }
  | { kind: "chunk"; token: string }
  | { kind: "preview"; token: string; counts: { projects: number; tasks: number; defects: number; attachments: number; watch_items: number; prompts: number } }
  | { kind: "restored"; safety: string };

export type AgentClient = "codex" | "claude_code" | "cursor" | "gemini_cli" | "antigravity" | "other";
export type LaunchMode = "open" | "copy";
export interface AgentLaunch extends TaskVersion {
  locale: "en" | "zh-CN";
  mode: { open: AgentClient } | { copy: AgentClient };
}
export interface TransferDetails {
  claim_event_id?: number;
  expected_event_id: number;
  reason: string;
}
export type Handoff = { kind: "draft" } | { kind: "prompt"; prompt: string };
interface ProjectVersion {
  project_id: number;
  expected_updated_at: string;
}

export interface Commands {
  ui_card_task: [{ request_id: string }, { task_id: number | null }];
  ui_editor_options: [Record<string, never>, Pick<BoardMetadata, "projects" | "tags">];
  ui_project_overview: [{ project_id: number }, ProjectOverview];
  ui_mcp_diagnostics: [Record<string, never>, {
    desktop_version: string;
    connections: {
      client: { name: string; version: string; pid: number; server_version: string; connected_ms: number };
      active_ms: number;
    }[];
  }];
  ui_agent_setup: [{ client: AgentClient; install: boolean }, { config: string; target: string | null }];
  ui_task_transfer: [{ action: TransferAction }, TransferReply];
  ui_backup: [{ action: BackupAction }, BackupReply];
  ui_read_attachment: [{ attachment_id: number; limit: number }, { data: string }];
  ui_export_attachment: [{ attachment_id: number }, { name: string }];
  ui_project_snapshot: [{ project_id: number; before_task?: number; before_defect?: number; filters: ProjectFilters }, ProjectSnapshot];
  list_watch_links: [{ owner: WatchOwner; before_id?: number }, Page<WatchLink> & { watch: WatchInfo | null }];
  ui_update_watch_links: [{ watch_id: number; revision: string; action: LinkAction },
    { changed: boolean; task_id: number | null; defect_id: number | null }];
  list_prompts: [PromptQuery, PromptPage];
  get_prompt: [{ prompt_id: number; version?: number }, Prompt];
  list_prompt_versions: [{ prompt_id: number; page: number }, PromptPage];
  render_prompt: [RenderRequest, Rendered];
  ui_manage_prompt: [{ action: PromptAction }, PromptSummary];
  ui_open_prompt_draft: [{ request: RenderRequest; preview: string }, { opened: true }];
  ui_list_watch_items: [WatchQuery & { include_contributions: boolean }, WatchPage];
  ui_watch_summary: [{ watch_id: number }, WatchSummary];
  ui_watch_history: [{ watch_id: number; before_id?: number }, Page<WatchHistoryEntry>];
  ui_update_watchlist: [{ action: WatchAction }, { ok: boolean }];
  ui_list_defects: [{ duplicate_of?: number; status: DefectStatus | null; severity?: Severity; before_id?: number; query?: string }, Page<DefectSummary>];
  ui_get_defect: [{ defect_id: number }, Defect];
  ui_create_defect: [{ attachments: AttachmentChanges; draft: DefectDraft }, Defect];
  ui_edit_defect: [{ attachments: AttachmentChanges; defect_id: number; expected_revision: number; draft: DefectDraft }, Defect];
  ui_defect_action: [{ defect_id: number; expected_revision: number; action: DefectAction }, Defect];
  ui_convert_defect: [{ defect_id: number; expected_revision: number }, Task];
  ui_board_revision: [{ read_only?: boolean }, { revision: number; draft_scope: string }];
  ui_record_label: [{ target: string }, { label: string | null }];
  ui_diagram_source: [{ offset: number }, { script: string; next_offset: number | null }];
  ui_preview_markdown: [{ source: string }, {
    html: RenderedHtml;
    checklist: ({ offset: number; checked: string; unchecked: string } | null)[];
  }];
  ui_board_snapshot: [Filters & { lane_pages?: PageDepths<Status>; scope?: BoardScope }, BoardSnapshot];
  get_work_report: [Omit<Required<ReportView>, "page"> & { locale: Exclude<LanguagePreference, "system"> } & (
    { include_markdown?: boolean; page: number; after?: never } | { include_markdown?: never; after: string; page?: never }
  ), WorkReport | Pick<WorkReport, "items">];
  ui_dashboard_snapshot: [{ date: string; pages: DashboardPages }, DashboardSnapshot];
  ui_today_snapshot: [{ date: string; filters: Filters["filters"]; pages: PageDepths<DuePeriod> }, TodaySnapshot];
  ui_week_snapshot: [{ date: string; filters: Filters["filters"]; pages: PageDepths<string> }, WeekSnapshot];
  ui_calendar_snapshot: [{ date: string; filters: Filters["filters"]; pages: number }, CalendarSnapshot];
  ui_list_due_tasks: [{ date: string; period: DuePeriod; before_id?: number; filters: Filters["filters"] }, Page<TaskSummary>];
  list_tasks: [{ status: Status; before_id?: number; filters: Filters["filters"]; include_blocked: boolean }, Page<TaskSummary>];
  list_inbox: [{ before_id?: number; filters: Filters["filters"] }, Page<TaskSummary>];
  ui_list_archived: [{ before_id: number; filters: Filters["filters"] }, Page<TaskSummary>];
  ui_archive_task: [TaskVersion, Task];
  ui_unarchive_task: [TaskVersion, Task];
  ui_delete_archived_task: [TaskVersion, { deleted: true }];
  ui_start_agent_task: [AgentLaunch, Handoff];
  ui_transfer_agent_task: [{ transfer: AgentLaunch & TransferDetails }, { revision: number; handoff: Handoff; open_error: string | null }];
  ui_open_codex_draft: [{ url: string; prompt: string }, { opened: true }];
  ui_get_task: [{ task_id: number; before_event_id?: number; activity_pages?: number; verification_pages?: number }, TaskDetail & { event_order?: number[] }];
  ui_add_task_comment: [{ task_id: number; request_id: string; body: string; reference?: CommentReference;
    files: AttachmentChanges["add"] }, { id: number }];
  ui_list_task_comments: [{ task_id: number; before_id: number }, Page<TaskComment>];
  list_mcp_audit: [{ task_id?: number; before_id?: number }, Page<McpAuditRecord>];
  ui_edit_history: [{ target: EditTarget; before_id?: number }, Page<Edit>];
  ui_verification_history: [{ task_id: number; before_event_id: number }, Page<Event>];
  ui_create_project: [ProjectDraft, Project];
  ui_update_project: [ProjectVersion & ProjectDraft, Project];
  ui_delete_project: [ProjectVersion, { deleted: true }];
  ui_create_task: [Draft & { card_request_id?: string; attachments: AttachmentChanges; project_id: number | null; context: TaskContext; source_url?: string;
    placement: { tags: string[]; status: InitialStatus | "inbox"; priority: Priority; parent_task_id?: number; due_date: string | null; planned_date: string | null } }, Task];
  ui_preview_task_source: [{ url: string }, SourcePreview];
  ui_edit_task: [TaskVersion & { attachments: AttachmentChanges; draft: Draft | null; project_id: number | null;
    context: TaskContext; tags: string[]; priority: Priority; schedule: { due_date: string | null; planned_date: string | null } }, Task];
  ui_global_search: [SearchView, { items: SearchHit[]; has_more: boolean }];
  ui_task_templates: [{ action: { kind: "list" } | { kind: "save"; draft: Draft } | { kind: "delete"; id: number } }, { items: { id: number; draft: Draft }[] }];
  ui_audit_verification: [{ task_id: number; link_id: number; verification_id: number }, RoundAudit];
  ui_check_git_delivery: [{ task_id: number; link_id: number; verification_id: number | null }, GitDeliveryCheck];
  ui_git_summary: [{ task_id: number; link_id: number }, GitSummary];
  ui_worktree_status: [{ project_id: number; task_id?: number; page: number }, WorktreePage];
  ui_git_worktrees: [{ task_id: number }, { items: GitWorktree[] }];
  ui_get_task_batch: [{ proposal_id: number }, BatchProposal];
  ui_plan: [{ action: PlanningAction }, {ok: boolean}];
  ui_batch_tasks: [{ batch: TaskBatch }, { changed: number }];
  ui_edit_task_card: [TaskVersion & { changes: CardChanges }, Task];
  ui_set_today_plan: [TaskVersion & { date: string; planned: boolean }, Task];
  ui_advance_task: [TaskVersion & { action: TaskAction | "reopen" | { cancel: { reason: string; expected_event_id: number | null } } }, Task];
  get_task_graph: [{ task_id: number }, TaskGraph];
  ui_search_prerequisites: [{ task_id: number; query: string }, { items: TaskReference[] }];
  ui_update_dependency: [{ task_id: number; blocker_id: number; action: "add" | "remove" }, TaskRelations];
  ui_review_task: [{ task_id: number; verification_id: number; decision: Decision; note: string }, Task];
  ui_release_claim: [{ task_id: number; claim_event_id: number; reason: string }, Task];
}

export type Tool = <K extends keyof Commands>(name: K, args: Commands[K][0]) => Promise<Commands[K][1]>;
export type OpenLink = (url: string) => Promise<void>;
