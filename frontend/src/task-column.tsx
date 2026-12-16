import { EmptyState } from "./page";
import { useState } from "react";
import type { DropTarget } from "./board-drag";
import { TaskCard, type CardControls } from "./cards";
import { lanes, type DuePeriod, type Page, type Status, type TaskSummary, type Tool, type ViewScope } from "./contract";
import { ArchiveTaskButtons, ArchiveTaskConfirmation, type ArchiveSelection } from "./detail-action";
import { useI18n } from "./i18n";

export type BoardColumn = ({ kind: "lane"; key: Status | DuePeriod } | { kind: "date"; key: string }) & { page: Page<TaskSummary> };

const weekDateFormats = {
  en: new Intl.DateTimeFormat("en", { weekday: "long", month: "short", day: "numeric", timeZone: "UTC" }),
  "zh-CN": new Intl.DateTimeFormat("zh-CN", { weekday: "long", month: "short", day: "numeric", timeZone: "UTC" }),
};

const todayLanes = {
  planned_today: ["Today's plan", "No tasks planned for today."],
  overdue: ["Overdue", "No overdue tasks."],
  due_today: ["Due today", "No tasks due today."],
} as const satisfies Record<DuePeriod, readonly [string, string]>;

export function isDuePeriod(key: string): key is DuePeriod {
  return Object.hasOwn(todayLanes, key);
}

interface ArchiveCardControls {
  tool: Tool;
  pending: boolean;
  onPendingChange: (pending: boolean) => void;
  onTaskLeftList: (id: number) => Promise<void>;
  report: (message: string) => void;
}

export function TaskColumn({ planDate, drop, column, onTask, onMore, busy, scope, today, controls, archiveControls }: {
  planDate?: string;
  drop: DropTarget | null;
  column: BoardColumn;
  onTask: (id: number, focusId: string) => void;
  controls: CardControls;
  onMore: (column: BoardColumn, cursor: number) => void;
  busy: boolean;
  scope: ViewScope;
  today: string;
  archiveControls?: ArchiveCardControls;
}) {
  const { t, locale } = useI18n();
  const [archiveSelection, setArchiveSelection] = useState<{ taskId: number; selection: ArchiveSelection } | null>(null);
  const { key, page } = column;
  const cursor = page.next_before_id;
  const date = column.kind === "date" ? key : undefined;
  const archive = scope === "archive";
  const period = isDuePeriod(key) ? key : undefined;
  const otherPlan = planDate !== today ? planDate : undefined;
  const label = scope === "inbox" ? t("Inbox") : otherPlan ? t("Plan for {date}", { date: otherPlan }) : date ? weekDateFormats[locale].format(new Date(`${date}T00:00:00Z`)) : t(archive ? "Archived tasks" :
    period ? todayLanes[period][0] : lanes.find(([status]) => status === key)![1]);
  const laneStatus = scope === "calendar" ? undefined : date ? (date < today ? "overdue" : date === today ? "due_today" : undefined) : key;
  return (
    <section className="lane" data-drop={drop?.target === key ? "true" : undefined} data-status={laneStatus} data-date={date} aria-label={label}>
      <div className="lane-header">
        <div className="lane-title">
          {!archive && <span className="lane-dot" aria-hidden />}
          <h3>{date ? <time dateTime={date}>{label}</time> : label}</h3>
        </div>
        <span className="lane-count" aria-hidden>{page.items.length}{cursor !== null ? "+" : ""}</span>
      </div>
      {!page.items.length && <EmptyState>{t(archive ? "No archived tasks match this view." :
        scope === "inbox" ? "No items here. Save an idea from Quick task or clear the filters." :
        scope === "calendar" ? "No unfinished tasks planned or due on this day." :
        period && !otherPlan ? todayLanes[period][1] : "No tasks")}</EmptyState>}
      {page.items.length > 0 && (
        <div className="lane-cards">
          {page.items.map((task) => {
            const card = <TaskCard key={task.id} insertBefore={drop?.before === task.id} task={task} onTask={onTask} scope={scope}
              today={today} date={date} period={period} controls={controls} disabled={archiveControls?.pending} />;
            const revision = task.archived_revision;
            if (!archiveControls || !task.archived_at || revision === undefined) return card;
            const selected = archiveSelection?.taskId === task.id ? archiveSelection.selection : null;
            const idSuffix = `-card-${task.id}`;
            return <article className="archive-card" key={task.id} aria-label={task.title}>
              {card}
              <div className="actions archive-card-actions">
                <ArchiveTaskButtons task={task} selection={selected} idSuffix={idSuffix} pending={archiveControls.pending}
                  onSelect={(action) => setArchiveSelection(action ? { taskId: task.id, selection: { action, revision } } : null)} />
              </div>
              {selected && <ArchiveTaskConfirmation key={selected.action} selection={selected} task={task} idSuffix={idSuffix}
                tool={archiveControls.tool} pending={archiveControls.pending} onPendingChange={archiveControls.onPendingChange}
                onClose={() => setArchiveSelection(null)} after={() => archiveControls.onTaskLeftList(task.id)} report={archiveControls.report} />}
            </article>;
          })}
        </div>
      )}
      {cursor !== null &&
        <button className="load-more" type="button" disabled={busy} onClick={() => onMore(column, cursor)}>
          {t(busy ? "Loading…" : date || isDuePeriod(key) ? "More tasks" : "Older tasks")}
        </button>}
    </section>
  );
}
