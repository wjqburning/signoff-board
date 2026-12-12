import type { LanguagePreference } from "./i18n";
import type { ColorScheme, ThemePreference } from "./theme";

export const lanes = [
  ["planned", "Planning"],
  ["ready", "Ready"],
  ["in_progress", "In Progress"],
  ["in_review", "Human Review"],
  ["done", "Done"],
] as const;

export type Status = (typeof lanes)[number][0];
export type InitialStatus = "planned" | "ready";
export type BoardScope = "board" | "archive";
export type ViewScope = BoardScope | "dashboard" | "today" | "week" | "calendar";
export type ViewPage = "search" | "projects" | "project-detail" | "defects" | "settings" | "task-detail";
export type DuePeriod = "planned_today" | "overdue" | "due_today";
export type Decision = "approve" | "return";
export type TaskAction = "plan" | "mark_ready" | "start" | "complete";

export const priorityLabels = {
  high: "High priority", normal: "Normal priority", low: "Low priority",
} as const;
export type Priority = keyof typeof priorityLabels;

export function isPriority(value: string): value is Priority {
  return Object.hasOwn(priorityLabels, value);
}

export interface Project {
  id: number;
  name: string;
  repository?: string | null;
  default_branch?: string | null;
  notes?: string;
  task_count: number;
  created_at: string;
  updated_at: string;
}

export interface ProjectOverview extends Project {
  repository_shortcuts: boolean;
  favorite: boolean;
  archived: boolean;
  completed_count: number;
  unfinished_count: number;
  overdue_count: number;
  pending_defect_count: number;
}

export interface ProjectDraft {
  name: string;
  repository: string | null;
  default_branch: string | null;
  notes: string;
}

export interface TaskContext {
  branch: string | null;
  pr_url: string | null;
  session_url: string | null;
}

interface TaskSource {
  kind: "codex_chat" | "github_issue" | "github_pull_request";
  url: string;
}

export const sourceLabels = {
  codex_chat: "Codex chat", github_issue: "GitHub Issue", github_pull_request: "GitHub pull request",
} as const satisfies Record<TaskSource["kind"], string>;

interface SourcePreview {
  source: TaskSource;
  repository: string | null;
  title: string | null;
  description: string | null;
  notice: string | null;
}

export const contextFields = [
  ["branch", "Branch"],
  ["pr_url", "Pull request URL"],
  ["session_url", "Agent session URL"],
] as const satisfies ReadonlyArray<readonly [keyof TaskContext, string]>;

export interface Draft {
  title: string;
  description: string;
  criteria: string[];
}

export interface Task extends Draft {
  tags: string[];
  id: number;
  status: Status;
  priority: Priority;
  due_date?: string;
  planned_date?: string;
  defect_id?: number;
  agent: string | null;
  project?: Project | null;
  context: TaskContext;
  edit_revision: number;
  archived_at?: string;
  source?: TaskSource;
}

export function isPersonalWork(task: { status: Status; agent: string | null }): boolean {
  return task.agent === null && (task.status === "in_progress" || task.status === "done");
}

export interface SearchView {
  query: string;
  page: number;
}

export type SearchHit =
  | { kind: "task"; id: number; title: string; project: string | null; status: Status; archived: boolean }
  | { kind: "defect"; id: number; title: string; project: string | null; status: DefectStatus }
  | { kind: "project"; id: number; title: string; repository: string | null };

export interface CardChanges {
  priority?: Priority;
  due_date?: string | null;
}

export interface TaskReference {
  id: number;
  title: string;
  status: Status;
}

export interface TaskRelations {
  parent: TaskReference | null;
  children: TaskReference[];
  prerequisites: TaskReference[];
}

export interface TaskSummary extends TaskReference {
  session_linked: boolean;
  has_proposal: boolean;
  tags: string[];
  edit_revision: number;
  priority: Priority;
  due_date?: string;
  planned_date?: string;
  agent: string | null;
  project_id?: number;
  project?: string;
  submitted_for_review_at?: string;
  archived_at?: string;
  archived_revision?: number;
  waiting_on?: TaskReference[];
}

