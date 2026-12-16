import { CalendarDates, type Reschedule } from "./month-calendar";
import { TaskTags } from "./task-tags";
import { useState, type FormEvent, type ReactNode } from "react";
import { PriorityField, TaskDateField } from "./task-fields";
import { defectStatusLabels, severityLabels, isPersonalWork, isClosed, taskStatusLabel, priorityLabels, type CardChanges, type DashboardSection, type DefectSummary, type DuePeriod, type TaskSummary, type ViewScope } from "./contract";
import { Deadline, PlannedDate, Time } from "./controls";
import { HandoffNotice, type useHandoff } from "./agents";
import { useI18n } from "./i18n";
import { BugIcon, CalendarIcon, ClockIcon, EditIcon, PlayIcon } from "./icons";

type PlanTask = Pick<TaskSummary, "id" | "planned_date" | "edit_revision" | "title">;
export interface PlanControls {
  pending: boolean;
  toggle: (task: PlanTask) => void;
}

export interface CardControls extends PlanControls {
  reschedule?: Reschedule;
  selection?: { revisions: ReadonlyMap<number, number>; toggle: (task: TaskSummary) => void };
  save: (task: TaskSummary, changes: CardChanges) => Promise<boolean>;
  handoff: ReturnType<typeof useHandoff>["result"];
  delegate: (task: TaskSummary) => Promise<boolean>;
  start: (task: TaskSummary) => void;
}

function CardEditor({ task, controls, close, id, stale }: {
  task: TaskSummary; controls: CardControls; close: () => void; id: string; stale: boolean;
}) {
  const { t } = useI18n();
  const [priority, setPriority] = useState(task.priority);
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (stale || controls.pending) return;
    const date = String(new FormData(event.currentTarget).get("due_date") ?? "") || null;
    const changes: CardChanges = {};
    if (priority !== task.priority) changes.priority = priority;
    if (date !== (task.due_date ?? null)) changes.due_date = date;
    if (!Object.keys(changes).length || await controls.save(task, changes)) close();
  }
  return <form id={id} className="card-editor" onSubmit={submit}>
    <PriorityField value={priority} onChange={setPriority} />
    <TaskDateField name="due_date" initial={task.due_date} />
    {stale && <p className="error" role="alert">{t("The task was edited elsewhere. Reopen it before editing.")}</p>}
    <div className="actions">
      <button className="compact-button" type="button" disabled={controls.pending} onClick={close}>{t("Cancel")}</button>
      <button className="compact-button primary" type="submit" disabled={controls.pending || stale}>{t("Save changes")}</button>
    </div>
  </form>;
}

export function PlanButton({ task, today, controls, compact }: {
  task: PlanTask; today: string; controls: PlanControls; compact?: boolean;
}) {
  const { t } = useI18n();
  const planned = task.planned_date === today;
  const label = t(planned ? "Remove from today's plan" : task.planned_date ? "Move to today's plan" : "Add to today's plan");
  return <button type="button" disabled={controls.pending} onClick={() => controls.toggle(task)}
    className={compact ? "icon-button plan-toggle" : undefined} data-planned={planned}
    aria-label={compact ? `${label} · ${task.title}` : undefined} title={compact ? label : undefined}>
    <CalendarIcon />
    {!compact && <span>{label}</span>}
  </button>;
}

export function taskCardId(id: number, period?: DuePeriod | DashboardSection) {
  return `task-card-${id}${period ? `-${period}` : ""}`;
}

