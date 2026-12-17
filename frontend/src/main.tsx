import * as Tooltip from "@radix-ui/react-tooltip";
import { setNonce } from "get-nonce";
import {
  createRef, useEffect, useEffectEvent, useImperativeHandle, useLayoutEffect, useRef, useState,
  type Ref,
} from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { LinkArea, localCalendarDate } from "./controls";
import {
  emptyFilters, errorMessage, initialDetailView, type BoardHost, type BoardView, type CalendarMove,
  type DashboardTab, type QueueKey, type ReportView, type DefectView, type Filters,
  type ProjectReturn, type ProjectView, type RecordLayout, type ScrollPosition,
  type SearchHit, type SearchView, type Task, type TaskDetail, type TaskLocation, type TaskOrigin, type TaskReturn, type ViewPage,
  type ViewScope,
} from "./contract";
import { TaskDetailsPage } from "./task-detail";
import { RecordWorkspace, type RecordList } from "./record-page";
import { AppPage, EmptyState } from "./page";
import { AgentProvider, useHandoff } from "./agents";
import { DraftProvider, DraftSlot } from "./drafts";
import { QuickTask } from "./quick-task";
import { TaskEditor } from "./task-editor";
import { LocaleProvider, useI18n } from "./i18n";
import { useBoardDrag } from "./board-drag";
import { BatchBar, useTaskSelection } from "./batch";
import { taskCardId, type CardControls } from "./cards";
import { BoardToolbar, type ToolbarPrimaryAction } from "./board-toolbar";
import { isDuePeriod, TaskColumn } from "./task-column";
import { ProjectDetailsPage } from "./project-detail";
import { WatchLinksPage } from "./watch-links";
import { PromptLibrary, type PromptView } from "./prompt-library";
import type { PromptContext } from "./contracts/prompts";
import { Watchlist, emptyWatchQuery, type WatchEditor } from "./watchlist";
import { Projects, type ProjectPageMode } from "./projects";
import { Defects, type DefectsHandle } from "./defects";
import type { BoardDestination } from "./board-sidebar";
import type { ViewTarget } from "./saved-views";
import { BoardFilters } from "./filter-panel";
import { GlobalSearch, searchHitId } from "./global-search";
import { ConversationCard, QueueDecision } from "./conversation-card";
import { Dashboard, initialQueue, queueItemId } from "./dashboard";
import { useWorkReport } from "./work-report";
import { MonthCalendar } from "./month-calendar";
import { Settings, useNotifications } from "./settings";
import { useTheme } from "./theme";
import { useBoardData } from "./use-board-data";
import { useTaskDetail } from "./use-task-detail";
import { useProjectDetail } from "./use-project-detail";
import { usePageNavigation, useRestorePosition, scrollPosition, type ActivePage } from "./page-navigation";
import { useBoardPoll } from "./use-board-poll";
import { MarkdownTools } from "./markdown";
import "./styles.css";

declare global {
  interface Window {
    registerSignoffBoard: (mount: (host: BoardHost) => BoardView) => void;
  }
}

type BoardControls = Omit<BoardView, "dispose">;
type EditingTask = {
  detail: TaskDetail | null;
  parent?: Task;
  defaultDueDate?: string;
  defaultPlannedDate?: string;
  returnTaskId: number | null;
  position: ScrollPosition;
  origin: TaskReturn;
  cancelPage?: ViewPage;
};

function projectOrigin(project: ProjectView, focusId?: string): ProjectReturn {
  return { page: "project-detail", project, ...scrollPosition(), focusId };
}

const layoutKey = "signoff-board.layout";

function savedLayout(): RecordLayout {
  try {
    return localStorage.getItem(layoutKey) === "list" ? "list" : "cards";
  } catch {
    return "cards";
  }
}

