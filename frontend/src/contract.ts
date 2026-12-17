import type { LanguagePreference } from "./i18n";
import type { ColorScheme, ThemePreference } from "./theme";
import type { Task, TaskContext, TaskSource, SearchView } from "./contracts/tasks";
export type {
  RenderedHtml, TaskContext, Draft, Task, SearchView, SearchHit, CardChanges, TaskReference, GraphTask,
  TaskGraph, TaskRelations, TaskSummary, Page, ProposedTask, BatchProposal, PlanningAction,
  CommentReference, CommentQuote, TaskComment, TaskDetail,
} from "./contracts/tasks";
import type { Project, ProjectView } from "./contracts/projects";
export type { Project, ProjectOverview, ProjectDraft, ProjectSnapshot, ProjectFilters, ProjectView } from "./contracts/projects";
import type { DefectView } from "./contracts/defects";
export type { DefectAction, DefectDraft, DefectSummary, MatchReason, Defect, DefectRoute, DefectView } from "./contracts/defects";
import type { DashboardTab, ReportView, QueueKey, PageDepths, DashboardPages } from "./contracts/dashboard";
export type {
  ProgressState, AgentState, AgentActivity, DashboardTab, ReportView, WorkReport, QueueKey,
  QueueQuery, ReviewQueue, DashboardSnapshot, DashboardSection, PageDepths, DashboardPages,
  BatchAction, TaskBatch, PendingCounts, BoardMetadata, CalendarMarker, CalendarDay, CalendarMove,
} from "./contracts/dashboard";
import type { GitTargetCheck, GitDeliveryCheck, GitCommit } from "./contracts/delivery";
export type {
  CiRun, RoundAudit, GitDelivery, EnvironmentState, EnvironmentRecord, EnvironmentObservation,
  EnvironmentUpdate, CheckOutcome, ReportRecord, GitTargetCheck, GitDeliveryCheck, GitSummary,
  WorktreeStatus, WorktreePage, GitWorktree, GitCommit, GitLink, GitAction,
} from "./contracts/delivery";
export type { RoundComparison, Event, EditTarget, McpAuditRecord, Edit } from "./contracts/history";
import type { Tool, OpenLink } from "./contracts/tools";
export type {
  TransferFormat, TaskImportFile, TransferAction, ImportPreview, BackupAction, BackupReply,
  AgentClient, LaunchMode, AgentLaunch, TransferDetails, Handoff, Commands, Tool, OpenLink,
} from "./contracts/tools";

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
export type ViewPage = "prompts" | "watchlist" | "search" | "projects" | "project-detail" | "defects" | "settings" | "task-detail" | "queue-decision";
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

export function isLocalRepository(repository: Project["repository"]) {
  return !!repository && !/^https?:\/\//i.test(repository);
}

export function projectEnvironments(project: Project) {
  const branches = project.environment_branches;
  return project.target_environments.map(name => ({
    name, branch: Object.hasOwn(branches, name) ? branches[name] : "",
  }));
}

export function environmentFields(rows: { name: string; branch: string }[]) {
  const targets = rows.map(row => ({ name: row.name.trim(), branch: row.branch.trim() }));
  return {
    target_environments: targets.map(row => row.name),
    environment_branches: Object.fromEntries(targets.filter(row => row.branch).map(row => [row.name, row.branch])),
  };
}

export const sourceLabels = {
  codex_chat: "Codex chat", github_issue: "GitHub Issue", github_pull_request: "GitHub pull request", codeup_merge_request: "Codeup MR",
} as const satisfies Record<TaskSource["kind"], string>;

export function taskReviewLinks({ source, context }: Pick<Task, "source" | "context">) {
  const links: { url: string; label: "Open Codeup MR" | "Open GitHub PR" | "Open MR / PR" }[] = [];
  if (source?.kind === "github_pull_request" || source?.kind === "codeup_merge_request") {
    links.push({ url: source.url, label: source.kind === "codeup_merge_request" ? "Open Codeup MR" : "Open GitHub PR" });
  }
  if (context.pr_url && context.pr_url !== links[0]?.url) links.push({ url: context.pr_url, label: "Open MR / PR" });
  return links;
}