export function TaskCard({ insertBefore, task, onTask, onTransfer, scope, today, date, disabled, period, controls, children }: {
  insertBefore?: boolean;
  children?: ReactNode;
  task: TaskSummary;
  onTask: (id: number, focusId: string) => void;
  onTransfer?: (focusId: string) => void;
  period?: DuePeriod | DashboardSection;
  controls: CardControls;
  scope: ViewScope | "project-detail";
  today: string;
  date?: string;
  disabled?: boolean;
}) {
  const { t } = useI18n();
  const [editing, setEditing] = useState<TaskSummary | null>(null);
  const [first, ...others] = task.waiting_on ?? [];
  const waitingLabel = first && t(others.length ? "Waiting for {task} and {count} more" : "Waiting for {task}", {
    task: `#${first.id} ${first.title}`, count: others.length,
  });
  const focusId = taskCardId(task.id, period);
  const selection = task.archived_at ? undefined : controls.selection;
  const schedule = scope === "calendar" && !selection && controls.reschedule;
  const card = (
    <button type="button" id={focusId} className="card"
      data-insert={insertBefore || undefined} data-task-id={task.id} data-priority={task.priority}
      data-movable={scope === "board" && !selection && !editing && !controls.pending || undefined}
      aria-pressed={selection?.revisions.has(task.id)}
      disabled={disabled || controls.pending} onClick={() => selection ? selection.toggle(task) : onTask(task.id, focusId)}>
      <strong className="card-title">{task.title}</strong>
      <span className="card-meta">
        <span className="card-id">#{task.id}</span>
        {task.has_proposal && <span className="card-chip">{t("Subtask proposal")}</span>}
        {scope !== "project-detail" && task.project && <span className="card-chip card-project">{task.project}</span>}
        {task.agent && <span className="card-chip card-agent">{task.agent}</span>}
        {(scope === "today" || scope === "dashboard" || scope === "project-detail" || date) && <span className="task-status" data-status={task.status}>
          <span className="status-dot" aria-hidden />
          {t(taskStatusLabel(task))}
        </span>}
        {isPersonalWork(task) && <span className="card-chip card-agent">{t("Personal")}</span>}
        {task.priority && task.priority !== "normal" && <span className="card-chip card-priority" data-priority={task.priority}>
          {t(priorityLabels[task.priority])}
        </span>}
        <TaskTags tags={task.tags} />
        {!schedule && task.planned_date && period !== "planned_today" && period !== "planned" && <PlannedDate date={task.planned_date} today={today} />}
        {!schedule && task.due_date && (!date || scope === "calendar" || task.due_date <= today) &&
          <Deadline date={task.due_date} today={today} closed={isClosed(task.status)} />}
      </span>
      {waitingLabel && <span className="card-waiting" title={waitingLabel}>{waitingLabel}</span>}
      {children}
      {!children && task.submitted_for_review_at && (
        <span className="submitted">
          <ClockIcon className="icon icon-xs" />
          <span>{t("Submitted")} <Time timestamp={task.submitted_for_review_at} /></span>
        </span>
      )}
      {task.archived_at && (
        <span className="card-archived">
          <ClockIcon className="icon icon-xs" />
          <span>{t(taskStatusLabel(task, true))} <Time timestamp={task.archived_at} /></span>
        </span>
      )}
    </button>
  );
  if (selection || isClosed(task.status)) return card;
  const editorId = focusId + "-editor";
  const canStart = task.status === "planned" || task.status === "ready";
  function close() {
    setEditing(null);
    document.getElementById(editorId + "-toggle")?.focus({ preventScroll: true });
  }
  const transfer = task.waiting_on?.length ? undefined : onTransfer;
  return <div className={schedule || transfer ? "actionable-card card-with-footer" : "actionable-card"} onKeyDown={(event) => {
    if (editing && event.key === "Escape" && !event.defaultPrevented && !event.nativeEvent.isComposing &&
        !document.querySelector(".choice-menu")) {
      event.preventDefault();
      if (!controls.pending) close();
    }
  }}>
    {card}
    <div className="card-tools">
      {task.status === "ready" && !task.session_linked && !task.requires_launch_id && !first && !transfer &&
        <button type="button" className="icon-button" disabled={controls.pending || !!editing}
          title={t("Hand off to agent")} aria-label={t("Hand off to agent") + " · " + task.title}
          onClick={() => void controls.delegate(task)}>
          <svg className="icon" viewBox="0 0 16 16" stroke="currentColor" strokeWidth="1.5" fill="none" aria-hidden="true">
            <rect x="1.5" y="2.5" width="13" height="11" rx="3"/><path d="m4 5.5 2.5 2.5L4 10.5M8 10.5h4"/>
          </svg>
        </button>}
      {canStart && <button type="button" className="icon-button" disabled={controls.pending || !!first || !!editing}
        aria-label={`${t("Start myself")} · ${task.title}`} title={waitingLabel || t("Start myself")}
        onClick={() => controls.start(task)}><PlayIcon /></button>}
      <PlanButton compact task={task} today={today} controls={{ ...controls, pending: controls.pending || !!editing }} />
      <button type="button" id={editorId + "-toggle"} className="icon-button" disabled={controls.pending}
        aria-label={`${t("Quick edit")} · ${task.title}`} title={t("Quick edit")} aria-expanded={!!editing}
        aria-controls={editing ? editorId : undefined} onClick={() => setEditing(editing ? null : task)}>
        <EditIcon />
      </button>
    </div>
    {transfer && !editing && <button type="button" className="compact-button transfer-shortcut"
      id={focusId + "-transfer"} disabled={disabled || controls.pending} onClick={() => transfer(focusId + "-transfer")}>
      {t("Review handoff")}
    </button>}
    {schedule && !editing && <CalendarDates task={task} pending={controls.pending} onMove={schedule} />}
    {task.status === "ready" && !task.session_linked && <HandoffNotice result={controls.handoff} task={task} />}
    {editing && <CardEditor task={editing} controls={controls} id={editorId} close={close}
      stale={task.edit_revision !== editing.edit_revision} />}
  </div>;
}

export function DefectBadges({ item }: { item: DefectSummary }) {
  const { t } = useI18n();
  return <>
    <span className="card-chip" data-severity={item.severity}>{t(item.severity ? severityLabels[item.severity] : "Ungraded")}</span>
    <span className="card-chip" data-defect-status={item.status}>{t(defectStatusLabels[item.status])}</span>
  </>;
}

export function DefectCard({ item, context, onOpen }: {
  item: DefectSummary;
  context: { projectName?: string; focusId?: string };
  onOpen: () => void;
}) {
  const { t } = useI18n();
  return <button type="button" id={context.focusId} className="defect-card" onClick={onOpen}>
    <span className="grid-card-header">
      <BugIcon className="grid-card-icon" />
      <strong>{item.title}</strong>
      <span className="card-chip card-id">#{item.id}</span>
    </span>
    <span className="card-meta">
      <DefectBadges item={item} />
      {context.projectName && <span className="card-chip card-project">{context.projectName}</span>}
      <span className="card-chip">{item.reporting_agent
        ? t("Agent report · {agent}", { agent: item.reporting_agent }) : t("Recorded by you")}</span>
      {item.task_id !== null && <span className="card-chip">{t("Linked task {task}", { task: `#${item.task_id}` })}</span>}
    </span>
    <span className="defect-card-time">
      <ClockIcon className="icon icon-xs" />
      <Time timestamp={item.created_at} />
    </span>
  </button>
}
