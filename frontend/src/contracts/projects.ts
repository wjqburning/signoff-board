import type { RenderedHtml } from "./tasks";
import type { TaskSummary, Page } from "./tasks";
import type { DefectSummary } from "./defects";
import type { Status, Priority, DefectStatus, ScrollPosition } from "../contract";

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

export interface ProjectSnapshot {
  notes_html: RenderedHtml;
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
