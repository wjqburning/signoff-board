import * as Tooltip from "@radix-ui/react-tooltip";
import { setNonce } from "get-nonce";
import { createRef, useEffect, useEffectEvent, useImperativeHandle, useLayoutEffect, useRef, useState, type Ref } from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { localCalendarDate } from "./controls";
import {
  emptyFilters, errorMessage, initialDetailView,
  type BoardHost, type BoardScope, type BoardView, type CalendarMove,
  type DashboardPages, type DashboardTab, type QueueKey, type ReportView,
  type DefectView, type DetailView, type DuePeriod, type Filters, type PageDepths,
  type ProjectReturn, type ProjectSnapshot, type ProjectView, type RecordLayout,
  type ReviewDraft, type ScrollPosition, type SearchHit, type SearchView, type Task, type TaskDetail, type TaskReturn,
  type Status, type ViewPage, type ViewScope,
} from "./contract";
import { appendPage, refreshPage, type TimelineDetail } from "./task-timeline";
import { TaskDetailsPage, type DetailPage } from "./task-detail";
import { AppPage } from "./page";
import { AgentProvider, useHandoff } from "./agents";
import { DraftProvider, DraftSlot } from "./drafts";
import { QuickTask } from "./quick-task";
import { TaskEditor } from "./task-editor";
import { LocaleProvider, useI18n } from "./i18n";
import { useBoardDrag } from "./board-drag";
import { BatchBar, useTaskSelection } from "./batch";
import type { CardControls } from "./cards";
import { BoardToolbar, type BoardDestination, type ToolbarPrimaryAction } from "./board-toolbar";
import { TaskColumn, isDuePeriod, type BoardColumn } from "./task-column";
import { ProjectDetailsPage } from "./project-detail";
import { Projects, type ProjectPageMode } from "./projects";
import { Defects, type DefectsHandle } from "./defects";
import { CustomViews } from "./custom-views";
import type { ViewTarget } from "./saved-views";
import { BoardFilters } from "./filter-panel";
import { GlobalSearch, searchHitId } from "./global-search";
import { ConversationCard, readCard } from "./conversation-card";
import { appendColumnPage, readBoardSnapshot, type DisplaySnapshot } from "./board-snapshot";
import { Dashboard, initialQueue, queueItemId } from "./dashboard";
import { useWorkReport } from "./work-report";
import { MonthCalendar } from "./month-calendar";
import { Settings, useNotifications } from "./settings";
import { useTheme } from "./theme";
import "./styles.css";

declare global {
  interface Window {
    registerSignoffBoard: (mount: (host: BoardHost) => BoardView) => void;
  }
}

type BoardControls = Omit<BoardView, "dispose">;
type ActivePage = ViewPage | "task-editor";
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

