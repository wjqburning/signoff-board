import { useState } from "react";
import { DefectBadges, type CardControls } from "./cards";
import { Deadline, LinkArea, Markdown, PlannedDate } from "./controls";
import {
  emptyFilters, lanes, priorityLabels, type BoardHost, type CardTarget, type Defect,
  type ProjectOverview, type ReviewDraft, type TaskDetail, type Tool,
} from "./contract";
import { useI18n } from "./i18n";
import { RefreshIcon } from "./icons";
import { ProjectCardHeader, ProjectMetrics, ProjectProgress } from "./projects";
import { TaskColumn, type BoardColumn } from "./task-column";
import { availableActions, LatestVerification, taskActionLabels } from "./task-detail";

export type CardData =
  | { kind: "task"; detail: TaskDetail; verificationId?: number }
  | { kind: "defect"; defect: Defect }
  | { kind: "project"; project: ProjectOverview }
  | { kind: "list"; column: BoardColumn };

export async function readCard(tool: Tool, card: CardTarget): Promise<CardData> {
  const { filters } = emptyFilters();
  switch (card.kind) {
    case "task":
    case "review":
      return { kind: "task", detail: await tool("ui_get_task", { task_id: card.id }),
        verificationId: card.kind === "review" ? card.verificationId : undefined };
    case "defect":
      return { kind: "defect", defect: await tool("ui_get_defect", { defect_id: card.id }) };
    case "project":
      return { kind: "project", project: await tool("ui_project_overview", { project_id: card.id }) };
    case "ready":
      return { kind: "list", column: { kind: "lane", key: "ready",
        page: await tool("list_tasks", { status: "ready", filters, include_blocked: false }) } };
    case "plan":
      return { kind: "list", column: { kind: "lane", key: "planned_today",
        page: await tool("ui_list_due_tasks", { date: card.date, period: "planned_today", filters }) } };
  }
}

export function ConversationCard({ data, host, today, controls, refresh, report, run, onOpen, onEdit, onMore, busy }: {
  data: CardData;
  host: BoardHost;
  today: string;
  controls: CardControls;
  refresh: () => Promise<void>;
  report: (message: string) => void;
  run: (action: () => Promise<unknown>) => Promise<boolean>;
  onOpen: (kind: "task" | "defect" | "project", id: number) => void;
  onEdit: (detail: TaskDetail) => void;
  busy: boolean;
  onMore: (column: BoardColumn, cursor: number) => void;
}) {
  const { t } = useI18n();
  const [reviewDraft, saveReviewDraft] = useState<ReviewDraft>();
  const { tool, openLink } = host;
  const { pending } = controls;

  function body() {
    if (data.kind === "list") return <TaskColumn column={data.column} scope="dashboard" today={today}
      planDate={host.card?.kind === "plan" ? host.card.date : undefined} drop={null} controls={controls} onTask={id => onOpen("task", id)} busy={busy || pending} onMore={onMore} />;
    if (data.kind === "project") return <>
      <ProjectCardHeader project={data.project} focusId="card-project" disabled={pending} onOpen={id => onOpen("project", id)} />
      <ProjectProgress project={data.project} />
      <ProjectMetrics project={data.project} />
      <div className="actions">
        <button type="button" disabled={pending} onClick={() => onOpen("project", data.project.id)}>{t("Project details")}</button>
      </div>
    </>;
    if (data.kind === "defect") {
      const item = data.defect;
      const linked = item.task_id;
      return <>
        <h2>#{item.id} {item.title}</h2>
        <div className="card-meta"><DefectBadges item={item} />
          {item.reporting_agent && <span className="card-chip">{item.reporting_agent}</span>}
        </div>
        {item.description_html && <Markdown html={item.description_html} className="card-excerpt" />}
        {!!item.possible_duplicates.length && <p className="muted">{t("Possible duplicates")} · {item.possible_duplicates.map(d => "#" + d.id).join(", ")}</p>}
        <div className="actions">
          <button type="button" disabled={pending} onClick={() => onOpen("defect", item.id)}>{t("View details")}</button>
          {linked !== null && <button type="button" disabled={pending} onClick={() => onOpen("task", linked)}>
            {t("Open task {task}", { task: "#" + linked })}</button>}
          {item.status === "needs_review" && <button type="button" className="primary" disabled={pending}
            onClick={() => void run(() => tool("ui_convert_defect", { defect_id: item.id, expected_revision: item.edit_revision }))}>
            {t("Convert to task")}</button>}
        </div>
      </>;
    }
    const { detail, verificationId } = data;
    const { task, latest_verification: latest } = detail;
    const blocker = detail.relations.prerequisites.find(item => item.status !== "done");
    return <>
      <h2>#{task.id} {task.title}</h2>
      <div className="card-meta">
        <span className="task-status" data-status={task.archived_at ? "archived" : task.status}>
          <span className="status-dot" aria-hidden />
          {t(task.archived_at ? "Archived" : lanes.find(([status]) => status === task.status)![1])}
        </span>
        <span className="card-chip card-priority" data-priority={task.priority}>{t(priorityLabels[task.priority])}</span>
        {task.project && <span className="card-chip card-project">{task.project.name}</span>}
        {task.agent && <span className="card-chip card-agent">{task.agent}</span>}
        {task.planned_date && <PlannedDate date={task.planned_date} today={today} />}
        {task.due_date && <Deadline date={task.due_date} today={today} completed={task.status === "done"} />}
      </div>
      {blocker && <p className="card-waiting">{t("Waiting for {task}", { task: "#" + blocker.id + " " + blocker.title })}</p>}
      {verificationId === undefined && task.description && <Markdown html={task.description} className="card-excerpt" />}
      {verificationId !== undefined && (latest?.id !== verificationId
        ? <p role="status">{t("A newer verification exists. Open task details to review it.")}</p>
        : <LatestVerification detail={detail} tool={tool} openLink={openLink} report={report}
            onTaskChanged={refresh} reviewDraft={reviewDraft} saveReviewDraft={saveReviewDraft} />)}
      <div className="actions">
        <button type="button" disabled={pending} onClick={() => onOpen("task", task.id)}>{t("View details")}</button>
        {!task.archived_at && verificationId === undefined && <>
          <button type="button" disabled={pending} onClick={() => onEdit(detail)}>{t("Edit task")}</button>
          {availableActions(task).map(action => <button type="button" key={action}
            className={action === "start" || action === "complete" ? "primary" : undefined}
            disabled={pending || (!!blocker && action === "start")} onClick={() => void run(() =>
              tool("ui_advance_task", { task_id: task.id, expected_revision: task.edit_revision, action }))}>
            {t(taskActionLabels[action])}</button>)}
        </>}
      </div>
    </>;
  }

  return <article id="card-root" tabIndex={-1} className="conversation-card">
    <header><span>{t("Signoff Board")} · {t(data.kind === "list" ? "Tasks" : data.kind === "project" ? "Project" :
      data.kind === "defect" ? "Defects" : data.verificationId === undefined ? "Task details" : "Latest verification")}</span>
      <button className="icon-button" type="button" disabled={pending} aria-label={t("Refresh")} title={t("Refresh")}
        onClick={() => void refresh()}><RefreshIcon /></button>
    </header>
    <LinkArea openLink={openLink} report={report}>{body()}</LinkArea>
  </article>;
}
