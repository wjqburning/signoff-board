import type { ReactNode } from "react";
import { AgentSignal, useCurrentActivity } from "./agent-activity";
import { DefectCard, TaskCard, type CardControls } from "./cards";
import { ReportPanel, type ReportControls } from "./work-report";
import { activityLabels } from "./task-event-meta";
import { Choice, Time } from "./controls";
import type { AgentActivity, DashboardSection, DashboardSnapshot, DashboardTab, QueueKey, QueueKind, QueueQuery, ReviewQueue, TaskSummary } from "./contract";
import { isQueueKind, queueLabels } from "./contract";
import { ClearFilters } from "./filter-panel";
import { useI18n } from "./i18n";
import { BranchIcon, BugIcon, EyeIcon, CalendarIcon, CheckIcon, ClockIcon, PlayIcon, ReturnIcon, CloseIcon } from "./icons";
import { ProjectCardHeader } from "./projects";
import { outcomeLabels } from "./verification-checks";
import { AppPage, CardFrame, PageButtons, EmptyState } from "./page";

const sections = {
  planned: { title: "Today's plan", empty: "No tasks planned for today.", Icon: CalendarIcon },
  overdue: { title: "Overdue", empty: "No overdue tasks.", Icon: ClockIcon },
  review: { title: "Human Review", empty: "No tasks awaiting review.", Icon: CheckIcon },
  agent: { title: "Agent work", empty: "No tasks being handled by agents.", Icon: PlayIcon },
  interrupted: { title: "Interrupted", empty: "No interrupted tasks.", Icon: ReturnIcon },
  defects: { title: "New defects", empty: "No defects awaiting review.", Icon: BugIcon },
} as const;
const metrics = ["planned", "overdue", "review", "defects"] as const;

function jumpTo(section: DashboardSection) {
  const heading = document.getElementById(`dashboard-${section}`);
  heading?.focus({ preventScroll: true });
  heading?.scrollIntoView({ block: "start" });
}

type OpenTask = (id: number, focusId: string, transferEventId?: number) => void;

function DashboardTask({ task, activity, section, today, controls, onTask }: {
  task: TaskSummary; activity?: AgentActivity; section: DashboardSection;
  today: string; controls: CardControls; onTask: OpenTask;
}) {
  const { t } = useI18n();
  const event = useCurrentActivity(activity);
  const transferId = event && ["failed", "blocked", "unknown", "interrupted"].includes(event.state) ? event.event_id : null;
  return <TaskCard scope="dashboard" period={section} task={task} today={today} controls={controls} onTask={onTask}
    onTransfer={transferId === null ? undefined : focusId => onTask(task.id, focusId, transferId)}>
    {event && <span className="agent-activity">
      <AgentSignal activity={event} />
      {event.verification_outcome && <span>{t("Agent verification")} · {t(outcomeLabels[event.verification_outcome])}</span>}
      {event.note && <span className="agent-note">{event.note}</span>}
    </span>}
  </TaskCard>;
}

const queueIcons = {
  review: CheckIcon, needs_review: BugIcon, awaiting_verification: EyeIcon,
  waiting_input: ClockIcon, failed: CloseIcon, blocked: EyeIcon, interrupted: ReturnIcon, proposal: BranchIcon, task_batch: BranchIcon, watch: EyeIcon,
} satisfies Record<QueueKind, typeof CheckIcon>;

export const initialQueue: QueueQuery = { page: 1, kind: null, project_id: null };
export const queueItemId = ({ kind, id }: QueueKey) => `queue-${kind}-${id}`;

interface QueueControls {
  onQuery: (query: QueueQuery) => void;
  onItem: (item: QueueKey) => void;
}

