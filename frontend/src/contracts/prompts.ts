export interface PromptDraft {
  project_id: number | null;
  name: string;
  category: string;
  tags: string[];
  body: string;
}

export interface PromptSummary extends Omit<PromptDraft, "body"> {
  id: number;
  version: number;
  revision: string;
  favorite: boolean;
  archived: boolean;
  author: string;
  updated_at: string;
}

export interface Prompt extends PromptSummary {
  body: string;
  variables: string[];
}

export interface PromptContext {
  project_id?: number;
  task_id?: number;
  defect_id?: number;
}

export interface PromptQuery {
  project_id?: number;
  query: string;
  category: string;
  tag: string;
  favorites_only: boolean;
  archived: boolean;
  page: number;
}

export interface PromptPage {
  items: PromptSummary[];
  has_more: boolean;
}

interface PromptKey {
  prompt_id: number;
  revision: string;
}

export type PromptAction = { kind: "create"; draft: PromptDraft } | (PromptKey & (
  | { kind: "edit"; draft: PromptDraft }
  | { kind: "favorite"; favorite: boolean }
  | { kind: "archive"; archived: boolean }
  | { kind: "restore"; version: number }
));

export interface RenderRequest extends PromptContext, PromptKey {
  values: Record<string, string>;
}

export interface Rendered {
  text: string | null;
  missing: string[];
  project_id: number | null;
}
