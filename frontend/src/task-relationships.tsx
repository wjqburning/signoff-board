import { useEffect, useRef, useState, type FormEvent } from "react";
import { errorMessage, taskStatusLabel, type Task, type TaskReference, type TaskRelations, type Tool } from "./contract";
import { DependencyGraph } from "./task-graph";
import { DetailActionPanel } from "./detail-action";
import { useI18n } from "./i18n";
import { CloseIcon, PlusIcon } from "./icons";

function RelationLabel({ task }: { task: TaskReference }) {
  const { t } = useI18n();
  return <>
    <span className="relation-title"><span className="task-id">#{task.id}</span> {task.title}</span>
    <span className="task-status" data-status={task.status}>
      <span className="status-dot" aria-hidden />
      {t(taskStatusLabel(task))}
    </span>
  </>;
}

function PrerequisitePicker({ taskId, tool, onPick, pending }: {
  taskId: number;
  tool: Tool;
  onPick: (id: number) => void;
  pending: boolean;
}) {
  const { t, diagnostic } = useI18n();
  const [criteria, setCriteria] = useState({ text: "" });
  const [matches, setMatches] = useState<{ criteria: typeof criteria; items: TaskReference[] }>();
  const [failure, setFailure] = useState<{ criteria: typeof criteria; message: string }>();
  const loading = matches?.criteria !== criteria && failure?.criteria !== criteria;

  useEffect(() => {
    let current = true;
    void tool("ui_search_prerequisites", { task_id: taskId, query: criteria.text }).then(
      ({ items }) => { if (current) setMatches({ criteria, items }); },
      (cause: unknown) => { if (current) setFailure({ criteria, message: errorMessage(cause) }); },
    );
    return () => { current = false; };
  }, [criteria, taskId, tool]);

  function search(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setCriteria({ text: String(new FormData(event.currentTarget).get("query") ?? "").trim() });
  }

  return <>
    <form className="relation-search" onSubmit={search}>
      <input type="search" aria-keyshortcuts="Meta+f Control+f" name="query" autoFocus aria-label={t("Search by title or task number")}
        placeholder={t("Search by title or task number")} maxLength={160} />
      <button type="submit" disabled={pending}>{t("Search")}</button>
    </form>
    {loading && <p role="status" className="muted">{t("Loading…")}</p>}
    {failure?.criteria === criteria && <p role="alert" className="error">{diagnostic(failure.message)}</p>}
    {matches?.criteria === criteria && (matches.items.length === 0
      ? <p role="status" className="muted">{t("No matching tasks.")}</p>
      : <ul className="relation-list">
        {matches.items.map((task) => <li key={task.id}>
          <button type="button" className="relation-task" disabled={pending} onClick={() => onPick(task.id)}>
            <RelationLabel task={task} />
          </button>
        </li>)}
      </ul>)}
  </>;
}

export function TaskRelationships({ task, relations, tool, onOpenTask, onAddSubtask, editorHasDraft, onTaskChanged, report }: {
  task: Task;
  relations: TaskRelations;
  tool: Tool;
  onOpenTask: (id: number) => void;
  onAddSubtask: () => void;
  editorHasDraft: boolean;
  onTaskChanged: () => Promise<void>;
  report: (message: string) => void;
}) {
  const { t, diagnostic } = useI18n();
  const [pickerOpen, setPickerOpen] = useState(false);
  const pickerTrigger = useRef<HTMLButtonElement>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const editable = task.status === "planned" || task.status === "ready";

  function closePicker() {
    setPickerOpen(false);
    pickerTrigger.current?.focus();
  }

  async function update(blockerId: number, action: "add" | "remove") {
    setPending(true);
    setError("");
    try {
      await tool("ui_update_dependency", { task_id: task.id, blocker_id: blockerId, action });
      if (action === "add") closePicker();
      await onTaskChanged().catch((cause: unknown) => report(errorMessage(cause)));
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setPending(false);
    }
  }

  function taskRows(items: TaskReference[], removable = false) {
    return <ul className="relation-list">{items.map((related) => <li key={related.id}>
      <button type="button" className="relation-task" id={(removable ? "prerequisite-task-" : "related-task-") + related.id} onClick={() => onOpenTask(related.id)}>
        <RelationLabel task={related} />
      </button>
      {removable && <button type="button" className="relation-remove"
        aria-label={t("Remove prerequisite {task}", { task: `#${related.id}` })}
        disabled={pending} onClick={() => void update(related.id, "remove")}>
        <CloseIcon className="icon icon-xs" />
      </button>}
    </li>)}</ul>;
  }

  return <div className="task-relationships">
    <DependencyGraph key={task.id} task={task} tool={tool} onOpenTask={onOpenTask} />
    {relations.parent && <section className="detail-section">
      <h3>{t("Parent task")}</h3>
      {taskRows([relations.parent])}
    </section>}
    {(!task.archived_at || relations.children.length > 0) && <section className="detail-section">
      <div className="section-heading">
        <h3>{t("Subtasks")}</h3>
        {!task.archived_at && <button id="add-subtask" type="button" disabled={editorHasDraft} onClick={onAddSubtask}>
          <PlusIcon className="icon icon-xs" />{t("Add subtask")}
        </button>}
      </div>
      {relations.children.length > 0 && taskRows(relations.children)}
    </section>}
    {(editable || relations.prerequisites.length > 0) && <section className="detail-section">
      <div className="section-heading">
        <h3>{t("Prerequisites")}</h3>
        {editable && <button id="add-prerequisite" type="button" ref={pickerTrigger} disabled={pending}
          aria-expanded={pickerOpen} aria-controls={pickerOpen ? "prerequisite-picker" : undefined}
          onClick={() => { setError(""); setPickerOpen(!pickerOpen); }}>
          <PlusIcon className="icon icon-xs" />{t("Add prerequisite")}
        </button>}
      </div>
      {relations.prerequisites.length > 0 && taskRows(relations.prerequisites, editable)}
      {editable && pickerOpen && <DetailActionPanel id="prerequisite-picker" title={t("Add prerequisite")}
        actions={<button type="button" disabled={pending} onClick={() => { setError(""); closePicker(); }}>{t("Cancel")}</button>}>
        <PrerequisitePicker taskId={task.id} tool={tool} onPick={(id) => void update(id, "add")} pending={pending} />
        {error && <p role="alert" className="error">{diagnostic(error)}</p>}
      </DetailActionPanel>}
      {(!editable || !pickerOpen) && error && <p role="alert" className="error">{diagnostic(error)}</p>}
    </section>}
  </div>;
}
