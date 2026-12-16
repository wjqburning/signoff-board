import type { RenderedHtml } from "./tasks";
import type { TaskReference } from "./tasks";

export interface CiRun {
  name: string;
  url: string;
  commit: string;
  status: "passed" | "failed" | "pending" | "cancelled" | "unknown";
}

export const ciLabels = {
  passed: "Passed", failed: "Failed", pending: "Pending", cancelled: "Canceled", unknown: "Unknown",
} as const satisfies Record<CiRun["status"], string>;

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
    evidence?: RenderedHtml;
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
export type VerificationCheck =
  | { criterion: number; passed: boolean; evidence: RenderedHtml }
  | { criteria: number[]; outcome: CheckOutcome; evidence: RenderedHtml };

export interface ReportScope {
  link_id: number;
  kind: "rollback" | "dependencies";
  environment: string | null;
}

export interface ReportRecord {
  report: ReportScope & {
    request_id: string;
    expected_revision: number;
    rollback_sha: string | null;
    markdown: RenderedHtml;
  };
  actor: string;
  created_at: string;
  target_branch: string | null;
  target_base_sha: string | null;
}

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

export interface GitCommit {
  sha: string;
  subject: string;
  state: "automatic" | "confirmed" | "pending" | "excluded";
  reason?: "target_branch" | "branch_mismatch" | "shared_branch" | "other_task" | "unverified_base" | "merge" | "imported";
}

export interface GitLink {
  id: number;
  repository: string;
  worktree: string;
  branch: string;
  base_sha: string;
  commits?: { head: string; items: GitCommit[] };
}

export type GitAction =
  | { kind: "link_git"; repository: string; worktree: GitWorktree; base_sha: string | null }
  | { kind: "sync_git_commits"; link_id: number; decision?: { head: string; sha: string; linked: boolean } }
  | { kind: "unlink_git"; link_id: number };
