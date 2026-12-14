import type { LanguagePreference } from "./i18n";
import type { ColorScheme, ThemePreference } from "./theme";

export const lanes = [
  ["planned", "Planning"],
  ["ready", "Ready"],
  ["in_progress", "In Progress"],
  ["in_review", "Human Review"],
  ["done", "Done"],
] as const;

export const taskStatuses = [...lanes, ["canceled", "Canceled"]] as const;
export type Status = (typeof taskStatuses)[number][0];

export function isClosed(status: Status) {
  return status === "done" || status === "canceled";
}

export function taskStatusLabel({ status, in_inbox }: { status: Status; in_inbox?: boolean }, archived = false) {
  if (in_inbox) return "Inbox";
  if (archived && status === "done") return "Archived";
  return taskStatuses.find(([value]) => value === status)![1];
}

export type InitialStatus = "planned" | "ready";
export type BoardScope = "board" | "archive" | "inbox";
export type ViewScope = BoardScope | "dashboard" | "today" | "week" | "calendar";
export type ViewPage = "search" | "projects" | "project-detail" | "defects" | "settings" | "task-detail";
export type DuePeriod = "planned_today" | "overdue" | "due_today";
export type Decision = "approve" | "approve_and_close" | "return";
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
  target_environments: string[];
  environment_branches: Record<string, string>;
  notes?: string;
  task_count: number;
  created_at: string;
  updated_at: string;
}

export function isLocalRepository(repository: Project["repository"]) {
  return !!repository && !/^https?:\/\//i.test(repository);
}

export function environmentBranch(project: Project, name: string) {
  return Object.hasOwn(project.environment_branches, name) ? project.environment_branches[name] : null;
}

export interface ProjectOverview extends Project {
  notes_excerpt: string;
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
  target_environments: string[];
  environment_branches: Record<string, string>;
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
  ["pr_url", "MR / PR URL"],
  ["session_url", "Agent session URL"],
] as const satisfies ReadonlyArray<readonly [keyof TaskContext, string]>;

export interface Draft {
  title: string;
  description: string;
  criteria: string[];
}