function Queue({ queue, projects, onQuery, onItem }: QueueControls & {
  queue: ReviewQueue; projects: DashboardSnapshot["projects"];
}) {
  const { t } = useI18n();
  const { kind, project_id, page, pages, total, items } = queue;
  const filtered = kind !== null || project_id !== null;
  const names = new Map(projects.map(project => [project.id, project.name]));
  const go = (page: number) => onQuery({ kind, project_id, page });
  return <section className="review-queue" aria-label={t("Review queue")}>
    <div className="filters" data-scope="queue">
      <Choice label={t("Project")} value={project_id?.toString() ?? ""}
        options={[{ value: "", label: t("All projects") }, { value: "0", label: t("No project") },
          ...projects.map(({ id, name }) => ({ value: String(id), label: name }))]}
        onChange={value => onQuery({ kind, project_id: value ? Number(value) : null, page: 1 })} />
      <Choice label={t("Item type")} value={kind}
        options={[{ value: "", label: t("All types") }, ...Object.entries(queueLabels).map(([value, label]) => ({ value, label: t(label) }))]}
        onChange={value => onQuery({ kind: isQueueKind(value) ? value : null, project_id, page: 1 })} />
      <ClearFilters disabled={!filtered} onClear={() => onQuery(initialQueue)} />
    </div>
    <div className="lane-header">
      <span className="muted">{t("After a decision, the next matching item opens automatically.")}</span>
      <span className="lane-count" aria-live="polite">{total}</span>
    </div>
    {!total && <EmptyState>{t(filtered ? "No items match these filters." : "No pending items.")}</EmptyState>}
    <div className="queue-items">
      {items.map(item => {
        const Icon = queueIcons[item.kind];
        const signal = item.kind === "blocked" || item.kind === "waiting_input" || item.kind === "failed";
        const id = queueItemId(item);
        return <button type="button" key={item.decision_key} id={id} className="card" onClick={() => onItem({ kind: item.kind, id: item.id, attention: item.attention })}>
          <span className="grid-card-header">
            <Icon className="grid-card-icon" />
            <strong>{item.title}</strong>
            <span className="card-id">#{item.id}</span>
          </span>
          <span className="card-meta">
            {item.attention && !signal && <strong className="queue-risk">{t(item.blocked ? "Blocked" : "Needs attention")}</strong>}
            <span className={signal ? "card-chip queue-risk" : "card-chip"}>{t(queueLabels[item.kind])}</span>
            <span>{item.project_id === null ? t(item.kind === "watch" ? "Watchlist" : "No project") : names.get(item.project_id)}</span>
          </span>
          {item.preview && <span className="agent-note">{item.preview}</span>}
        </button>;
      })}
    </div>
    <PageButtons label={t("Review queue")} page={page}
      previous={page > 1 ? () => go(page - 1) : undefined}
      next={page < pages ? () => go(page + 1) : undefined} />
  </section>;
}

