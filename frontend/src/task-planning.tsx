import { useState, type RefObject } from "react";
import { errorMessage, type Commands, type Recurrence, type TaskDetail, type Tool } from "./contract";
import { Choice, Markdown } from "./controls";
import { useI18n } from "./i18n";

type Templates = Commands["ui_task_templates"];

export function TaskTemplates({ form, tool }: { form: RefObject<HTMLFormElement | null>; tool: Tool }) {
  const { t, diagnostic } = useI18n();
  const [items, setItems] = useState<Templates[1]["items"]>([]);
  const [name, setName] = useState("");
  const [selected, setSelected] = useState("");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [confirm, setConfirm] = useState<"delete" | "replace" | null>(null);
  const item = items.find(entry => String(entry.id) === selected);

  async function update(action: Templates[0]["action"]) {
    setError("");
    setPending(true);
    setConfirm(null);
    try {
      const { items } = await tool("ui_task_templates", { action });
      setItems(items);
      if (action.kind === "save") {
        const saved = items.find(entry => entry.draft.title === action.draft.title.trim());
        if (saved) setSelected(String(saved.id));
        setName("");
      } else if (action.kind === "delete") setSelected("");
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setPending(false);
    }
  }

  function fields() {
    const description = form.current?.elements.namedItem("description");
    const criteria = form.current?.elements.namedItem("criteria");
    if (description instanceof HTMLTextAreaElement && criteria instanceof HTMLTextAreaElement) return { description, criteria };
  }

  function apply() {
    const inputs = fields();
    if (!item || !inputs) return;
    if (confirm !== "replace" && (inputs.description.value || inputs.criteria.value)) {
      setConfirm("replace");
      return;
    }
    inputs.description.value = item.draft.description;
    inputs.criteria.value = item.draft.criteria.join("\n");
    inputs.description.dispatchEvent(new Event("input", { bubbles: true }));
    setConfirm(null);
  }

  function save() {
    const inputs = fields();
    if (inputs) void update({ kind: "save", draft: {
      title: name.trim(), description: inputs.description.value,
      criteria: inputs.criteria.value.split(/\r?\n/).map(line => line.trim()).filter(Boolean),
    } });
  }

  return <details className="context-fields" onToggle={event => {
    if (event.currentTarget.open) void update({kind: "list"});
  }}>
    <summary>{t("Task templates")}</summary>
    <fieldset className="planning-controls" disabled={pending}>
      {items.length > 0 && <div className="planning-row">
        <Choice label={t("Task templates")} value={selected} onChange={id => { setSelected(id); setConfirm(null); }}
          options={[{ value: "", label: t("Choose template") }, ...items.map(({ id, draft }) => ({ value: String(id), label: draft.title }))]} />
        <button type="button" disabled={!item} onClick={apply}>{t(confirm === "replace" ? "Replace description and criteria" : "Apply template")}</button>
        <button type="button" disabled={!item} className="danger"
          onClick={() => confirm === "delete" && item ? void update({ kind: "delete", id: item.id }) : setConfirm("delete")}>
          {t(confirm === "delete" ? "Confirm delete" : "Delete")}</button>
      </div>}
      <div className="planning-row">
        <label className="field">{t("Template name")}
          <input value={name} maxLength={160} onChange={e => setName(e.target.value)}
            onKeyDown={e => { if (e.key === "Enter" && !e.nativeEvent.isComposing) { e.preventDefault(); if (name.trim()) save(); } }} />
        </label>
        <button type="button" disabled={!name.trim()} onClick={save}>{t("Save description and criteria")}</button>
      </div>
      {error && <p role="alert" className="error">{diagnostic(error)}</p>}
    </fieldset>
  </details>;
}

const intervals = { daily: "Daily", weekly: "Weekly", monthly: "Monthly" } as const;

export function TaskPlanning({ detail, today, pending, setPending, tool, after, report }: {
  detail: TaskDetail; today: string; pending: boolean; setPending: (value: boolean) => void;
  tool: Tool; after: (resolved?: "proposal") => Promise<void>; report: (message: string) => void;
}) {
  const { t } = useI18n();
  const { task, recurrence, proposal } = detail;
  const [cadence, setCadence] = useState<Recurrence["cadence"]>(recurrence?.cadence ?? "weekly");
  const [next, setNext] = useState(recurrence?.next_on ?? "");
  async function submit(choice: { kind: "repeat"; rule: Recurrence | null } | { kind: "decide"; proposal_id: number; accept: boolean }) {
    setPending(true);
    report("");
    try {
      await tool("ui_plan", { action: { ...choice, task_id: task.id, expected_revision: task.edit_revision } });
      await after(choice.kind === "decide" ? "proposal" : undefined);
    } catch (cause) {
      report(errorMessage(cause));
    } finally {
      setPending(false);
    }
  }
  return <>
    {proposal && <section className="detail-section">
      <h3>{t("Subtask proposal")} · {proposal.agent}</h3>
      <ol>{proposal.children.map(({ draft, depends_on }, index) => <li key={index}>
        <strong>{draft.title}</strong>
        {depends_on.length > 0 && <span className="card-chip">{t("After steps")} {depends_on.join(", ")}</span>}
        {draft.description && <Markdown className="proposal-text" html={detail.proposal_html[index].description} />}
        <ul>{detail.proposal_html[index].criteria.map((html, i) => <li key={i}><Markdown inline html={html} /></li>)}</ul>
      </li>)}</ol>
      <div className="actions">
        <button type="button" disabled={pending || task.status === "done"} className="primary"
          onClick={() => void submit({ kind: "decide", proposal_id: proposal.id, accept: true })}>{t("Create planned subtasks")}</button>
        <button type="button" disabled={pending}
          onClick={() => void submit({ kind: "decide", proposal_id: proposal.id, accept: false })}>{t("Reject proposal")}</button>
      </div>
    </section>}
    {(!task.archived_at || recurrence) && <details className="detail-section">
      <summary>{t("Repeat task")}{recurrence && " · " + t(intervals[recurrence.cadence]) + " · " + recurrence.next_on}</summary>
      <p className="muted">{t("Create a planned copy on each date, without a deadline. Missed dates are filled in when the board opens.")}</p>
      <form className="planning-row" onSubmit={event => {
        event.preventDefault();
        if (!pending) void submit({ kind: "repeat", rule: { cadence, next_on: next } });
      }}>
        <Choice label={t("Repeat task")} value={cadence}
          options={Object.entries(intervals).map(([value, label]) => ({ value, label: t(label) }))}
          onChange={value => { if (value === "daily" || value === "weekly" || value === "monthly") setCadence(value); }} />
        <label className="field">{t("Next occurrence")}
          <input type="date" min={today} value={next} required onChange={event => setNext(event.target.value)} />
        </label>
        <button disabled={pending} type="submit">{t("Save changes")}</button>
        {recurrence && <button disabled={pending} className="danger" type="button"
          onClick={() => void submit({ kind: "repeat", rule: null })}>{t("Stop repeating")}</button>}
      </form>
    </details>}
  </>;
}