function Board({ host, viewRef, restored, onRestored }: {
  host: BoardHost; viewRef: Ref<BoardControls>; restored: boolean; onRestored: (safety: string) => void;
}) {
  const [error, setError] = useState("");
  const selection = useTaskSelection();
  const {
    projectView, currentProject, projectDetail, selectProject, leaveProject,
    loadProject, changeProjectView, projectBusy, projectEpoch,
  } = useProjectDetail(host, setError, selection.close);
  const { activePage, activePageRef, showPage, pendingRestore } =
    usePageNavigation(host, selection.close, leaveProject, setError);
  const {
    snapshot, setSnapshot, today, calendarDate, setCalendarDate, calendar, value, scope, scopeRef, setScope,
    dashboardTab, selectDashboard, dashboardPages, filtersRef, displayedDate, boardViewState, cancelQueued,
    listEpoch, boardBusy, more, dashboardCard,
    loadBoard, loadMore, changeDashboardPage, changeFilters, applyFilters,
  } = useBoardData(host, activePageRef, setError, selection.close);
  const {
    detail, restoreTask, detailView, detailViewRef, reviewDraft, currentTask, paging,
    loadTask, closeTask, loadDetailPage, changeDetailView, detailEpoch, detailBusy,
  } = useTaskDetail(host, setError);
  useRestorePosition(pendingRestore, activePage,
    activePage === "task-detail" ? !!detail : activePage === "project-detail" ? !!projectDetail :
      !!activePage || scope !== "dashboard" || !!snapshot.dashboard || !!snapshot.card);
  const [backupPending, setBackupPending] = useState(false);
  const [showRestored, setShowRestored] = useState(restored);
  const { t, diagnostic, preference } = useI18n();
  const handoff = useHandoff(host.tool);
  const { theme, selectTheme } = useTheme(host.previousView?.theme, host.setWindowTheme);
  const [showArchived, setShowArchived] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const taskTrail = useRef<TaskLocation[]>(host.previousView?.taskTrail ?? []);
  const [layout, setLayout] = useState(() => host.previousView?.layout ?? savedLayout());

  function selectLayout(next: RecordLayout) {
    setLayout(next);
    try { localStorage.setItem(layoutKey, next); } catch { /* Embedded boards may only allow session state. */ }
  }

  const notifications = useNotifications(host.notifications);
  const [taskDrafts, setTaskDrafts] = useState<EditingTask[]>([]);
  const editing = taskDrafts.at(-1) ?? null;
  const [quickOpen, setQuickOpen] = useState(false);
  const [quickCreated, setQuickCreated] = useState<Task>();
  const quickOrigin = useRef<{ position: ScrollPosition; focus: Element | null } | null>(null);
  const [taskSaving, setTaskSaving] = useState(false);
  const [taskActionPending, setTaskActionPending] = useState(false);
  const [defectView, setDefectView] = useState<DefectView | null>(host.previousView?.defects ?? null);
  const [defectDrafts, setDefectDrafts] = useState<DefectView[]>([]);
  const defectViewRef = useRef(defectView);
  const [search, setSearch] = useState<SearchView>(() => host.previousView?.search ?? { query: "", page: 1 });
  const [searchVersion, setSearchVersion] = useState(0);
  const searchOrigin = useRef<{
    page: ActivePage | null; position: ScrollPosition; focusId: string;
    project?: ProjectView; defect?: DefectView;
    task?: TaskOrigin;
  } | null>(null);

  const taskReturn = useRef<TaskReturn>(host.previousView?.taskReturn ?? { page: null, left: 0, top: 0 });
  const defectsRef = useRef<DefectsHandle>(null);
  const [defectSaving, setDefectSaving] = useState(false);
  const [watchLinkId, setWatchLinkId] = useState(host.previousView?.watchLinkId);
  const [watchQuery, setWatchQuery] = useState(host.previousView?.watchlist ?? emptyWatchQuery);
  const [watchEditor, setWatchEditor] = useState<WatchEditor | null>(null);
  const [watchPending, setWatchPending] = useState(false);
  const [promptContext, setPromptContext] = useState<PromptContext>(host.previousView?.promptContext ?? {});
  const [promptView, setPromptView] = useState<PromptView>({ kind: "list" });
  const [promptPending, setPromptPending] = useState(false);
  const [promptVersion, setPromptVersion] = useState(0);
  const [watchVersion, setWatchVersion] = useState(0);
  const [projectMode, setProjectMode] = useState<ProjectPageMode>("list");
  const [projectSaving, setProjectSaving] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [reportView, setReportView] = useState<ReportView>(host.previousView?.reportView ?? { period: "day", project_id: null, page: 1 });
  const reportOpen = scope === "dashboard" && dashboardTab === "report";
  const report = useWorkReport(host.tool, reportOpen ? snapshot.dashboard : undefined, today, reportView);

  async function refresh() {
    cancelQueued();
    const id = currentTask.current;
    const page = activePageRef.current;
    if (page === "prompts") setPromptVersion(version => version + 1);
    if (page === "watchlist") setWatchVersion(version => version + 1);
    if (page === "search") setSearchVersion((version) => version + 1);
    await Promise.all([loadBoard(), page === "defects"
      ? defectsRef.current?.refresh()
      : page === "project-detail" && projectView.current ? loadProject(projectView.current)
      : page === "task-detail" && id !== null ? loadTask(id) : undefined]);
  }

  useEffect(() => {
    if (restored) void refresh().catch((cause: unknown) => setError(errorMessage(cause)));
  }, [restored]);

  async function runCardAction(write: () => Promise<unknown>) {
    setTaskActionPending(true);
    setError("");
    try {
      await write();
      await refresh().catch((cause: unknown) => setError(errorMessage(cause)));
      return true;
    } catch (cause) {
      setError(errorMessage(cause));
      return false;
    } finally {
      setTaskActionPending(false);
    }
  }

  async function runRefresh(load: () => Promise<void>) {
    setError("");
    setRefreshing(true);
    try {
      await load();
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setRefreshing(false);
    }
  }

  async function enterCardPage(open: () => void) {
    setTaskActionPending(true);
    setError("");
    try {
      // Fetch choices only on entry. A conversation may contain dozens of cards.
      const options = await host.tool("ui_editor_options", {});
      setSnapshot(previous => ({ ...previous, ...options }));
      open();
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setTaskActionPending(false);
    }
  }

  function reschedule({ task_id, expected_revision, field, from }: CalendarMove, date: string) {
    if (date === from || taskActionPending || refreshing || selection.cards) return Promise.resolve(false);
    return runCardAction(async () => {
      if (field === "planned_date") {
        await host.tool("ui_set_today_plan", { task_id, expected_revision, date, planned: true });
      } else {
        await host.tool("ui_edit_task_card", { task_id, expected_revision, changes: { due_date: date } });
      }
      if (scopeRef.current === "calendar") changeCalendarDay(date);
    });
  }

  const { dragging, drop, dropDate, handlers } = useBoardDrag(
    id => loadedTasks().find(task => task.id === id),
    action => void runCardAction(() => host.tool("ui_plan", { action })),
    reschedule,
  );

  const controls: CardControls = {
    reschedule,
    selection: selection.cards ?? undefined,
    pending: taskActionPending || refreshing,
    toggle(task) {
      if (localCalendarDate() !== today) {
        void refresh().then(() => setError(t("The date changed. Check today's plan and try again.")))
          .catch((cause: unknown) => setError(errorMessage(cause)));
        return;
      }
      void runCardAction(() => host.tool("ui_set_today_plan", {
        task_id: task.id, expected_revision: task.edit_revision, date: today, planned: task.planned_date !== today,
      }));
    },
    save: (task, changes) => runCardAction(() => host.tool("ui_edit_task_card", {
      task_id: task.id, expected_revision: task.edit_revision, changes,
    })),
    handoff: handoff.result,
    delegate: task => runCardAction(() => handoff.start(task)),
    start: (task) => void runCardAction(() => host.tool("ui_advance_task", {
      task_id: task.id, expected_revision: task.edit_revision, action: "start",
    })),
  };

  function canPoll() {
    if (host.card?.kind === "review") {
      const card = snapshot.card;
      if (activePageRef.current || card?.kind !== "task") return false;
      const { task, latest_verification } = card.detail;
      if (task.status !== "in_review" || latest_verification?.id !== host.card.verificationId) return false;
    }
    return !quickOpen && host.root.isConnected && !document.hidden && !dragging.current &&
      !backupPending && !taskActionPending &&
      !boardBusy() && !projectBusy.current && !detailBusy() && activePageRef.current !== "task-editor" &&
      (activePageRef.current !== "defects" || defectsRef.current?.canRefresh() !== false) &&
      (activePageRef.current !== "prompts" || (!promptPending && promptView.kind === "list")) &&
      (activePageRef.current !== "watchlist" || (!watchPending && !watchEditor)) &&
      (activePageRef.current !== "projects" || (!projectSaving && projectMode === "list")) &&
      !document.querySelector(".choice-menu, .record-prompts[open]");
  }

  const { poll, liveError } = useBoardPoll(host, canPoll, displayedDate, async () => {
    const pending = refresh();
    const boardRequest = listEpoch.current;
    const taskRequest = detailEpoch.current;
    const projectRequest = projectEpoch.current;
    await pending;
    return boardRequest === listEpoch.current && taskRequest === detailEpoch.current && projectRequest === projectEpoch.current;
  });

  useImperativeHandle(viewRef, () => ({
    refresh,
    quickTask: openQuickTask,
    selectedTask: () => activePageRef.current === "task-detail" ? currentTask.current :
      activePageRef.current === "task-editor" ? editing?.returnTaskId ?? null : null,
    filters: () => filtersRef.current,
    viewState: () => ({
      ...boardViewState(), language: preference, theme, layout, search, dashboardTab, reportView,
      managementPage: activePageRef.current === "task-editor" ? null : activePageRef.current,
      promptContext, watchLinkId, watchlist: watchQuery, defects: defectViewRef.current ?? undefined, projectView: projectView.current,
      detail: detailViewRef.current, taskReturn: taskReturn.current, taskTrail: taskTrail.current, reviewDraft: reviewDraft.current }),
    poll,
  }));

  // An explicit refresh renews the host session. Post-write updates only read data.
  const reload = () => runRefresh(host.reload);

  function openScope(target: ViewScope) {
    showPage(null);
    scopeRef.current = target;
    setScope(target);
    closeTask();
    setSnapshot(prior => ({ ...prior, card: undefined, dashboard: undefined, days: undefined, columns: [] }));
    void refresh().catch((cause: unknown) => setError(errorMessage(cause)));
  }

  function openDashboard(tab: DashboardTab, kind?: QueueKey["kind"] | null) {
    if (tab === "queue" && kind !== undefined) dashboardPages.current.queue = { ...initialQueue, kind };
    selectDashboard(tab);
    openScope("dashboard");
  }

  function changeCalendarDay(date: string) {
    selection.close();
    calendar.current = { date, pages: 1 };
    setCalendarDate(date);
    closeTask();
    setSnapshot((prior) => ({ ...prior, columns: [] }));
  }

  function selectCalendarDate(date: string) {
    if (date === calendar.current.date) return;
    changeCalendarDay(date);
    void refresh().catch((cause: unknown) => setError(errorMessage(cause)));
  }

  async function taskLeftList(id: number) {
    try {
      await loadBoard();
    } finally {
      if (currentTask.current === id && activePageRef.current === "task-detail") returnToTaskList();
    }
  }

  async function saved(task: Task) {
    if (editing) {
      const { origin, returnTaskId } = editing;
      taskReturn.current = returnTaskId === null && origin.page === "project-detail" && task.project?.id === origin.project.id
        ? { ...origin, project: { ...origin.project, tasks: [] } } : origin;
    }
    setTaskDrafts((drafts) => drafts.slice(0, -1));
    showPage("task-detail");
    await Promise.all([loadTask(task.id), loadBoard()]).catch((cause: unknown) => setError(errorMessage(cause)));
  }

  function openProject(view: ProjectView, origin?: ProjectReturn) {
    selectProject(view);
    showPage("project-detail", origin, origin?.focusId);
    void loadProject(view).catch((cause: unknown) => setError(errorMessage(cause)));
  }

  function returnToDashboard(position: ScrollPosition, focusId: string) {
    if (scopeRef.current !== "dashboard") {
      scopeRef.current = "dashboard";
      setScope("dashboard");
    }
    showPage(null, position, focusId);
    void refresh().catch((cause: unknown) => setError(errorMessage(cause)));
  }

  function returnFromProject() {
    const view = projectView.current;
    if (view?.listOrigin === "search") return showPage("search", view.listPosition, searchHitId("project", view.id));
    if (view?.listOrigin === "card") return returnToDashboard(view.listPosition, "card-project");
    if (view?.listOrigin === "dashboard") return returnToDashboard(view.listPosition, `dashboard-project-${view.id}`);
    returnToProjects();
  }

  function returnToProjects() {
    const view = projectView.current;
    showPage("projects", view?.listPosition, view && `project-card-${view.id}`);
  }

  function openTask(id: number, focusId?: string, transferEventId?: number) {
    taskTrail.current = [];
    if (activePageRef.current !== "task-detail") {
      const page = activePageRef.current;
      taskReturn.current = activePageRef.current === "project-detail" && projectView.current
        ? projectOrigin(projectView.current, focusId)
        : { page: page === "search" || page === "defects" || page === "watchlist" ? page : null, ...scrollPosition(), focusId };
    }
    showPage("task-detail");
    void loadTask(id, transferEventId).catch((cause: unknown) => setError(errorMessage(cause)));
  }

  function taskLocation(id: number): TaskLocation {
    return { id, position: scrollPosition(), focusId: document.activeElement?.id || undefined,
      view: detailViewRef.current, draft: reviewDraft.current };
  }

  function taskOrigin(id: number): TaskOrigin {
    return { ...taskLocation(id), page: "task-detail", origin: taskReturn.current, trail: [...taskTrail.current] };
  }

  function openRelatedTask(id: number) {
    const from = currentTask.current;
    if (from === null || from === id) return;
    const trail = taskTrail.current;
    const prior = trail.findIndex(entry => entry.id === id);
    if (prior >= 0) {
      const [entry] = trail.splice(prior);
      return restoreLocation(entry);
    }
    trail.push(taskLocation(from));
    showPage("task-detail");
    void loadTask(id).catch((cause: unknown) => setError(errorMessage(cause)));
  }

  function restoreLocation(entry: TaskLocation | TaskOrigin) {
    if ("page" in entry) {
      taskReturn.current = entry.origin;
      taskTrail.current = entry.trail;
    }
    showPage("task-detail", entry.position, entry.focusId ?? "task-detail-page-title");
    void restoreTask(entry.id, entry.view, entry.draft).catch((cause: unknown) => setError(errorMessage(cause)));
  }

  function openQueueItem(item: QueueKey, position = scrollPosition()) {
    taskTrail.current = [];
    closeTask();
    const origin = { left: position.left, top: position.top, focusId: queueItemId(item), queueItem: item };
    if (item.kind === "needs_review" || item.kind === "awaiting_verification") {
      openDefects({ route: { kind: "detail", id: item.id }, status: null, query: "", cursors: [],
        origin: { ...origin, page: "dashboard" } });
    } else {
      taskReturn.current = { ...origin, page: null };
      if (item.kind === "task_batch" || item.kind === "watch") return showPage("queue-decision");
      showPage("task-detail");
      void loadTask(item.id).catch((cause: unknown) => setError(errorMessage(cause)));
    }
  }

  async function advanceQueue(item: QueueKey, position: ScrollPosition) {
    const page = activePageRef.current;
    const previousPage = dashboardPages.current.queue?.page;
    const stillOpen = () => activePageRef.current === page && scopeRef.current === "dashboard" &&
      (page === "queue-decision" ? taskReturn.current.page === null && taskReturn.current.queueItem === item
        : page === "task-detail" ? currentTask.current === item.id && taskReturn.current.page === null && taskReturn.current.queueItem === item
        : page === "defects" && defectViewRef.current?.origin === position);
    if (!stillOpen()) return;
    try {
      const queue = await loadBoard(item);
      if (!queue || !stillOpen()) return;
      const next = queue.items[queue.next_index];
      if (next) openQueueItem(next, queue.page === previousPage ? position : { left: 0, top: 0 });
      else {
        closeTask();
        showPage(null);
      }
    } catch (cause) {
      if (!stillOpen()) return;
      closeTask();
      showPage(null);
      setError(errorMessage(cause));
    }
  }

  function returnToTaskList() {
    const parent = taskTrail.current.pop();
    if (parent) return restoreLocation(parent);
    const origin = taskReturn.current;
    closeTask();
    if (origin.page === "project-detail") openProject(origin.project, origin);
    else if (host.card && !origin.page) returnToDashboard(origin, origin.focusId ?? "card-root");
    else showPage(origin.page, origin, origin.focusId);
  }

  function openTaskEditor(detail: TaskDetail | null, parent?: Task, fromProject?: ProjectReturn) {
    if (!editing || fromProject) {
      if (activePageRef.current !== "task-detail") taskTrail.current = [];
      const returnTaskId = activePageRef.current === "task-detail" ? currentTask.current : null;
      const position = scrollPosition();
      const draft: EditingTask = {
        detail, parent, returnTaskId, position,
        origin: fromProject ?? (returnTaskId === null ? {
          page: activePage === "search" || activePage === "defects" ? activePage : null, ...position,
        } : taskReturn.current),
        cancelPage: activePage === "settings" || activePage === "projects" ? activePage : undefined,
        defaultPlannedDate: !detail && !parent && !fromProject && scope === "today" ? localCalendarDate() : undefined,
        defaultDueDate: !detail && !parent && !fromProject && scope === "calendar" ? calendarDate : undefined,
      };
      setTaskDrafts((drafts) => [...drafts, draft]);
    }
    showPage("task-editor");
  }

  async function cancelTaskEditor() {
    if (!editing) return;
    const control = editing.detail ? "edit-task" : editing.parent ? "add-subtask" : "new-task";
    setTaskDrafts((drafts) => drafts.slice(0, -1));
    if (editing.returnTaskId === null) {
      if (editing.origin.page === "project-detail") openProject(editing.origin.project, editing.origin);
      else showPage(editing.cancelPage ?? editing.origin.page, editing.position, control);
      return;
    }
    taskReturn.current = editing.origin;
    showPage("task-detail", editing.position, control);
    if (editing.returnTaskId !== detail?.task.id) {
      await loadTask(editing.returnTaskId).catch((cause: unknown) => setError(errorMessage(cause)));
    }
  }

  function navigateDefects(next: DefectView) {
    const prior = defectViewRef.current;
    defectViewRef.current = next;
    setDefectView(next);
    if (prior?.route !== next.route || prior.cursors.length !== next.cursors.length) window.scrollTo(0, 0);
  }

  function openDefects(view: DefectView) {
    // Preserve the current form when a project or task opens another defect.
    if (editingDefect && view !== defectView) {
      setDefectDrafts((drafts) => [...drafts, defectView]);
    }
    navigateDefects(view);
    showPage("defects");
  }

  function resumeDefectDraft() {
    const draft = defectDrafts.at(-1);
    if (!draft) return;
    setDefectDrafts(defectDrafts.slice(0, -1));
    openDefects(draft);
  }

  async function projectsChanged(change?: { deletedProjectId?: number }) {
    if (change?.deletedProjectId !== undefined && filtersRef.current.filters.project_id === change.deletedProjectId) {
      const next: Filters = {
        ...filtersRef.current,
        filters: { ...filtersRef.current.filters, project_id: null },
      };
      applyFilters(next, "board");
    }
    await refresh().catch((cause: unknown) => setError(errorMessage(cause)));
  }

  const searchOpen = activePage === "search";
  const projectDetailsOpen = activePage === "project-detail";
  const activeScope = activePage ?? (scope === "dashboard" && dashboardTab !== "overview" ? dashboardTab : scope);
  const defectsOpen = activePage === "defects";
  const promptsOpen = activePage === "prompts";
  const watchOpen = activePage === "watchlist";
  const projectsOpen = activePage === "projects";
  const settingsOpen = activePage === "settings";
  const taskEditorOpen = activePage === "task-editor";
  const taskDetailsOpen = activePage === "task-detail";
  const taskQueueItem = taskReturn.current.page === null ? taskReturn.current.queueItem : undefined;
  const taskBack = { label: t(taskTrail.current.length ? "Back to task" : taskQueueItem ? "Back to review queue" :
    taskReturn.current.page === "watchlist" ? "Back to linked records" :
    taskReturn.current.page === "search" ? "Back to search" :
    taskReturn.current.page === "project-detail" ? "Back to project" :
    taskReturn.current.page === "defects" ? "Back to defect" : host.card ? "Back to card" : scope === "inbox" ? "Back to inbox" : scope === "dashboard" ? dashboardTab === "report" ? "Back to reports" :
      dashboardTab === "agent" ? "Back to agent status" : "Back to dashboard" : "Back to tasks"), onClick: returnToTaskList };
  const editingDefect = defectView?.route.kind === "create" || defectView?.route.kind === "edit";
  const defectFormOpen = defectsOpen && editingDefect;
  const projectFormOpen = projectsOpen && projectMode !== "list";
  const showLayout = (!activePage && !reportOpen) || searchOpen || projectDetailsOpen ||
    (promptsOpen && promptView.kind === "list") || (watchOpen && !watchEditor && !watchLinkId) ||
    (projectsOpen && !projectFormOpen) || (defectsOpen && defectView?.route.kind === "list");
  const switchingDisabled = promptPending || watchPending || backupPending || taskActionPending || (defectsOpen && defectSaving) || (projectsOpen && projectSaving) || (taskEditorOpen && taskSaving);
  const primaryAction: ToolbarPrimaryAction | undefined = activeScope === "inbox" ? {
    id: "new-task", label: "Add to inbox", disabled: switchingDisabled, onClick: openQuickTask,
  } : promptsOpen ? promptView.kind !== "list" ? undefined : {
    id: "new-prompt", label: "New prompt", disabled: switchingDisabled,
    onClick: () => setPromptView({ kind: "create" }),
  } : watchOpen && watchLinkId ? undefined : watchOpen ? {
    id: "new-watch", label: "Add to watchlist", disabled: !!watchEditor || switchingDisabled,
    onClick: () => setWatchEditor("new"),
  } : projectsOpen || projectDetailsOpen ? {
    id: "new-project", label: "New project", disabled: projectFormOpen || switchingDisabled,
    onClick: () => { showPage("projects"); setProjectMode("create"); },
  } : defectsOpen && defectView ? {
    id: "new-defect", label: defectDrafts.length ? "Resume draft" : "New defect", disabled: defectFormOpen || switchingDisabled,
    onClick: defectDrafts.length ? resumeDefectDraft :
      () => navigateDefects({ ...defectView, origin: undefined, route: { kind: "create" } }),
  } : !searchOpen && !defectsOpen && (activeScope !== "archive" && (!taskDetailsOpen || scope !== "archive") || editing) ? {
    id: "new-task", label: editing && !taskEditorOpen ? "Resume draft" : "New task",
    disabled: backupPending || taskEditorOpen || taskActionPending, onClick: () => openTaskEditor(null),
  } : undefined;

  const canSelect = !host.card && (projectDetailsOpen || (!activePage && scope !== "archive" && !reportOpen && !(scope === "dashboard" && dashboardTab === "queue")));
  function loadedTasks() {
    if (projectDetailsOpen) return projectDetail?.data.tasks.items ?? [];
    if (!snapshot.dashboard) return snapshot.columns.flatMap(column => column.page.items);
    const { planned, overdue, review, agent, interrupted } = snapshot.dashboard;
    const sections = dashboardTab === "agent" ? [agent, review, interrupted] : [planned, overdue, review, agent, interrupted];
    return sections.flatMap(section => section.items);
  }

  function recordList(): RecordList | undefined {
    if (projectDetailsOpen && currentProject && !currentProject.listOrigin) {
      return {
        rows: snapshot.projects.filter(project => showArchived || !project.archived)
          .map(({ id, name }) => ({ id, title: name })),
        select: id => {
          leaveProject();
          openProject({ id, listPosition: currentProject.listPosition, tasks: [], defects: [], filters: {} });
        },
      };
    }
    const origin = taskReturn.current;
    if (taskDetailsOpen && !taskTrail.current.length && origin.page === null && !origin.queueItem && scope !== "dashboard") {
      const rows = [...new Map(loadedTasks().map(task => [task.id, task])).values()];
      return { rows, select: id => {
        const column = snapshot.columns.find(c => c.page.items.some(task => task.id === id));
        const period = column && isDuePeriod(column.key) ? column.key : undefined;
        taskReturn.current = { ...origin, focusId: taskCardId(id, period) };
        openTask(id);
      } };
    }
  }

  function openQuickTask() {
    if (host.card || switchingDisabled || document.querySelector(".choice-menu")) return;
    if (quickOpen) {
      host.root.querySelector<HTMLInputElement>("#quick-sentence")?.focus();
      return;
    }
    quickOrigin.current = { position: scrollPosition(), focus: document.activeElement };
    setQuickCreated(undefined);
    setQuickOpen(true);
    window.scrollTo(0, 0);
  }

  useLayoutEffect(() => {
    const origin = quickOrigin.current;
    if (quickOpen || !origin) return;
    quickOrigin.current = null;
    if (origin.focus instanceof HTMLElement) origin.focus.focus({ preventScroll: true });
    window.scrollTo(origin.position);
  }, [quickOpen]);

  function closeQuickTask(created?: Task) {
    setQuickOpen(false);
    if (created) {
      setQuickCreated(created);
      void refresh().catch((cause: unknown) => setError(errorMessage(cause)));
    }
  }

  const onShortcut = useEffectEvent((event: KeyboardEvent) => {
    if (quickOpen || document.querySelector("dialog[open]")) return;
    if (host.card || !host.root.isConnected || event.defaultPrevented || event.isComposing || event.shiftKey || event.altKey ||
      !(event.metaKey || event.ctrlKey)) return;
    const key = event.key.toLowerCase();
    if (key !== "k" && key !== "n" && key !== "f") return;
    event.preventDefault();
    if (event.repeat || switchingDisabled || document.querySelector(".choice-menu")) return;
    if (key === "n") {
      if (activeScope === "inbox") return openQuickTask();
      if (promptsOpen) {
        if (promptView.kind === "list") setPromptView({ kind: "create" });
        return;
      }
      if (watchOpen) {
        if (!watchEditor && !watchLinkId) setWatchEditor("new");
        return;
      }
      if (!taskEditorOpen && !projectFormOpen && !defectFormOpen) {
        openTaskEditor(null, undefined, projectDetailsOpen && currentProject ? projectOrigin(currentProject, "project-new-task") : undefined);
      }
      return;
    }
    if (key === "f") {
      const fields = Array.from(host.root.querySelectorAll<HTMLInputElement>('input[type="search"]:enabled'))
        .filter(input => !input.closest("[hidden], [inert]") && input.getClientRects().length);
      const lane = document.activeElement?.closest(".lane");
      const input = fields.find(field => lane?.contains(field)) ?? fields[0];
      if (input) {
        input.focus();
        input.select();
        return;
      }
    }
    openSearch();
  });

  useEffect(() => {
    window.addEventListener("keydown", onShortcut);
    return () => window.removeEventListener("keydown", onShortcut);
  }, []);

  function openSearch() {
    if (searchOpen) {
      const input = document.querySelector<HTMLInputElement>("#global-query");
      input?.focus();
      input?.select();
      return;
    }
    // Reopening search from a result must not make Back cycle between the two pages.
    if (!(taskDetailsOpen && taskReturn.current.page === "search" ||
      projectDetailsOpen && currentProject?.listOrigin === "search" ||
      defectsOpen && defectView?.route.kind === "detail" && defectView.origin?.page === "search")) {
      searchOrigin.current = {
        page: activePage, position: scrollPosition(), focusId: document.activeElement?.id || "global-search",
        project: projectDetailsOpen ? currentProject : undefined,
        defect: (defectsOpen || taskDetailsOpen && taskReturn.current.page === "defects") && defectView ? defectView : undefined,
        task: taskDetailsOpen && currentTask.current !== null ? taskOrigin(currentTask.current) : undefined,
      };
    }
    showPage("search", { top: 0, left: 0 }, "global-query");
  }

  function leaveSearch() {
    const origin = searchOrigin.current;
    searchOrigin.current = null;
    if (!origin) return showPage(null);
    const { page, position, focusId, project, defect, task } = origin;
    if (project) return openProject(project, { page: "project-detail", project, ...position, focusId });
    if (defect && defect !== defectView) {
      setDefectDrafts((drafts) => drafts.filter((draft) => draft !== defect));
      navigateDefects(defect);
    }
    if (task) return restoreLocation({ ...task, position, focusId });
    showPage(page, position, focusId);
  }

  function openSearchHit(hit: SearchHit) {
    const focusId = searchHitId(hit.kind, hit.id);
    if (hit.kind === "task") return openTask(hit.id, focusId);
    if (hit.kind === "project") return openProject({
      id: hit.id, listOrigin: "search", listPosition: scrollPosition(), tasks: [], defects: [], filters: {},
    });
    openDefects({
      status: "needs_review", query: "", cursors: [], ...defectView, route: { kind: "detail", id: hit.id },
      origin: { page: "search", ...scrollPosition(), focusId },
    });
  }

  function currentTarget(): ViewTarget | null {
    if (defectsOpen && defectView?.route.kind === "list") {
      const { status, severity, query } = defectView;
      return { scope: "defects", filters: { status, severity, query } };
    }
    if (projectDetailsOpen && currentProject && projectDetail) {
      return { scope: "project-detail", projectId: currentProject.id, filters: currentProject.filters };
    }
    if (activePage) return null;
    if (scope !== "dashboard") {
      // The other task views share search filters but do not filter by lane.
      return { scope, filters: { status: scope === "board" ? value.status : null, filters: value.filters } };
    }
    if (dashboardTab === "queue" && snapshot.dashboard?.queue) {
      const { kind, project_id } = snapshot.dashboard.queue;
      return { scope: "queue", filters: { kind, project_id } };
    }
    return null;
  }

  function applyView(target: ViewTarget) {
    switch (target.scope) {
      case "defects":
        openDefects({ ...target.filters, route: { kind: "list" }, cursors: [] });
        return;
      case "project-detail":
        leaveProject();
        openProject({ id: target.projectId, filters: target.filters, listPosition: { left: 0, top: 0 }, tasks: [], defects: [] });
        return;
      case "queue":
        dashboardPages.current.queue = { ...target.filters, page: 1 };
        openDashboard("queue");
        return;
      default:
        applyFilters(target.filters, target.scope);
        openScope(target.scope);
    }
  }

  function openWatch(id: number) {
    if (switchingDisabled) return;
    setWatchEditor(null);
    setWatchLinkId(id);
    showPage("watchlist");
  }

  function navigate(destination: BoardDestination) {
    if (switchingDisabled) return;
    switch (destination) {
      case "prompts":
        if (promptsOpen && promptView.kind === "list") return;
        if (!promptsOpen) setPromptContext(
          taskDetailsOpen && detail ? { task_id: detail.task.id, project_id: detail.task.project?.id } :
          defectsOpen && defectView?.route.kind === "detail" ? { defect_id: defectView.route.id } :
          projectDetailsOpen ? { project_id: currentProject?.id } : {}
        );
        setPromptView({ kind: "list" });
        showPage("prompts");
        return;
      case "watchlist":
        setWatchLinkId(undefined);
        showPage("watchlist");
        return;
      case "projects":
        if (projectsOpen) return;
        else if (projectDetailsOpen) returnToProjects();
        else showPage("projects");
        return;
      case "defects":
        if (defectsOpen && defectView?.route.kind === "list") return;
        else if (defectDrafts.length && !editingDefect) resumeDefectDraft();
        else if (defectView?.origin && defectView.route.kind === "detail") {
          openDefects({ ...defectView, origin: undefined, route: { kind: "list" } });
        } else openDefects(defectView ?? { route: { kind: "list" }, status: "needs_review", query: "", cursors: [] });
        return;
      case "dashboard":
      case "agent":
      case "queue":
      case "report":
        if (activeScope !== destination) openDashboard(destination === "dashboard" ? "overview" : destination);
        return;
      default:
        if (activeScope !== destination) openScope(destination);
    }
  }

  return (
    <Tooltip.Provider delayDuration={350}>
      {quickOpen && <div className="app quick-entry">
        <DraftSlot id="task:quick">
          <QuickTask destination={activeScope === "inbox" ? "inbox" : "planned"} projects={snapshot.projects} availableTags={snapshot.tags} tool={host.tool}
            shortcutError={host.shortcutError} close={closeQuickTask} />
        </DraftSlot>
      </div>}
      <div className="app" hidden={quickOpen} data-layout={host.card ? "cards" : layout}>
        {!host.card && <BoardToolbar pending={snapshot.pending} selection={canSelect ? selection.toolbar : undefined}
          layout={showLayout ? layout : undefined} onLayout={selectLayout}
          activeView={activeScope} navigationDisabled={switchingDisabled} refreshing={refreshing}
          refreshDisabled={refreshing || (watchOpen && !!watchEditor) || defectFormOpen || projectFormOpen || taskEditorOpen || switchingDisabled}
          onNavigate={navigate} onSearch={openSearch} onQuickTask={openQuickTask} onRefresh={() => void reload()}
          onSettings={() => showPage("settings")} primary={primaryAction}
          projects={snapshot.projects} projectId={currentProject?.id} target={currentTarget()} onApply={applyView} />}
        {canSelect && selection.cards && <BatchBar revisions={selection.cards.revisions} replace={selection.replace}
          tasks={loadedTasks()} projects={snapshot.projects.filter(project => !project.archived)} pending={taskActionPending} onClose={selection.close}
          apply={batch => runCardAction(() => host.tool("ui_batch_tasks", { batch }))} />}
        {quickCreated && <div className="actions board-error quick-created" role="status">
          <span>{t(quickCreated.in_inbox ? "Saved to inbox." : "Task created.")} #{quickCreated.id} · {quickCreated.title}</span>
          <button type="button" className="compact-button" onClick={() => setQuickCreated(undefined)}>{t("Close")}</button>
        </div>}
        {showRestored && <div className="backup-tools" role="status">
          <span>{t("Board restored. A copy of your previous data is available in Settings.")}</span>
          <button type="button" onClick={() => setShowRestored(false)}>{t("Close")}</button>
        </div>}
        {error && <p className="error board-error" role="alert">{diagnostic(error)}</p>}
        {liveError && <p className="muted board-error" role="status">{t("Live updates paused. Retrying.")} {diagnostic(liveError)}</p>}
        {promptsOpen && <PromptLibrary tool={host.tool} openLink={host.openLink} projects={snapshot.projects}
          version={promptVersion} context={promptContext} view={promptView} setView={setPromptView}
          pending={promptPending} setPending={setPromptPending} />}
        {watchOpen && (watchLinkId ? <WatchLinksPage key={watchLinkId} id={watchLinkId} tool={host.tool}
          openLink={host.openLink} version={watchVersion} projects={snapshot.projects}
          pending={watchPending} setPending={setWatchPending} back={() => setWatchLinkId(undefined)}
          refresh={() => void loadBoard().catch(cause => setError(errorMessage(cause)))}
          openTask={openTask} openDefect={id => openDefects({
            status: null, query: "", cursors: [], route: { kind: "detail", id },
            origin: { page: "watchlist", ...scrollPosition(), focusId: "watch-links-title" },
          })} /> : <Watchlist openLinks={openWatch} tool={host.tool} openLink={host.openLink} version={watchVersion}
          query={watchQuery} setQuery={setWatchQuery} editor={watchEditor} setEditor={setWatchEditor}
          pending={watchPending} setPending={setWatchPending} />)}
        <div hidden={!searchOpen}>
          <GlobalSearch active={searchOpen} view={search} version={searchVersion} tool={host.tool}
            onChange={setSearch} onBack={leaveSearch} onOpen={openSearchHit} />
        </div>
        <RecordWorkspace.Provider value={host.card ? null : { host, projects: snapshot.projects, disabled: switchingDisabled,
          expanded, setExpanded, list: recordList() }}>
        {defectView && [...defectDrafts, defectView].map((view, index) => {
          const current = index === defectDrafts.length;
          return <div key={index} hidden={!current || !defectsOpen}>
            <Defects view={view} pageId={current ? "defect-page" : `defect-draft-${index}`}
              viewRef={current ? defectsRef : null} active={current && defectsOpen} pending={defectSaving} projects={snapshot.projects}
              defaultProject={view.origin?.page === "project-detail" ? view.origin.project.id : scope === "dashboard" ? null : value.filters.project_id} tool={host.tool} openLink={host.openLink}
              onOpenWatch={host.card ? undefined : openWatch}
              onBackToOrigin={(origin) => origin.page === "task-detail" ? restoreLocation(origin) : origin.page === "project-detail" ? openProject(origin.project, origin)
                : origin.page === "search" || origin.page === "watchlist" ? showPage(origin.page, origin, origin.focusId) : returnToDashboard(origin, origin.focusId)}
              onResolved={advanceQueue}
              onChanged={() => void loadBoard().catch((cause: unknown) => setError(errorMessage(cause)))}
              onChange={navigateDefects} onTask={(id) => openTask(id, "open-defect-task")} onPendingChange={setDefectSaving} />
          </div>;
        })}
        {(projectsOpen || projectMode !== "list") && <div hidden={!projectsOpen}>
          <Projects showArchived={showArchived} setShowArchived={setShowArchived} projects={snapshot.projects} mode={projectMode} onModeChange={setProjectMode}
            onOpen={(id) => openProject({ id, listPosition: scrollPosition(), tasks: [], defects: [], filters: {} })}
            pending={projectSaving} onPendingChange={setProjectSaving} tool={host.tool}
            openLink={host.openLink} onChanged={projectsChanged} report={setError} />
        </div>}
        {projectDetailsOpen && (projectDetail && currentProject ? (
          <ProjectDetailsPage tool={host.tool} overview={snapshot.projects.find(project => project.id === currentProject.id)}
            apply={action => void runCardAction(() => host.tool("ui_plan", { action }))} controls={controls} data={projectDetail.data} loaded={projectDetail.view} view={currentProject} today={today} openLink={host.openLink} report={setError}
            onBack={returnFromProject} onTask={openTask} onChange={changeProjectView}
            onNewTask={(focusId) => openTaskEditor(null, undefined, projectOrigin(currentProject, focusId))}
            onDefect={(route, focusId) => openDefects({
              status: "needs_review", query: "", cursors: [], ...defectView, route,
              origin: projectOrigin(currentProject, focusId),
            })} />
        ) : <AppPage id="project-detail-page" title={t("Project details")}
          back={{ label: t(currentProject?.listOrigin === "card" ? "Back to card" : currentProject?.listOrigin === "search" ? "Back to search" : currentProject?.listOrigin === "dashboard" ? "Back to dashboard" : "Back to projects"), onClick: returnFromProject }}>
          {!error && <p className="muted" role="status">{t("Loading…")}</p>}
        </AppPage>)}
        {settingsOpen && <Settings theme={theme} selectTheme={selectTheme} notifications={notifications}
          projects={snapshot.projects} onImported={() => refresh().catch((cause: unknown) => setError(errorMessage(cause)))}
          tool={host.tool} onPendingChange={setBackupPending} onRestored={onRestored} />}
        {taskDrafts.map((draft, index) => {
          const current = index === taskDrafts.length - 1;
          const project = draft.origin.page === "project-detail" && draft.returnTaskId === null ? draft.origin.project : undefined;
          const id = draft.detail ? "task:edit:" + draft.detail.task.id : draft.parent ? "task:child:" + draft.parent.id :
            project ? "task:project:" + project.id : "task:new";
          return <div key={index} hidden={!current || !taskEditorOpen}>
            <DraftSlot key={id} id={id} base={draft.detail?.task.edit_revision}>
              <TaskEditor availableTags={snapshot.tags} detail={draft.detail} parent={draft.parent} projects={snapshot.projects}
                pageId={current ? "task-editor-page" : `task-draft-${index}`}
                backLabel={t(project ? "Back to project" : host.card && draft.returnTaskId === null ? "Back to card" : draft.detail || draft.parent ? "Back to task" : scope === "dashboard" ? "Back to dashboard" : "Back to tasks")}
                defaultPlannedDate={draft.defaultPlannedDate} defaultDueDate={draft.defaultDueDate} active={current && taskEditorOpen} pending={taskSaving}
                onPendingChange={setTaskSaving} defaultProjectId={project?.id ?? (scope === "dashboard" ? null : value.filters.project_id)} tool={host.tool} openLink={host.openLink}
                close={() => void cancelTaskEditor()} saved={(task) => void saved(task)} />
            </DraftSlot>
          </div>;
        })}
        {!activePage && snapshot.card && <ConversationCard data={snapshot.card} host={host} today={today} controls={controls}
          report={setError} run={runCardAction} busy={more.size > 0} onMore={(column, cursor) => void loadMore(column, cursor)}
          refresh={reload} onTaskChanged={() => runRefresh(refresh)}
          onOpen={(kind, id) => void enterCardPage(() => {
            if (kind === "task") openTask(id, "card-root");
            if (kind === "defect") openDefects({ route: { kind: "detail", id }, status: null, query: "", cursors: [],
              origin: { page: "card", ...scrollPosition(), focusId: "card-root" } });
            if (kind === "project") openProject({ id, listOrigin: "card", listPosition: scrollPosition(), tasks: [], defects: [], filters: {} });
          })}
          onEdit={detail => void enterCardPage(() => openTaskEditor(detail))} />}
        {(!host.card || dashboardCard) && !activePage && scope === "dashboard" && (snapshot.dashboard ?
          <Dashboard data={snapshot.dashboard} report={report} reportView={reportView} onReportView={setReportView} onCardRefresh={dashboardCard ? reload : undefined} tab={dashboardTab} onTab={openDashboard} onQuery={query => changeDashboardPage("queue", query)} onItem={openQueueItem}
            today={today} controls={controls} onPage={changeDashboardPage} onTask={openTask}
            onDefect={(id, focusId) => openDefects({
              status: "needs_review", query: "", cursors: [], ...defectView, route: { kind: "detail", id },
              origin: { page: "dashboard", ...scrollPosition(), focusId },
            })}
            onProject={(id) => openProject({ id, listOrigin: "dashboard", listPosition: scrollPosition(), tasks: [], defects: [], filters: {} })}
            onAllProjects={() => navigate("projects")} />
          : !error && <p id="dashboard" className="muted" role="status">{t("Loading…")}</p>)}
        {!activePage && scope !== "dashboard" && <>
        <BoardFilters value={value} snapshot={snapshot} changed={changeFilters} scope={scope} />
        <main id="lanes" data-scope={scope}
          {...handlers} aria-label={t(scope === "inbox" ? "Inbox" : scope === "archive" ? "Archive" : scope === "today" ? "Today" :
          scope === "week" ? "This week" : scope === "calendar" ? "Calendar" : "Task lanes")}>
          {scope === "calendar" && <MonthCalendar selected={calendarDate} today={today} days={snapshot.days ?? []}
            dropDate={dropDate} disabled={controls.pending || !!selection.cards} onSelect={selectCalendarDate} />}
          {snapshot.scope === "week" && snapshot.columns.length === 0 &&
            <EmptyState>{t("No unfinished tasks due this week.")}</EmptyState>}
          {snapshot.columns.map((column) => (
            <TaskColumn drop={drop} key={column.key} column={column} busy={more.has(column.key)} scope={scope} today={today}
              archiveControls={scope === "archive" ? { tool: host.tool, pending: taskActionPending,
                onPendingChange: setTaskActionPending, onTaskLeftList: taskLeftList, report: setError } : undefined}
              onTask={openTask} controls={controls}
              onMore={(next, cursor) => void loadMore(next, cursor)} />
          ))}
        </main>
        </>}
        {activePage === "queue-decision" && (taskQueueItem?.kind === "task_batch" || taskQueueItem?.kind === "watch") &&
          <AppPage id="queue-decision" title={t(taskQueueItem.kind === "watch" ? "Watch summary" : "Task batch")}
          back={{ ...taskBack, disabled: taskActionPending }}>
          <LinkArea openLink={host.openLink} report={setError}>
            <QueueDecision key={queueItemId(taskQueueItem)} kind={taskQueueItem.kind} id={taskQueueItem.id} tool={host.tool} snapshot={snapshot.dashboard}
              pending={taskActionPending} onOpenTask={id => openTask(id, "queue-decision")}
              run={async write => {
                setTaskActionPending(true);
                setError("");
                try {
                  await write();
                  await advanceQueue(taskQueueItem, taskReturn.current);
                } catch (cause) {
                  setError(errorMessage(cause));
                } finally {
                  setTaskActionPending(false);
                }
              }} />
          </LinkArea>
        </AppPage>}
        {taskDetailsOpen && (detail ? (
          <TaskDetailsPage plan={controls} key={detail.task.id} detail={detail} today={today} tool={host.tool} openLink={host.openLink} report={setError}
            transferEventId={detail.transferEventId} view={detailView} paging={paging} onViewChanged={changeDetailView} onLoadPage={(kind) => void loadDetailPage(kind)}
            reviewDraft={reviewDraft.current} saveReviewDraft={(draft) => { reviewDraft.current = draft; }}
            back={taskBack} queueKind={taskQueueItem?.id === detail.task.id ? taskQueueItem.kind : undefined} onEdit={() => openTaskEditor(detail)}
            onAddSubtask={() => openTaskEditor(null, detail.task)} editorHasDraft={editing !== null}
            onOpenTask={openRelatedTask} onOpenWatch={host.card ? undefined : openWatch}
            onOpenDefect={(id) => openDefects({ route: { kind: "detail", id }, status: null, query: "", cursors: [],
              origin: taskReturn.current.page === "defects" ? defectView?.origin :
                host.card?.kind === "defect" && host.card.id === id ? { page: "card", ...scrollPosition(), focusId: "card-root" } :
                taskOrigin(detail.task.id) })}
            actionPending={taskActionPending} onActionPendingChange={setTaskActionPending} onTaskLeftList={taskLeftList}
            onTaskChanged={resolved => {
              if (taskQueueItem?.id === detail.task.id && taskQueueItem.kind === resolved) {
                return advanceQueue(taskQueueItem, taskReturn.current);
              }
              return refresh();
            }} />
        ) : <AppPage id="task-detail-page" title={t("Task details")} back={taskBack}>
          {!error && <p className="muted" role="status">{t("Loading…")}</p>}
        </AppPage>)}
        </RecordWorkspace.Provider>
      </div>
    </Tooltip.Provider>
  );
}

