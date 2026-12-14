import * as Tooltip from "@radix-ui/react-tooltip";
import type { ReactNode } from "react";
import type { PendingCounts, RecordLayout, ViewPage, ViewScope } from "./contract";
import { ArchiveIcon, BoardIcon, BrandMark, BugIcon, CalendarIcon, CardsIcon, ListIcon, ClockIcon, DashboardIcon, FolderIcon, InboxIcon, PlusIcon, QuickTaskIcon, RefreshIcon, SearchIcon, SelectTasksIcon, SettingsIcon, WeekIcon } from "./icons";
import { useI18n } from "./i18n";

const viewGroups = [
  [
    { view: "dashboard", id: "toggle-dashboard", label: "Dashboard", Icon: DashboardIcon },
    { view: "inbox", id: "toggle-inbox", label: "Inbox", Icon: InboxIcon },
    { view: "board", id: "toggle-board", label: "Board", Icon: BoardIcon },
    { view: "today", id: "toggle-today", label: "Today", Icon: ClockIcon },
    { view: "week", id: "toggle-week", label: "This week", Icon: WeekIcon },
    { view: "calendar", id: "toggle-calendar", label: "Calendar", Icon: CalendarIcon },
  ],
  [
    { view: "projects", id: "projects", label: "Projects", Icon: FolderIcon },
    { view: "defects", id: "defects", label: "Defects", Icon: BugIcon },
    { view: "archive", id: "toggle-archive", label: "Archive", Icon: ArchiveIcon },
  ],
] as const;

export type BoardDestination = (typeof viewGroups)[number][number]["view"];

const primaryLabels = ["Add to inbox", "New task", "New project", "New defect", "Resume draft"] as const;

interface ToolbarAction {
  id: string;
  label: string;
  disabled?: boolean;
  onClick: () => void;
}

export interface ToolbarPrimaryAction extends Omit<ToolbarAction, "label"> {
  label: (typeof primaryLabels)[number];
}

function UtilityButton({ id, label, disabled, onClick, active, controls, busy, shortcut, children }: ToolbarAction & {
  active?: boolean;
  controls?: string;
  busy?: boolean;
  shortcut?: string;
  children: ReactNode;
}) {
  return <Tooltip.Root>
    <Tooltip.Trigger asChild>
      <button type="button" id={id} className="icon-button toolbar-utility" aria-label={label}
        aria-pressed={active} aria-keyshortcuts={shortcut} aria-controls={controls} aria-busy={busy} disabled={disabled} onClick={onClick}>
        {children}
      </button>
    </Tooltip.Trigger>
    <Tooltip.Portal>
      <Tooltip.Content className="tooltip" sideOffset={6}>{label}</Tooltip.Content>
    </Tooltip.Portal>
  </Tooltip.Root>;
}

