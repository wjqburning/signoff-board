import { createContext, useContext, useImperativeHandle, useState, type FormEvent, type Ref } from "react";
import { AttachmentList, useAttachments } from "./attachments";
import { errorMessage, type CommentQuote, type OpenLink, type TaskComment, type Tool } from "./contract";
import { contextLink, Markdown, Time } from "./controls";
import { DraftSlot, useDraftForm, useInitialDraft } from "./drafts";
import { useI18n } from "./i18n";
import { MarkdownField } from "./markdown-field";

export interface Composer { quote: (value: CommentQuote) => void }
export const ComposerContext = createContext<Composer | null>(null);

export function QuoteButton({ source }: { source: () => CommentQuote }) {
  const { t } = useI18n();
  const composer = useContext(ComposerContext);
  return composer && <button type="button" className="compact-button quote-button"
    onClick={() => composer.quote(source())}>{t("Quote")}</button>;
}

export function excerpt(html: string) {
  return new DOMParser().parseFromString(html, "text/html").body.textContent.trim().slice(0, 240);
}

function Quote({ value: { target, created_at, actor, excerpt }, remove }: { value: CommentQuote; remove?: () => void }) {
  const { t } = useI18n();
  const label = "event" in target ? t("Activity #{id}", { id: target.event }) :
    "edit" in target ? t("Edit #{id}", { id: target.edit }) : t("Comment #{id}", { id: target.comment });
  return <blockquote className="comment-quote">
    <div className="comment-meta">
      <strong>{label}</strong>
      <span>{actor === "Human" ? t("Human") : actor}</span>
      <Time timestamp={created_at} />
      {remove && <button type="button" className="compact-button" onClick={remove}>{t("Remove quote")}</button>}
    </div>
    {excerpt}
  </blockquote>;
}

interface EditorProps {
  taskId: number;
  tool: Tool;
  openLink: OpenLink;
  after: () => Promise<void>;
  ref: Ref<Composer>;
}

function CommentEditor({ taskId, tool, openLink, after, ref }: EditorProps) {
  const { t, diagnostic } = useI18n();
  const { snapshot, reset } = useInitialDraft();
  const [quote, setQuote] = useState(snapshot?.quote);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const files = useAttachments([], tool, pending, "task");
  const auto = useDraftForm({ choices: { quote, log: files.log }, added: files.added, pending });
  const form = auto.ref;
  const blocked = pending || auto.blocked;
  useImperativeHandle(ref, () => ({
    quote(value) {
      if (blocked) return;
      setQuote(value);
      form.current?.scrollIntoView({ block: "center" });
      form.current?.querySelector<HTMLElement>("textarea[name=body]:not([hidden]), .preview-toggle[aria-expanded=true]")?.focus();
    },
  }), [form, blocked]);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (blocked) return;
    const body = String(new FormData(event.currentTarget).get("body") ?? "");
    if (!body.trim()) return setError("Comment is required.");
    setPending(true);
    setError("");
    try {
      const request_id = auto.requestId();
      const { add } = await files.changes("comment-" + request_id + ".log");
      await tool("ui_add_task_comment", { task_id: taskId, request_id, body, reference: quote?.target, files: add });
    } catch (cause) {
      setPending(false);
      setError(errorMessage(cause));
      return;
    }
    auto.clear();
    reset();
    await after();
  }

  return <form className="comment-form" ref={form} onPaste={files.onPaste} onInput={auto.onInput} onSubmit={submit}>
    {auto.notice}
    <fieldset disabled={pending}>
      {quote && <Quote value={quote} remove={() => setQuote(undefined)} />}
      <MarkdownField label={t("Comment (Markdown)")} name="body" tool={tool} openLink={openLink}
        defaultValue={snapshot?.fields.body} maxLength={8000} />
      {files.editor}
      {error && <p role="alert" className="error">{diagnostic(error)}</p>}
      <div className="actions"><button type="submit" className="primary" disabled={blocked}>
        {t(pending ? "Posting…" : "Post comment")}
      </button></div>
    </fieldset>
  </form>;
}

export function TaskCommentItem({ comment, tool }: { comment: TaskComment; tool: Tool }) {
  const { t } = useI18n();
  return <article className="task-comment">
    <div className="comment-meta">
      <strong>{t("Comment #{id}", { id: comment.id })}</strong>
      <span>{comment.agent ? t("Agent") + " · " + comment.agent : t("Human")}</span>
      <Time timestamp={comment.created_at} />
      {comment.handoff_revision !== undefined && <span className="card-chip">{t("Agent handoff · revision {version}", { version: comment.handoff_revision })}</span>}
      <QuoteButton source={() => ({ target: { comment: comment.id }, actor: comment.agent ?? "Human",
        created_at: comment.created_at, excerpt: excerpt(comment.body) })} />
    </div>
    {comment.reference && <Quote value={comment.reference} />}
    <Markdown html={comment.body} />
    {comment.previous_session_url && contextLink(comment.previous_session_url) &&
      <a href={comment.previous_session_url} title={comment.previous_session_url}>{t("Open previous session")}</a>}
    <AttachmentList files={comment.attachments} tool={tool} owner="task" />
  </article>;
}

export function TaskCommentForm(editor: EditorProps) {
  const { t } = useI18n();
  return <section className="detail-section task-comments">
    <h3>{t("Comments")}</h3>
    <DraftSlot id={"comment:" + editor.taskId}><CommentEditor {...editor} /></DraftSlot>
  </section>;
}
