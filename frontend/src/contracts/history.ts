import type { ProgressState } from "./dashboard";
import type {
  GitDelivery, EnvironmentRecord, EnvironmentObservation, CheckOutcome, VerificationCheck,
  ReportScope, ReportRecord,
} from "./delivery";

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

export interface McpAuditRecord {
  id: number;
  operation: string;
  created_at: string;
  client: string;
  agent: string | null;
  tool: string;
  task_id: number | null;
  resource: "task" | "project" | "defect" | "event" | "verification" | "comment" | "attachment" |
    "git_link" | "proposal" | "task_batch" | "prerequisite" | "edit" | "call";
  resource_id: number | null;
  outcome: "created" | "updated" | "deleted" | "failed";
  fields: string[];
}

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
