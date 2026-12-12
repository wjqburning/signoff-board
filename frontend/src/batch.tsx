import { useState } from "react";
import type { BatchAction, Priority, Project, TaskBatch, TaskSummary } from "./contract";
import { Choice } from "./controls";
import { useI18n } from "./i18n";
import { PriorityField } from "./task-fields";

export function useTaskSelection() {
  const [revisions, setRevisions] = useState<Map<number, number> | null>(null);
  function toggle(task: TaskSummary) {
    setRevisions((prior) => {
      if (!prior) return prior;
      const next = new Map(prior);
      if (!next.delete(task.id)) next.set(task.id, task.edit_revision);
      return next;
    });
  }
  return {
    cards: revisions && { revisions, toggle },
    close: () => setRevisions(null),
    toolbar: { active: !!revisions, toggle: () => setRevisions(revisions ? null : new Map()) },
    replace: setRevisions,
  };
}

export function BatchBar({ tasks, revisions, replace, onClose, projects, pending, apply }: {
  tasks: TaskSummary[];
  revisions: ReadonlyMap<number, number>;
  replace: (selection: Map<number, number>) => void;
  onClose: () => void;
  projects: Project[];
  pending: boolean;
  apply: (batch: TaskBatch) => Promise<boolean>;
}) {
  const { t } = useI18n();
  const [operation, setOperation] = useState("priority");
  const [priority, setPriority] = useState<Priority>("normal");
  const [project, setProject] = useState("");
  const available = new Map(tasks.filter(task => !task.archived_at).map(task => [task.id, task]));
  const selected = Array.from(revisions, ([task_id, expected_revision]) => ({ task_id, expected_revision }));
  const count = selected.length;
  const stale = selected.some(item => available.get(item.task_id)?.edit_revision !== item.expected_revision);
  const incomplete = operation === "archive" && selected.some(item => available.get(item.task_id)?.status !== "done");
  const action: BatchAction | null = operation === "priority" ? { kind: "set_priority", priority }
    : operation === "archive" ? { kind: "archive" }
    : project === "none" ? { kind: "remove_project" }
    : projects.some(p => String(p.id) === project) ? { kind: "set_project", project_id: Number(project) } : null;

  async function submit() {
    if (!action || pending || stale || incomplete || !count) return;
    if (await apply({ tasks: selected, action })) onClose();
  }

  return <fieldset className="batch-bar" aria-label={t("Batch action")} disabled={pending}>
    <strong role="status">{t("{count} selected", { count })}</strong>
    <button type="button" disabled={!available.size} onClick={() =>
      replace(new Map(Array.from(available, ([id, task]) => [id, task.edit_revision])))}>
      {t("Select loaded tasks")}
    </button>
    <button type="button" disabled={!count} onClick={() => replace(new Map())}>{t("Clear selection")}</button>
    <Choice label={t("Batch action")} value={operation} onChange={setOperation} options={[
      { value: "priority", label: t("Change priority") },
      { value: "project", label: t("Change project") },
      { value: "archive", label: t("Archive") },
    ]} />
    {operation === "priority" && <PriorityField value={priority} onChange={setPriority} />}
    {operation === "project" && <Choice label={t("Project")} value={action ? project : ""} onChange={setProject}
      options={[{ value: "", label: t("Choose a project") }, { value: "none", label: t("No project") },
        ...projects.map(p => ({ value: String(p.id), label: p.name }))]} />}
    <button type="button" className="primary" disabled={!count || !action || stale || incomplete} onClick={() => void submit()}>
      {t(operation === "archive" ? "Archive {count} tasks" : "Apply to {count} tasks", { count })}
    </button>
    <button type="button" onClick={onClose}>{t("Cancel")}</button>
    {(stale || incomplete) && <span role="alert" className="error">
      {t(stale ? "Selection changed. Clear it and select tasks again." : "Only completed tasks can be archived.")}
    </span>}
  </fieldset>;
}
