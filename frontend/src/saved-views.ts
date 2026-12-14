import type { DefectView, Filters, ProjectFilters, QueueQuery, ViewScope } from "./contract";

export type ViewTarget =
  | { scope: Exclude<ViewScope, "dashboard">; filters: Filters }
  | { scope: "defects"; filters: Pick<DefectView, "status" | "severity" | "query"> }
  | { scope: "queue"; filters: Omit<QueueQuery, "page"> }
  | { scope: "project-detail"; projectId: number; filters: ProjectFilters };

export interface SavedView {
  id: number;
  name: string;
  target: ViewTarget;
  favorite: boolean;
  pinned: boolean;
}

export type ViewChange =
  | { action: "create"; name: string; target: ViewTarget }
  | { action: "rename"; id: number; name: string }
  | { action: "favorite" | "pinned"; id: number; value: boolean }
  | { action: "delete"; id: number };

export function sameTarget(left: ViewTarget, right: ViewTarget) {
  if (left.scope !== right.scope) return false;
  if (left.scope === "project-detail" && right.scope === "project-detail") {
    // Project filters can be entered in any order. Clearing a text box leaves an empty string.
    const a = left.filters, b = right.filters;
    return left.projectId === right.projectId && (a.task_query || "") === (b.task_query || "") &&
      (a.defect_query || "") === (b.defect_query || "") && a.task_status === b.task_status &&
      a.defect_status === b.defect_status && a.priority === b.priority && a.tag === b.tag;
  }
  if (left.scope === "defects" && right.scope === "defects") {
    return left.filters.query === right.filters.query && left.filters.status === right.filters.status &&
      left.filters.severity === right.filters.severity;
  }
  if (left.scope === "queue" && right.scope === "queue") {
    return left.filters.kind === right.filters.kind && left.filters.project_id === right.filters.project_id;
  }
  if (!("filters" in left.filters) || !("filters" in right.filters)) return false;
  const a = left.filters.filters, b = right.filters.filters;
  return left.filters.status === right.filters.status && a.query === b.query &&
    a.project_id === b.project_id && a.agent === b.agent && a.tag === b.tag;
}

export function openViews(scope: string): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open("signoff-board.views." + scope, 1);
    request.onupgradeneeded = () => {
      request.result.createObjectStore("views", { keyPath: "id", autoIncrement: true })
        .createIndex("name", "nameKey", { unique: true });
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

// Each change reads the latest record and returns the list from the same transaction.
// Concurrent windows can toggle independent flags without replacing each other's changes.
export function transactViews(db: IDBDatabase, change?: ViewChange): Promise<SavedView[]> {
  return new Promise((resolve, reject) => {
    const tx = db.transaction("views", change ? "readwrite" : "readonly");
    const store = tx.objectStore("views");
    let result: IDBRequest<SavedView[]>;
    tx.onabort = () => reject(tx.error ?? new Error("View no longer exists."));
    tx.oncomplete = () => resolve(result.result.sort((a, b) =>
      Number(b.favorite) - Number(a.favorite) || a.name.localeCompare(b.name)));
    function list() {
      result = store.getAll();
    }
    function write(view: Omit<SavedView, "id">) {
      const name = view.name.trim();
      if (!name) return tx.abort();
      store.put({ ...view, name, nameKey: name.normalize().toLowerCase() });
      list();
    }
    if (!change) return list();
    if (change.action === "create") {
      write({ name: change.name, target: change.target, favorite: false, pinned: false });
      return;
    }
    const request: IDBRequest<SavedView | undefined> = store.get(change.id);
    request.onsuccess = () => {
      const view = request.result;
      if (!view) return tx.abort();
      if (change.action === "delete") {
        store.delete(change.id);
        list();
      } else if (change.action === "rename") write({ ...view, name: change.name });
      else write({ ...view, [change.action]: change.value });
    };
  });
}
