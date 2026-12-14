import { useEffect, useState } from "react";
import { errorMessage, taskStatusLabel, type Tool, type WorktreePage, type WorktreeStatus } from "./contract";
import { useI18n } from "./i18n";
import { PageButtons } from "./page";

type WorktreeProps = {
  projectId: number;
  taskId?: number;
  tool: Tool;
  onOpenTask: (id: number) => void;
};

function Directory({ item, taskId, onOpenTask }: Pick<WorktreeProps, "taskId" | "onOpenTask"> & { item: WorktreeStatus }) {
  const { t, diagnostic } = useI18n();
  const { checkout } = item;
  return <article className="worktree-row">
    <div className="worktree-info">
      <div className="card-meta">
        {checkout.kind === "present" && <>
          <strong>{checkout.branch ?? t("Detached HEAD")}</strong>
          <code title={checkout.head}>{checkout.head.slice(0, 8)}</code>
          {checkout.main && <span className="card-chip">{t("Main worktree")}</span>}
          {checkout.configured && !checkout.main && <span className="card-chip">{t("Configured project directory")}</span>}
          {checkout.locked && <span className="card-chip">{t("Locked by Git")}</span>}
          <span className="card-chip" data-tone={checkout.dirty ? "warning" : "clean"}>
            {t(checkout.dirty ? "Uncommitted changes" : "Worktree clean")}
          </span>
        </>}
        {checkout.kind === "missing" && <span className="card-chip" data-tone="error">{t("Missing or unregistered worktree")}</span>}
        {checkout.kind === "unavailable" && <span className="card-chip" data-tone="error">{t("Worktree check failed")}</span>}
      </div>
      <code>{item.path}</code>
      {checkout.kind === "unavailable" && <p className="error">{diagnostic(checkout.reason)}</p>}
      {item.active_count > 1 && checkout.kind === "present" && <p className="worktree-warning">{t("{count} active tasks share this directory", { count: item.active_count })}</p>}
      {item.retained && <p className="worktree-warning">{t("Worktree retained after completion. Review before cleanup.")}</p>}
    </div>
    <div className="worktree-assignments">
      {!item.task_count && <span className="muted">{t("No linked tasks in this project")}</span>}
      {item.tasks.map(task => {
        const changed = checkout.kind === "present" && (!checkout.branch || !task.branches.includes(checkout.branch));
        return <button type="button" className="relation-task" key={task.id}
          aria-current={task.id === taskId ? "true" : undefined} disabled={task.id === taskId}
          onClick={() => onOpenTask(task.id)}>
          <span className="relation-title">#{task.id} {task.title}</span>
          <span className="card-meta">
            {task.agent && <strong>{task.agent}</strong>}
            <span className="task-status" data-status={task.status}>{t(taskStatusLabel(task))}</span>
            {changed && <span className="card-chip" data-tone="warning">{t("Branch changed")}</span>}
            {(changed || checkout.kind !== "present" || task.branches.length > 1) &&
              <code>{task.branches.join(" · ")}</code>}
          </span>
        </button>;
      })}
      {item.task_count > item.tasks.length &&
        <span className="muted">{t("{count} more linked tasks", { count: item.task_count - item.tasks.length })}</span>}
    </div>
  </article>;
}

type Result = { data: WorktreePage; time: string } | { error: string };

export function WorktreePanel({ projectId, taskId, tool, onOpenTask }: WorktreeProps) {
  const { t, diagnostic, formatTime } = useI18n();
  const [request, setRequest] = useState<{ page: number }>();
  const [loaded, setLoaded] = useState<{ request: { page: number }; result: Result }>();
  const result = loaded && loaded.request === request ? loaded.result : undefined;
  useEffect(() => {
    if (!request) return;
    let active = true;
    void tool("ui_worktree_status", { project_id: projectId, task_id: taskId, page: request.page }).then(
      data => { if (active) setLoaded({ request, result: { data, time: new Date().toISOString() } }); },
      (cause: unknown) => { if (active) setLoaded({ request, result: { error: errorMessage(cause) } }); },
    );
    return () => { active = false; };
  }, [request, projectId, taskId, tool]);

  return <details className="detail-section worktree-panel"
    onToggle={event => setRequest(event.currentTarget.open ? { page: 0 } : undefined)}>
    <summary id="worktree-status">{t(taskId === undefined ? "Worktree overview" : "Worktree status")}</summary>
    {request && <>
      <div className="section-heading">
        <span className="muted" role="status">{result && "data" in result
          ? t("Checked at {time}", { time: formatTime(result.time) }) : t("Check local worktrees on demand. No Git changes.")}</span>
        <button type="button" className="compact-button" disabled={!result}
          onClick={() => setRequest({ page: request.page })}>{t(result ? "Refresh" : "Loading…")}</button>
      </div>
      {result && "error" in result && <p role="alert" className="error">{diagnostic(result.error)}</p>}
      {result && "data" in result && <>
        {!result.data.items.length && <p className="muted">{t("No worktrees to display.")}</p>}
        {result.data.items.map(item => <Directory key={item.path} item={item} taskId={taskId} onOpenTask={onOpenTask} />)}
        <PageButtons label={t("Worktree pages")} page={request.page + 1}
          previous={request.page ? () => setRequest({ page: request.page - 1 }) : undefined}
          next={result.data.has_more ? () => setRequest({ page: request.page + 1 }) : undefined} />
      </>}
    </>}
  </details>;
}
