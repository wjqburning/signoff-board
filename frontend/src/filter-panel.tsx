import type { ReactNode } from "react";
import {
  defectStatusLabels, emptyFilters, lanes, taskStatuses,
  type BoardMetadata, type DefectStatus, type Filters, type Project, type Status, type ViewScope,
} from "./contract";
import { TagFilter } from "./task-tags";
import { Choice, type ChoiceItem } from "./controls";
import { useI18n } from "./i18n";
import { ClearIcon, SearchIcon } from "./icons";

export function ClearFilters({ disabled, onClear }: { disabled: boolean; onClear: () => void }) {
  const { t } = useI18n();
  return <button type="button" disabled={disabled} className="clear-filters" onClick={onClear}>
    <ClearIcon className="icon icon-xs" />
    <span>{t("Clear filters")}</span>
  </button>;
}

export function FilterPanel({ id, scope, label, searchLabel, placeholder, query, onQuery, onSubmit, canClear, onClear, children }: {
  id: string;
  scope: ViewScope | "prompts" | "watchlist" | "defects" | "project-tasks" | "project-defects";
  label: string;
  searchLabel: string;
  placeholder: string;
  query: string;
  onQuery: (query: string) => void;
  onSubmit: () => void;
  canClear: boolean;
  onClear: () => void;
  children: ReactNode;
}) {
  return <div className="filter-panel">
    <form id={id} className="filters" data-scope={scope} aria-label={label}
      onSubmit={(event) => { event.preventDefault(); onSubmit(); }}>
      <label className="field filter-search">
        <span>{searchLabel}</span>
        <span className="search-box">
          <SearchIcon className="icon search-icon" />
          <input type="search" aria-keyshortcuts="Meta+f Control+f" name="query" value={query} maxLength={160} placeholder={placeholder}
            onChange={(event) => onQuery(event.currentTarget.value)} />
        </span>
      </label>
      {children}
      <ClearFilters disabled={!canClear} onClear={onClear} />
    </form>
  </div>;
}

export function TaskStatusFilter({ value, onChange, statuses = taskStatuses }: {
  statuses?: typeof lanes | typeof taskStatuses;
  value: Status | null;
  onChange: (next: Status | null) => void;
}) {
  const { t } = useI18n();
  return <Choice label={t("Status")} value={value}
    options={[{ value: "", label: t("All statuses") }, ...statuses.map(([value, label]) => ({ value, label: t(label) }))]}
    onChange={(next) => onChange(statuses.find(([value]) => value === next)?.[0] ?? null)} />;
}

export function DefectStatusFilter({ value, onChange }: {
  value: DefectStatus | null;
  onChange: (next: DefectStatus | null) => void;
}) {
  const { t } = useI18n();
  return <Choice label={t("Status")} value={value}
    options={[{ value: "", label: t("All statuses") },
      ...Object.entries(defectStatusLabels).map(([value, label]) => ({ value, label: t(label) }))]}
    onChange={(next) => onChange(isDefectStatus(next) ? next : null)} />;
}

function isDefectStatus(value: string): value is DefectStatus {
  return Object.hasOwn(defectStatusLabels, value);
}

function agentChoices(label: string, values: string[], selected: string | null): ChoiceItem[] {
  const items = selected && !values.includes(selected) ? [...values, selected] : values;
  return [{ value: "", label }, ...items.map((value) => ({ value, label: value }))];
}

function projectChoices(label: string, projects: Project[], selected: number | null): ChoiceItem[] {
  const options: ChoiceItem[] = [
    { value: "", label },
    ...projects.map((project) => ({ value: String(project.id), label: project.name })),
  ];
  if (selected !== null && !projects.some((project) => project.id === selected)) {
    options.push({ value: String(selected), label: `#${selected}` });
  }
  return options;
}

export function BoardFilters({ value, snapshot, changed, scope }: {
  value: Filters;
  snapshot: Pick<BoardMetadata, "projects" | "agents" | "tags">;
  changed: (next: Filters, delay?: number) => void;
  scope: ViewScope;
}) {
  const { t } = useI18n();
  const { status, filters } = value;
  const filterStatus = scope === "board";
  const active = (filterStatus && !!status) || Object.values(filters).some(Boolean);
  return (
    <FilterPanel id="filters" scope={scope} label={t("Filter tasks")} searchLabel={t("Search title")}
      placeholder={t("Search tasks")} query={filters.query ?? ""}
      onQuery={(query) => changed({ status, filters: { ...filters, query: query || null } }, 180)}
      onSubmit={() => changed(value)} canClear={active}
      onClear={() => changed({ ...emptyFilters(), status: filterStatus ? null : status })}>
      {scope !== "inbox" && <Choice label={t("Project")} value={filters.project_id === null ? "" : String(filters.project_id)}
        options={projectChoices(t("All projects"), snapshot.projects, filters.project_id)}
        onChange={(project) => changed({ status, filters: { ...filters, project_id: project ? Number(project) : null } })} />}
      {filterStatus && <TaskStatusFilter statuses={lanes} value={status} onChange={(status) => changed({ status, filters })} />}
      <TagFilter tags={snapshot.tags} value={filters.tag}
        onChange={tag => changed({ status, filters: { ...filters, tag } })} />
      {scope !== "inbox" && <Choice label={t("Agent")} value={filters.agent} options={agentChoices(t("All agents"), snapshot.agents, filters.agent)}
        onChange={(agent) => changed({ status, filters: { ...filters, agent: agent || null } })} />}
    </FilterPanel>
  );
}