window.registerSignoffBoard((host) => {
  // Radix Select's scroll lock inserts a stylesheet while its menu is open.
  if (host.styleNonce) setNonce(host.styleNonce);
  const root = createRoot(host.root);
  const ref = createRef<BoardControls>();
  function renderBoard(safety?: string) {
    // A restored database can have different records under the same IDs.
    // Drop all mounted editors, drafts, selections and paging cursors together.
    const previous = safety ? ref.current?.viewState() : undefined;
    const source: BoardHost = safety ? {
      ...host, previousFilters: undefined, selectedTask: null,
      previousView: {
        theme: previous?.theme, layout: previous?.layout, scope: "dashboard",
        lanePages: {}, archivePages: {}, detail: initialDetailView(),
      },
    } : host;
    flushSync(() => root.render(<LocaleProvider previous={host.previousView?.language}>
      <MarkdownTools.Provider value={host.tool}><AgentProvider><DraftProvider key={safety} tool={host.tool} scope={host.draftScope} restored={!!safety}>
        <Board host={source} viewRef={ref} restored={!!safety} onRestored={renderBoard} />
      </DraftProvider></AgentProvider></MarkdownTools.Provider>
    </LocaleProvider>));
    if (safety) window.scrollTo(0, 0);
  }
  renderBoard();
  return {
    refresh: () => ref.current!.refresh(),
    quickTask: () => ref.current?.quickTask(),
    selectedTask: () => ref.current?.selectedTask() ?? null,
    filters: () => ref.current?.filters() ?? emptyFilters(),
    viewState: () => ref.current!.viewState(),
    poll: () => ref.current?.poll(),
    dispose: () => root.unmount(),
  };
});
