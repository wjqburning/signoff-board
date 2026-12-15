import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { errorMessage, isClosed, taskStatusLabel, type GraphTask, type TaskGraph, type TaskReference, type Tool } from "./contract";
import { useI18n } from "./i18n";

type GraphProps = { task: TaskReference; tool: Tool; onOpenTask: (id: number) => void };
type DiagramProps = Pick<GraphProps, "onOpenTask"> & {
  graph: TaskGraph;
  currentId?: number;
  stages?: number[][];
  kind: "family" | "dependencies";
};

const width = 184;
const height = 82;
const columnGap = 52;
const rowGap = 14;
const padding = 14;

function layout(tasks: GraphTask[], kind: DiagramProps["kind"], stages?: number[][]) {
  // Each relation is acyclic separately. A parent can depend on its own child.
  const incoming = new Map(tasks.map(task => [task.id, kind === "dependencies" ? task.prerequisite_ids :
    task.parent_id === null ? [] : [task.parent_id]]));
  const levels = new Map<number, number>();
  stages?.forEach((positions, index) => positions.forEach(id => levels.set(id, index)));
  function level(id: number): number {
    const cached = levels.get(id);
    if (cached !== undefined) return cached;
    const depth = Math.max(-1, ...incoming.get(id)!.map(level)) + 1;
    levels.set(id, depth);
    return depth;
  }
  for (const [id, links] of incoming) if (links.length) level(id);
  const columns: GraphTask[][] = [];
  for (const task of tasks) {
    if (levels.has(task.id)) (columns[level(task.id)] ??= []).push(task);
  }
  const rows = Math.max(0, ...columns.map(column => column.length));
  const nodes = columns.flatMap((column, index) => column.map((task, row) => ({
    task,
    left: padding + index * (width + columnGap),
    top: padding + (row + (rows - column.length) / 2) * (height + rowGap),
  })));
  const positions = new Map(nodes.map(node => [node.task.id, node]));
  const edges = nodes.flatMap(({ task, left, top }) => incoming.get(task.id)!.map(id => {
    const start = positions.get(id)!;
    const x = start.left + width;
    const y = start.top + height / 2;
    const end = top + height / 2;
    // Longer links bypass intermediate cards along the top of the canvas.
    const path = left - x === columnGap
      ? `M${x} ${y} C${x + 25} ${y} ${left - 25} ${end} ${left - 7} ${end}`
      : `M${x} ${y} h14 V6 H${left - 16} V${end} H${left - 7}`;
    return { from: id, to: task.id, path, arrow: `M${left} ${end} l-8 -4 v8 Z`,
      inactive: kind === "dependencies" && (start.task.status === "done" || isClosed(task.status)) };
  }));
  return { nodes, edges, incoming, width: columns.length * (width + columnGap) - columnGap + 2 * padding,
    height: rows * (height + rowGap) - rowGap + 2 * padding };
}

