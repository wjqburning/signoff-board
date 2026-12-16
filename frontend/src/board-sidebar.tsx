import { useEffect, useRef, useState, type Ref } from "react";
import type { PendingCounts, ProjectOverview, ViewPage } from "./contract";
import { CustomViews } from "./custom-views";
import { useI18n } from "./i18n";
import {
  ArchiveIcon, BoardIcon, BrandMark, BugIcon, CalendarIcon, ClockIcon, CloseIcon,
  CheckIcon, DashboardIcon, EyeIcon, PlayIcon, ListIcon, FolderIcon, InboxIcon, PromptIcon, SettingsIcon, SidebarIcon, WeekIcon,
} from "./icons";
import type { ViewTarget } from "./saved-views";

const taskViews = [
  { view: "board", id: "task-board", label: "Board", Icon: BoardIcon },
  { view: "today", id: "toggle-today", label: "Today", Icon: ClockIcon },
  { view: "week", id: "toggle-week", label: "This week", Icon: WeekIcon },
  { view: "calendar", id: "toggle-calendar", label: "Calendar", Icon: CalendarIcon },
  { view: "archive", id: "toggle-archive", label: "Archive", Icon: ArchiveIcon },
] as const;

const groups = [
  { title: "Workspace", items: [
    { view: "dashboard", id: "toggle-dashboard", label: "Dashboard", Icon: DashboardIcon },
    { view: "queue", id: "toggle-queue", label: "Review queue", Icon: CheckIcon },
    { view: "inbox", id: "toggle-inbox", label: "Inbox", Icon: InboxIcon },
  ] },
  { title: "Development", items: [
    { view: "board", id: "toggle-board", label: "Tasks", Icon: BoardIcon },
    { view: "projects", id: "projects", label: "Projects", Icon: FolderIcon },
    { view: "defects", id: "defects", label: "Defects", Icon: BugIcon },
    { view: "watchlist", id: "watchlist", label: "Watchlist", Icon: EyeIcon },
  ] },
  { title: "Agent", items: [
    { view: "agent", id: "toggle-agent", label: "Agent status", Icon: PlayIcon },
    { view: "prompts", id: "prompts", label: "Prompts", Icon: PromptIcon },
  ] },
  { title: "Data", items: [
    { view: "report", id: "toggle-report", label: "Statistics & reports", Icon: ListIcon },
  ] },
] as const;

export type BoardDestination = (typeof groups)[number]["items"][number]["view"] | (typeof taskViews)[number]["view"];

export function isTaskView(view: SidebarProps["activeView"]) {
  return taskViews.some(item => item.view === view);
}

export function TaskNavigation({ activeView, navigationDisabled, onNavigate, onViews }:
  Pick<SidebarProps, "activeView" | "navigationDisabled" | "onNavigate"> & { onViews: () => void }) {
  const { t } = useI18n();
  return <nav className="task-views" aria-label={t("Task views")}>
    {taskViews.map(({ view, id, label, Icon }) =>
      <button type="button" key={view} id={id} className="board-view-button" aria-pressed={activeView === view}
        disabled={navigationDisabled} onClick={() => onNavigate(view)}><Icon />{t(label)}</button>)}
    <button type="button" className="board-view-button" aria-haspopup="dialog" aria-controls="view-manager"
      disabled={navigationDisabled} onClick={onViews}>{t("Custom views")}</button>
  </nav>;
}

export interface SidebarProps {
  activeView: BoardDestination | ViewPage | "task-editor";
  pending?: PendingCounts;
  navigationDisabled: boolean;
  onNavigate: (destination: BoardDestination) => void;
  onSettings: () => void;
  projects: ProjectOverview[];
  projectId?: number;
  target: ViewTarget | null;
  onApply: (target: ViewTarget) => void;
}

function pageTitle(view: SidebarProps["activeView"]) {
  switch (view) {
    case "task-detail": return "Task details";
    case "task-editor": return "Task editor";
    case "project-detail": return "Project details";
    case "queue-decision": return "Review queue";
    case "settings": return "Settings";
    case "search": return "Global search";
    default:
      for (const group of groups) {
        const page = group.items.find(item => item.view === view);
        if (page) return page.label;
      }
      return "Signoff Board";
  }
}

const collapseKey = "signoff-board.sidebar-collapsed";

function useMedia(query: string) {
  const [matches, setMatches] = useState(() => matchMedia(query).matches);
  useEffect(() => {
    const media = matchMedia(query);
    const update = () => setMatches(media.matches);
    update();
    media.addEventListener("change", update);
    return () => media.removeEventListener("change", update);
  }, [query]);
  return matches;
}

