import { useLayoutEffect, useRef, useState } from "react";
import { type BoardHost, type ScrollPosition, type ViewPage } from "./contract";

export type ActivePage = ViewPage | "task-editor";

export function scrollPosition(): ScrollPosition {
  return { left: window.scrollX, top: window.scrollY };
}

export function usePageNavigation(
  host: BoardHost, closeSelection: () => void, leaveProject: () => void, setError: (message: string) => void,
) {
  const [activePage, setActivePage] = useState<ActivePage | null>(() =>
    host.previousView?.managementPage ?? (host.selectedTask != null ? "task-detail" : null));
  const activePageRef = useRef(activePage);
  const pendingRestore = useRef<{ page: ActivePage | null; position: ScrollPosition; focusId?: string } | undefined>(undefined);

  function showPage(page: ActivePage | null, position?: ScrollPosition, focusId?: string) {
    closeSelection();
    if (activePageRef.current === "project-detail" && page !== "project-detail") {
      leaveProject();
    }
    pendingRestore.current = position ? { page, position, focusId } : undefined;
    activePageRef.current = page;
    setActivePage(page);
    setError("");
    if (!position) window.scrollTo(0, 0);
  }

  return { activePage, activePageRef, showPage, pendingRestore };
}

export function useRestorePosition(
  pendingRestore: ReturnType<typeof usePageNavigation>["pendingRestore"], activePage: ActivePage | null, ready: boolean,
) {
  useLayoutEffect(() => {
    const restore = pendingRestore.current;
    if (!ready || !restore || restore.page !== activePage) return;
    pendingRestore.current = undefined;
    window.scrollTo(restore.position);
    if (restore.focusId) {
      const target = document.getElementById(restore.focusId);
      target?.focus({ preventScroll: true });
      if (restore.focusId === "global-query" && target instanceof HTMLInputElement) target.select();
    }
  });
}