export interface Page<T> {
  items: T[];
  next_before_id: number | null;
}

export const severityLabels = {
  critical: "Critical", major: "Major", normal: "Normal", minor: "Minor",
} as const;
export type Severity = keyof typeof severityLabels;

export const defectStatusLabels = {
  needs_review: "Needs review", converted: "Converted", awaiting_verification: "Awaiting verification",
  closed: "Closed", deferred: "Deferred", ignored: "Ignored", false_positive: "False positive", duplicate: "Duplicate",
} as const;
export type DefectStatus = keyof typeof defectStatusLabels;

export type DefectAction =
  | { kind: "ignore" | "false_positive" | "defer" | "restore" | "verify" }
  | { kind: "duplicate"; original_id: number }
  | { kind: "return" | "reopen"; reason: string }
  | { kind: "set_severity"; severity: Severity };

export interface DefectDraft {
  severity: Severity | null;
  title: string;
  description: string;
  project_id: number | null;
}

export interface DefectSummary {
  status: DefectStatus;
  severity: Severity | null;
  duplicate_of: number | null;
  id: number;
  title: string;
  project_id: number | null;
  task_id: number | null;
  reporting_agent: string | null;
  created_at: string;
}

export interface Attachment {
  id: number;
  name: string;
  size: number;
  defect_id: number | null;
}

export interface AttachmentChanges {
  add: Array<{ name: string; data: string }>;
  remove: number[];
}

export interface Defect extends DefectSummary {
  possible_duplicates: DefectSummary[];
  attachments: Attachment[];
  description: string;
  description_html: string;
  edit_revision: number;
}

export type DefectRoute = { kind: "list" | "create" } | { kind: "detail" | "edit"; id: number; fromDuplicate?: number };

export interface DefectView {
  route: DefectRoute;
  status: DefectStatus | null;
  severity?: Severity;
  query: string;
  cursors: number[];
  origin?: DefectOrigin;
}

export interface ProjectSnapshot {
  tags: string[];
  project: Project;
  tasks: Page<TaskSummary>;
  defects: Page<DefectSummary>;
  task_count: number;
  defect_count: number;
}

export interface ProjectFilters {
  tag?: string;
  task_query?: string;
  task_status?: Status;
  priority?: Priority;
  defect_query?: string;
  defect_status?: DefectStatus;
}

export interface ProjectView {
  filters: ProjectFilters;
  id: number;
  listPosition: ScrollPosition;
  listOrigin?: "dashboard" | "search" | "card";
  tasks: number[];
  defects: number[];
}

interface DashboardGroup<T> {
  total: number;
  page: number;
  pages: number;
  items: T[];
}

export interface AgentActivity {
  kind: "claimed" | "progress" | "agent_verification" | "returned" | "released";
  agent: string;
  created_at: string;
  note: string;
}

export interface DashboardSnapshot {
  tags: string[];
  planned: DashboardGroup<TaskSummary>;
  overdue: DashboardGroup<TaskSummary>;
  agent: DashboardGroup<TaskSummary>;
  interrupted: DashboardGroup<TaskSummary>;
  activity: Partial<Record<number, AgentActivity>>;
  review: DashboardGroup<TaskSummary>;
  defects: DashboardGroup<DefectSummary>;
  projects: ProjectOverview[];
}

export type DashboardSection = Exclude<keyof DashboardSnapshot, "projects" | "activity" | "tags">;
export type PageDepths<Key extends string> = Partial<Record<Key, number>>;
export type DashboardPages = PageDepths<DashboardSection>;

interface Lane {
  status: Status;
  page: Page<TaskSummary>;
}

export type BatchAction =
  | { kind: "archive" }
  | { kind: "set_priority"; priority: Priority }
  | { kind: "set_project"; project_id: number }
  | { kind: "remove_project" };