export const contextFields = [
  ["branch", "Branch"],
  ["pr_url", "MR / PR URL"],
  ["session_url", "Agent session URL"],
] as const satisfies ReadonlyArray<readonly [keyof TaskContext, string]>;

export function isPersonalWork(task: { status: Status; agent: string | null }): boolean {
  return task.agent === null && (task.status === "in_progress" || task.status === "done");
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

export const queueLabels = {
  review: "Task review", needs_review: "Defect triage", awaiting_verification: "Fix verification",
  waiting_input: "Waiting for input", failed: "Execution failed",
  blocked: "Blocked", interrupted: "Interrupted agent work", proposal: "Subtask proposal", task_batch: "Task batch", watch: "Watch decision",
} as const;
export type QueueKind = keyof typeof queueLabels;
export function isQueueKind(value: string): value is QueueKind {
  return Object.hasOwn(queueLabels, value);
}
export interface Recurrence { cadence: "daily" | "weekly" | "monthly"; next_on: string }
export type ProjectAction =
  | { kind: "favorite" | "archive_project"; project_id: number; value: boolean }
  | { kind: "open_repository"; project_id: number; app: "finder" | "terminal" | "editor" | "codex" | "cursor" | "antigravity" };
export const worktreeApps = [
  ["openidea", "OpenIDEA"], ["editor", "VS Code"], ["cursor", "Cursor"], ["finder", "Finder"],
] as const;
export type WorktreeApp = (typeof worktreeApps)[number][0];

export function gitEvidenceLabel(check: Pick<GitDeliveryCheck, "commits" | "files">, target: Extract<GitTargetCheck, { kind: "compared" }>) {
  if (target.contains_head) return "Result commit in history";
  if (check.commits && target.included === check.commits) return "All original commits in history";
  const matched = target.included + target.equivalent;
  if (matched && matched === check.commits) return "Equivalent patches found";
  if (matched) return "Partial commit match";
  if (check.files && !target.differing_files) return "Paths match · verify manually";
  return "No matching commits found";
}

export function isLinkedCommit(commit: GitCommit) {
  return commit.state === "automatic" || commit.state === "confirmed";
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

export interface TaskLocation {
  id: number;
  view: DetailView;
  draft?: ReviewDraft;
  position: ScrollPosition;
  focusId?: string;
}

export interface TaskOrigin extends TaskLocation {
  page: "task-detail";
  origin: TaskReturn;
  trail: TaskLocation[];
}

export type DefectOrigin = ProjectReturn | TaskOrigin | (ScrollPosition & { page: "dashboard" | "search" | "card" | "watchlist"; focusId: string; queueItem?: QueueKey });

export type TaskReturn = ProjectReturn | (ScrollPosition & { page: "defects" | "search" | "watchlist" | null; focusId?: string; queueItem?: QueueKey });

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
  watchLinkId?: number;
  promptContext?: import("./contracts/prompts").PromptContext;
  watchlist?: import("./contracts/watchlist").WatchQuery;
  managementPage?: ViewPage | null;
  projectView?: ProjectView;
  defects?: DefectView;
  detail: DetailView;
  taskReturn?: TaskReturn;
  taskTrail?: TaskLocation[];
  reviewDraft?: ReviewDraft;
}

export type QuickTaskCard = { kind: "new_task"; sentence?: string; requestId: string };
export type CardTarget =
  | { kind: "queue" }
  | { kind: "agent_status" }
  | { kind: "task_batch" | "watch"; id: number }
  | QuickTaskCard
  | { kind: "verify_defect"; id: number; revision: number }
  | { kind: "task" | "defect" | "project"; id: number }
  | { kind: "review"; id: number; verificationId: number }
  | { kind: "plan"; date: string }
  | { kind: "ready" };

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