export interface Task extends Draft {
  in_inbox: boolean;
  requires_launch_id: boolean;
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
  | { kind: "task"; id: number; title: string; project: string | null; status: Status; archived: boolean; in_inbox: boolean }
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

export interface GraphTask extends TaskReference {
  parent_id: number | null;
  prerequisite_ids: number[];
  blocked: boolean;
}

export interface TaskGraph {
  tasks: GraphTask[];
  critical: Array<{ task_id: number; affected: number }>;
  truncated: boolean;
}

export interface TaskRelations {
  parent: TaskReference | null;
  children: TaskReference[];
  prerequisites: TaskReference[];
}

export interface TaskSummary extends TaskReference {
  in_inbox: boolean;
  requires_launch_id: boolean;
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
  | { kind: "duplicate"; original_id: number; original_revision: number }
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

export type MatchReason = "title" | "description" | "path" | "frame";

export interface Defect extends DefectSummary {
  possible_duplicates: (DefectSummary & { match_reasons: MatchReason[] })[];
  merged_count: number;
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
  notes_html: string;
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

export type ProgressState = "running" | "waiting_input" | "blocked" | "failed";
export type AgentState = ProgressState | "waiting_start" | "in_review" | "interrupted" | "unknown";

export interface AgentActivity {
  state: AgentState;
  quiet_at: number | null;
  event_id: number | null;
  decision_key: string | null;
  verification_outcome: CheckOutcome | null;
  kind: "handoff" | "claimed" | "progress" | "agent_verification" | "returned" | "released";
  agent: string;
  created_at: string;
  note: string;
}

export type DashboardTab = "overview" | "agent" | "queue" | "report";

export interface ReportView {
  period: "day" | "week";
  date?: string;
  project_id: number | null;
  page: number;
}

interface ReportSpans {
  execution_seconds: number;
  input_seconds: number;
  review_seconds: number;
}

export interface WorkReport {
  start_date: string;
  end_date: string;
  page: number;
  pages: number;
  totals: ReportSpans & { completed: number; late: number; returns: number; fixed: number };
  agent_performance: Array<{
    agent: string;
    completed: number;
    approved_rounds: number;
    reviewed_rounds: number;
    pass_rate_pct: number | null;
    rework_tasks: number;
    returns: number;
    retest_returns: number;
    average_delivery_seconds: number | null;
    timed_rounds: number;
  }>;
  items: Array<ReportSpans & {
    kind: "task" | "defect"; id: number; title: string; event_label: string;
    completed: boolean; late: boolean; returns: number; summary: string; review_note: string;
  }>;
  markdown: string;
}
export const queueLabels = {
  review: "Task review", needs_review: "Defect triage", awaiting_verification: "Fix verification",
  waiting_input: "Waiting for input", failed: "Execution failed",
  blocked: "Blocked", interrupted: "Interrupted agent work", proposal: "Subtask proposal",
} as const;
export type QueueKind = keyof typeof queueLabels;
export function isQueueKind(value: string): value is QueueKind {
  return Object.hasOwn(queueLabels, value);
}
export interface QueueKey {
  attention: boolean;
  kind: QueueKind;
  id: number;
}
export interface QueueQuery {
  kind: QueueKind | null;
  project_id: number | null;
  page: number;
}
export interface ReviewQueue extends QueueQuery, DashboardGroup<QueueKey & {
  title: string; project_id: number | null; decision_key: string; blocked: boolean; preview: string;
}> {
  next_index: number;
}

export interface DashboardSnapshot {
  inbox_count: number;
  queue: ReviewQueue | null;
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

export type DashboardSection = Exclude<keyof DashboardSnapshot, "inbox_count" | "projects" | "activity" | "tags" | "queue">;
export type PageDepths<Key extends string> = Partial<Record<Key, number>>;
export type DashboardPages = PageDepths<DashboardSection> & { queue?: QueueQuery & { after?: QueueKey } };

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
  inbox: number;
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

export interface CalendarMarker extends Pick<TaskSummary, "id" | "title" | "edit_revision"> {
  count: number;
}

export interface CalendarDay {
  date: string;
  planned: CalendarMarker | null;
  due: CalendarMarker | null;
}

export interface CalendarMove {
  task_id: number;
  expected_revision: number;
  field: "planned_date" | "due_date";
  from: string;
}

interface CalendarSnapshot extends BoardMetadata {
  days: CalendarDay[];
  page: Page<TaskSummary>;
}

export interface CiRun {
  name: string;
  url: string;
  commit: string;
  status: "passed" | "failed" | "pending" | "cancelled" | "unknown";
}

export interface RoundAudit {
  verification_id: number;
  result_sha: string;
  verified_commits: number;
  head: string;
  includes_result: boolean;
  changed_paths: number;
  dirty: boolean;
  reported_ci_runs: number;
  ci_matching_result: number;
  ci_passing_on_result: number;
}

export interface GitDelivery {
  ci?: CiRun[];
  link_id: number;
  source_branch: string;
  base_sha: string;
  result_sha: string;
  suggested_target?: string;
  feature_commits: string[];
  push_status: "not_pushed" | "partial" | "pushed" | "unknown";
  dependencies: string[];
  outstanding_issues: string[];
  review_url?: string;
}

export interface EnvironmentState {
  source_branch: string;
  target_branch: string | null;
  target_base_sha: string | null;
  review_url: string | null;
  merge_sha: string | null;
  push_status: GitDelivery["push_status"];
  merge_status: "unknown" | "not_merged" | "merged";
  deployment_status: "unknown" | "not_deployed" | "deployed";
}

interface EnvironmentEntry {
  link_id: number;
  environment: string;
  state: EnvironmentState;
}

export interface EnvironmentRecord extends EnvironmentEntry {
  revision: number;
  actor: string;
  updated_at: string;
}

export interface EnvironmentObservation {
  link_id: number;
  state: EnvironmentState;
  update: {
    environment: string;
    expected_revision: number;
    changes: Partial<EnvironmentState>;
    evidence?: string;
  };
  request_id: string;
  revision: number;
  agent: string;
  created_at: string;
}

export interface EnvironmentUpdate extends EnvironmentEntry {
  task_id: number;
  verification_id: number;
  expected_revision: number;
}

export type CheckOutcome = "passed" | "failed" | "not_run" | "blocked";
type VerificationCheck =
  | { criterion: number; passed: boolean; evidence: string }
  | { criteria: number[]; outcome: CheckOutcome; evidence: string };

interface ReportScope {
  link_id: number;
  kind: "rollback" | "dependencies";
  environment: string | null;
}

export interface ReportRecord {
  report: ReportScope & {
    request_id: string;
    expected_revision: number;
    rollback_sha: string | null;
    markdown: string;
  };
  actor: string;
  created_at: string;
  target_branch: string | null;
  target_base_sha: string | null;
}

export interface RoundComparison {
  baseline_id: number;
  baseline_at: string;
  criteria: ("new" | "changed" | "unchanged" | "ambiguous")[];
  previous_evidence: { current_criteria: number[]; outcome: CheckOutcome; evidence: string }[];
  expired_criteria: string[];
  expired_results: string[];
  added_files: number[];
  added_commits: number[];
  added_tests: number[];
  added_references: number[];
}

export interface Event {
  progress_state?: ProgressState;
  delivery_reports?: ReportRecord[];
  delivery_reminders?: (ReportScope & {verification_id: number})[];
  verification_outcome?: CheckOutcome;
  delivery_environments?: EnvironmentRecord[];
  environment_observations?: EnvironmentObservation[];
  id: number;
  kind: string;
  actor: string;
  note: string;
  created_at: string;
  verification: {
    deliveries?: GitDelivery[];
    checks: VerificationCheck[];
    responses?: { return_id: number; item: number; criterion?: number; addressed: boolean; note: string }[];
    defect_retest?: { defect_id: number; expected_revision: number; criterion: number };
    files?: string[];
    commits?: string[];
    tests?: string[];
    references: string[];
  } | null;
  execution_snapshot?: { title: string; description: string; criteria: string[] };
  execution_description_html?: string;
  execution_criteria_html?: string[];
  verification_brief?: { title: string; description: string };
  verification_criteria?: string[];
  verification_description_html?: string;
  tests_html?: string[];
  delivery_notes_html?: Record<number, { dependencies: string[]; outstanding_issues: string[] }>;
  verification_criteria_html?: string[];
}

export type EditTarget = { task: number } | { defect: number };

export interface Edit {
  id: number;
  actor: string;
  created_at: string;
  changes: Array<{
    field: "duplicate_of" | "status" | "tags" | "title" | "description" | "criteria" | "priority" | "due_date" | "planned_date" |
      "project" | "branch" | "pr_url" | "session_url" | "severity" | "attachments";
    before: string;
    after: string;
  }>;
}

export interface Recurrence { cadence: "daily" | "weekly" | "monthly"; next_on: string }
export type ProjectAction =
  | { kind: "favorite" | "archive_project"; project_id: number; value: boolean }
  | { kind: "open_repository"; project_id: number; app: "finder" | "terminal" | "editor" | "codex" | "cursor" | "antigravity" };
export const worktreeApps = [
  ["openidea", "OpenIDEA"], ["editor", "VS Code"], ["cursor", "Cursor"], ["finder", "Finder"],
] as const;
export type WorktreeApp = (typeof worktreeApps)[number][0];

export type GitTargetCheck = { environment: string; branch: string | null } & (
  | { kind: "unavailable"; reason: string }
  | { kind: "compared"; target_sha: string; contains_head: boolean; included: number; equivalent: number; differing_files: number }
);

export interface GitDeliveryCheck {
  source_branch: string;
  base_sha: string;
  head: string;
  files: number;
  commits: number;
  targets: GitTargetCheck[];
}

export function gitEvidenceLabel(check: Pick<GitDeliveryCheck, "commits" | "files">, target: Extract<GitTargetCheck, { kind: "compared" }>) {
  if (target.contains_head) return "Result commit in history";
  if (check.commits && target.included === check.commits) return "All original commits in history";
  const matched = target.included + target.equivalent;
  if (matched && matched === check.commits) return "Equivalent patches found";
  if (matched) return "Partial commit match";
  if (check.files && !target.differing_files) return "Paths match · verify manually";
  return "No matching commits found";
}

export interface GitSummary {
  head: string;
  commits: number;
  files: number;
  insertions: number;
  deletions: number;
  binary_files: number;
  dirty: boolean;
  diff_command: string;
}

export interface WorktreeStatus {
  path: string;
  checkout:
    | { kind: "missing" }
    | { kind: "unavailable"; reason: string }
    | { kind: "present"; branch: string | null; head: string; main: boolean; configured: boolean; locked: boolean; dirty: boolean };
  tasks: (TaskReference & { branches: string[]; agent: string | null })[];
  task_count: number;
  active_count: number;
  retained: boolean;
}

export interface WorktreePage {
  items: WorktreeStatus[];
  has_more: boolean;
}

export interface GitWorktree {
  path: string;
  branch: string;
  head: string;
}

export type GitAction =
  | { kind: "link_git"; repository: string; worktree: GitWorktree; base_sha: string | null }
  | { kind: "unlink_git"; link_id: number };

export type PlanningAction = ProjectAction
  | { kind: "set_delivery_environment"; update: EnvironmentUpdate }
  | { kind: "open_worktree"; task_id: number; link_id: number; expected_head: string | null; app: WorktreeApp }
  | ({ task_id: number; expected_revision: number } & (
    | GitAction
    | { kind: "move"; target: Status; before_id: number | null }
    | { kind: "repeat"; rule: Recurrence | null }
    | { kind: "decide"; proposal_id: number; accept: boolean }
  ));

export type CommentReference = { event: number } | { edit: number } | { comment: number };
export interface CommentQuote {
  target: CommentReference;
  actor: string;
  created_at: string;
  excerpt: string;
}

export interface TaskComment {
  previous_session_url?: string;
  id: number;
  agent: string | null;
  created_at: string;
  body: string;
  reference: CommentQuote | null;
  attachments: Attachment[];
}

export interface TaskDetail {
  agent_activity: AgentActivity | null;
  worktree_shortcuts: boolean;
  git_links: { id: number; repository: string; worktree: string; branch: string; base_sha: string }[];
  comments: Page<TaskComment>;
  recurrence: Recurrence | null;
  project_notes_html: string;
  proposal_html: { description: string; criteria: string[] }[];
  proposal: { id: number; agent: string; children: { draft: Draft; depends_on: number[] }[] } | null;
  attachments: Attachment[];
  task: Task;
  relations: TaskRelations;
  raw_description: string;
  criteria_html?: string[];
  events: Page<Event>;
  latest_verification: Event | null;
  latest_return?: Event;
  return_items: string[];
  comparison: RoundComparison | null;
  can_close_defect: boolean;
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

export type ActivitySource = "events" | "edits" | "comments";
export type TimelineFilter = "all" | ActivitySource;

export interface DetailView {
  timelineFilter: TimelineFilter;
  activityPages: number;
  verificationPages: number;
  historyOpen: boolean;
  criterion: string;
}

export const initialDetailView = (): DetailView => ({
  timelineFilter: "all", activityPages: 1, verificationPages: 0, historyOpen: false, criterion: "",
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

export type DefectOrigin = ProjectReturn | (ScrollPosition & { page: "dashboard" | "search" | "card"; focusId: string; queueItem?: QueueKey });

export type TaskReturn = ProjectReturn | (ScrollPosition & { page: "defects" | "search" | null; focusId?: string; queueItem?: QueueKey });

export type RecordLayout = "cards" | "list";

interface ViewState {
  layout?: RecordLayout;
  language?: LanguagePreference;
  theme?: ThemePreference;
  scope: ViewScope;
  lanePages: PageDepths<Status>;
  archivePages: PageDepths<Status>;
  inboxPages?: PageDepths<Status>;
  inboxFilters?: Filters;
  dashboardPages?: DashboardPages;
  dashboardTab?: DashboardTab;
  reportView?: ReportView;
  todayPages?: PageDepths<DuePeriod>;
  weekPages?: PageDepths<string>;
  calendar?: { date: string; pages: number };
  search?: SearchView;
  managementPage?: ViewPage | null;
  projectView?: ProjectView;
  defects?: DefectView;
  detail: DetailView;
  taskReturn?: TaskReturn;
  reviewDraft?: ReviewDraft;
}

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
  | { kind: "preview"; token: string; counts: { projects: number; tasks: number; defects: number; attachments: number } }
  | { kind: "restored"; safety: string };

export type AgentClient = "codex" | "claude_code" | "cursor" | "gemini_cli" | "antigravity" | "other";
export type LaunchMode = "open" | "copy";
export interface AgentLaunch {
  task_id: number;
  expected_revision: number;
  locale: "en" | "zh-CN";
  mode: { open: AgentClient } | { copy: AgentClient };
}
export interface TransferDetails {
  claim_event_id?: number;
  expected_event_id: number;
  reason: string;
}
export type Handoff = { kind: "draft" } | { kind: "prompt"; prompt: string };
export type QuickTaskCard = { kind: "new_task"; sentence?: string; requestId: string };
export type CardTarget =
  | { kind: "queue" }
  | { kind: "agent_status" }
  | QuickTaskCard
  | { kind: "verify_defect"; id: number; revision: number }
  | { kind: "task" | "defect" | "project"; id: number }
  | { kind: "review"; id: number; verificationId: number }
  | { kind: "plan"; date: string }
  | { kind: "ready" };

export interface Commands {
  ui_card_task: [{ request_id: string }, { task_id: number | null }];
  ui_editor_options: [Record<string, never>, Pick<BoardMetadata, "projects" | "tags">];
  ui_project_overview: [{ project_id: number }, ProjectOverview];
  ui_agent_setup: [{ client: AgentClient; install: boolean }, { config: string; target: string | null }];
  ui_task_transfer: [{ action: TransferAction }, TransferReply];
  ui_backup: [{ action: BackupAction }, BackupReply];
  ui_read_attachment: [{ attachment_id: number; limit: number }, { data: string }];
  ui_export_attachment: [{ attachment_id: number }, { name: string }];
  ui_project_snapshot: [{ project_id: number; before_task?: number; before_defect?: number; filters: ProjectFilters }, ProjectSnapshot];
  ui_list_defects: [{ duplicate_of?: number; status: DefectStatus | null; severity?: Severity; before_id?: number; query?: string }, Page<DefectSummary>];
  ui_get_defect: [{ defect_id: number }, Defect];
  ui_create_defect: [{ attachments: AttachmentChanges; draft: DefectDraft }, Defect];
  ui_edit_defect: [{ attachments: AttachmentChanges; defect_id: number; expected_revision: number; draft: DefectDraft }, Defect];
  ui_defect_action: [{ defect_id: number; expected_revision: number; action: DefectAction }, Defect];
  ui_convert_defect: [{ defect_id: number; expected_revision: number }, Task];
  ui_board_revision: [Record<string, never>, { revision: number; draft_scope: string }];
  ui_preview_markdown: [{ source: string }, { html: string }];
  ui_board_snapshot: [Filters & { lane_pages?: PageDepths<Status>; scope?: BoardScope }, BoardSnapshot];
  get_work_report: [Required<ReportView> & { locale: Exclude<LanguagePreference, "system"> }, WorkReport];
  ui_dashboard_snapshot: [{ date: string; pages: DashboardPages }, DashboardSnapshot];
  ui_today_snapshot: [{ date: string; filters: Filters["filters"]; pages: PageDepths<DuePeriod> }, TodaySnapshot];
  ui_week_snapshot: [{ date: string; filters: Filters["filters"]; pages: PageDepths<string> }, WeekSnapshot];
  ui_calendar_snapshot: [{ date: string; filters: Filters["filters"]; pages: number }, CalendarSnapshot];
  ui_list_due_tasks: [{ date: string; period: DuePeriod; before_id?: number; filters: Filters["filters"] }, Page<TaskSummary>];
  list_tasks: [{ status: Status; before_id?: number; filters: Filters["filters"]; include_blocked: boolean }, Page<TaskSummary>];
  list_inbox: [{ before_id?: number; filters: Filters["filters"] }, Page<TaskSummary>];
  ui_list_archived: [{ before_id: number; filters: Filters["filters"] }, Page<TaskSummary>];
  ui_archive_task: [{ task_id: number }, Task];
  ui_unarchive_task: [{ task_id: number; expected_revision: number }, Task];
  ui_delete_archived_task: [{ task_id: number; expected_revision: number }, { deleted: true }];
  ui_start_agent_task: [AgentLaunch, Handoff];
  ui_transfer_agent_task: [{ transfer: AgentLaunch & TransferDetails }, { revision: number; handoff: Handoff; open_error: string | null }];
  ui_open_codex_draft: [{ url: string; prompt: string }, { opened: true }];
  ui_get_task: [{ task_id: number; before_event_id?: number; activity_pages?: number; verification_pages?: number }, TaskDetail];
  ui_add_task_comment: [{ task_id: number; request_id: string; body: string; reference?: CommentReference;
    files: AttachmentChanges["add"] }, { id: number }];
  ui_list_task_comments: [{ task_id: number; before_id: number }, Page<TaskComment>];
  ui_edit_history: [{ target: EditTarget; before_id?: number }, Page<Edit>];
  ui_verification_history: [{ task_id: number; before_event_id: number }, Page<Event>];
  ui_create_project: [ProjectDraft, Project];
  ui_update_project: [{ project_id: number } & ProjectDraft, Project];
  ui_delete_project: [{ project_id: number }, { deleted: true }];
  ui_create_task: [Draft & { card_request_id?: string; attachments: AttachmentChanges; project_id: number | null; context: TaskContext; source_url?: string;
    placement: { tags: string[]; status: InitialStatus | "inbox"; priority: Priority; parent_task_id?: number; due_date: string | null; planned_date: string | null } }, Task];
  ui_preview_task_source: [{ url: string }, SourcePreview];
  ui_edit_task: [{ attachments: AttachmentChanges; task_id: number; expected_revision: number; draft: Draft | null; project_id: number | null;
    context: TaskContext; tags: string[]; priority: Priority; schedule: { due_date: string | null; planned_date: string | null } }, Task];
  ui_global_search: [SearchView, { items: SearchHit[]; has_more: boolean }];
  ui_task_templates: [{ action: { kind: "list" } | { kind: "save"; draft: Draft } | { kind: "delete"; id: number } }, { items: { id: number; draft: Draft }[] }];
  ui_audit_verification: [{ task_id: number; link_id: number; verification_id: number }, RoundAudit];
  ui_check_git_delivery: [{ task_id: number; link_id: number; verification_id: number | null }, GitDeliveryCheck];
  ui_git_summary: [{ task_id: number; link_id: number }, GitSummary];
  ui_worktree_status: [{ project_id: number; task_id?: number; page: number }, WorktreePage];
  ui_git_worktrees: [{ task_id: number }, { items: GitWorktree[] }];
  ui_plan: [{ action: PlanningAction }, {ok: boolean}];
  ui_batch_tasks: [{ batch: TaskBatch }, { changed: number }];
  ui_edit_task_card: [{ task_id: number; expected_revision: number; changes: CardChanges }, Task];
  ui_set_today_plan: [{ task_id: number; expected_revision: number; date: string; planned: boolean }, Task];
  ui_advance_task: [{ task_id: number; expected_revision: number; action: TaskAction | "reopen" | { cancel: { reason: string; expected_event_id: number | null } } }, Task];
  get_task_graph: [{ task_id: number }, TaskGraph];
  ui_search_prerequisites: [{ task_id: number; query: string }, { items: TaskReference[] }];
  ui_update_dependency: [{ task_id: number; blocker_id: number; action: "add" | "remove" }, TaskRelations];
  ui_review_task: [{ task_id: number; verification_id: number; decision: Decision; note: string }, Task];
  ui_release_claim: [{ task_id: number; claim_event_id: number; reason: string }, Task];
}

export type Tool = <K extends keyof Commands>(name: K, args: Commands[K][0]) => Promise<Commands[K][1]>;
export type OpenLink = (url: string) => Promise<void>;

export type NotificationStatus = "off" | "on" | "blocked" | "unavailable";

export interface BoardHost {
  shortcutError?: string;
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
  quickTask(): void;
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
