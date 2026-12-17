import { useRef, useState } from "react";
import { errorMessage, initialDetailView, type BoardHost, type DetailView, type ReviewDraft } from "./contract";
import { appendPage, readTaskDetail, refreshPage, type TimelineDetail } from "./task-timeline";
import { type DetailPage } from "./task-detail-types";
import { useBoardRequest } from "./board-request";

export function useTaskDetail(host: BoardHost, setError: (message: string) => void) {
  const request = useBoardRequest(host);
  const [detail, setDetail] = useState<(TimelineDetail & { transferEventId?: number }) | null>(null);
  const [detailView, setDetailView] = useState(() => host.previousView?.detail ?? initialDetailView());
  const [paging, setPaging] = useState<DetailPage | null>(null);
  const detailViewRef = useRef(detailView);
  const reviewDraft = useRef<ReviewDraft | undefined>(host.previousView?.reviewDraft);
  const detailPaging = useRef<DetailPage | null>(null);
  const currentTask = useRef(host.selectedTask ?? null);

  function changeDetailView(change: Partial<DetailView>) {
    const next = { ...detailViewRef.current, ...change };
    detailViewRef.current = next;
    setDetailView(next);
  }

  async function loadTask(id: number, transferEventId?: number) {
    if (id !== currentTask.current) {
      setDetail(null);
      changeDetailView(initialDetailView());
      reviewDraft.current = undefined;
    }
    currentTask.current = id;
    detailPaging.current = null;
    setPaging(null);
    const { activityPages, verificationPages } = detailViewRef.current;
    await request.run(async commit => {
      const [next, edits] = await Promise.all([
        readTaskDetail(host.tool, { task_id: id, activity_pages: activityPages, verification_pages: verificationPages }),
        host.tool("ui_edit_history", { target: { task: id } })
          .catch((cause: unknown) => ({ error: errorMessage(cause) })),
      ]);
      commit(() => {
        if (next.task.status !== "in_review" || next.latest_verification?.id !== reviewDraft.current?.verificationId) {
          reviewDraft.current = undefined;
        }
        setDetail(previous => {
          const current = previous?.task.id === id ? previous : undefined;
          return {
            ...next,
            transferEventId,
            edits: "error" in edits ? edits :
              refreshPage(current && "items" in current.edits ? current.edits : undefined, edits),
            comments: refreshPage(current?.comments, next.comments),
          };
        });
      });
    });
  }

  async function loadDetailPage(kind: DetailPage) {
    if (!detail || request.busy.current || detailPaging.current) return;
    const id = detail.task.id;
    const history = detail.earlier_verifications;
    const stream = kind === "history" ? history : detail[kind];
    if (stream && "error" in stream) return;
    const before = stream ? stream.next_before_id : detail.latest_verification?.id;
    if (before == null) return;
    const epoch = request.epoch.current;
    detailPaging.current = kind;
    setPaging(kind);
    try {
      if (kind === "comments") {
        const page = await host.tool("ui_list_task_comments", { task_id: id, before_id: before });
        if (epoch !== request.epoch.current) return;
        setDetail({ ...detail, comments: appendPage(detail.comments, page) });
      } else if (kind === "edits") {
        if ("error" in detail.edits) return;
        const page = await host.tool("ui_edit_history", { target: { task: id }, before_id: before });
        if (epoch !== request.epoch.current) return;
        setDetail({ ...detail, edits: appendPage(detail.edits, page) });
      } else if (kind === "events") {
        const { events } = await readTaskDetail(host.tool, { task_id: id, before_event_id: before });
        if (epoch !== request.epoch.current) return;
        changeDetailView({ activityPages: detailViewRef.current.activityPages + 1 });
        setDetail({ ...detail, events: appendPage(detail.events, events) });
      } else {
        const page = await host.tool("ui_verification_history", { task_id: id, before_event_id: before });
        if (epoch !== request.epoch.current) return;
        changeDetailView({ verificationPages: detailViewRef.current.verificationPages + 1 });
        setDetail({ ...detail, earlier_verifications: { ...page, items: [...(history?.items ?? []), ...page.items] } });
      }
    } catch (cause) {
      if (epoch === request.epoch.current) setError(errorMessage(cause));
    } finally {
      if (epoch === request.epoch.current) {
        detailPaging.current = null;
        setPaging(null);
      }
    }
  }

  function restoreTask(id: number, view: DetailView, draft?: ReviewDraft) {
    currentTask.current = id;
    setDetail(null);
    changeDetailView(view);
    reviewDraft.current = draft;
    return loadTask(id);
  }

  function closeTask() {
    request.invalidate();
    currentTask.current = null;
    detailPaging.current = null;
    setPaging(null);
    changeDetailView(initialDetailView());
    reviewDraft.current = undefined;
    setDetail(null);
    setError("");
  }

  return {
    detail, restoreTask, detailView, detailViewRef, reviewDraft, currentTask, paging,
    loadTask, closeTask, loadDetailPage, changeDetailView,
    detailEpoch: request.epoch, detailBusy: () => request.busy.current || !!detailPaging.current,
  };
}
