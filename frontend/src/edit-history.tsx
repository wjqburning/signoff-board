import { useState, type ReactNode } from "react";
import { defectStatusLabels, errorMessage, isPriority, priorityLabels, severityLabels, type Edit, type EditTarget, type McpAuditRecord, type Page, type Tool } from "./contract";
import { QuoteButton } from "./task-comments";
import { Time } from "./controls";
import { MarkdownDiff } from "./markdown-diff";
import { useI18n, type Message } from "./i18n";

type Field = Edit["changes"][number]["field"];
const labels: Record<Field, Message> = {
  title: "Title", description: "Description", criteria: "Acceptance criteria", tags: "Tags", priority: "Priority",
  due_date: "Due date", planned_date: "Planned date", project: "Project", branch: "Branch",
  duplicate_of: "Original defect", status: "Status", pr_url: "MR / PR URL", session_url: "Agent session URL", severity: "Severity", attachments: "Attachments",
};

export function EditHistory({ target, tool }: { target: EditTarget; tool: Tool }) {
  return <HistoryList<Edit> title="Edit history" empty="No edits recorded." older="Load earlier edits"
    read={before_id => tool("ui_edit_history", { target, before_id })}
    render={edit => <EditRecord key={edit.id} edit={edit} />} />;
}

const outcomes = {
  created: "Created", updated: "Updated", deleted: "Deleted", failed: "Write failed",
} satisfies Record<McpAuditRecord["outcome"], Message>;
const resources = {
  task: "Task", project: "Project", defect: "Defect", event: "Task event", verification: "Verification",
  comment: "Comment", attachment: "Attachment", git_link: "Git link", proposal: "Subtask proposal", task_batch: "Task batch",
  watch_link: "Watch link", watch_item: "Watch item", prerequisite: "Prerequisite", edit: "Edit", call: "MCP call",
} satisfies Record<McpAuditRecord["resource"], Message>;

const auditFields: Readonly<Record<string, Message | undefined>> = {
  ...labels, defect_id: "Defect", snapshot: "Remote snapshot", checked_at: "Last checked", agent: "Agent", project_id: "Project", task_id: "Task", archived_at: "Archived",
  progress: "Progress", agent_verification: "Agent verification", returned: "Returned",
  delivery_reviews: "Review links", delivery_environments: "Delivery environments",
  delivery_reports: "Delivery reports", environment_observations: "Environment observations",
  resolution: "Resolution", commits: "Git commits",
};

export function McpAuditHistory({ taskId, tool }: { taskId: number; tool: Tool }) {
  const { t } = useI18n();
  const fieldName = (field: string) => {
    const label = auditFields[field];
    return label ? t(label) : field;
  };
  return <HistoryList<McpAuditRecord> key={taskId} title="MCP audit trail" empty="No MCP writes recorded."
    older="Load earlier operations" read={before_id => tool("list_mcp_audit", { task_id: taskId, before_id })}
    render={entry => <article key={entry.id}>
      <div className="detail-meta">
        {entry.agent && entry.agent !== entry.client ? entry.agent + " · " : ""}{entry.client}
        {" · "}<Time timestamp={entry.created_at} />
      </div>
      <strong className={entry.outcome === "failed" ? "error" : undefined}>{t(outcomes[entry.outcome])}</strong>
      {" · "}{t(resources[entry.resource])}{entry.resource_id !== null && ` #${entry.resource_id}`}
      {" · "}<code>{entry.tool}</code>
      {entry.fields.length > 0 && <div className="muted">{entry.fields.map(fieldName).join(" · ")}</div>}
    </article>} />;
}

export function HistoryList<T>({ title, empty, older, read, render }: {
  title: Message; empty: Message; older: Message;
  read: (before?: number) => Promise<Page<T>>; render: (entry: T) => ReactNode;
}) {
  const { t, diagnostic } = useI18n();
  const [page, setPage] = useState<Page<T>>();
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");

  async function load(before?: number) {
    if (loading) return;
    setLoading(true);
    setError("");
    try {
      const next = await read(before);
      setPage(before ? { ...next, items: [...(page?.items ?? []), ...next.items] } : next);
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setLoading(false);
    }
  }

  return <details className="edit-history detail-section" onToggle={event => {
    if (event.currentTarget.open && !page) void load();
  }}>
    <summary>{t(title)}</summary>
    {page && <button className="compact-button" type="button" disabled={loading} onClick={() => void load()}>
      {t("Refresh")}
    </button>}
    {page?.items.length === 0 && <p className="muted">{t(empty)}</p>}
    {page?.items.map(render)}
    {error && <p role="alert" className="error">{diagnostic(error)}</p>}
    {loading ? <p role="status" className="muted">{t("Loading…")}</p> :
      (page?.next_before_id || (!page && error)) && <button type="button" onClick={() => void load(page?.next_before_id ?? undefined)}>
        {t(page ? older : "Retry")}
      </button>}
  </details>;
}

export function EditRecord({ edit, collapsible = false }: { edit: Edit; collapsible?: boolean }) {
  const { t } = useI18n();
  const fields = edit.changes.map(change => t(labels[change.field])).join(", ");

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

  const changes = edit.changes.map(({ field, before, after }) => <div className="edit-change" key={field}>
    <strong>{t(labels[field])}</strong>
    <div><span>{t("Before")}</span><del>{display(field, before)}</del></div>
    <div><span>{t("After")}</span><ins>{display(field, after)}</ins></div>
    {(field === "description" || field === "criteria") &&
      <MarkdownDiff label={t("Compare Markdown source")} before={before} after={after} />}
  </div>);
  return <article>
    <div className="detail-meta">{edit.actor === "Human" ? t("Human") : edit.actor} · <Time timestamp={edit.created_at} />
      <QuoteButton source={() => ({ target: { edit: edit.id }, actor: edit.actor, created_at: edit.created_at,
        excerpt: fields })} />
    </div>
    {collapsible ? <details><summary>{fields}</summary>{changes}</details> : changes}
  </article>;
}
