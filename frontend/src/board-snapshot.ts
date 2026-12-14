import type {
  BoardMetadata, BoardScope, CalendarDay, DashboardPages, DashboardSnapshot, DuePeriod,
  Filters, Page, PageDepths, PendingCounts, QueueKey, Status, TaskSummary, Tool, ViewScope,
} from "./contract";
import type { CardData } from "./conversation-card";
import type { BoardColumn } from "./task-column";

export interface DisplaySnapshot extends Omit<BoardMetadata, "pending"> {
  pending?: PendingCounts;
  dashboard?: DashboardSnapshot;
  card?: CardData;
  columns: BoardColumn[];
  scope?: ViewScope;
  days?: CalendarDay[];
}

interface BoardQuery extends Filters {
  scope: ViewScope;
  date: string;
  after?: QueueKey;
  dashboard: DashboardPages;
  today: PageDepths<DuePeriod>;
  week: PageDepths<string>;
  calendar: { date: string; pages: number };
  lanes: Record<BoardScope, PageDepths<Status>>;
}

export async function readBoardSnapshot(tool: Tool, query: BoardQuery): Promise<DisplaySnapshot> {
  const { scope, date, filters, status, after } = query;
  switch (scope) {
    case "dashboard": {
      const { queue, ...groups } = query.dashboard;
      const dashboard = await tool("ui_dashboard_snapshot", {
        date, pages: queue ? { ...groups, queue: { ...queue, after } } : groups,
      });
      const { tags, projects, inbox_count, review, defects } = dashboard;
      return { dashboard, tags, projects, agents: [], columns: [],
        pending: { inbox: inbox_count, review: review.total, defects: defects.total } };
    }
    case "today": {
      const { lanes, ...metadata } = await tool("ui_today_snapshot", {
        date, filters, pages: query.today,
      });
      return { ...metadata, columns: lanes.map(({ period, page }) => ({ kind: "lane", key: period, page })) };
    }
    case "week": {
      const { lanes, ...metadata } = await tool("ui_week_snapshot", {
        date, filters, pages: query.week,
      });
      return { ...metadata, columns: lanes.map(({ date, page }) => ({ kind: "date", key: date, page })) };
    }
    case "calendar": {
      const { page, ...metadata } = await tool("ui_calendar_snapshot", {
        ...query.calendar, filters,
      });
      return { ...metadata, columns: [{ kind: "date", key: query.calendar.date, page }] };
    }
    default: {
      const { lanes, ...metadata } = await tool("ui_board_snapshot", {
        status, filters, scope, lane_pages: query.lanes[scope],
      });
      return { ...metadata, columns: lanes.map(({ status, page }) => ({ kind: "lane", key: status, page })) };
    }
  }
}

export function appendColumnPage(snapshot: DisplaySnapshot, column: BoardColumn, cursor: number,
  page: Page<TaskSummary>): DisplaySnapshot {
  function append(lane: BoardColumn): BoardColumn {
    if (lane.kind !== column.kind || lane.key !== column.key || lane.page.next_before_id !== cursor) return lane;
    // Priority edits in another view can move a loaded task across the page boundary.
    const loaded = new Set(lane.page.items.map(item => item.id));
    const items = [...lane.page.items, ...page.items.filter(item => !loaded.has(item.id))];
    return { ...lane, page: { ...page, items } };
  }
  const { card } = snapshot;
  return card?.kind === "list"
    ? { ...snapshot, card: { ...card, column: append(card.column) } }
    : { ...snapshot, columns: snapshot.columns.map(append) };
}
