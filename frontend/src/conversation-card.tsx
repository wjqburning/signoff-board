import { readTaskDetail } from "./task-timeline";
import { BatchReview } from "./task-planning";
import { AgentProgress } from "./agent-activity";
import { PreparationPrompt } from "./agents";
import { WatchSummaryPanel } from "./watchlist";
import type { WatchSummary } from "./contracts/watchlist";
import { useEffect, useState } from "react";
import { DefectBadges, type CardControls } from "./cards";
import { contextLink, Deadline, LinkArea, Markdown, PlannedDate } from "./controls";
import {
  emptyFilters, errorMessage, isClosed, type DashboardSnapshot, taskStatusLabel, priorityLabels, type BoardHost, type CardTarget, type Defect,
  type ProjectOverview, type QuickTaskCard, type ReviewDraft, type TaskDetail, type BatchProposal, type Tool,
} from "./contract";
import { useI18n } from "./i18n";
import { RepairDecision } from "./defects";
import { DraftSlot } from "./drafts";
import { CardFrame } from "./page";
import { QuickTask } from "./quick-task";
import { ProjectCardHeader, ProjectMetrics, ProjectProgress } from "./projects";
import { TaskColumn, type BoardColumn } from "./task-column";
import { availableActions, taskActionLabels } from "./task-actions";
import { LatestVerification } from "./task-verification";

type DecisionData =
  | { kind: "watch"; item: WatchSummary }
  | { kind: "task_batch"; batch: BatchProposal };

export type CardData =
  | DecisionData
  | { kind: "task"; detail: TaskDetail; verificationId?: number }
  | { kind: "defect"; defect: Defect; revision?: number }
  | { kind: "new_task"; card: QuickTaskCard; projects: ProjectOverview[]; tags: string[] }
  | { kind: "project"; project: ProjectOverview }
  | { kind: "list"; column: BoardColumn };

async function readDecision(tool: Tool, kind: DecisionData["kind"], id: number): Promise<DecisionData> {
  if (kind === "watch") return { kind, item: await tool("ui_watch_summary", { watch_id: id }) };
  return { kind, batch: await tool("ui_get_task_batch", { proposal_id: id }) };
}

interface DecisionActions {
  tool: Tool;
  pending: boolean;
  run: (action: () => Promise<unknown>) => void;
  onOpenTask: (id: number) => void;
}

function DecisionPanel({ data, tool, pending, run, onOpenTask }: DecisionActions & { data: DecisionData }) {
  return data.kind === "watch"
    ? <WatchSummaryPanel item={data.item} pending={pending}
        acknowledge={action => run(() => tool("ui_update_watchlist", { action }))} />
    : <BatchReview batch={data.batch} pending={pending}
        onDecision={action => run(() => tool("ui_plan", { action }))} onOpenTask={onOpenTask} />;
}

export function QueueDecision({ id, kind, snapshot, ...actions }: DecisionActions & {
  id: number; kind: DecisionData["kind"]; snapshot?: DashboardSnapshot;
}) {
  const { t, diagnostic } = useI18n();
  const [result, setResult] = useState<DecisionData | string>();
  const { tool } = actions;
  useEffect(() => {
    let active = true;
    void readDecision(tool, kind, id).then(
      data => { if (active) setResult(data); },
      (cause: unknown) => { if (active) setResult(errorMessage(cause)); },
    );
    return () => { active = false; };
  }, [kind, id, tool, snapshot]);
  if (typeof result === "string") return <p className="error" role="alert">{diagnostic(result)}</p>;
  return result ? <DecisionPanel data={result} {...actions} /> : <p role="status">{t("Loading…")}</p>;
}