export function Diagram({ graph, currentId, stages, kind, onOpenTask }: DiagramProps) {
  const { t } = useI18n();
  const viewport = useRef<HTMLDivElement>(null);
  const [highlight, setHighlight] = useState<number>();
  const chart = useMemo(() => layout(graph.tasks, kind, stages), [graph.tasks, kind, stages]);
  const family = kind === "family";
  const label = t(family ? "Parent → subtask" : "Prerequisite → dependent task");
  const current = chart.nodes.find(node => node.task.id === currentId);
  useLayoutEffect(() => {
    const area = viewport.current;
    if (!area || !current) return;
    area.scrollLeft = current.left + (width - area.clientWidth) / 2;
    area.scrollTop = current.top + (height - area.clientHeight) / 2;
  }, [current?.left, current?.top]);
  if (!chart.edges.length) return null;
  return <section className="relationship-diagram">
    <h4>{label}</h4>
    {currentId !== undefined && <p className="muted">{t(family ? "Parent links do not block work." : "Dashed arrows mark inactive dependencies.")}</p>}
    <div ref={viewport} className="graph-scroll" tabIndex={0} role="region" aria-label={label}>
      <div className="graph-canvas" style={{ width: chart.width, height: chart.height }}>
        <svg width={chart.width} height={chart.height} aria-hidden>
          {chart.edges.map(edge => <g key={`${edge.from}-${edge.to}`}
            data-muted={highlight !== undefined && highlight !== edge.from && highlight !== edge.to}
            data-inactive={edge.inactive}>
            <path d={edge.path} stroke="currentColor" strokeWidth="1.7" fill="none" />
            <path d={edge.arrow} fill="currentColor" />
          </g>)}
        </svg>
        {chart.nodes.map(({ task, left, top }) => {
          const ids = chart.incoming.get(task.id)!.map(id => `#${id}`);
          const links = ids.length ? `${t(family ? "Parent task" : "Prerequisites")} · ${ids.join(", ")}` : "";
          const status = t(taskStatusLabel(task));
          const here = currentId === task.id;
          const title = [`#${task.id} ${task.title}`, status, links].filter(Boolean).join("\n");
          return <button key={task.id} type="button" className="graph-node" title={title} aria-label={title}
            disabled={here} aria-current={here ? "true" : undefined}
            data-critical={!family && graph.critical.some(item => item.task_id === task.id)}
            style={{ left, top, width, height }} onClick={() => onOpenTask(task.id)}
            onMouseEnter={() => setHighlight(task.id)} onMouseLeave={() => setHighlight(undefined)}
            onFocus={() => setHighlight(task.id)} onBlur={() => setHighlight(undefined)}>
            <span className="graph-node-heading">#{task.id} {here && t("Current task")}
              {!family && task.blocked && !isClosed(task.status) && <span> · {t("Blocked")}</span>}
            </span>
            <strong>{task.title}</strong>
            <span className="task-status" data-status={task.status}>{status}</span>
          </button>;
        })}
      </div>
    </div>
  </section>;
}

function GraphContent({ task, tool, onOpenTask }: GraphProps) {
  const { t, diagnostic } = useI18n();
  const [attempt, setAttempt] = useState(0);
  const [result, setResult] = useState<{ graph: TaskGraph } | { error: string }>();
  useEffect(() => {
    let active = true;
    void tool("get_task_graph", { task_id: task.id }).then(
      graph => { if (active) setResult({ graph }); },
      (cause: unknown) => { if (active) setResult({ error: errorMessage(cause) }); },
    );
    return () => { active = false; };
  }, [task, tool, attempt]);
  if (!result) return <p role="status">{t("Loading…")}</p>;
  if ("error" in result) return <div role="alert" className="error">
    {diagnostic(result.error)} <button type="button" onClick={() => { setResult(undefined); setAttempt(attempt + 1); }}>{t("Retry")}</button>
  </div>;
  const { graph } = result;
  if (graph.tasks.length === 1) return <p className="muted">{t("No connected tasks.")}</p>;
  const byId = new Map(graph.tasks.map(node => [node.id, node]));
  return <>
    {graph.truncated && <p role="status">{t("Showing {count} connected tasks. Impact counts cover visible paths only. Open a task to explore further.", { count: graph.tasks.length })}</p>}
    {graph.critical.length > 0 && <section className="graph-critical">
      <h4>{t("Critical prerequisites")}</h4>
      <p className="muted">{t("Unresolved roots, ranked by the number of distinct open tasks downstream.")}</p>
      <div className="graph-roots">{graph.critical.map(({ task_id, affected }) => {
        const root = byId.get(task_id)!;
        return <button key={task_id} type="button" disabled={task_id === task.id} onClick={() => onOpenTask(task_id)}>
          <span>#{task_id} {root.title}</span>
          <strong>{t("Affected: {count}", { count: affected })}</strong>
        </button>;
      })}</div>
      {graph.critical.some(item => byId.get(item.task_id)?.status === "canceled") &&
        <p>{t("Canceled prerequisites still block work. Check the waiting task before removing a prerequisite.")}</p>}
    </section>}
    <Diagram graph={graph} currentId={task.id} kind="dependencies" onOpenTask={onOpenTask} />
    <Diagram graph={graph} currentId={task.id} kind="family" onOpenTask={onOpenTask} />
  </>;
}

export function DependencyGraph(props: GraphProps) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  return <details className="detail-section dependency-graph" onToggle={event => setOpen(event.currentTarget.open)}>
    <summary>{t("Task dependency graph")}</summary>
    {open && <GraphContent {...props} />}
  </details>;
}