export interface TaskBatch {
  tasks: { task_id: number; expected_revision: number }[];
  action: BatchAction;
}

export interface PendingCounts {
  review: number;
  defects: number;
}

export interface BoardMetadata {
  tags: string[];
  pending: PendingCounts;
  projects: ProjectOverview[];
  agents: string[];
}

interface BoardSnapshot extends BoardMetadata {
  lanes: Lane[];
}

interface TodaySnapshot extends BoardMetadata {
  lanes: { period: DuePeriod; page: Page<TaskSummary> }[];
}

interface WeekSnapshot extends BoardMetadata {
  lanes: { date: string; page: Page<TaskSummary> }[];
}

export interface CalendarDay {
  date: string;
  count: number;
}

interface CalendarSnapshot extends BoardMetadata {
  days: CalendarDay[];
  page: Page<TaskSummary>;
}

export interface Event {
  id: number;
  kind: string;
  actor: string;
  note: string;
  created_at: string;
  verification: {
    checks: Array<{ criterion: number; passed: boolean; evidence: string }>;
    files?: string[];
    commits?: string[];
    tests?: string[];
    references: string[];
  } | null;
  verification_brief?: { title: string; description: string };
  verification_criteria?: string[];
  verification_description_html?: string;
  verification_criteria_html?: string[];
}

export type EditTarget = { task: number } | { defect: number };

export interface Edit {
  id: number;
  actor: string;
  created_at: string;
  changes: Array<{
    field: "status" | "tags" | "title" | "description" | "criteria" | "priority" | "due_date" | "planned_date" |
      "project" | "branch" | "pr_url" | "session_url" | "severity" | "attachments";
    before: string;
    after: string;
  }>;
}

export interface Recurrence { cadence: "daily" | "weekly" | "monthly"; next_on: string }
export type ProjectAction =
  | { kind: "favorite" | "archive_project"; project_id: number; value: boolean }
  | { kind: "open_repository"; project_id: number; app: "finder" | "terminal" | "editor" | "codex" | "cursor" | "antigravity" };
export type PlanningAction = ProjectAction | ({
  task_id: number; expected_revision: number;
} & (
  | { kind: "move"; target: Status; before_id: number | null }
  | { kind: "repeat"; rule: Recurrence | null }
  | { kind: "decide"; proposal_id: number; accept: boolean }
));

export interface TaskDetail {
  recurrence: Recurrence | null;
  proposal: { id: number; agent: string; children: { draft: Draft; depends_on: number[] }[] } | null;
  attachments: Attachment[];
  task: Task;
  relations: TaskRelations;
  raw_description: string;
  criteria_html?: string[];
  events: Page<Event>;
  latest_verification: Event | null;
  latest_return?: Event;
  latest_release?: Event;
  active_claim_event_id?: number;
  requirements_change?: { id: number; created_at: string; fields: Edit["changes"][number]["field"][]; message: string };
  earlier_verifications?: Page<Event>;
}

export interface Filters {
  status: Status | null;
  filters: {
    tag: string | null;
    query: string | null;
    project_id: number | null;
    agent: string | null;
  };
}

export const emptyFilters = (): Filters => ({
  status: null, filters: { query: null, project_id: null, agent: null, tag: null },
});

export interface DetailView {
  activityPages: number;
  verificationPages: number;
  historyOpen: boolean;
  criterion: string;
}

export const initialDetailView = (): DetailView => ({
  activityPages: 1, verificationPages: 0, historyOpen: false, criterion: "",
});

export interface ReviewDraft {
  verificationId: number;
  note: string;
}

export interface ScrollPosition {
  top: number;
  left: number;
}

export interface ProjectReturn extends ScrollPosition {
  page: "project-detail";
  project: ProjectView;
  focusId?: string;
}

export type DefectOrigin = ProjectReturn | (ScrollPosition & { page: "dashboard" | "search" | "card"; focusId: string });

