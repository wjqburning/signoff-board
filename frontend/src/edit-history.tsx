import { useState } from "react";
import { defectStatusLabels, errorMessage, isPriority, priorityLabels, severityLabels, type Edit, type EditTarget, type Page, type Tool } from "./contract";
import { Time } from "./controls";
import { useI18n, type Message } from "./i18n";

type Field = Edit["changes"][number]["field"];
const labels: Record<Field, Message> = {
  title: "Title", description: "Description", criteria: "Acceptance criteria", tags: "Tags", priority: "Priority",
  due_date: "Due date", planned_date: "Planned date", project: "Project", branch: "Branch",
  status: "Status", pr_url: "Pull request URL", session_url: "Agent session URL", severity: "Severity", attachments: "Attachments",
};

export function EditHistory({ target, tool }: { target: EditTarget; tool: Tool }) {
  const { t, diagnostic } = useI18n();
  const [page, setPage] = useState<Page<Edit>>();
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");

  async function load() {
    if (loading) return;
    setLoading(true);
    setError("");
    try {
      const next = await tool("ui_edit_history", { target, before_id: page?.next_before_id ?? undefined });
      setPage({ ...next, items: [...(page?.items ?? []), ...next.items] });
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setLoading(false);
    }
  }

  function display(field: Field, value: string) {
    if (field === "priority" && isPriority(value)) return t(priorityLabels[value]);
    if (field === "status") {
      const label = Object.entries(defectStatusLabels).find(([key]) => key === value)?.[1];
      if (label) return t(label);
    }
    if (field === "severity") {
      const label = Object.entries(severityLabels).find(([key]) => key === value)?.[1];
      if (label) return t(label);
    }
    return value || "—";
  }

  return <details className="edit-history detail-section" onToggle={(event) => {
    if (event.currentTarget.open && !page) void load();
  }}>
    <summary>{t("Edit history")}</summary>
    {page?.items.length === 0 && <p className="muted">{t("No edits recorded.")}</p>}
    {page?.items.map((edit) => <article key={edit.id}>
      <div className="detail-meta">{edit.actor === "Human" ? t("Human") : edit.actor} · <Time timestamp={edit.created_at} /></div>
      {edit.changes.map(({ field, before, after }) => <div className="edit-change" key={field}>
        <strong>{t(labels[field])}</strong>
        <div><span>{t("Before")}</span><del>{display(field, before)}</del></div>
        <div><span>{t("After")}</span><ins>{display(field, after)}</ins></div>
      </div>)}
    </article>)}
    {error && <p role="alert" className="error">{diagnostic(error)}</p>}
    {loading ? <p role="status" className="muted">{t("Loading…")}</p> :
      (page?.next_before_id || error) && <button type="button" onClick={() => void load()}>
        {t(error ? "Retry" : "Load earlier edits")}
      </button>}
  </details>;
}