export function Dashboard({ data, report, reportView, onReportView, onCardRefresh, tab, onTab, onQuery, onItem, today, controls, onPage, onTask, onDefect, onProject, onAllProjects }: QueueControls & ReportControls & {
  data: DashboardSnapshot;
  onCardRefresh?: () => Promise<void>;
  tab: DashboardTab;
  onTab: (tab: DashboardTab, kind?: QueueKind | null) => void;
  today: string;
  controls: CardControls;
  onPage: (section: DashboardSection, page: number) => void;
  onTask: OpenTask;
  onDefect: (id: number, focusId: string) => void;
  onProject: (id: number) => void;
  onAllProjects: () => void;
}) {
  const { t, locale } = useI18n();
  const date = new Intl.DateTimeFormat(locale, { dateStyle: "full", timeZone: "UTC" }).format(new Date(`${today}T00:00:00Z`));
  const frequent = data.projects.filter(project => !project.archived).sort((a, b) =>
    Number(b.favorite) - Number(a.favorite) ||
    b.task_count - a.task_count || b.pending_defect_count - a.pending_defect_count).slice(0, 5);

  function panel(section: DashboardSection, cards: ReactNode) {
    const { title, empty, Icon } = sections[section];
    const { page, pages, total } = data[section];
    const id = `dashboard-${section}`;
    return <section className="lane" aria-labelledby={id} data-section={section}>
      <div className="lane-header">
        <div className="lane-title">
          <Icon />
          <h3 id={id} tabIndex={-1}>{t(title)}</h3>
        </div>
        <span className="lane-count">{total}</span>
      </div>
      {total ? <div className="lane-cards">{cards}</div> : <EmptyState>{t(empty)}</EmptyState>}
      <PageButtons label={t(title)} page={page}
        previous={page > 1 ? () => onPage(section, page - 1) : undefined}
        next={page < pages ? () => onPage(section, page + 1) : undefined} />
    </section>;
  }

  function taskPanel(section: Exclude<DashboardSection, "defects">) {
    return panel(section, data[section].items.map((task) => {
      const event = section === "interrupted" || section === "review" || section === "agent" ? data.activity[task.id] : undefined;
      return <DashboardTask key={task.id} task={task} activity={event} section={section} today={today} controls={controls} onTask={onTask} />;
    }));
  }

  function decisions() {
    if (tab === "queue") return data.queue
      ? <Queue queue={data.queue} projects={data.projects} onQuery={onQuery} onItem={onItem} />
      : <p role="status">{t("Loading…")}</p>;
    return <div className="dashboard-columns">
      {taskPanel("review")}{taskPanel("interrupted")}{taskPanel("agent")}
    </div>;
  }
  if (onCardRefresh) return <CardFrame title={t(tab === "queue" ? "Review queue" : "Agent status")}
    refresh={onCardRefresh} pending={controls.pending}>{decisions()}</CardFrame>;

  const title = { overview: "Personal dashboard", agent: "Agent status", queue: "Review queue", report: "Statistics & reports" } as const;
  return <AppPage id="dashboard" title={t(title[tab])}
    titleAside={tab === "overview" && <time className="muted" dateTime={today}>{date}</time>}>
    {tab === "agent" && <div className="actions agent-summary">
      <span>{t("Running")} · {data.running}</span>
      <span>{t("Agent issues")} · {data.exceptions}</span>
      <button type="button" className="compact-button" onClick={() => onTab("queue", "waiting_input")}>
        {t("Waiting for input")} · {data.waiting_input}
      </button>
    </div>}
    {tab === "report" ? <ReportPanel report={report} reportView={reportView} onReportView={onReportView}
      projects={data.projects} today={today} onTask={onTask} onDefect={onDefect} /> : tab !== "overview" ? decisions() : <>
    <div className="dashboard-metrics workspace-metrics">
      <button type="button" onClick={() => onTab("queue", null)}>
        <CheckIcon /><span>{t("Review queue")}</span><strong>{data.queue?.total ?? 0}</strong>
      </button>
      <button type="button" onClick={() => onTab("agent")}>
        <PlayIcon /><span>{t("Running")}</span><strong>{data.running}</strong>
      </button>
      <button type="button" data-section="interrupted" onClick={() => onTab("agent")}
        title={t("Failed, blocked, interrupted or unknown")}>
        <ReturnIcon /><span>{t("Agent issues")}</span><strong>{data.exceptions}</strong>
      </button>
      <button type="button" onClick={() => onTab("queue", "waiting_input")}>
        <ClockIcon /><span>{t("Waiting for input")}</span><strong>{data.waiting_input}</strong>
      </button>
    </div>
    {data.watch_decisions > 0 && <div className="actions">
      <button type="button" onClick={() => onTab("queue", "watch")}>
        <EyeIcon />{t("Watch decision")}<span className="lane-count">{data.watch_decisions}</span>
      </button>
    </div>}
    <div className="dashboard-metrics dashboard-shortcuts">
      {metrics.map((key) => {
        const { title, Icon } = sections[key];
        const total = data[key].total;
        return <button type="button" key={key} data-section={key} onClick={() => jumpTo(key)}>
          <Icon />
          <span>{t(key === "defects" ? "Pending defects" : title)}</span>
          <strong>{total}</strong>
        </button>;
      })}
    </div>
    <div className="dashboard-columns">
      <div>{taskPanel("review")}{taskPanel("planned")}{taskPanel("overdue")}</div>
      <div>{taskPanel("agent")}{taskPanel("interrupted")}</div>
      <div>
        <section className="lane recent-activity" aria-labelledby="recent-activity">
          <div className="lane-header"><h3 id="recent-activity" tabIndex={-1}>{t("Recent activity")}</h3></div>
          {!data.recent.length && <EmptyState>{t("No recent activity.")}</EmptyState>}
          {data.recent.map(event => {
            const id = "recent-event-" + event.id;
            const label = activityLabels[event.kind];
            return <button type="button" className="card" key={event.id} id={id}
              onClick={() => onTask(event.task_id, id)}>
              <span className="card-meta">{label ? t(label) : event.kind} · {event.actor === "Human" ? t("Human") : event.actor}</span>
              <strong className="card-title">#{event.task_id} {event.title}</strong>
              <span className="muted"><Time timestamp={event.created_at} /></span>
            </button>;
          })}
        </section>
        {panel("defects", data.defects.items.map((item) => {
          const focusId = `dashboard-defect-${item.id}`;
          const projectName = data.projects.find((p) => p.id === item.project_id)?.name;
          return <DefectCard key={item.id} item={item} context={{ focusId, projectName }}
            onOpen={() => onDefect(item.id, focusId)} />;
        }))}
        <section className="lane" aria-label={t("Frequent projects")}>
          <div className="lane-header">
            <h3>{t("Frequent projects")}</h3>
            <button type="button" className="compact-button" onClick={onAllProjects}>{t("All projects overview")}</button>
          </div>
          {frequent.length ? <div className="lane-cards">{frequent.map((project) => (
            <div className="project-item" key={project.id}>
              <ProjectCardHeader project={project} focusId={`dashboard-project-${project.id}`} onOpen={onProject} />
              <span className="card-meta">
                <span>{t("Unfinished tasks")} {project.unfinished_count}</span>
                <span>{t("Pending defects")} {project.pending_defect_count}</span>
              </span>
            </div>
          ))}</div> : <EmptyState>{t(data.projects.length ? "All projects are archived." : "No projects yet.")}</EmptyState>}
        </section>
      </div>
    </div>
    </>}
  </AppPage>;
}
