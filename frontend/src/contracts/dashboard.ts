import type { TaskSummary, TaskVersion, Page } from "./tasks";
import type { ProjectOverview } from "./projects";
import type { DefectSummary } from "./defects";
import type { CheckOutcome } from "./delivery";
import type { Status, DuePeriod, Priority, QueueKind } from "../contract";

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
    kind: "task" | "defect"; id: number; title: string; event_label: string; resource_uri: string;
    completed: boolean; late: boolean; returns: number; summary: string; review_note: string;
  }>;
  markdown?: string;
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
  running: number;
  exceptions: number;
  waiting_input: number;
  recent: { id: number; task_id: number; title: string; kind: string; actor: string; created_at: string }[];
  watch_decisions: number;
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

export type DashboardSection = { [K in keyof DashboardSnapshot]: DashboardSnapshot[K] extends DashboardGroup<unknown> ? K : never }[keyof DashboardSnapshot];
export type PageDepths<Key extends string> = Partial<Record<Key, number>>;
export type DashboardPages = PageDepths<DashboardSection> & { view?: DashboardTab; recent?: boolean; queue?: QueueQuery & { after?: QueueKey } };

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
  tasks: TaskVersion[];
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

export interface BoardSnapshot extends BoardMetadata {
  lanes: Lane[];
}

export interface TodaySnapshot extends BoardMetadata {
  lanes: { period: DuePeriod; page: Page<TaskSummary> }[];
}

export interface WeekSnapshot extends BoardMetadata {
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

export interface CalendarSnapshot extends BoardMetadata {
  days: CalendarDay[];
  page: Page<TaskSummary>;
}