export function BoardToolbar({ children, pending, selection, layout, onLayout, activeView, navigationDisabled, refreshing, refreshDisabled, onNavigate, onSettings, onSearch, onQuickTask, onRefresh, primary }: {
  children: ReactNode;
  pending?: PendingCounts;
  selection?: { active: boolean; toggle: () => void };
  layout?: RecordLayout;
  onLayout: (layout: RecordLayout) => void;
  activeView: ViewScope | ViewPage | "task-editor";
  navigationDisabled: boolean;
  refreshing: boolean;
  refreshDisabled: boolean;
  onNavigate: (destination: BoardDestination) => void;
  onSettings: () => void;
  onSearch: () => void;
  onQuickTask: () => void;
  onRefresh: () => void;
  primary?: ToolbarPrimaryAction;
}) {
  const { t } = useI18n();
  const settingsOpen = activeView === "settings";

  return <header className="board-header">
    <div className="board-brand">
      <BrandMark />
      <h1>{t("Signoff Board")}</h1>
    </div>
    <nav className="board-navigation" aria-label={t("Board views")}>
      {viewGroups.map((group) => (
        <div key={group[0].view} className="board-view-group">
          {group.map(({ view, id, label, Icon }) => {
            const count = view === "inbox" ? pending?.inbox : view === "board" ? pending?.review : view === "defects" ? pending?.defects : 0;
            const hint = count ? t(view === "inbox" ? "{count} tasks to sort" : view === "board" ? "{count} tasks awaiting human review" : "{count} defects awaiting confirmation", { count }) : undefined;
            const active = activeView === view || (view === "projects" && activeView === "project-detail");
            const panel = view === "projects" ? (activeView === "project-detail" ? "project-detail-page" : "project-page")
              : view === "defects" ? "defect-page" : view === "dashboard" ? "dashboard" : "lanes";
            return <button type="button" id={id} className="board-view-button" key={view} aria-pressed={active}
              title={hint} aria-label={hint ? `${t(label)} · ${hint}` : undefined}
              aria-controls={active ? panel : undefined} disabled={navigationDisabled} onClick={() => onNavigate(view)}>
              <Icon />
              <span>{t(label)}</span>
              {!!count && <span aria-hidden="true" className="pending-count">{count > 99 ? "99+" : count}</span>}
            </button>;
          })}
        </div>
      ))}
    </nav>
    <div className="board-tools" role="group" aria-label={t("Board actions")}>
      <div className="layout-switch" role="group" aria-label={t("Display layout")} aria-hidden={!layout}>
        <UtilityButton id="layout-cards" label={t("Card view")} active={layout === "cards"}
          disabled={navigationDisabled || !layout} onClick={() => onLayout("cards")}>
          <CardsIcon />
        </UtilityButton>
        <UtilityButton id="layout-list" label={t("Compact list")} active={layout === "list"}
          disabled={navigationDisabled || !layout} onClick={() => onLayout("list")}>
          <ListIcon />
        </UtilityButton>
      </div>
      <div className="board-utilities">
        <div className="selection-slot" aria-hidden={!selection}>
          <UtilityButton id="batch-select" label={t("Select tasks")} active={selection?.active}
            disabled={navigationDisabled || !selection} onClick={() => selection?.toggle()}>
            <SelectTasksIcon />
          </UtilityButton>
        </div>
        <UtilityButton id="quick-task" label={t("Quick task")} onClick={onQuickTask} disabled={navigationDisabled}>
          <QuickTaskIcon />
        </UtilityButton>
        <UtilityButton id="global-search" label={`${t("Global search")} (⌘K)`} onClick={onSearch}
          disabled={navigationDisabled} active={activeView === "search"} shortcut="Meta+k Control+k">
          <SearchIcon />
        </UtilityButton>
        <UtilityButton id="refresh" label={t("Refresh")} onClick={onRefresh} disabled={refreshDisabled}
          busy={refreshing || undefined}>
          <RefreshIcon className={refreshing ? "icon spinning" : "icon"} />
        </UtilityButton>
        <UtilityButton id="settings" label={t("Settings")} onClick={onSettings} disabled={navigationDisabled}
          active={settingsOpen} controls={settingsOpen ? "settings-page" : undefined}>
          <SettingsIcon />
        </UtilityButton>
      </div>
      <div className="board-primary-slot">
        <span className="board-primary-size" aria-hidden="true">
          <PlusIcon />
          <span className="board-primary-labels">
            {primaryLabels.map((label) => <span key={label}>{t(label)}</span>)}
          </span>
        </span>
        {primary && <button type="button" className="primary board-primary" id={primary.id}
          aria-keyshortcuts={primary.id === "new-task" ? "Meta+n Control+n" : undefined}
          title={primary.id === "new-task" ? `${t(primary.label)} (⌘N)` : undefined}
          disabled={primary.disabled} onClick={primary.onClick}>
          <PlusIcon />
          <span>{t(primary.label)}</span>
        </button>}
      </div>
    </div>
    {children}
  </header>;
}