export async function readCard(tool: Tool, card: Exclude<CardTarget, { kind: "queue" | "agent_status" }>): Promise<CardData> {
  const { filters } = emptyFilters();
  switch (card.kind) {
    case "watch":
    case "task_batch":
      return readDecision(tool, card.kind, card.id);
    case "task":
    case "review":
      return { kind: "task", detail: await readTaskDetail(tool, { task_id: card.id }),
        verificationId: card.kind === "review" ? card.verificationId : undefined };
    case "new_task": {
      const { task_id } = await tool("ui_card_task", { request_id: card.requestId });
      if (task_id !== null) return { kind: "task", detail: await readTaskDetail(tool, { task_id }) };
      return { kind: "new_task", card, ...await tool("ui_editor_options", {}) };
    }
    case "defect":
    case "verify_defect":
      return { kind: "defect", revision: card.kind === "verify_defect" ? card.revision : undefined, defect: await tool("ui_get_defect", { defect_id: card.id }) };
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

export function ConversationCard({ data, host, today, controls, refresh, onTaskChanged, report, run, onOpen, onEdit, onMore, busy }: {
  data: CardData;
  host: BoardHost;
  today: string;
  controls: CardControls;
  refresh: () => Promise<void>;
  onTaskChanged: () => Promise<void>;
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

  const [cancelled, setCancelled] = useState(false);

  function body() {
    if (data.kind === "task_batch" || data.kind === "watch") return <DecisionPanel
      data={data} pending={pending} tool={tool} run={run} onOpenTask={id => onOpen("task", id)} />;
    if (data.kind === "new_task") return cancelled
      ? <button type="button" onClick={() => setCancelled(false)}>{t("New task")}</button>
      : <DraftSlot id={"task:quick:" + data.card.requestId}>
          <QuickTask projects={data.projects} availableTags={data.tags} tool={tool} card={data.card}
            close={task => task ? void onTaskChanged() : setCancelled(true)} />
        </DraftSlot>;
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
      const verification = data.revision !== undefined;
      const triage = !verification && item.status === "needs_review";
      return <>
        <h2>#{item.id} {item.title}</h2>
        <div className="card-meta"><DefectBadges item={item} />
          {item.reporting_agent && <span className="card-chip">{item.reporting_agent}</span>}
        </div>
        {item.description_html && <Markdown html={item.description_html} className="card-excerpt" />}
        {verification && (item.status !== "awaiting_verification" || data.revision !== item.edit_revision
          ? <p role="status">{t(item.status === "closed" ? "Fix verified. The defect is closed." :
              item.status === "converted" ? "The task was returned for repair." :
              "This verification is out of date. Open the defect for its current status.")}</p>
          : <fieldset className="defect-decisions" disabled={pending}>
              <RepairDecision tool={tool} openLink={openLink} defect={item} pending={pending} onAction={(action, clear) => void run(async () => {
                await tool("ui_defect_action", { defect_id: item.id, expected_revision: item.edit_revision, action });
                clear?.();
              })} />
            </fieldset>)}
        {!verification && !!item.possible_duplicates.length && <p className="muted">{t("Possible duplicates")} · {item.possible_duplicates.map(d => "#" + d.id).join(", ")}</p>}
        <div className="actions">
          <button type="button" disabled={pending} onClick={() => onOpen("defect", item.id)}>{t("View details")}</button>
          {linked !== null && <button type="button" disabled={pending} onClick={() => onOpen("task", linked)}>
            {t("Open task {task}", { task: "#" + linked })}</button>}
          {triage && <button type="button" className="primary" disabled={pending}
            onClick={() => void run(() => tool("ui_convert_defect", { defect_id: item.id, expected_revision: item.edit_revision }))}>
            {t("Convert to task")}</button>}
        </div>
        {triage && <PreparationPrompt kind="defect" item={item} disabled={pending} />}
      </>;
    }
    const { detail, verificationId } = data;
    const { task, latest_verification: latest } = detail;
    const session = contextLink(task.context.session_url);
    const blocker = detail.relations.prerequisites.find(item => item.status !== "done");
    return <>
      <h2>#{task.id} {task.title}</h2>
      <div className="card-meta">
        <span className="task-status" data-status={task.archived_at ? "archived" : task.status}>
          <span className="status-dot" aria-hidden />
          {t(taskStatusLabel(task, !!task.archived_at))}
        </span>
        <span className="card-chip card-priority" data-priority={task.priority}>{t(priorityLabels[task.priority])}</span>
        {task.project && <span className="card-chip card-project">{task.project.name}</span>}
        {task.agent && <span className="card-chip card-agent">{task.agent}</span>}
        {task.planned_date && <PlannedDate date={task.planned_date} today={today} />}
        {task.due_date && <Deadline date={task.due_date} today={today} closed={isClosed(task.status)} />}
      </div>
      {blocker && <p className="card-waiting">{t("Waiting for {task}", { task: "#" + blocker.id + " " + blocker.title })}</p>}
      {verificationId === undefined && <AgentProgress detail={detail} />}
      {verificationId === undefined && session &&
        <a href={session}>{t("Open agent session")}</a>}
      {verificationId === undefined && task.description && <Markdown html={task.description} className="card-excerpt" />}
      {verificationId !== undefined && (latest?.id !== verificationId
        ? <p role="status">{t("A newer verification exists. Open task details to review it.")}</p>
        : <LatestVerification detail={detail} tool={tool} openLink={openLink} report={report}
            onTaskChanged={onTaskChanged} reviewDraft={reviewDraft} saveReviewDraft={saveReviewDraft} />)}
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
      {verificationId === undefined && task.status === "planned" && !task.archived_at &&
        <PreparationPrompt kind="task" item={task} disabled={pending} />}
    </>;
  }

  const title = data.kind === "watch" ? "Watch summary" : data.kind === "task_batch" ? "Task batch" : data.kind === "list" ? "Tasks" : data.kind === "project" ? "Project" :
    data.kind === "new_task" ? "New task" : data.kind === "defect" ? (data.revision === undefined ? "Defects" : "Fix verification") :
    data.verificationId === undefined ? "Task details" : "Latest verification";
  return <CardFrame title={t(title)} pending={pending} refresh={refresh}>
    <LinkArea openLink={openLink} report={report}>{body()}</LinkArea>
  </CardFrame>;
}
