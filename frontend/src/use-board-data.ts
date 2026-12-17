import { useEffect, useRef, useState, type RefObject } from "react";
import { localCalendarDate } from "./controls";
import {
  emptyFilters, errorMessage, type BoardHost, type BoardScope, type DashboardPages, type DashboardTab, type QueueKey,
  type DuePeriod, type Filters, type PageDepths, type Status, type ViewScope,
} from "./contract";
import { isDuePeriod, type BoardColumn } from "./task-column";
import { readCard } from "./conversation-card";
import { appendColumnPage, readBoardSnapshot, type DisplaySnapshot } from "./board-snapshot";
import { initialQueue } from "./dashboard";
import { useBoardRequest } from "./board-request";
import { type ActivePage } from "./page-navigation";

export function useBoardData(
  host: BoardHost, activePageRef: RefObject<ActivePage | null>, setError: (message: string) => void, closeSelection: () => void,
) {
  const [snapshot, setSnapshot] = useState<DisplaySnapshot>({ columns: [], projects: [], agents: [], tags: [] });
  const [today, setToday] = useState(localCalendarDate);
  const [calendarDate, setCalendarDate] = useState(() => host.previousView?.calendar?.date ?? today);
  const [boardFilters, setBoardFilters] = useState(() => host.previousFilters ?? emptyFilters());
  const [inboxFilters, setInboxFilters] = useState(() => host.previousView?.inboxFilters ?? emptyFilters());
  const [scope, setScope] = useState<ViewScope>(() => host.previousView?.scope ?? "dashboard");
  const [more, setMore] = useState<ReadonlySet<string>>(() => new Set());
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
  const dashboardPages = useRef<DashboardPages>(host.previousView?.dashboardPages ?? {});
  const [dashboardTab, setDashboardTab] = useState<DashboardTab>(host.card?.kind === "queue" ? "queue" :
    host.card?.kind === "agent_status" ? "agent" : host.previousView?.dashboardTab ?? "overview");
  const currentTab = useRef(dashboardTab);

  function selectDashboard(tab: DashboardTab) {
    currentTab.current = tab;
    setDashboardTab(tab);
  }
  const todayPages = useRef<PageDepths<DuePeriod>>(host.previousView?.todayPages ?? {});
  const weekPages = useRef<PageDepths<string>>(host.previousView?.weekPages ?? {});
  const calendar = useRef({ date: calendarDate, pages: host.previousView?.calendar?.pages ?? 1 });
  const queued = useRef<number | undefined>(undefined);
  const moreBusy = useRef(new Set<string>());
  const { run, invalidate, epoch: listEpoch, busy: listBusy } = useBoardRequest(host);
  useEffect(() => cancelQueued, []);

  async function loadBoard(after?: QueueKey) {
    if (host.card && !dashboardCard && activePageRef.current) {
      if (activePageRef.current === "project-detail") {
        await run(async commit => {
          const options = await host.tool("ui_editor_options", {});
          commit(() => setSnapshot(previous => ({ ...previous, ...options })));
        });
      }
      return;
    }
    const requestedFilters = currentFilters();
    const currentScope = scopeRef.current;
    const date = localCalendarDate();
    if (date !== displayedDate.current) {
      todayPages.current = {};
      dashboardPages.current = { queue: dashboardPages.current.queue };
    }
    moreBusy.current.clear();
    setMore(new Set());
    return run(async commit => {
      let result: DisplaySnapshot;
      if (cardTarget && !dashboardCard) {
        const card = await readCard(host.tool, cardTarget);
        result = { card, columns: [], agents: [], tags: snapshot.tags, projects: snapshot.projects };
      } else {
        // The overview always counts the complete queue, without losing its saved filters.
        const { queue, ...groups } = dashboardPages.current;
        const dashboard = currentTab.current === "overview" ? { ...groups, queue: initialQueue, recent: true } :
          currentTab.current === "queue" ? { ...groups, queue: queue ?? initialQueue } : groups;
        result = await readBoardSnapshot(host.tool, {
          ...requestedFilters, scope: currentScope, date, after,
          dashboard: { ...dashboard, view: currentTab.current }, today: todayPages.current, week: weekPages.current,
          calendar: calendar.current, lanes: pages.current,
        });
      }
      commit(() => {
        if (currentScope === "week") {
          const visibleDates = new Set(result.columns.map(({ key }) => key));
          weekPages.current = Object.fromEntries(Object.entries(weekPages.current).filter(([key]) => visibleDates.has(key)));
        }
        if (result.dashboard) {
          const { planned, overdue, review, agent, interrupted, defects, queue } = result.dashboard;
          dashboardPages.current = {
            planned: planned.page, overdue: overdue.page, review: review.page, agent: agent.page,
            interrupted: interrupted.page, defects: defects.page,
            queue: queue && currentTab.current === "queue"
              ? { kind: queue.kind, project_id: queue.project_id, page: queue.page } : dashboardPages.current.queue,
          };
        }
        displayedFilters.current = requestedFilters;
        displayedDate.current = date;
        setToday(date);
        setSnapshot({ ...result, scope: currentScope });
      });
      return result.dashboard?.queue;
    });
  }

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
    closeSelection();
    applyFilters(next);
    setError("");
    // Invalidate the old result immediately, including while a search is being typed.
    invalidate();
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

  function changeDashboardPage<K extends keyof DashboardPages>(section: K, page: DashboardPages[K]) {
    closeSelection();
    dashboardPages.current = { ...dashboardPages.current, [section]: page };
    setError("");
    void loadBoard().catch((cause: unknown) => setError(errorMessage(cause)));
  }

  function boardViewState() {
    return {
      scope: scopeRef.current, lanePages: pages.current.board, archivePages: pages.current.archive,
      inboxPages: pages.current.inbox, inboxFilters: inboxFiltersRef.current,
      dashboardPages: dashboardPages.current, todayPages: todayPages.current,
      weekPages: weekPages.current, calendar: calendar.current,
    };
  }

  function boardBusy() {
    return queued.current !== undefined || listBusy.current || moreBusy.current.size > 0;
  }

  function cancelQueued() {
    window.clearTimeout(queued.current);
    queued.current = undefined;
  }

  return {
    snapshot, setSnapshot, today, calendarDate, setCalendarDate, calendar, value, scope, scopeRef, setScope,
    dashboardTab, selectDashboard, dashboardPages, filtersRef, displayedDate, boardViewState, cancelQueued,
    listEpoch, boardBusy, more, dashboardCard,
    loadBoard, loadMore, changeDashboardPage, changeFilters, applyFilters,
  };
}
