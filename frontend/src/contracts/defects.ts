import type { RenderedHtml } from "./tasks";
import type { Severity, DefectStatus, Attachment, DefectOrigin } from "../contract";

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

export type MatchReason = "title" | "description" | "path" | "frame";

export interface Defect extends DefectSummary {
  possible_duplicates: (DefectSummary & { match_reasons: MatchReason[] })[];
  merged_count: number;
  attachments: Attachment[];
  description: string;
  description_html: RenderedHtml;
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
