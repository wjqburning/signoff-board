import type { RenderedHtml } from "./tasks";
import type { CiRun } from "./delivery";
import type { Priority } from "../contract";

export const watchStages = {
  watching: "Watching", planned: "Ready to contribute", working: "In development",
  waiting: "Waiting for maintainer", review: "In code review", action: "Action needed", done: "Done",
} as const;

export const watchRelations = {
  following: "Following only", author: "Opened by me", participant: "Participating", dependency: "Upstream dependency",
} as const;

export interface WatchFields {
  title: string;
  stage: keyof typeof watchStages;
  relation: keyof typeof watchRelations;
  priority: Priority;
  reason: string;
}

export const remoteStates = {
  open: "Open on GitHub", draft: "Draft PR", closed: "Closed on GitHub",
  merged: "Merged on GitHub", unknown: "Remote state unknown",
} as const;

export const codeupStates = {
  open: "Open on Codeup", draft: "Draft MR", closed: "Closed on Codeup",
  merged: "Merged on Codeup", unknown: "Remote state unknown",
} as const satisfies Record<keyof typeof remoteStates, string>;

export interface RemoteChecks {
  maintainer_reply?: string;
  head_sha?: string;
  review?: "pending" | "approved" | "changes_requested" | "unknown";
  conflicts?: "clear" | "conflicting" | "unknown";
  ci?: CiRun["status"];
  merge_sha?: string;
}

interface WatchCheck {
  decision: { id: number; question: string; acknowledged_at: string | null } | null;
  checks: RemoteChecks;
  id: number;
  state: keyof typeof remoteStates | null;
  checked_at: string;
}

export interface WatchHistoryEntry extends WatchCheck {
  changes: (keyof RemoteChecks | "decision" | "state" | "title" | "summary" | "remote_updated_at")[];
  title: string;
  agent: string;
  observed_at: string;
  remote_updated_at: string | null;
  summary_html: RenderedHtml;
}

export interface WatchItem {
  provider: "github" | "codeup";
  latest: WatchCheck | null;
  link_count: number;
  id: number;
  revision: string;
  repository: string;
  number: number;
  url: string;
  is_pr: boolean;
  fields: WatchFields;
  reason_html: RenderedHtml;
  summary_preview: string;
  favorite: boolean;
  archived: boolean;
}

export interface WatchSummary extends Pick<WatchItem, "id" | "revision" | "provider" | "is_pr" | "url" | "archived"> {
  title: string;
  latest: WatchHistoryEntry | null;
  decision_key: string | null;
}

export type AcknowledgeWatch = Pick<WatchItem, "id" | "revision"> & {
  kind: "acknowledge"; snapshot_id: number; decision_id: number;
};

export interface WatchQuery {
  query: string;
  repository: string;
  is_pr: boolean | null;
  stage: WatchFields["stage"] | null;
  relation: WatchFields["relation"] | null;
  archived: boolean;
  favorites_only: boolean;
  focus?: "completed" | "archive_ready";
  page: number;
}

export interface WatchPage {
  contributions?: Record<WatchFields["relation"], number> & {
    completed: number;
    closed_issues: number;
    merged_prs: number;
    merged_mrs: number;
    archive_ready: number;
  };
  items: WatchItem[];
  total: number;
  page: number;
  pages: number;
}

export type WatchAction =
  | AcknowledgeWatch
  | { kind: "archive_page"; items: { id: number; revision: string; snapshot_id: number }[] }
  | { kind: "add"; url: string; fields: WatchFields }
  | (Pick<WatchItem, "id" | "revision"> & (
    | { kind: "edit"; fields: WatchFields }
    | { kind: "favorite"; favorite: boolean }
    | { kind: "archive"; archived: boolean }
  ));

export type WatchOwner = { watch: number } | { task: number } | { defect: number };

export type WatchLink = {
  id: number;
  watch_id: number;
  watch_title: string;
  url: string;
  archived: boolean;
  title: string;
  converted: boolean;
} & ({ task_id: number; defect_id: null } | { task_id: null; defect_id: number });

export interface WatchInfo {
  id: number;
  title: string;
  revision: string;
  priority: Priority;
  archived: boolean;
  url: string;
  converted_task_id: number | null;
}

export type LinkAction =
  | { kind: "convert"; title: string; project_id: number | null }
  | { kind: "link_task"; task_id: number }
  | { kind: "link_defect"; defect_id: number }
  | { kind: "unlink"; link_id: number };
