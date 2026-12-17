import type { ActivitySource, Commands, Edit, Page, TaskDetail, TimelineFilter, Tool } from "./contract";

export async function readTaskDetail(tool: Tool, query: Commands["ui_get_task"][0]): Promise<TaskDetail> {
  const { event_order, ...detail } = await tool("ui_get_task", query);
  if (!event_order) return detail;
  const events = new Map(detail.events.items.map(event => [event.id, event]));
  for (const event of [detail.latest_verification, detail.latest_return, detail.latest_release,
    ...(detail.earlier_verifications?.items ?? [])]) {
    if (event) events.set(event.id, event);
  }
  const items = event_order.map(id => {
    const event = events.get(id);
    if (!event) throw new Error(`Missing task event #${id}`);
    return event;
  });
  return { ...detail, events: { ...detail.events, items } };
}

type Streams = Pick<TaskDetail, "events" | "comments"> & { edits: Page<Edit> };
export type TimelineDetail = TaskDetail & { edits: Page<Edit> | { error: string } };
type Entry = {
  [K in ActivitySource]: { source: K; item: Streams[K]["items"][number] }
}[ActivitySource];

// IDs are local to each table. Break timestamp ties consistently across pages.
const rank = { comments: 0, edits: 1, events: 2 };

export function timeline(streams: Streams, filter: TimelineFilter) {
  const entries: Entry[] = [];
  if (filter === "all" || filter === "events")
    for (const item of streams.events.items) entries.push({ source: "events", item });
  if (filter === "all" || filter === "edits")
    for (const item of streams.edits.items) entries.push({ source: "edits", item });
  if (filter === "all" || filter === "comments")
    for (const item of streams.comments.items) entries.push({ source: "comments", item });

  entries.sort((a, b) => b.item.created_at.localeCompare(a.item.created_at) ||
    rank[a.source] - rank[b.source] || b.item.id - a.item.id);

  // Stop at the first unfinished stream. Its next page may precede any later row.
  const end = entries.findIndex(({ source, item }) => streams[source].next_before_id === item.id);
  return end < 0 ? { items: entries, more: null } : { items: entries.slice(0, end + 1), more: entries[end].source };
}

export function appendPage<T>(current: Page<T>, older: Page<T>): Page<T> {
  return { ...older, items: [...current.items, ...older.items] };
}

// Retain the loaded tail of an append-only stream only when the pages overlap.
export function refreshPage<T extends { id: number }>(current: Page<T> | undefined, fresh: Page<T>): Page<T> {
  if (!current || fresh.next_before_id === null) return fresh;
  const overlap = current.items.findIndex(item => item.id === fresh.next_before_id);
  if (overlap < 0) return fresh;
  return { ...current, items: [...fresh.items, ...current.items.slice(overlap + 1)] };
}