export type TaskReturn = ProjectReturn | (ScrollPosition & { page: "defects" | "search" | null; focusId?: string });

export type RecordLayout = "cards" | "list";

interface ViewState {
  layout?: RecordLayout;
  language?: LanguagePreference;
  theme?: ThemePreference;
  scope: ViewScope;
  lanePages: PageDepths<Status>;
  archivePages: PageDepths<Status>;
  dashboardPages?: DashboardPages;
  agentStatusOpen?: boolean;
  todayPages?: PageDepths<DuePeriod>;
  weekPages?: PageDepths<string>;
  calendar?: { date: string; pages: number };
  search?: SearchView;
  managementPage?: ViewPage | null;
  projectView?: ProjectView;
  defects?: DefectView;
  defectsOpen?: boolean;
  detail: DetailView;
  taskReturn?: TaskReturn;
  reviewDraft?: ReviewDraft;
}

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
  | { kind: "preview"; token: string; counts: { projects: number; tasks: number; defects: number; attachments: number } }
  | { kind: "restored"; safety: string };

export type AgentClient = "codex" | "claude_code" | "cursor" | "gemini_cli" | "antigravity" | "other";
export type LaunchMode = "open" | "copy";
export type Handoff = { kind: "draft" } | { kind: "prompt"; prompt: string };
export type CardTarget =
  | { kind: "task" | "defect" | "project"; id: number }
  | { kind: "review"; id: number; verificationId: number }
  | { kind: "plan"; date: string }
  | { kind: "ready" };

