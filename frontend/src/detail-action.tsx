import { useAgent, type useHandoff } from "./agents";
import { Choice, LinkArea } from "./controls";
import { HandoffSummary } from "./handoff-summary";
import { useDraftForm, useInitialDraft } from "./drafts";
import { useEffect, useId, useRef, useState, type FormEvent, type ReactNode } from "react";
import { errorMessage, type OpenLink, type Task, type TaskDetail, type Tool } from "./contract";
import { ArchiveIcon, TrashIcon, UndoIcon } from "./icons";
import { useI18n } from "./i18n";
import { MarkdownField } from "./markdown-field";
import { FormActions } from "./page";

export function DetailActionPanel({ id, title, actions, children }: {
  id: string;
  title: string;
  actions?: ReactNode;
  children: ReactNode;
}) {
  const headingId = useId();
  return <section id={id} className="detail-action" aria-labelledby={headingId}>
    <div className="section-heading">
      <h4 id={headingId}>{title}</h4>
      {actions}
    </div>
    {children}
  </section>;
}

interface ActionFormProps {
  pending: boolean;
  onPendingChange: (pending: boolean) => void;
  onClose: () => void;
  report: (message: string) => void;
}

function DetailActionForm({ id, title, pending, onPendingChange, onClose, report, perform, after, danger, disabled, submitLabel, auto, children }: ActionFormProps & {
  id: string;
  title: string;
  perform: (data: FormData) => Promise<unknown>;
  after: () => Promise<void>;
  danger?: boolean;
  disabled?: boolean;
  submitLabel?: string;
  auto?: ReturnType<typeof useDraftForm>;
  children: ReactNode;
}) {
  const { diagnostic } = useI18n();
  const [error, setError] = useState("");
  const confirmation = useRef<HTMLFormElement>(null);
  const form = auto?.ref ?? confirmation;
  useEffect(() => {
    form.current?.querySelector<HTMLElement>(".handoff-summary, textarea, .form-actions button")?.focus();
  }, []);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (pending || disabled || auto?.blocked) return;
    const data = new FormData(event.currentTarget);
    setError("");
    onPendingChange(true);
    try {
      await perform(data);
      auto?.clear();
      onClose();
      await after().catch((cause: unknown) => report(errorMessage(cause)));
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      onPendingChange(false);
    }
  }

  return <DetailActionPanel id={id} title={title}>
    <form ref={form} onInput={auto?.onInput} className="detail-action-form" onSubmit={(event) => void submit(event)}>
      {auto?.notice}
      {children}
      {error && <p className="error" role="alert">{diagnostic(error)}</p>}
      <FormActions submitDisabled={disabled || auto?.blocked} onCancel={onClose} pending={pending} danger={danger} submitLabel={submitLabel ?? title} />
    </form>
  </DetailActionPanel>;
}

const taskArchiveActions = {
  archive: { id: "archive-task", title: "Archive task", Icon: ArchiveIcon },
  unarchive: { id: "unarchive-task", title: "Unarchive task", Icon: UndoIcon },
  delete: { id: "delete-archived-task", title: "Delete task", Icon: TrashIcon },
} as const;

type TaskArchiveAction = keyof typeof taskArchiveActions;
export interface ArchiveSelection {
  action: TaskArchiveAction;
  revision: number;
}

export function ArchiveTaskButtons({ task, selection, idSuffix = "", pending, onSelect }: {
  task: Pick<Task, "status" | "archived_at">;
  selection: ArchiveSelection | null;
  idSuffix?: string;
  pending: boolean;
  onSelect: (action: TaskArchiveAction | null) => void;
}) {
  const { t } = useI18n();
  const actions: TaskArchiveAction[] = task.status === "canceled" ? ["delete"] : task.archived_at ? ["unarchive", "delete"] : ["archive"];
  return actions.map((action) => {
    const { id, title, Icon } = taskArchiveActions[action];
    const expanded = selection?.action === action;
    return <button key={action} id={id + idSuffix} type="button"
      className={action === "delete" ? "danger" : undefined} disabled={pending}
      aria-expanded={expanded} aria-controls={expanded ? id + idSuffix + "-panel" : undefined}
      onClick={() => onSelect(expanded ? null : action)}>
      <Icon />
      <span>{t(title)}</span>
    </button>;
  });
}

export function ArchiveTaskConfirmation({ selection, task, idSuffix = "", tool, after, ...form }: ActionFormProps & {
  selection: ArchiveSelection;
  task: Pick<Task, "id" | "title" | "status">;
  idSuffix?: string;
  tool: Tool;
  after: () => Promise<void>;
}) {
  const { t } = useI18n();
  const { action, revision } = selection;
  const { id, title } = taskArchiveActions[action];
  const deleting = action === "delete";
  const request = { task_id: task.id, expected_revision: revision };
  const message = action === "archive"
    ? t("Move {title} to Archive. Its activity, review notes, and verification evidence will remain available.", { title: task.title })
    : action === "unarchive"
      ? t("Move {title} back to Done. Its history and verification evidence will remain available.", { title: task.title })
      : t("Permanently delete {title} and its activity, review notes, and verification evidence?", { title: task.title });

  function perform() {
    switch (action) {
      case "archive": return tool("ui_archive_task", request);
      case "unarchive": return tool("ui_unarchive_task", request);
      case "delete": return tool("ui_delete_archived_task", request);
    }
  }

  return <DetailActionForm {...form} id={id + idSuffix + "-panel"} title={t(title)} perform={perform}
    after={after} danger={deleting} submitLabel={deleting ? t("Permanently delete") : undefined}>
    <p className={deleting ? "error" : "muted"}>{message}</p>
    {deleting && <p className="muted">{t(task.status === "canceled"
      ? "Related tasks are kept and unlinked. This removes the prerequisite from dependent tasks."
      : "Related tasks are kept and unlinked. Any original defect report goes back to Needs review.")}</p>}
  </DetailActionForm>;
}

