import { useDraftForm, useInitialDraft } from "./drafts";
import { useEffect, useId, useRef, useState, type FormEvent, type ReactNode } from "react";
import { errorMessage, type OpenLink, type Task, type Tool } from "./contract";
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

function DetailActionForm({ id, title, pending, onPendingChange, onClose, report, perform, after, danger, submitLabel, auto, children }: ActionFormProps & {
  id: string;
  title: string;
  perform: (data: FormData) => Promise<unknown>;
  after: () => Promise<void>;
  danger?: boolean;
  submitLabel?: string;
  auto?: ReturnType<typeof useDraftForm>;
  children: ReactNode;
}) {
  const { diagnostic } = useI18n();
  const [error, setError] = useState("");
  const confirmation = useRef<HTMLFormElement>(null);
  const form = auto?.ref ?? confirmation;
  useEffect(() => {
    // Focus the reason field or the non-destructive action when the panel expands.
    form.current?.querySelector<HTMLElement>("textarea, .form-actions button")?.focus();
  }, []);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (pending || auto?.blocked) return;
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
      <FormActions submitDisabled={auto?.blocked} onCancel={onClose} pending={pending} danger={danger} submitLabel={submitLabel ?? title} />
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

export function ArchiveTaskButtons({ archived, selection, idSuffix = "", pending, onSelect }: {
  archived: boolean;
  selection: ArchiveSelection | null;
  idSuffix?: string;
  pending: boolean;
  onSelect: (action: TaskArchiveAction | null) => void;
}) {
  const { t } = useI18n();
  const actions: TaskArchiveAction[] = archived ? ["unarchive", "delete"] : ["archive"];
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
  task: Pick<Task, "id" | "title">;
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
      case "archive": return tool("ui_archive_task", { task_id: task.id });
      case "unarchive": return tool("ui_unarchive_task", request);
      case "delete": return tool("ui_delete_archived_task", request);
    }
  }

  return <DetailActionForm {...form} id={id + idSuffix + "-panel"} title={t(title)} perform={perform}
    after={after} danger={deleting} submitLabel={deleting ? t("Permanently delete") : undefined}>
    <p className={deleting ? "error" : "muted"}>{message}</p>
    {deleting && <p className="muted">{t("Related tasks are kept and unlinked. Any original defect report goes back to Needs review.")}</p>}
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