export interface Commands {
  ui_editor_options: [Record<string, never>, Pick<BoardMetadata, "projects" | "tags">];
  ui_project_overview: [{ project_id: number }, ProjectOverview];
  ui_agent_setup: [{ client: AgentClient; install: boolean }, { config: string; target: string | null }];
  ui_backup: [{ action: BackupAction }, BackupReply];
  ui_read_attachment: [{ attachment_id: number; limit: number }, { data: string }];
  ui_export_attachment: [{ attachment_id: number }, { name: string }];
  ui_project_snapshot: [{ project_id: number; before_task?: number; before_defect?: number; filters: ProjectFilters }, ProjectSnapshot];
  ui_list_defects: [{ status: DefectStatus | null; severity?: Severity; before_id?: number; query?: string }, Page<DefectSummary>];
  ui_get_defect: [{ defect_id: number }, Defect];
  ui_create_defect: [{ attachments: AttachmentChanges; draft: DefectDraft }, Defect];
  ui_edit_defect: [{ attachments: AttachmentChanges; defect_id: number; expected_revision: number; draft: DefectDraft }, Defect];
  ui_defect_action: [{ defect_id: number; expected_revision: number; action: DefectAction }, Defect];
  ui_convert_defect: [{ defect_id: number; expected_revision: number }, Task];
  ui_board_revision: [Record<string, never>, { revision: number; draft_scope: string }];
  ui_preview_markdown: [{ source: string }, { html: string }];
  ui_board_snapshot: [Filters & { lane_pages?: PageDepths<Status>; scope?: BoardScope }, BoardSnapshot];
  ui_dashboard_snapshot: [{ date: string; pages: DashboardPages }, DashboardSnapshot];
  ui_today_snapshot: [{ date: string; filters: Filters["filters"]; pages: PageDepths<DuePeriod> }, TodaySnapshot];
  ui_week_snapshot: [{ date: string; filters: Filters["filters"]; pages: PageDepths<string> }, WeekSnapshot];
  ui_calendar_snapshot: [{ date: string; filters: Filters["filters"]; pages: number }, CalendarSnapshot];
  ui_list_due_tasks: [{ date: string; period: DuePeriod; before_id?: number; filters: Filters["filters"] }, Page<TaskSummary>];
  list_tasks: [{ status: Status; before_id?: number; filters: Filters["filters"]; include_blocked: boolean }, Page<TaskSummary>];
  ui_list_archived: [{ before_id: number; filters: Filters["filters"] }, Page<TaskSummary>];
  ui_archive_task: [{ task_id: number }, Task];
  ui_unarchive_task: [{ task_id: number; expected_revision: number }, Task];
  ui_delete_archived_task: [{ task_id: number; expected_revision: number }, { deleted: true }];
  ui_start_agent_task: [{ task_id: number; expected_revision: number; locale: "en" | "zh-CN"; mode: { open: AgentClient } | { copy: AgentClient } }, Handoff];
  ui_open_codex_draft: [{ url: string; prompt: string }, { opened: true }];
  ui_get_task: [{ task_id: number; before_event_id?: number; activity_pages?: number; verification_pages?: number }, TaskDetail];
  ui_edit_history: [{ target: EditTarget; before_id?: number }, Page<Edit>];
  ui_verification_history: [{ task_id: number; before_event_id: number }, Page<Event>];
  ui_create_project: [ProjectDraft, Project];
  ui_update_project: [{ project_id: number } & ProjectDraft, Project];
  ui_delete_project: [{ project_id: number }, { deleted: true }];
  ui_create_task: [Draft & { attachments: AttachmentChanges; project_id: number | null; context: TaskContext; source_url?: string;
    placement: { tags: string[]; status: InitialStatus; priority: Priority; parent_task_id?: number; due_date: string | null; planned_date: string | null } }, Task];
  ui_preview_task_source: [{ url: string }, SourcePreview];
  ui_edit_task: [{ attachments: AttachmentChanges; task_id: number; expected_revision: number; draft: Draft | null; project_id: number | null;
    context: TaskContext; tags: string[]; priority: Priority; schedule: { due_date: string | null; planned_date: string | null } }, Task];
  ui_global_search: [SearchView, { items: SearchHit[]; has_more: boolean }];
  ui_task_templates: [{ action: { kind: "list" } | { kind: "save"; draft: Draft } | { kind: "delete"; id: number } }, { items: { id: number; draft: Draft }[] }];
  ui_plan: [{ action: PlanningAction }, {ok: boolean}];
  ui_batch_tasks: [{ batch: TaskBatch }, { changed: number }];
  ui_edit_task_card: [{ task_id: number; expected_revision: number; changes: CardChanges }, Task];
  ui_set_today_plan: [{ task_id: number; expected_revision: number; date: string; planned: boolean }, Task];
  ui_advance_task: [{ task_id: number; expected_revision: number; action: TaskAction }, Task];
  ui_search_prerequisites: [{ task_id: number; query: string }, { items: TaskReference[] }];
  ui_update_dependency: [{ task_id: number; blocker_id: number; action: "add" | "remove" }, TaskRelations];
  ui_review_task: [{ task_id: number; verification_id: number; decision: Decision; note: string }, Task];
  ui_release_claim: [{ task_id: number; claim_event_id: number; reason: string }, Task];
}

export type Tool = <K extends keyof Commands>(name: K, args: Commands[K][0]) => Promise<Commands[K][1]>;
export type OpenLink = (url: string) => Promise<void>;

export type NotificationStatus = "off" | "on" | "blocked" | "unavailable";

export interface BoardHost {
  card?: CardTarget;
  draftScope?: string;
  root: HTMLElement;
  tool: Tool;
  openLink: OpenLink;
  reload: () => Promise<void>;
  notifications?: (enabled: boolean | null, locale: string) => Promise<NotificationStatus | null>;
  setWindowTheme?: (theme: ColorScheme | null) => Promise<void>;
  styleNonce?: string;
  selectedTask?: number | null;
  previousFilters?: Filters;
  previousView?: ViewState;
}

export interface BoardView {
  refresh(): Promise<void>;
  selectedTask(): number | null;
  filters(): Filters;
  viewState(): ViewState;
  poll(): void;
  dispose(): void;
}

export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