export function TransferAgent({ detail, eventId, handoff, tool, openLink, after, ...form }: ActionFormProps & {
  detail: TaskDetail; eventId: number; handoff: ReturnType<typeof useHandoff>;
  tool: Tool; openLink: OpenLink; after: () => Promise<void>;
}) {
  const { t } = useI18n();
  const { options } = useAgent();
  const { task, active_claim_event_id: claim } = detail;
  const { snapshot } = useInitialDraft();
  const auto = useDraftForm({ pending: form.pending });
  const [expected] = useState({ id: task.id, edit_revision: task.edit_revision, eventId, claim });
  const changed = expected.edit_revision !== task.edit_revision || expected.eventId !== eventId || expected.claim !== claim;
  return <DetailActionForm {...form} auto={auto} id="transfer-agent-panel" title={t("Transfer to another agent")}
    submitLabel={t("Confirm transfer")} after={after} disabled={changed}
    perform={data => handoff.start(expected, { claim_event_id: expected.claim, expected_event_id: expected.eventId,
      reason: String(data.get("reason") ?? "") })}>
    {changed && <p role="alert" className="error">{t("The task changed. Review the latest progress before transferring.")}</p>}
    <LinkArea openLink={openLink} report={form.report}>
      <HandoffSummary detail={detail} />
    </LinkArea>
    {task.agent && <p>{t("This ends {agent}’s claim. Stop the old session first to avoid concurrent file edits.", { agent: task.agent })}</p>}
    <p className="muted">{t("Only the new instructions can claim the transfer. Previous links, progress and evidence stay on this task.")}</p>
    <Choice label={t("Receiving agent")} value={handoff.selected.value} options={options} onChange={handoff.select} />
    <p className="muted">{t(handoff.method === "copy" ? "Copy instructions for the new session." :
      handoff.selected.value === "codex" ? "Open a new Codex draft for review." : "Open the project and copy instructions.")}</p>
    <MarkdownField label={t("Handoff note (optional, Markdown)")} name="reason" tool={tool} openLink={openLink}
      defaultValue={snapshot?.fields.reason} maxLength={7600} />
  </DetailActionForm>;
}

export function ReleaseClaim({ taskId, claimEventId, agent, tool, openLink, after, ...form }: ActionFormProps & {
  taskId: number;
  claimEventId: number;
  agent: string;
  tool: Tool;
  openLink: OpenLink;
  after: () => Promise<void>;
}) {
  const { t } = useI18n();
  const { snapshot } = useInitialDraft();
  const auto = useDraftForm({ pending: form.pending });
  return <DetailActionForm {...form} auto={auto} id="release-claim-panel" title={t("Release claim")} danger after={after}
    perform={(data) => tool("ui_release_claim", {
      task_id: taskId, claim_event_id: claimEventId, reason: String(data.get("reason") ?? ""),
    })}>
    <p className="muted">{t("Release {agent}’s claim and move the task back to Ready. The next Agent can read the reason below.", { agent })}</p>
    <MarkdownField label={t("Release reason (Markdown)")} name="reason" tool={tool} openLink={openLink}
      defaultValue={snapshot?.fields.reason} maxLength={8000} required />
  </DetailActionForm>;
}

export function CancelTask({ task, eventId, tool, openLink, after, ...form }: ActionFormProps & {
  task: Task;
  eventId: number | null;
  tool: Tool;
  openLink: OpenLink;
  after: () => Promise<void>;
}) {
  const { t } = useI18n();
  const { snapshot } = useInitialDraft();
  const auto = useDraftForm({ pending: form.pending });
  // A live refresh must not authorize canceling a newer claim or submission.
  const [expected] = useState({ expected_revision: task.edit_revision, expected_event_id: eventId });
  return <DetailActionForm {...form} auto={auto} id="cancel-task-panel" title={t("Cancel task")}
    danger submitLabel={t("Confirm cancellation")} after={after}
    perform={data => tool("ui_advance_task", {
      task_id: task.id, expected_revision: expected.expected_revision,
      action: { cancel: { reason: String(data.get("reason") ?? ""), expected_event_id: expected.expected_event_id } },
    })}>
    <p className="muted">{t("This permanently cancels the task and moves it to Archive. Any claim, recurrence and pending proposal will end. Dependent tasks stay blocked.")}</p>
    {task.defect_id !== undefined && <p className="muted">{t("The linked defect will return to Needs review.")}</p>}
    <MarkdownField label={t("Cancellation reason (Markdown)")} name="reason" tool={tool} openLink={openLink}
      defaultValue={snapshot?.fields.reason} maxLength={8000} required />
  </DetailActionForm>;
}
