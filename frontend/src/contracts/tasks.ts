// Only the Rust UI projection can supply HTML to the Markdown renderer.
export type RenderedHtml = string & { readonly __renderedHtml: unique symbol };

import type { Project } from "./projects";
import type { AgentActivity } from "./dashboard";
import type { EnvironmentUpdate, GitLink, GitAction } from "./delivery";
import type { RoundComparison, Event, Edit } from "./history";
import type { Status, Priority, DefectStatus, Attachment, Recurrence, ProjectAction, WorktreeApp } from "../contract";

export interface TaskContext {
  branch: string | null;
  pr_url: string | null;
  session_url: string | null;
}

export interface TaskSource {
  kind: "codex_chat" | "github_issue" | "github_pull_request" | "codeup_merge_request";
  url: string;
}

export interface SourcePreview {
  source: TaskSource;
  repository: string | null;
  title: string | null;
  description: string | null;
  notice: string | null;
}

export interface Draft {
  title: string;
  description: string;
  criteria: string[];
}

export interface TaskVersion {
  task_id: number;
  expected_revision: number;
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

export interface ProposedTask {
  draft: Draft;
  depends_on: number[];
}

export interface BatchProposal {
  id: number;
  request_id: string;
  agent: string;
  project_id: number | null;
  project_name: string | null;
  tasks: ProposedTask[];
  proposal_html: TaskDetail["proposal_html"];
  stages: number[][];
  decision: "accepted" | "rejected" | null;
  task_ids: number[] | null;
}

export type PlanningAction = ProjectAction
  | { kind: "decide_batch"; proposal_id: number; request_id: string; accept: boolean }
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
  handoff_revision?: number;
  previous_session_url?: string;
  id: number;
  agent: string | null;
  created_at: string;
  body: RenderedHtml;
  reference: CommentQuote | null;
  attachments: Attachment[];
}

export interface TaskDetail {
  handoff_summary?: {
    comment_id: number; agent: string; created_at: string; revision: number; needs_review: boolean; body: RenderedHtml;
  };
  agent_activity: AgentActivity | null;
  worktree_shortcuts: boolean;
  git_links: GitLink[];
  comments: Page<TaskComment>;
  comments_since_verification: number | null;
  recurrence: Recurrence | null;
  project_notes_html: RenderedHtml;
  proposal_html: { description: RenderedHtml; criteria: RenderedHtml[] }[];
  proposal: { id: number; agent: string; children: ProposedTask[] } | null;
  attachments: Attachment[];
  task: Task & { description: RenderedHtml };
  relations: TaskRelations;
  raw_description: string;
  criteria_html?: RenderedHtml[];
  events: Page<Event>;
  earlier_progress?: Event;
  latest_verification: Event | null;
  latest_return?: Event;
  return_items: RenderedHtml[];
  comparison: RoundComparison | null;
  can_close_defect: boolean;
  latest_release?: Event;
  active_claim_event_id?: number;
  requirements_change?: { id: number; created_at: string; fields: Edit["changes"][number]["field"][]; message: string };
  earlier_verifications?: Page<Event>;
}