function scrollPosition(): ScrollPosition {
  return { left: window.scrollX, top: window.scrollY };
}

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
  const [backupPending, setBackupPending] = useState(false);
  const [showRestored, setShowRestored] = useState(restored);
  const { t, diagnostic, preference } = useI18n();
  const handoff = useHandoff(host.tool);
  const { theme, selectTheme } = useTheme(host.previousView?.theme, host.setWindowTheme);
  const [showArchived, setShowArchived] = useState(false);
  const [layout, setLayout] = useState(() => host.previousView?.layout ?? savedLayout());

  function selectLayout(next: RecordLayout) {
    setLayout(next);
    try { localStorage.setItem(layoutKey, next); } catch { /* Embedded boards may only allow session state. */ }
  }

  const notifications = useNotifications(host.notifications);
  const [snapshot, setSnapshot] = useState<DisplaySnapshot>({ columns: [], projects: [], agents: [], tags: [] });
  const [today, setToday] = useState(localCalendarDate);
  const [calendarDate, setCalendarDate] = useState(() => host.previousView?.calendar?.date ?? today);
  const [boardFilters, setBoardFilters] = useState(() => host.previousFilters ?? emptyFilters());
  const [inboxFilters, setInboxFilters] = useState(() => host.previousView?.inboxFilters ?? emptyFilters());
  const [scope, setScope] = useState<ViewScope>(() => host.previousView?.scope ?? "dashboard");
  const [detail, setDetail] = useState<TimelineDetail | null>(null);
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
  const [activePage, setActivePage] = useState<ActivePage | null>(() =>
    host.previousView?.managementPage ?? (host.selectedTask != null ? "task-detail" : null));
  const activePageRef = useRef(activePage);
  const [search, setSearch] = useState<SearchView>(() => host.previousView?.search ?? { query: "", page: 1 });
  const [searchVersion, setSearchVersion] = useState(0);
  const searchOrigin = useRef<{
    page: ActivePage | null; position: ScrollPosition; focusId: string;
    project?: ProjectView; defect?: DefectView;
    task?: { id: number; origin: TaskReturn; view: DetailView; draft?: ReviewDraft };
  } | null>(null);

  const selection = useTaskSelection();
  const taskReturn = useRef<TaskReturn>(host.previousView?.taskReturn ?? { page: null, left: 0, top: 0 });
  const pendingRestore = useRef<{ page: ActivePage | null; position: ScrollPosition; focusId?: string } | undefined>(undefined);
  const defectsRef = useRef<DefectsHandle>(null);
  const [defectSaving, setDefectSaving] = useState(false);
  const projectView = useRef<ProjectView | undefined>(host.previousView?.projectView);
  const [currentProject, setCurrentProject] = useState(projectView.current);
  const [projectDetail, setProjectDetail] = useState<{ view: ProjectView; data: ProjectSnapshot } | null>(null);
  const projectTimer = useRef<number | undefined>(undefined);
  const projectEpoch = useRef(0);
  const projectBusy = useRef(false);
  const [projectMode, setProjectMode] = useState<ProjectPageMode>("list");
  const [projectSaving, setProjectSaving] = useState(false);
  const [error, setError] = useState("");
  const [liveError, setLiveError] = useState("");
  const [refreshing, setRefreshing] = useState(false);
  const [more, setMore] = useState<ReadonlySet<string>>(() => new Set());
  const [detailView, setDetailView] = useState(() => host.previousView?.detail ?? initialDetailView());
  const [paging, setPaging] = useState<DetailPage | null>(null);
  const filtersRef = useRef(boardFilters);
  const inboxFiltersRef = useRef(inboxFilters);
  const value = scope === "inbox" ? inboxFilters : boardFilters;
  function currentFilters() {
    return scopeRef.current === "inbox" ? inboxFiltersRef.current : filtersRef.current;
  }
  const displayedFilters = useRef(value);
  const displayedDate = useRef(today);
  const scopeRef = useRef(scope);
  const pages = useRef<Record<BoardScope, PageDepths<Status>>>({
    inbox: host.previousView?.inboxPages ?? {},
    board: host.previousView?.lanePages ?? {}, archive: host.previousView?.archivePages ?? {},
  });
  const cardTarget = host.card;
  const dashboardCard = cardTarget?.kind === "queue" || cardTarget?.kind === "agent_status";
  const [dashboardTab, setDashboardTab] = useState<DashboardTab>(host.card?.kind === "queue" ? "queue" :
    host.card?.kind === "agent_status" ? "agent" : host.previousView?.dashboardTab ?? "overview");
  const [reportView, setReportView] = useState<ReportView>(host.previousView?.reportView ?? { period: "day", project_id: null, page: 1 });
  const reportOpen = scope === "dashboard" && dashboardTab === "report";
  const report = useWorkReport(host.tool, reportOpen ? snapshot.dashboard : undefined, today, reportView);
  const dashboardPages = useRef<DashboardPages>(host.previousView?.dashboardPages ?? (host.card?.kind === "queue" ? { queue: initialQueue } : {}));
  const todayPages = useRef<PageDepths<DuePeriod>>(host.previousView?.todayPages ?? {});
  const weekPages = useRef<PageDepths<string>>(host.previousView?.weekPages ?? {});
  const calendar = useRef({ date: calendarDate, pages: host.previousView?.calendar?.pages ?? 1 });
  const detailViewRef = useRef(detailView);
  const reviewDraft = useRef<ReviewDraft | undefined>(host.previousView?.reviewDraft);
  const queued = useRef<number | undefined>(undefined);
  const listEpoch = useRef(0);
  const detailEpoch = useRef(0);
  const listBusy = useRef(false);
  const detailBusy = useRef(false);
  const detailPaging = useRef<DetailPage | null>(null);
  const moreBusy = useRef(new Set<string>());
  const polling = useRef(false);
  const lastRevision = useRef<number | undefined>(undefined);
  const currentTask = useRef(host.selectedTask ?? null);

  useLayoutEffect(() => {
    const restore = pendingRestore.current;
    if (!restore || restore.page !== activePage || (activePage === "task-detail" && !detail) ||
      (activePage === "project-detail" && !projectDetail) ||
      (!activePage && scope === "dashboard" && !snapshot.dashboard && !snapshot.card)) return;
    pendingRestore.current = undefined;
    window.scrollTo(restore.position);
    if (restore.focusId) {
      const target = document.getElementById(restore.focusId);
      target?.focus({ preventScroll: true });
      if (restore.focusId === "global-query" && target instanceof HTMLInputElement) target.select();
    }
  }, [activePage, detail, projectDetail, scope, snapshot.dashboard, snapshot.card]);

  useEffect(() => () => {
    window.clearTimeout(queued.current);
    window.clearTimeout(projectTimer.current);
    listEpoch.current++;
    projectEpoch.current++;
    detailEpoch.current++;
  }, []);

  function changeDetailView(change: Partial<DetailView>) {
    const next = { ...detailViewRef.current, ...change };
    detailViewRef.current = next;
    setDetailView(next);
  }

  function commitResults(update: () => void) {
    if (host.root.isConnected) update();
    else flushSync(update);
  }

  async function loadBoard(after?: QueueKey) {
    if (host.card && !dashboardCard && activePageRef.current) {
      if (activePageRef.current === "project-detail") {
        const options = await host.tool("ui_editor_options", {});
        setSnapshot(previous => ({ ...previous, ...options }));
      }
      return;
    }
    const epoch = ++listEpoch.current;
    const requestedFilters = currentFilters();
    const currentScope = scopeRef.current;
    const date = localCalendarDate();
    if (date !== displayedDate.current) {
      todayPages.current = {};
      dashboardPages.current = { queue: dashboardPages.current.queue };
    }
    listBusy.current = true;
    moreBusy.current.clear();
    setMore(new Set());
    try {
      let result: DisplaySnapshot;
      if (cardTarget && !dashboardCard) {
        const card = await readCard(host.tool, cardTarget);
        result = { card, columns: [], agents: [], tags: snapshot.tags, projects: snapshot.projects };
      } else {
        result = await readBoardSnapshot(host.tool, {
          ...requestedFilters, scope: currentScope, date, after,
          dashboard: dashboardPages.current, today: todayPages.current, week: weekPages.current,
          calendar: calendar.current, lanes: pages.current,
        });
      }
      if (epoch === listEpoch.current) {
        if (currentScope === "week") {
          const visibleDates = new Set(result.columns.map(({ key }) => key));
          weekPages.current = Object.fromEntries(Object.entries(weekPages.current).filter(([key]) => visibleDates.has(key)));
        }
        if (result.dashboard) {
          const { planned, overdue, review, agent, interrupted, defects, queue } = result.dashboard;
          dashboardPages.current = {
            planned: planned.page, overdue: overdue.page, review: review.page, agent: agent.page,
            interrupted: interrupted.page, defects: defects.page,
            queue: queue && dashboardPages.current.queue ? { kind: queue.kind, project_id: queue.project_id, page: queue.page } : undefined,
          };
        }
        displayedFilters.current = requestedFilters;
        displayedDate.current = date;
        commitResults(() => { setToday(date); setSnapshot({ ...result, scope: currentScope }); });
        return result.dashboard?.queue;
      }
    } catch (cause) {
      if (epoch === listEpoch.current) throw cause;
    } finally {
      if (epoch === listEpoch.current) listBusy.current = false;
    }
  }

  async function loadTask(id: number) {
    const epoch = ++detailEpoch.current;
    if (id !== currentTask.current) {
      setDetail(null);
      changeDetailView(initialDetailView());
      reviewDraft.current = undefined;
    }
    currentTask.current = id;
    detailBusy.current = true;
    detailPaging.current = null;
    setPaging(null);
    const { activityPages, verificationPages } = detailViewRef.current;
    try {
      const [next, edits] = await Promise.all([
        host.tool("ui_get_task", { task_id: id, activity_pages: activityPages, verification_pages: verificationPages }),
        host.tool("ui_edit_history", { target: { task: id } })
          .catch((cause: unknown) => ({ error: errorMessage(cause) })),
      ]);
      if (epoch === detailEpoch.current) {
        if (next.task.status !== "in_review" || next.latest_verification?.id !== reviewDraft.current?.verificationId) {
          reviewDraft.current = undefined;
        }
        commitResults(() => setDetail(previous => {
          const current = previous?.task.id === id ? previous : undefined;
          return {
            ...next,
            edits: "error" in edits ? edits :
              refreshPage(current && "items" in current.edits ? current.edits : undefined, edits),
            comments: refreshPage(current?.comments, next.comments),
          };
        }));
      }
    } catch (cause) {
      if (epoch === detailEpoch.current) throw cause;
    } finally {
      if (epoch === detailEpoch.current) detailBusy.current = false;
    }
  }

  function changeProjectView(view: ProjectView, delay = 0) {
    selection.close();
    setError("");
    projectView.current = view;
    setCurrentProject(view);
    projectEpoch.current++;
    projectBusy.current = true;
    window.clearTimeout(projectTimer.current);
    projectTimer.current = window.setTimeout(() => {
      void loadProject(view).catch((cause: unknown) => setError(errorMessage(cause)));
    }, delay);
  }

  async function loadProject(view: ProjectView) {
    window.clearTimeout(projectTimer.current);
    const epoch = ++projectEpoch.current;
    projectBusy.current = true;
    try {
      const data = await host.tool("ui_project_snapshot", {
        project_id: view.id, filters: view.filters, before_task: view.tasks.at(-1), before_defect: view.defects.at(-1),
      });
      if (epoch !== projectEpoch.current) return;
      commitResults(() => setProjectDetail({ view, data }));
    } catch (cause) {
      if (epoch !== projectEpoch.current) return;
      // Restore the filters and cursors that match the visible cards after a failed request.
      if (projectDetail && projectDetail.view.id === view.id) {
        projectView.current = projectDetail.view;
        setCurrentProject(projectDetail.view);
      }
      throw cause;
    } finally {
      if (epoch === projectEpoch.current) projectBusy.current = false;
    }
  }

  async function refresh() {
    window.clearTimeout(queued.current);
    queued.current = undefined;
    const id = currentTask.current;
    const page = activePageRef.current;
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

  async function refreshCard() {
    setError("");
    setRefreshing(true);
    try {
      await refresh();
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
    return !quickOpen && host.root.isConnected && !document.hidden && !dragging.current && queued.current === undefined &&
      !backupPending && !taskActionPending &&
      !listBusy.current && !projectBusy.current && !detailBusy.current && !moreBusy.current.size &&
      !detailPaging.current && activePageRef.current !== "task-editor" &&
      (activePageRef.current !== "defects" || defectsRef.current?.canRefresh() !== false) &&
      (activePageRef.current !== "projects" || (!projectSaving && projectMode === "list")) &&
      !document.querySelector(".choice-menu");
  }

  useImperativeHandle(viewRef, () => ({
    refresh,
    quickTask: openQuickTask,
    selectedTask: () => activePageRef.current === "task-detail" ? currentTask.current :
      activePageRef.current === "task-editor" ? editing?.returnTaskId ?? null : null,
    filters: () => filtersRef.current,
    viewState: () => ({ language: preference, theme, layout, scope: scopeRef.current, lanePages: pages.current.board, archivePages: pages.current.archive,
      inboxPages: pages.current.inbox, inboxFilters: inboxFiltersRef.current,
      search, dashboardTab, reportView, dashboardPages: dashboardPages.current, todayPages: todayPages.current, weekPages: weekPages.current, calendar: calendar.current,
      managementPage: activePageRef.current === "task-editor" ? null : activePageRef.current,
      defects: defectViewRef.current ?? undefined, projectView: projectView.current,
      detail: detailViewRef.current, taskReturn: taskReturn.current, reviewDraft: reviewDraft.current }),
    async poll() {
      if (polling.current || !canPoll()) return;
      polling.current = true;
      try {
        const { revision } = await host.tool("ui_board_revision", {});
        if ((revision !== lastRevision.current || displayedDate.current !== localCalendarDate()) && canPoll()) {
          const boardRequest = listEpoch.current + 1;
          const taskRequest = detailEpoch.current + (currentTask.current !== null && activePageRef.current === "task-detail" ? 1 : 0);
          await refresh();
          if (boardRequest === listEpoch.current && taskRequest === detailEpoch.current) {
            lastRevision.current = revision;
          }
        }
        setLiveError("");
      } catch (cause) {
        setLiveError(errorMessage(cause));
      } finally {
        polling.current = false;
      }
    },
  }));

  function applyFilters(next: Filters, target = scopeRef.current) {
    if (target === "inbox") {
      pages.current.inbox = {};
      inboxFiltersRef.current = next;
      setInboxFilters(next);
      return;
    }
    const prior = filtersRef.current;
    if (next.filters.query !== prior.filters.query ||
      next.filters.tag !== prior.filters.tag || next.filters.project_id !== prior.filters.project_id || next.filters.agent !== prior.filters.agent) {
      pages.current.board = {};
      pages.current.archive = {};
      todayPages.current = {};
      weekPages.current = {};
      calendar.current.pages = 1;
    } else if (next.status !== prior.status) {
      pages.current.board = {};
    }
    filtersRef.current = next;
    setBoardFilters(next);
  }

  function changeFilters(next: Filters, delay = 0) {
    selection.close();
    applyFilters(next);
    setError("");
    // Invalidate the old result immediately, including while a search is being typed.
    listEpoch.current++;
    window.clearTimeout(queued.current);
    queued.current = window.setTimeout(() => {
      queued.current = undefined;
      void loadBoard().catch((cause: unknown) => setError(errorMessage(cause)));
    }, delay);
  }

  async function loadMore(column: BoardColumn, cursor: number) {
    const { key, kind } = column;
    const epoch = listEpoch.current;
    if (queued.current !== undefined || listBusy.current || displayedFilters.current !== currentFilters() ||
      moreBusy.current.has(key)) return;
    if (scopeRef.current === "calendar") {
      // The selected day combines plans and deadlines. The week cursor is due-only.
      calendar.current.pages++;
      await loadBoard().catch((cause: unknown) => {
        calendar.current.pages--;
        setError(errorMessage(cause));
      });
      return;
    }
    moreBusy.current.add(key);
    setMore(new Set(moreBusy.current));
    const currentScope = scopeRef.current;
    const request = { before_id: cursor, filters: displayedFilters.current.filters };
    try {
      const page = kind === "date"
        ? await host.tool("ui_list_due_tasks", { ...request, date: key, period: "due_today" })
        : isDuePeriod(key)
        ? await host.tool("ui_list_due_tasks", { ...request, date: host.card?.kind === "plan" ? host.card.date : displayedDate.current, period: key })
        : currentScope === "inbox" ? await host.tool("list_inbox", request)
        : currentScope === "archive" ? await host.tool("ui_list_archived", request)
        : await host.tool("list_tasks", { ...request, status: key, include_blocked: host.card?.kind !== "ready" });
      if (epoch !== listEpoch.current) return;
      if (kind === "date") {
        weekPages.current[key] = (weekPages.current[key] ?? 1) + 1;
      } else if (isDuePeriod(key)) {
        todayPages.current[key] = (todayPages.current[key] ?? 1) + 1;
      } else if (currentScope === "board" || currentScope === "archive" || currentScope === "inbox") {
        const counts = pages.current[currentScope];
        counts[key] = (counts[key] ?? 1) + 1;
      }
      setSnapshot(prior => appendColumnPage(prior, column, cursor, page));
    } catch (cause) {
      if (epoch === listEpoch.current) setError(errorMessage(cause));
    } finally {
      if (epoch === listEpoch.current) {
        moreBusy.current.delete(key);
        setMore(new Set(moreBusy.current));
      }
    }
  }

  async function loadDetailPage(kind: DetailPage) {
    if (!detail || detailBusy.current || detailPaging.current) return;
    const id = detail.task.id;
    const history = detail.earlier_verifications;
    const stream = kind === "history" ? history : detail[kind];
    if (stream && "error" in stream) return;
    const before = stream ? stream.next_before_id : detail.latest_verification?.id;
    if (before == null) return;
    const epoch = detailEpoch.current;
    detailPaging.current = kind;
    setPaging(kind);
    try {
      if (kind === "comments") {
        const page = await host.tool("ui_list_task_comments", { task_id: id, before_id: before });
        if (epoch !== detailEpoch.current) return;
        setDetail({ ...detail, comments: appendPage(detail.comments, page) });
      } else if (kind === "edits") {
        if ("error" in detail.edits) return;
        const page = await host.tool("ui_edit_history", { target: { task: id }, before_id: before });
        if (epoch !== detailEpoch.current) return;
        setDetail({ ...detail, edits: appendPage(detail.edits, page) });
      } else if (kind === "events") {
        const { events } = await host.tool("ui_get_task", { task_id: id, before_event_id: before });
        if (epoch !== detailEpoch.current) return;
        changeDetailView({ activityPages: detailViewRef.current.activityPages + 1 });
        setDetail({ ...detail, events: appendPage(detail.events, events) });
      } else {
        const page = await host.tool("ui_verification_history", { task_id: id, before_event_id: before });
        if (epoch !== detailEpoch.current) return;
        changeDetailView({ verificationPages: detailViewRef.current.verificationPages + 1 });
        setDetail({ ...detail, earlier_verifications: { ...page, items: [...(history?.items ?? []), ...page.items] } });
      }
    } catch (cause) {
      if (epoch === detailEpoch.current) setError(errorMessage(cause));
    } finally {
      if (epoch === detailEpoch.current) {
        detailPaging.current = null;
        setPaging(null);
      }
    }
  }

  async function reload() {
    setError("");
    setRefreshing(true);
    try {
      await host.reload();
    } finally {
      setRefreshing(false);
    }
  }

  function closeTask() {
    detailEpoch.current++;
    currentTask.current = null;
    detailBusy.current = false;
    detailPaging.current = null;
    setPaging(null);
    changeDetailView(initialDetailView());
    reviewDraft.current = undefined;
    setDetail(null);
    setError("");
  }

  function toggleScope(next: ViewScope) {
    openScope(!activePageRef.current && scopeRef.current === next ? "board" : next);
  }

  function openScope(target: ViewScope) {
    showPage(null);
    scopeRef.current = target;
    setScope(target);
    closeTask();
    setSnapshot((prior) => ({ pending: prior.pending, columns: [], projects: [], agents: [], tags: [] }));
    void refresh().catch((cause: unknown) => setError(errorMessage(cause)));
  }

  function changeDashboardTab(tab: DashboardTab) {
    if (tab === dashboardTab) return;
    setDashboardTab(tab);
    if (tab === "queue") changeDashboardPage("queue", initialQueue);
    else {
      selection.close();
      dashboardPages.current.queue = undefined;
    }
  }

  function changeDashboardPage<K extends keyof DashboardPages>(section: K, page: DashboardPages[K]) {
    selection.close();
    dashboardPages.current = { ...dashboardPages.current, [section]: page };
    setError("");
    void loadBoard().catch((cause: unknown) => setError(errorMessage(cause)));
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

  function showPage(page: ActivePage | null, position?: ScrollPosition, focusId?: string) {
    selection.close();
    if (activePageRef.current === "project-detail" && page !== "project-detail") {
      window.clearTimeout(projectTimer.current);
      projectEpoch.current++;
      projectBusy.current = false;
      setProjectDetail(null);
    }
    pendingRestore.current = position ? { page, position, focusId } : undefined;
    activePageRef.current = page;
    setActivePage(page);
    setError("");
    if (!position) window.scrollTo(0, 0);
  }

  function openProject(view: ProjectView, origin?: ProjectReturn) {
    projectView.current = view;
    setCurrentProject(view);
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

  function openTask(id: number, focusId?: string) {
    if (activePageRef.current !== "task-detail") {
      taskReturn.current = activePageRef.current === "project-detail" && projectView.current
        ? projectOrigin(projectView.current, focusId)
        : { page: activePageRef.current === "search" ? "search" : activePageRef.current === "defects" ? "defects" : null, ...scrollPosition(), focusId };
    }
    showPage("task-detail");
    void loadTask(id).catch((cause: unknown) => setError(errorMessage(cause)));
  }

  function openQueueItem(item: QueueKey, position = scrollPosition()) {
    closeTask();
    const origin = { left: position.left, top: position.top, focusId: queueItemId(item), queueItem: item };
    if (item.kind === "needs_review" || item.kind === "awaiting_verification") {
      openDefects({ route: { kind: "detail", id: item.id }, status: null, query: "", cursors: [],
        origin: { ...origin, page: "dashboard" } });
    } else {
      taskReturn.current = { ...origin, page: null };
      showPage("task-detail");
      void loadTask(item.id).catch((cause: unknown) => setError(errorMessage(cause)));
    }
  }

  async function advanceQueue(item: QueueKey, position: ScrollPosition) {
    const page = activePageRef.current;
    const previousPage = dashboardPages.current.queue?.page;
    const stillOpen = () => activePageRef.current === page && scopeRef.current === "dashboard" &&
      (page === "task-detail" ? currentTask.current === item.id && taskReturn.current.page === null && taskReturn.current.queueItem === item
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
    const origin = taskReturn.current;
    closeTask();
    if (origin.page === "project-detail") openProject(origin.project, origin);
    else if (host.card && !origin.page) returnToDashboard(origin, origin.focusId ?? "card-root");
    else showPage(origin.page, origin, origin.focusId);
  }

  function openTaskEditor(detail: TaskDetail | null, parent?: Task, fromProject?: ProjectReturn) {
    if (!editing || fromProject) {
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
      filtersRef.current = next;
      pages.current.board = {};
      pages.current.archive = {};
      todayPages.current = {};
      weekPages.current = {};
      calendar.current.pages = 1;
      setBoardFilters(next);
    }
    await refresh().catch((cause: unknown) => setError(errorMessage(cause)));
  }

  const searchOpen = activePage === "search";
  const projectDetailsOpen = activePage === "project-detail";
  const activeScope = activePage ?? scope;
  const defectsOpen = activePage === "defects";
  const projectsOpen = activePage === "projects";
  const settingsOpen = activePage === "settings";
  const taskEditorOpen = activePage === "task-editor";
  const taskDetailsOpen = activePage === "task-detail";
  const taskQueueItem = taskReturn.current.page === null ? taskReturn.current.queueItem : undefined;
  const taskBack = { label: t(taskQueueItem ? "Back to review queue" :
    taskReturn.current.page === "search" ? "Back to search" :
    taskReturn.current.page === "project-detail" ? "Back to project" :
    taskReturn.current.page === "defects" ? "Back to defect" : host.card ? "Back to card" : scope === "inbox" ? "Back to inbox" : scope === "dashboard" ? "Back to dashboard" : "Back to tasks"), onClick: returnToTaskList };
  const editingDefect = defectView?.route.kind === "create" || defectView?.route.kind === "edit";
  const defectFormOpen = defectsOpen && editingDefect;
  const projectFormOpen = projectsOpen && projectMode !== "list";
  const showLayout = (!activePage && !reportOpen) || searchOpen || projectDetailsOpen ||
    (projectsOpen && !projectFormOpen) || (defectsOpen && defectView?.route.kind === "list");
  const switchingDisabled = backupPending || taskActionPending || (defectsOpen && defectSaving) || (projectsOpen && projectSaving) || (taskEditorOpen && taskSaving);
  const primaryAction: ToolbarPrimaryAction | undefined = activeScope === "inbox" ? {
    id: "new-task", label: "Add to inbox", disabled: switchingDisabled, onClick: openQuickTask,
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
    const sections = dashboardTab === "agent" ? [agent, review, interrupted] : [planned, overdue, review, agent];
    return sections.flatMap(section => section.items);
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
    if (quickOpen) return;
    if (host.card || !host.root.isConnected || event.defaultPrevented || event.isComposing || event.shiftKey || event.altKey ||
      !(event.metaKey || event.ctrlKey)) return;
    const key = event.key.toLowerCase();
    if (key !== "k" && key !== "n" && key !== "f") return;
    event.preventDefault();
    if (event.repeat || switchingDisabled || document.querySelector(".choice-menu")) return;
    if (key === "n") {
      if (activeScope === "inbox") return openQuickTask();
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
        task: taskDetailsOpen && currentTask.current !== null ? {
          id: currentTask.current, origin: taskReturn.current, view: detailViewRef.current, draft: reviewDraft.current,
        } : undefined,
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
    if (task) {
      taskReturn.current = task.origin;
      currentTask.current = task.id;
      setDetail(null);
      changeDetailView(task.view);
      reviewDraft.current = task.draft;
      void loadTask(task.id).catch((cause: unknown) => setError(errorMessage(cause)));
    }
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
        setProjectDetail(null);
        openProject({ id: target.projectId, filters: target.filters, listPosition: { left: 0, top: 0 }, tasks: [], defects: [] });
        return;
      case "queue":
        dashboardPages.current.queue = { ...target.filters, page: 1 };
        setDashboardTab("queue");
        openScope("dashboard");
        return;
      default:
        applyFilters(target.filters, target.scope);
        openScope(target.scope);
    }
  }

  function navigateFromToolbar(destination: BoardDestination) {
    switch (destination) {
      case "projects":
        if (projectsOpen) toggleScope("board");
        else if (projectDetailsOpen) returnToProjects();
        else showPage("projects");
        return;
      case "defects":
        if (defectsOpen) toggleScope("board");
        else if (defectDrafts.length && !editingDefect) resumeDefectDraft();
        else if (defectView?.origin && defectView.route.kind === "detail") {
          openDefects({ ...defectView, origin: undefined, route: { kind: "list" } });
        } else openDefects(defectView ?? { route: { kind: "list" }, status: "needs_review", query: "", cursors: [] });
        return;
      case "dashboard":
      case "board":
        if (activeScope === destination) return;
        break;
    }
    toggleScope(destination);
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
          refreshDisabled={refreshing || defectFormOpen || projectFormOpen || taskEditorOpen || switchingDisabled}
          onNavigate={navigateFromToolbar} onSearch={openSearch} onQuickTask={openQuickTask} onRefresh={() => void reload()}
          onSettings={() => settingsOpen ? toggleScope("board") : showPage("settings")} primary={primaryAction}>
          <CustomViews target={currentTarget()} disabled={switchingDisabled} onApply={applyView} />
        </BoardToolbar>}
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
        <div hidden={!searchOpen}>
          <GlobalSearch active={searchOpen} view={search} version={searchVersion} tool={host.tool}
            onChange={setSearch} onBack={leaveSearch} onOpen={openSearchHit} />
        </div>
        {defectView && [...defectDrafts, defectView].map((view, index) => {
          const current = index === defectDrafts.length;
          return <div key={index} hidden={!current || !defectsOpen}>
            <Defects view={view} pageId={current ? "defect-page" : `defect-draft-${index}`}
              viewRef={current ? defectsRef : null} active={current && defectsOpen} pending={defectSaving} projects={snapshot.projects}
              defaultProject={view.origin?.page === "project-detail" ? view.origin.project.id : scope === "dashboard" ? null : value.filters.project_id} tool={host.tool} openLink={host.openLink}
              onBackToOrigin={(origin) => origin.page === "project-detail" ? openProject(origin.project, origin)
                : origin.page === "search" ? showPage("search", origin, origin.focusId) : returnToDashboard(origin, origin.focusId)}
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
          refresh={refreshCard}
          onOpen={(kind, id) => void enterCardPage(() => {
            if (kind === "task") openTask(id, "card-root");
            if (kind === "defect") openDefects({ route: { kind: "detail", id }, status: null, query: "", cursors: [],
              origin: { page: "card", ...scrollPosition(), focusId: "card-root" } });
            if (kind === "project") openProject({ id, listOrigin: "card", listPosition: scrollPosition(), tasks: [], defects: [], filters: {} });
          })}
          onEdit={detail => void enterCardPage(() => openTaskEditor(detail))} />}
        {(!host.card || dashboardCard) && !activePage && scope === "dashboard" && (snapshot.dashboard ?
          <Dashboard data={snapshot.dashboard} report={report} reportView={reportView} onReportView={setReportView} onCardRefresh={dashboardCard ? refreshCard : undefined} tab={dashboardTab} onTab={changeDashboardTab} onQuery={query => changeDashboardPage("queue", query)} onItem={openQueueItem}
            today={today} controls={controls} onPage={changeDashboardPage} onTask={openTask}
            onDefect={(id, focusId) => openDefects({
              status: "needs_review", query: "", cursors: [], ...defectView, route: { kind: "detail", id },
              origin: { page: "dashboard", ...scrollPosition(), focusId },
            })}
            onProject={(id) => openProject({ id, listOrigin: "dashboard", listPosition: scrollPosition(), tasks: [], defects: [], filters: {} })}
            onAllProjects={() => navigateFromToolbar("projects")} />
          : !error && <p id="dashboard" className="muted" role="status">{t("Loading…")}</p>)}
        {!activePage && scope !== "dashboard" && <>
        <BoardFilters value={value} snapshot={snapshot} changed={changeFilters} scope={scope} />
        <main id="lanes" data-scope={scope}
          {...handlers} aria-label={t(scope === "inbox" ? "Inbox" : scope === "archive" ? "Archive" : scope === "today" ? "Today" :
          scope === "week" ? "This week" : scope === "calendar" ? "Calendar" : "Task lanes")}>
          {scope === "calendar" && <MonthCalendar selected={calendarDate} today={today} days={snapshot.days ?? []}
            dropDate={dropDate} disabled={controls.pending || !!selection.cards} onSelect={selectCalendarDate} />}
          {snapshot.scope === "week" && snapshot.columns.length === 0 &&
            <p className="lane-empty" role="status">{t("No unfinished tasks due this week.")}</p>}
          {snapshot.columns.map((column) => (
            <TaskColumn drop={drop} key={column.key} column={column} busy={more.has(column.key)} scope={scope} today={today}
              archiveControls={scope === "archive" ? { tool: host.tool, pending: taskActionPending,
                onPendingChange: setTaskActionPending, onTaskLeftList: taskLeftList, report: setError } : undefined}
              onTask={openTask} controls={controls}
              onMore={(next, cursor) => void loadMore(next, cursor)} />
          ))}
        </main>
        </>}
        {taskDetailsOpen && (detail ? (
          <TaskDetailsPage plan={controls} key={detail.task.id} detail={detail} today={today} tool={host.tool} openLink={host.openLink} report={setError}
            view={detailView} paging={paging} onViewChanged={changeDetailView} onLoadPage={(kind) => void loadDetailPage(kind)}
            reviewDraft={reviewDraft.current} saveReviewDraft={(draft) => { reviewDraft.current = draft; }}
            back={taskBack} queueKind={taskQueueItem?.id === detail.task.id ? taskQueueItem.kind : undefined} onEdit={() => openTaskEditor(detail)}
            onAddSubtask={() => openTaskEditor(null, detail.task)} editorHasDraft={editing !== null}
            onOpenTask={openTask}
            onOpenDefect={(id) => openDefects({ route: { kind: "detail", id }, status: null, query: "", cursors: [],
              origin: taskReturn.current.page === "project-detail" ? taskReturn.current :
                taskReturn.current.page === "search" ? { ...taskReturn.current, page: "search",
                  focusId: taskReturn.current.focusId ?? "global-query" } :
                taskReturn.current.page === "defects" ? defectView?.origin :
                host.card ? { page: "card", left: 0, top: 0, focusId: "card-root" } : undefined })}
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
      <AgentProvider><DraftProvider key={safety} tool={host.tool} scope={host.draftScope} restored={!!safety}>
        <Board host={source} viewRef={ref} restored={!!safety} onRestored={renderBoard} />
      </DraftProvider></AgentProvider>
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
