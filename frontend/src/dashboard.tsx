import { useEffect, useState, type ReactNode } from "react";
import { DefectCard, TaskCard, type CardControls } from "./cards";
import { Time } from "./controls";
import type { AgentActivity, DashboardSection, DashboardSnapshot, Status } from "./contract";
import { useI18n } from "./i18n";
import { BugIcon, CalendarIcon, CheckIcon, ClockIcon, PlayIcon, ReturnIcon } from "./icons";
import { ProjectCardHeader } from "./projects";
import { AppPage, PageButtons } from "./page";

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

const activityLabels = {
  claimed: "Claimed", progress: "Progress", agent_verification: "Agent verification",
  released: "Claim released", returned: "Returned",
} as const;

function Activity({ event, status, now }: { event: AgentActivity; status: Status; now: number }) {
  const { t } = useI18n();
  const interrupted = event.kind === "released" || event.kind === "returned";
  const failed = event.kind === "agent_verification" && status === "in_progress";
  const quiet = status === "in_progress" && now - Date.parse(event.created_at) >= 60 * 60 * 1000;
  return <span className="agent-activity">
    <span>{interrupted && `${event.agent} · `}{t(activityLabels[event.kind])}{failed && ` · ${t("Failed")}`} · <Time timestamp={event.created_at} /></span>
    {event.note && <span className="agent-note">{event.note}</span>}
    {quiet && <strong>{t("No Agent update for 1h or more. Check progress.")}</strong>}
  </span>;
}

export function Dashboard({ data, agentStatusOpen, onAgentStatusChange, today, controls, onPage, onTask, onDefect, onProject, onAllProjects }: {
  data: DashboardSnapshot;
  agentStatusOpen: boolean;
  onAgentStatusChange: (open: boolean) => void;
  today: string;
  controls: CardControls;
  onPage: (section: DashboardSection, page: number) => void;
  onTask: (id: number, focusId: string) => void;
  onDefect: (id: number, focusId: string) => void;
  onProject: (id: number) => void;
  onAllProjects: () => void;
}) {
  const { t, locale } = useI18n();
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (!agentStatusOpen || !data.agent.total) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 60_000);
    return () => window.clearInterval(timer);
  }, [agentStatusOpen, data.agent.total]);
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
      {total ? <div className="lane-cards">{cards}</div> : <p className="lane-empty">{t(empty)}</p>}
      <PageButtons label={t(title)} page={page}
        previous={page > 1 ? () => onPage(section, page - 1) : undefined}
        next={page < pages ? () => onPage(section, page + 1) : undefined} />
    </section>;
  }

  function taskPanel(section: Exclude<DashboardSection, "defects">) {
    return panel(section, data[section].items.map((task) => {
      const event = agentStatusOpen ? data.activity[task.id] : undefined;
      return <TaskCard key={task.id} scope="dashboard" period={section} task={task} today={today} controls={controls} onTask={onTask}>
        {event && <Activity event={event} status={task.status} now={now} />}
      </TaskCard>;
    }));
  }

  return <AppPage id="dashboard" title={t("Personal dashboard")}
    titleAside={<time className="muted" dateTime={today}>{date}</time>}
    actions={<>
      <button type="button" aria-pressed={!agentStatusOpen} onClick={() => onAgentStatusChange(false)}>{t("Overview")}</button>
      <button type="button" aria-pressed={agentStatusOpen} onClick={() => onAgentStatusChange(true)}>
        <PlayIcon />{t("Agent status")}<span className="lane-count">{data.agent.total + data.review.total + data.interrupted.total}</span>
      </button>
    </>}>
    {agentStatusOpen ? <div className="dashboard-columns">
      {taskPanel("agent")}{taskPanel("review")}{taskPanel("interrupted")}
    </div> : <>
    <div className="dashboard-metrics">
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
      <div>{taskPanel("planned")}{taskPanel("overdue")}</div>
      <div>{taskPanel("review")}{taskPanel("agent")}</div>
      <div>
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
          ))}</div> : <p className="lane-empty">{t(data.projects.length ? "All projects are archived." : "No projects yet.")}</p>}
        </section>
      </div>
    </div>
    </>}
  </AppPage>;
}