export function BoardSidebar({ activeView, pending, navigationDisabled, onNavigate, onSettings,
  projects, projectId, target, onApply, viewsRef }: SidebarProps & { viewsRef: Ref<HTMLButtonElement> }) {
  const { t } = useI18n();
  const section = isTaskView(activeView) ? "board" : activeView;
  const drawer = useRef<HTMLDialogElement>(null);
  const narrow = useMedia("(max-width: 799px)");
  const compact = useMedia("(max-width: 1119px)");
  const [preference, setPreference] = useState(() => {
    try { return localStorage.getItem(collapseKey); } catch { return null; }
  });
  const collapsed = !narrow && (preference === null ? compact : preference === "true");
  const favorites = projects.filter(p => p.favorite && !p.archived);
  const favoriteOpen = activeView === "project-detail" && favorites.some(p => p.id === projectId);
  const toggleLabel = t(narrow ? "Open navigation" : collapsed ? "Expand sidebar" : "Collapse sidebar");

  function toggleSidebar(button: HTMLButtonElement) {
    if (narrow) {
      button.focus({ preventScroll: true });
      drawer.current?.showModal();
      return;
    }
    const next = String(!collapsed);
    setPreference(next);
    try { localStorage.setItem(collapseKey, next); } catch { /* Session-only in restricted hosts. */ }
  }

  function select(action: () => void) {
    drawer.current?.close();
    action();
  }

  const content = <>
    <div className="board-brand">
      <BrandMark />
      <strong>{t("Signoff Board")}</strong>
      {narrow && <button className="icon-button" type="button" aria-label={t("Close navigation")}
        onClick={() => drawer.current?.close()}><CloseIcon /></button>}
    </div>
    <div className="sidebar-scroll">
      <nav className="board-navigation" aria-label={t("Board views")}>
        {groups.map(group => <div className="board-view-group" key={group.title} role="group" aria-label={t(group.title)}>
          <span className="sidebar-heading">{t(group.title)}</span>
          {group.items.map(({ view, id, label, Icon }) => {
            const count = view === "inbox" ? pending?.inbox : view === "board" ? pending?.review : view === "defects" ? pending?.defects : 0;
            const hint = count ? t(view === "inbox" ? "{count} tasks to sort" : view === "board"
              ? "{count} tasks awaiting human review" : "{count} defects awaiting confirmation", { count }) : undefined;
            const active = section === view || (view === "projects" && activeView === "project-detail" && !favoriteOpen);
            const name = hint ? t(label) + " · " + hint : t(label);
            return <button type="button" id={id} className="board-view-button" key={view} aria-pressed={active}
              title={collapsed ? name : hint} aria-label={name} disabled={navigationDisabled} onClick={() => select(() => onNavigate(view))}>
              <Icon /><span>{t(label)}</span>
              {!!count && <span aria-hidden="true" className="pending-count">{count > 99 ? "99+" : count}</span>}
            </button>;
          })}
        </div>)}
      </nav>
      <CustomViews toggleRef={viewsRef} target={target} disabled={navigationDisabled} onApply={view => select(() => onApply(view))} />
      {favorites.length > 0 && <nav className="board-view-group favorite-projects" aria-label={t("Favorite projects")}>
        <span className="sidebar-heading">{t("Favorite projects")}</span>
        {favorites.map(p => <button key={p.id} className="board-view-button" type="button"
          disabled={navigationDisabled} aria-label={p.name} title={p.name}
          aria-pressed={activeView === "project-detail" && projectId === p.id}
          onClick={() => select(() => onApply({scope:"project-detail", projectId:p.id, filters:{}}))}>
          <span className="project-initial" aria-hidden="true">{Array.from(p.name)[0]}</span>
          <span>{p.name}</span>
        </button>)}
      </nav>}
    </div>
    <div className="sidebar-footer">
      <button id="settings" type="button" className="board-view-button" disabled={navigationDisabled}
        title={t("Settings")} aria-label={t("Settings")} aria-pressed={activeView === "settings"}
        onClick={() => select(onSettings)}><SettingsIcon /><span>{t("Settings")}</span></button>
    </div>
  </>;

  return <>
    <div className="board-location">
      <button id="toggle-navigation" type="button" className="icon-button toolbar-utility"
        aria-label={toggleLabel} title={toggleLabel} aria-controls="board-sidebar"
        aria-expanded={narrow ? undefined : !collapsed} aria-haspopup={narrow ? "dialog" : undefined}
        onClick={event => toggleSidebar(event.currentTarget)}><SidebarIcon /></button>
      <h1>{t(pageTitle(section))}</h1>
    </div>
    {narrow ? <dialog id="board-sidebar" className="board-sidebar" ref={drawer} aria-label={t("Board views")}
      onKeyDown={event => event.stopPropagation()}
      onClick={event => { if (event.target === event.currentTarget && event.clientX >= event.currentTarget.getBoundingClientRect().right) drawer.current?.close(); }}
    >{content}</dialog> : <aside id="board-sidebar" className="board-sidebar" data-collapsed={collapsed}>{content}</aside>}
  </>;
}
