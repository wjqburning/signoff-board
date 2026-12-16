import { WorktreePanel } from "./worktree-status";
import { TagFilter } from "./task-tags";
import { useLayoutEffect, useRef, type ReactNode } from "react";
import { DefectCard, TaskCard, type CardControls } from "./cards";
import { isLocalRepository, isPriority, priorityLabels, type DefectRoute, type OpenLink, type ProjectAction, type ProjectOverview, type ProjectFilters, type ProjectSnapshot, type ProjectView, type Tool } from "./contract";
import { FilterPanel, DefectStatusFilter, TaskStatusFilter } from "./filter-panel";
import { Choice, LinkArea, Markdown } from "./controls";
import { useI18n } from "./i18n";
import { PlusIcon } from "./icons";
import { RecordPage } from "./record-page";
import { Pagination, EmptyState } from "./page";
import { ProjectInfo, ProjectTools } from "./projects";

function ProjectLane({ title, count, create, pagination, filters, busy, children }: {
  filters: ReactNode;
  busy: boolean;
  title: string;
  count: number;
  create: { id: string; label: string; onClick: (focusId: string) => void };
  pagination: ReactNode;
  children: ReactNode;
}) {
  return <section className="lane" aria-label={title}>
    <div className="lane-header">
      <div className="lane-title"><h3>{title}</h3><span className="lane-count" aria-live="polite">{busy ? "…" : count}</span></div>
      <button type="button" id={create.id} className="compact-button" onClick={() => create.onClick(create.id)}>
        <PlusIcon className="icon icon-xs" />{create.label}
      </button>
      {!busy && pagination}
    </div>
    {filters}
    <div className="lane-cards" aria-busy={busy} inert={busy}>{children}</div>
  </section>;
}

export function ProjectDetailsPage({ overview, apply, controls, tool, data, view, loaded, today, openLink, report, onBack, onChange, onTask, onDefect, onNewTask }: {
  overview: ProjectOverview | undefined;
  tool: Tool;
  apply: (action: ProjectAction) => void;
  data: ProjectSnapshot;
  controls: CardControls;
  view: ProjectView;
  loaded: ProjectView;
  today: string;
  openLink: OpenLink;
  report: (message: string) => void;
  onBack: () => void;
  onChange: (view: ProjectView, delay?: number) => void;
  onTask: (id: number, focusId: string) => void;
  onDefect: (route: DefectRoute, focusId: string) => void;
  onNewTask: (focusId: string) => void;
}) {
  const { t } = useI18n();
  const { project, tasks, defects } = data;
  const { filters } = view;
  const tasksFiltered = !!(filters.task_query || filters.task_status || filters.priority || filters.tag);
  const defectsFiltered = !!(filters.defect_query || filters.defect_status);

  function filter(column: "tasks" | "defects", changes: ProjectFilters, delay = 0) {
    onChange({ ...view, [column]: [], filters: { ...filters, ...changes } }, delay);
  }

  const heading = useRef<HTMLHeadingElement>(null);
  useLayoutEffect(() => { heading.current?.focus({ preventScroll: true }); }, [project.id]);

  return <RecordPage record={{ project_id: project.id }} id="project-detail-page" title={project.name} titleRef={heading}
    back={{ label: t(view.listOrigin === "card" ? "Back to card" : view.listOrigin === "search" ? "Back to search" : view.listOrigin === "dashboard" ? "Back to dashboard" : "Back to projects"), onClick: onBack }}>
    <LinkArea openLink={openLink} report={report}>
      <div className="project-info"><ProjectInfo project={project} />
        {overview && <ProjectTools project={overview} apply={apply} pending={controls.pending} />}
        {data.notes_html && <Markdown className="project-item-notes" html={data.notes_html} />}
      </div>
    </LinkArea>
    {isLocalRepository(project.repository) &&
      <WorktreePanel key={JSON.stringify([project.id, project.repository])} projectId={project.id} tool={tool}
        onOpenTask={id => onTask(id, "worktree-status")} />}
    <div className="project-columns">
      <ProjectLane title={t("Tasks")} count={data.task_count} busy={view.tasks !== loaded.tasks}
        filters={<FilterPanel id="project-task-filters" scope="project-tasks" label={t("Filter tasks")}
          searchLabel={t("Search tasks")} placeholder={t("Search by title or task number")}
          query={filters.task_query ?? ""} onQuery={(task_query) => filter("tasks", { task_query }, 180)}
          onSubmit={() => filter("tasks", {})} canClear={tasksFiltered}
          onClear={() => filter("tasks", { task_query: "", task_status: undefined, priority: undefined, tag: undefined })}>
          <TaskStatusFilter value={filters.task_status ?? null}
            onChange={(status) => filter("tasks", { task_status: status ?? undefined })} />
          <TagFilter tags={data.tags} value={filters.tag} onChange={tag => filter("tasks", { tag: tag ?? undefined })} />
          <Choice label={t("Priority")} value={filters.priority ?? null}
            options={[{ value: "", label: t("All priorities") },
              ...Object.entries(priorityLabels).map(([value, label]) => ({ value, label: t(label) }))]}
            onChange={(value) => filter("tasks", { priority: isPriority(value) ? value : undefined })} />
        </FilterPanel>}
        create={{ id: "project-new-task", label: t("New task"), onClick: onNewTask }}
        pagination={<Pagination label={t("Task pages")} cursors={view.tasks} nextCursor={tasks.next_before_id}
          onChange={(next) => onChange({ ...view, tasks: next })} />}>
        {!tasks.items.length && <EmptyState>{t(tasksFiltered ? "No matching tasks." : "No tasks")}</EmptyState>}
        {tasks.items.map((task) => <TaskCard key={task.id} task={task} today={today} scope="project-detail"
          onTask={onTask} controls={controls} />)}
      </ProjectLane>
      <ProjectLane title={t("Defects")} count={data.defect_count} busy={view.defects !== loaded.defects}
        filters={<FilterPanel id="project-defect-filters" scope="project-defects" label={t("Filter defects")}
          searchLabel={t("Search defects")} placeholder={t("Search by title or defect number")}
          query={filters.defect_query ?? ""} onQuery={(defect_query) => filter("defects", { defect_query }, 180)}
          onSubmit={() => filter("defects", {})} canClear={defectsFiltered}
          onClear={() => filter("defects", { defect_query: "", defect_status: undefined })}>
          <DefectStatusFilter value={filters.defect_status ?? null}
            onChange={(status) => filter("defects", { defect_status: status ?? undefined })} />
        </FilterPanel>}
        create={{ id: "project-new-defect", label: t("New defect"), onClick: (id) => onDefect({ kind: "create" }, id) }}
        pagination={<Pagination label={t("Defect pages")} cursors={view.defects} nextCursor={defects.next_before_id}
          onChange={(next) => onChange({ ...view, defects: next })} />}>
        {!defects.items.length && <EmptyState>{t(defectsFiltered ? "No matching defects." : "No defects")}</EmptyState>}
        {defects.items.map((item) => {
          const id = `defect-card-${item.id}`;
          return <DefectCard key={item.id} context={{ focusId: id }} item={item}
            onOpen={() => onDefect({ kind: "detail", id: item.id }, id)} />;
        })}
      </ProjectLane>
    </div>
  </RecordPage>;
}
