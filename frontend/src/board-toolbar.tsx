import * as Tooltip from "@radix-ui/react-tooltip";
import { useRef, type ReactNode } from "react";
import type { RecordLayout } from "./contract";
import { BoardSidebar, TaskNavigation, isTaskView, type SidebarProps } from "./board-sidebar";
import { CardsIcon, ListIcon, PlusIcon, QuickTaskIcon, RefreshIcon, SearchIcon, SelectTasksIcon } from "./icons";
import { useI18n } from "./i18n";

const primaryLabels = ["New prompt", "Add to inbox", "New task", "New project", "New defect", "Add to watchlist", "Resume draft"] as const;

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

export function BoardToolbar({ selection, layout, onLayout, refreshing, refreshDisabled, onSearch, onQuickTask, onRefresh, primary, ...sidebar }: SidebarProps & {
  selection?: { active: boolean; toggle: () => void };
  layout?: RecordLayout;
  onLayout: (layout: RecordLayout) => void;
  refreshing: boolean;
  refreshDisabled: boolean;
  onSearch: () => void;
  onQuickTask: () => void;
  onRefresh: () => void;
  primary?: ToolbarPrimaryAction;
}) {
  const { t } = useI18n();
  const hasNewShortcut = primary?.id === "new-task" || primary?.id === "new-watch" || primary?.id === "new-prompt";
  const { navigationDisabled, activeView } = sidebar;

  const views = useRef<HTMLButtonElement>(null);
  return <>
  <header className="board-header">
    <BoardSidebar {...sidebar} viewsRef={views} />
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
      </div>
      <div className="board-primary-slot">
        <span className="board-primary-size" aria-hidden="true">
          <PlusIcon />
          <span className="board-primary-labels">
            {primaryLabels.map((label) => <span key={label}>{t(label)}</span>)}
          </span>
        </span>
        {primary && <button type="button" className="primary board-primary" id={primary.id}
          aria-keyshortcuts={hasNewShortcut ? "Meta+n Control+n" : undefined}
          title={hasNewShortcut ? `${t(primary.label)} (⌘N)` : undefined}
          disabled={primary.disabled} onClick={primary.onClick}>
          <PlusIcon />
          <span>{t(primary.label)}</span>
        </button>}
      </div>
    </div>
  </header>
  {isTaskView(activeView) && <TaskNavigation activeView={activeView} navigationDisabled={navigationDisabled}
    onNavigate={sidebar.onNavigate} onViews={() => views.current?.click()} />}
  </>;
}
