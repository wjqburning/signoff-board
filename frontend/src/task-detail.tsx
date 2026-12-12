import { HandoffNotice, useAgent, useHandoff } from "./agents";
import { TaskTags } from "./task-tags";
import { DraftSlot, useDraftForm, useInitialDraft } from "./drafts";
import { EditHistory } from "./edit-history";
import { AttachmentList } from "./attachments";
import { useId, useLayoutEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { PlanButton, type PlanControls } from "./cards";
import { Choice, Deadline, LinkArea, Markdown, PlannedDate, Time } from "./controls";
import { ArchiveTaskButtons, ArchiveTaskConfirmation, ReleaseClaim, type ArchiveSelection } from "./detail-action";
import { MarkdownField } from "./markdown-field";
import { AppPage } from "./page";
import { TaskPlanning } from "./task-planning";
import { TaskRelationships } from "./task-relationships";
import { useI18n, type Message } from "./i18n";
import { CheckIcon, ChevronDownIcon, CloseIcon, EditIcon, PlayIcon, ReturnIcon, UndoIcon } from "./icons";
import {
  contextFields, errorMessage, isPersonalWork, lanes, priorityLabels, sourceLabels,
  type Decision, type DetailView, type Event, type OpenLink, type Page, type ReviewDraft, type TaskAction, type TaskDetail, type Tool,
} from "./contract";

export type DetailPage = "activity" | "history";

interface DetailProps {
  plan: PlanControls;
  today: string;
  tool: Tool;
  openLink: OpenLink;
  report: (message: string) => void;
  detail: TaskDetail;
  view: DetailView;
  paging: DetailPage | null;
  onViewChanged: (change: Partial<DetailView>) => void;
  onLoadPage: (kind: DetailPage) => void;
  reviewDraft?: ReviewDraft;
  saveReviewDraft: (draft: ReviewDraft) => void;
  back: { label: string; onClick: () => void };
  onEdit: () => void;
  onAddSubtask: () => void;
  editorHasDraft: boolean;
  onOpenTask: (id: number) => void;
  onOpenDefect: (id: number) => void;
  actionPending: boolean;
  onActionPendingChange: (pending: boolean) => void;
  onTaskLeftList: (id: number) => Promise<void>;
  onTaskChanged: () => Promise<void>;
}

function passed(event: Event): boolean {
  return event.verification?.checks.every((check) => check.passed) ?? false;
}

function Evidence({ references, sources }: { references: string[]; sources: string[] }) {
  const { t } = useI18n();
  const expected = new Set<string>();
  const links = new Map<string, string>();
  const parser = new DOMParser();
  function extract(html: string) {
    return parser.parseFromString(html, "text/html").querySelectorAll<HTMLAnchorElement>("a[href]");
  }
  for (const reference of references) for (const link of extract(reference)) expected.add(link.href);
  for (const source of sources) {
    for (const link of extract(source)) {
      if (!expected.has(link.href) && !links.has(link.href))
        links.set(link.href, link.textContent?.trim() || link.href);
    }
  }
  if (!references.length && !links.size) return null;
  return (
    <section className="evidence-links">
      <h3>{t("Evidence & references")}</h3>
      {references.map((html, index) => <Markdown key={index} html={html} />)}
      {links.size > 0 && <ul>{Array.from(links, ([url, label]) => <li key={url}><a href={url}>{label}</a></li>)}</ul>}
    </section>
  );
}

function CriterionText({ text, html }: { text: string; html?: string }) {
  return html ? <Markdown html={html} inline /> : text;
}

function Verification({ event, criterion }: { event: Event; criterion?: string }) {
  const { t } = useI18n();
  if (!event.verification) return null;
  const criteria = event.verification_criteria ?? [];
  const checks = event.verification.checks.filter((check) => !criterion || criteria[check.criterion - 1] === criterion);
  return (
    <div className="verification">
      <Markdown html={event.note} />
      {([["Changed files", event.verification.files], ["Git commits", event.verification.commits],
        ["Test results", event.verification.tests]] as const).map(([label, entries]) => entries?.length ?
        <section key={label} className="change-summary"><h3>{t(label)}</h3>
          <ul>{entries.map((line, index) => <li key={index}><code>{line}</code></li>)}</ul>
        </section> : null)}
      <details className="verification-snapshot">
        <summary>{t("Verification snapshot")}</summary>
        {event.verification_brief ? <>
          <strong>{event.verification_brief.title}</strong>
          {event.verification_description_html && <Markdown html={event.verification_description_html} />}
        </> : <p className="muted">{t("Only the criteria were recorded for this earlier verification.")}</p>}
        <ol>{criteria.map((text, index) => <li key={index}>
          <CriterionText text={text} html={event.verification_criteria_html?.[index]} />
        </li>)}</ol>
      </details>
      <ol className="verification-checks">
        {checks.map((check) => (
          <li className="verification-check" data-passed={check.passed ? "true" : "false"} key={check.criterion} value={check.criterion}>
            <div className="check-heading">
              <div className="check-title-row">
                <span className="check-number" aria-hidden>{check.criterion}</span>
                <div className="check-criterion">
                  <CriterionText text={criteria[check.criterion - 1] ?? t("Criterion {number}", { number: check.criterion })}
                    html={event.verification_criteria_html?.[check.criterion - 1]} />
                </div>
              </div>
              <span className={check.passed ? "check-result" : "check-result failed"}>
                {check.passed ? <CheckIcon className="icon icon-xs" /> : <CloseIcon className="icon icon-xs" />}
                <span>{t(check.passed ? "Pass" : "Fail")}</span>
              </span>
            </div>
            <Markdown html={check.evidence} className="check-evidence" />
          </li>
        ))}
      </ol>
      <Evidence references={event.verification.references} sources={[event.note, ...checks.map((check) => check.evidence)]} />
    </div>
  );
}

function EarlierVerifications({ history, view, paging, onViewChanged, onLoadPage }: {
  history?: Page<Event>;
  view: DetailView;
  paging: DetailPage | null;
  onViewChanged: DetailProps["onViewChanged"];
  onLoadPage: DetailProps["onLoadPage"];
}) {
  const { t } = useI18n();
  const panelId = useId();
  const { historyOpen: open, criterion } = view;
  const events = history?.items ?? [];
  const options = new Map<string, string>();
  const parser = new DOMParser();
  for (const event of events) {
    event.verification_criteria?.forEach((value, index) => {
      if (options.has(value)) return;
      const html = event.verification_criteria_html?.[index];
      const label = html && parser.parseFromString(html, "text/html").body.textContent;
      options.set(value, label || value);
    });
  }
  const shown = events.filter((event) => !criterion || event.verification_criteria?.includes(criterion));
  return (
    <section className="verification-history">
      <button type="button" className="history-trigger" aria-expanded={open} aria-controls={panelId} onClick={() => {
        onViewChanged({ historyOpen: !open });
        if (!open && !history) onLoadPage("history");
      }}><ChevronDownIcon className="chevron" /><span>{t("Earlier verifications")}</span></button>
      <div id={panelId} hidden={!open}>
        {events.length > 0 && (
          <Choice label={t("Acceptance criterion")} value={criterion}
            options={[{ value: "", label: t("All criteria") }, ...Array.from(options, ([value, label]) => ({ value, label }))]}
            onChange={(criterion) => onViewChanged({ criterion })} />
        )}
        {history && !shown.length && <p className="muted">{t("No matching earlier verifications.")}</p>}
        {shown.map((event) => (
          <article className="event" key={event.id}>
            <EventMeta event={event} />
            <Verification event={event} criterion={criterion} />
          </article>
        ))}
        {(!history || history.next_before_id !== null) && (
          <button type="button" disabled={paging !== null} onClick={() => onLoadPage("history")}>
            {t(paging === "history" ? "Loading…" : history ? "Older verifications" : "Load earlier verifications")}
          </button>
        )}
      </div>
    </section>
  );
}

const activityLabels: Partial<Record<string, Message>> = {
  created: "Created", claimed: "Claimed", progress: "Progress", approved: "Approved",
  returned: "Returned", released: "Claim released",
  planned: "Moved to planning", marked_ready: "Marked ready",
  manual_started: "Started by you", manual_completed: "Completed by you",
};

function EventActor({ event }: { event: Event }) {
  const { t } = useI18n();
  return event.actor === "Human" && ["created", "approved", "returned", "released", "planned", "marked_ready",
    "manual_started", "manual_completed"].includes(event.kind)
    ? t("Human") : event.actor;
}

export function availableActions(task: TaskDetail["task"]) {
  const actions: TaskAction[] = [];
  if (task.status === "planned") actions.push("mark_ready", "start");
  if (task.status === "ready") actions.push("plan", "start");
  if (task.status === "in_progress" && isPersonalWork(task)) actions.push("complete");
  return actions;
}

export const taskActionLabels = {
  plan: "Move to planning", mark_ready: "Mark ready", start: "Start myself", complete: "Mark complete",
} as const satisfies Record<TaskAction, Message>;

function EventMeta({ event }: { event: Event }) {
  return <p className="detail-meta"><EventActor event={event} /> · <Time timestamp={event.created_at} /></p>;
}

function Feedback({ event, title, children }: { event: Event; title: string; children?: ReactNode }) {
  return (
    <section className="return-feedback">
      <h3>{title}</h3>
      <EventMeta event={event} />
      <Markdown html={event.note} />
      {children}
    </section>
  );
}

function Activity({ events, activeClaim, hasSource, paging, onLoadPage }: {
  events: Page<Event>; activeClaim?: number; hasSource: boolean; paging: DetailPage | null; onLoadPage: DetailProps["onLoadPage"];
}) {
  const { t } = useI18n();
  const recentProgress = activeClaim === undefined ? undefined :
    events.items.find((event) => event.kind === "progress" && event.id > activeClaim);
  return (
    <section className="activity">
      <h3>{t("Activity")}</h3>
      <ol className="activity-timeline" role="list">
        {events.items.map((event) => {
          const label = activityLabels[event.kind];
          return (
            <li className="timeline-event" data-kind={event.kind}
              data-passed={event.verification ? String(passed(event)) : undefined} key={event.id}>
              <strong>{event.verification ? `${t("Agent verification")} · ${t(passed(event) ? "Passed" : "Failed")}` :
                label ? t(label) : event.kind.replaceAll("_", " ")}</strong>
              <EventMeta event={event} />
              {event.verification
                ? <details><summary>{t("Checks and evidence")}</summary><Verification event={event} /></details>
                : event.kind === "created" ? <p>{t(hasSource ? "Task created from a source link." : "Task created.")}</p>
                : event.note && (event === recentProgress ? <Markdown html={event.note} /> :
                  <details><summary>{t("View note")}</summary><Markdown html={event.note} /></details>)}
            </li>
          );
        })}
      </ol>
      {events.next_before_id !== null && <button type="button" onClick={() => onLoadPage("activity")} disabled={paging !== null}>
        {t(paging === "activity" ? "Loading…" : "Older activity")}
      </button>}
    </section>
  );
}

function Review({ id, verification, tool, openLink, report, after, draft, saveDraft }: {
  id: number; verification: Event; tool: Tool; report: DetailProps["report"]; after: DetailProps["onTaskChanged"];
  openLink: OpenLink;
  draft?: ReviewDraft;
  saveDraft: DetailProps["saveReviewDraft"];
}) {
  const { t } = useI18n();
  const [pending, setPending] = useState(false);
  const { snapshot } = useInitialDraft();
  const auto = useDraftForm({ pending, onDiscard: () => saveDraft({ verificationId: verification.id, note: "" }) });
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const origin = (event.nativeEvent as SubmitEvent).submitter;
    if (pending || auto.blocked || !(origin instanceof HTMLButtonElement)) return;
    const decision: Decision = origin.value === "return" ? "return" : "approve";
    const note = String(new FormData(event.currentTarget).get("note") ?? "");
    if (decision === "return" && !note.trim()) {
      report("Enter a return reason.");
      event.currentTarget.querySelector("textarea")?.focus();
      return;
    }
    setPending(true);
    try {
      await tool("ui_review_task", { task_id: id, verification_id: verification.id, decision, note });
      auto.clear();
      await after();
    } catch (error) {
      report(errorMessage(error));
    } finally {
      setPending(false);
    }
  }
  return (
    <form className="review-form" ref={auto.ref} onInput={auto.onInput} onSubmit={submit}>
      {auto.notice}
      <MarkdownField label={t("Review note (required for return, Markdown)")} name="note" tool={tool} openLink={openLink}
        maxLength={8000} defaultValue={snapshot?.fields.note ?? (draft?.verificationId === verification.id ? draft.note : "")}
        onChange={(event) => saveDraft({ verificationId: verification.id, note: event.currentTarget.value })} />
      <div className="actions">
        <button type="submit" value="approve" className="primary approve-button" disabled={pending || auto.blocked}>
          <CheckIcon />
          <span>{t("Approve")}</span>
        </button>
        <button type="submit" value="return" className="danger return-button" disabled={pending || auto.blocked}>
          <ReturnIcon />
          <span>{t("Return")}</span>
        </button>
      </div>
    </form>
  );
}

function ContinueSession({ taskId, returnId, chatUrl, tool, report }: {
  taskId: number;
  returnId: number;
  chatUrl: string;
  tool: Tool;
  report: DetailProps["report"];
}) {
  const { t } = useI18n();
  const [opening, setOpening] = useState(false);
  const [opened, setOpened] = useState(false);
  const native = chatUrl.startsWith("codex://threads/");
  const promptId = useId();
  const prompt = [
    t("Continue Signoff Board task #{task} in this agent session after human review returned it.", { task: taskId }),
    t("Call get_task for task #{task}. Confirm it is Ready, its session link belongs to this chat, and latest_return.id is {event}. Stop if any of these changed.", { task: taskId, event: returnId }),
    t("Read latest_return.note and the current acceptance criteria. Claim the task with a fresh UUID v4, address the feedback, record progress, and submit a new verification with evidence for every criterion."),
  ].join("\n\n");

  async function continueFixing() {
    setOpening(true);
    setOpened(false);
    report("");
    try {
      await tool("ui_open_codex_draft", { url: chatUrl, prompt });
      setOpened(true);
    } catch (cause) {
      report(errorMessage(cause));
    } finally {
      setOpening(false);
    }
  }

  return (
    <>
      {native && <><p className="muted">{t("Opens a retry draft in the original Codex chat, replacing any unsent text there.")}</p>
      <button type="button" className="primary" onClick={() => void continueFixing()} disabled={opening}>
        <PlayIcon />
        <span>{t(opening ? "Opening Codex…" : "Continue fixing")}</span>
      </button>
      {opened && <p className="muted" role="status">{t("Review and send the draft in Codex.")}</p>}</>}
      <details open={!native}>
        <summary>{t("Copy retry prompt manually")}</summary>
        <label className="field" htmlFor={promptId}>{t("Retry prompt")}
          <textarea id={promptId} value={prompt} readOnly rows={5}
            onFocus={(event) => event.currentTarget.select()} />
        </label>
      </details>
    </>
  );
}

function separateCriteria({ task, latest_verification: latest }: TaskDetail) {
  return !latest?.verification || JSON.stringify(latest.verification_criteria) !== JSON.stringify(task.criteria);
}

export function LatestVerification({ detail, tool, openLink, report, onTaskChanged, reviewDraft, saveReviewDraft }:
  Pick<DetailProps, "detail" | "tool" | "openLink" | "report" | "onTaskChanged" | "reviewDraft" | "saveReviewDraft">) {
  const { t } = useI18n();
  const { task, latest_verification: latest } = detail;
  if (!latest?.verification) return null;
  return <section className="detail-section latest-verification" data-passed={passed(latest) ? "true" : "false"}>
    <div className="section-heading">
      <h3>{t("Latest verification")}</h3>
      <span className={passed(latest) ? "check-result" : "check-result failed"}>
        {passed(latest) ? <CheckIcon className="icon icon-xs" /> : <CloseIcon className="icon icon-xs" />}
        <span>{t(passed(latest) ? "Passed" : "Failed")}</span>
      </span>
    </div>
    <EventMeta event={latest} />
    {(separateCriteria(detail) || (latest.verification_brief && (latest.verification_brief.title !== task.title ||
      latest.verification_brief.description !== detail.raw_description))) &&
      <p className="muted">{t("The task has changed. This result applies to the snapshot below.")}</p>}
    <Verification event={latest} />
    {task.status === "in_review" &&
      <DraftSlot key={latest.id} id={"review:" + task.id + ":" + latest.id}>
        <Review id={task.id} verification={latest} tool={tool} openLink={openLink} report={report} after={onTaskChanged}
          draft={reviewDraft} saveDraft={saveReviewDraft} />
      </DraftSlot>}
  </section>;
}

export function TaskDetailsPage({ plan, detail, today, tool, openLink, report, back, onEdit, onAddSubtask, editorHasDraft, onOpenTask, onOpenDefect,
  actionPending, onActionPendingChange, onTaskLeftList, onTaskChanged,
  view, paging, onViewChanged, onLoadPage, reviewDraft, saveReviewDraft }: DetailProps) {
  const { t, diagnostic } = useI18n();
  const { task, relations, latest_verification: latest, latest_return: latestReturn, latest_release: latestRelease,
    active_claim_event_id: activeClaim } = detail;
  const separatedCriteria = separateCriteria(detail);
  const handoff = useHandoff(tool);
  const { options } = useAgent();
  const [opening, setOpening] = useState(false);
  const [moving, setMoving] = useState(false);
  const [moveError, setMoveError] = useState<{ revision: number; message: string }>();
  const [detailAction, setDetailAction] = useState<ArchiveSelection | number | null>(null);
  const archived = Boolean(task.archived_at);
  const archiveSelection = detailAction !== null && typeof detailAction === "object" &&
    (archived ? detailAction.action !== "archive" : detailAction.action === "archive") ? detailAction : null;
  const releasing = activeClaim !== undefined && detailAction === activeClaim;
  const blocked = relations.prerequisites.some((prerequisite) => prerequisite.status !== "done");
  const canDelegate = task.status === "ready" && !task.context.session_url;
  const personal = isPersonalWork(task);
  const actions = availableActions(task);
  const chatUrl = task.context.session_url;
  const activeReturn = latestReturn && task.status !== "done" &&
    (!latest || latestReturn.id > latest.id) && (!latestRelease || latestReturn.id > latestRelease.id);
  const activeRelease = latestRelease && task.status === "ready" && (!latestReturn || latestRelease.id > latestReturn.id);
  const defectId = task.defect_id;
  const hasContext = Boolean(task.project || task.source || defectId || Object.values(task.context).some(Boolean));
  const heading = useRef<HTMLHeadingElement>(null);
  useLayoutEffect(() => { heading.current?.focus({ preventScroll: true }); }, []);

  async function advance(action: TaskAction) {
    setMoving(true);
    setMoveError(undefined);
    try {
      await tool("ui_advance_task", { task_id: task.id, expected_revision: task.edit_revision, action });
      await onTaskChanged();
    } catch (cause) {
      setMoveError({ revision: task.edit_revision, message: errorMessage(cause) });
    } finally {
      setMoving(false);
    }
  }

  async function delegate() {
    setOpening(true);
    report("");
    try {
      await handoff.start(task);
    } catch (cause) {
      report(errorMessage(cause));
    } finally {
      setOpening(false);
    }
  }

  return (
    <AppPage id="task-detail-page" title={task.title} titleRef={heading} back={{ ...back, disabled: actionPending }}
      meta={<div className="detail-status">
        <span className="task-id">#{task.id}</span>
        <span className="task-status" data-status={task.archived_at ? "archived" : task.status}>
          <span className="status-dot" aria-hidden />
          <span>{task.archived_at ? t("Archived") : t(lanes.find(([key]) => key === task.status)![1])}</span>
        </span>
        {personal && <span className="card-chip card-agent">{t("Personal")}</span>}
        {blocked && <span className="card-chip blocked-chip">{t("Blocked")}</span>}
        <span className="card-chip card-priority" data-priority={task.priority}>{t(priorityLabels[task.priority ?? "normal"])}</span>
        <TaskTags tags={task.tags} />
        {task.planned_date && <PlannedDate date={task.planned_date} today={today} />}
        {task.due_date && <Deadline date={task.due_date} today={today} completed={task.status === "done"} />}
        {task.archived_at && <span className="detail-meta"><Time timestamp={task.archived_at} /></span>}
      </div>}
      actions={<>
        {!archived && task.status !== "done" && <PlanButton task={task} today={today}
          controls={{ ...plan, pending: plan.pending || moving || opening || editorHasDraft }} />}
        {activeClaim !== undefined && task.agent && <button id="release-claim" type="button" className="danger"
          aria-expanded={releasing} aria-controls={releasing ? "release-claim-panel" : undefined} disabled={actionPending}
          onClick={() => setDetailAction(releasing ? null : activeClaim)}>
          <UndoIcon />
          <span>{t("Release claim")}</span>
        </button>}
        {task.status === "done" && <ArchiveTaskButtons archived={archived} selection={archiveSelection}
          pending={actionPending} onSelect={(action) => setDetailAction(action ? { action, revision: task.edit_revision } : null)} />}
        {actions.map((action) => <button key={action} type="button"
          className={action === "complete" || (action === "start" && task.status === "planned") ? "primary" : undefined}
          disabled={actionPending || moving || opening || (blocked && action === "start")}
          onClick={() => void advance(action)}>{t(taskActionLabels[action])}</button>)}
        {canDelegate && <div className="actions agent-handoff">
          <Choice label={t("Agent")} value={handoff.selected.value} options={options} onChange={handoff.select} />
          <button type="button" className="primary" onClick={() => void delegate()}
            disabled={actionPending || blocked || moving || opening}>
            <PlayIcon /><span>{t("Hand off to agent")}</span>
          </button>
        </div>}
        {!task.archived_at && <button id="edit-task" type="button" disabled={moving || actionPending || editorHasDraft} onClick={onEdit}>
          <EditIcon />
          <span>{t("Edit task")}</span>
        </button>}
      </>}>
      {task.status === "done" && archiveSelection &&
        <ArchiveTaskConfirmation key={archiveSelection.action} selection={archiveSelection} task={task} tool={tool}
          pending={actionPending} onPendingChange={onActionPendingChange} onClose={() => setDetailAction(null)}
          after={() => onTaskLeftList(task.id)} report={report} />}
      {releasing && task.agent && <DraftSlot key={activeClaim} id={"release:" + task.id + ":" + activeClaim}>
        <ReleaseClaim taskId={task.id} claimEventId={activeClaim} agent={task.agent}
          tool={tool} openLink={openLink} pending={actionPending} onPendingChange={onActionPendingChange}
          onClose={() => setDetailAction(null)} after={onTaskChanged} report={report} />
      </DraftSlot>}
      {moveError?.revision === task.edit_revision && <p className="error task-move-error" role="alert">{diagnostic(moveError.message)}</p>}
      {canDelegate && <HandoffNotice task={task} result={handoff.result} />}
      <LinkArea openLink={openLink} report={report}>
        <div className="detail-layout">
          <div className="detail-main">
            {detail.requirements_change && <p className="muted" role="status">
              {t("Requirements changed during this claim. The Agent must check the updated task before submitting.")}
            </p>}
            {activeReturn && (
              <Feedback event={latestReturn} title={t("Latest return feedback")}>
                {task.status === "ready" && !blocked && chatUrl &&
                  <ContinueSession key={latestReturn.id} taskId={task.id} returnId={latestReturn.id} chatUrl={chatUrl}
                    tool={tool} report={report} />}
              </Feedback>
            )}
            {activeRelease && <Feedback event={latestRelease} title={t("Latest release reason")} />}
            {task.description && <section className="detail-section">
              <h3>{t("Task description")}</h3>
              <Markdown html={task.description} />
            </section>}
            <AttachmentList files={detail.attachments} tool={tool} owner="task" />
            {separatedCriteria && task.criteria.length > 0 && <section className="detail-section">
              <h3>{t("Acceptance criteria")}</h3>
              <ol>{task.criteria.map((text, index) => <li key={index}>
                <CriterionText text={text} html={detail.criteria_html?.[index]} />
              </li>)}</ol>
            </section>}
            <TaskPlanning key={JSON.stringify(detail.recurrence)} detail={detail} today={today} tool={tool}
              pending={actionPending || moving} setPending={onActionPendingChange} after={onTaskChanged} report={report} />
            <TaskRelationships task={task} relations={relations} tool={tool} onOpenTask={onOpenTask}
              onAddSubtask={onAddSubtask} editorHasDraft={editorHasDraft} onTaskChanged={onTaskChanged} report={report} />
            <LatestVerification detail={detail} tool={tool} openLink={openLink} report={report} onTaskChanged={onTaskChanged}
              reviewDraft={reviewDraft} saveReviewDraft={saveReviewDraft} />
            {latest?.verification &&
              <EarlierVerifications history={detail.earlier_verifications} view={view} paging={paging}
                onViewChanged={onViewChanged} onLoadPage={onLoadPage} />}
            <EditHistory key={task.id + ":" + task.edit_revision} tool={tool} target={{ task: task.id }} />
          </div>
          <aside className="detail-sidebar">
            {hasContext && <section className="detail-section context-card">
              <h3>{t("Project and links")}</h3>
              <dl className="task-context">
                {defectId !== undefined && <div className="context-row" data-field="defect">
                  <dt>{t("Source defect")}</dt>
                  <dd><button type="button" onClick={() => onOpenDefect(defectId)}>
                    {t("Open defect {defect}", { defect: `#${defectId}` })}
                  </button></dd>
                </div>}
                {task.source && <div className="context-row" data-field="source"><dt>{t("Source")}</dt><dd>
                  <a className="task-source" href={task.source.url} title={task.source.url}>{t(sourceLabels[task.source.kind])}</a>
                </dd></div>}
                {task.project && (
                  <>
                    <div className="context-row" data-field="project">
                      <dt>{t("Project")}</dt>
                      <dd>{task.project.name}</dd>
                    </div>
                    {task.project.repository && (
                      <div className="context-row" data-field="repository">
                        <dt>{t("Repository")}</dt>
                        <dd>
                          {/^https?:\/\//i.test(task.project.repository)
                            ? <a href={task.project.repository} title={task.project.repository}>{task.project.repository}</a>
                            : task.project.repository}
                        </dd>
                      </div>
                    )}
                    {task.project.default_branch && !task.context.branch && (
                      <div className="context-row" data-field="branch">
                        <dt>{t("Branch")}</dt>
                        <dd className="branch-with-default">
                          <span>{task.project.default_branch}</span>
                          <span className="default-tag">{t("Default")}</span>
                        </dd>
                      </div>
                    )}
                    {task.project.notes && (
                      <div className="context-row" data-field="project_notes">
                        <dt>{t("Project notes")}</dt>
                        <dd className="project-notes-text">{task.project.notes}</dd>
                      </div>
                    )}
                  </>
                )}
                {contextFields.map(([key, label]) => {
                  const value = task.context[key];
                  if (!value) return null;
                  const href = /^(https?:\/\/|codex:\/\/threads\/)/i.test(value) ? value : null;
                  const linkText = key === "session_url" ? t("Open agent session") : value;
                  return <div className="context-row" data-field={key} key={key}><dt>{t(label)}</dt><dd>{href ? <a href={href} title={value}>{linkText}</a> : value}</dd></div>;
                })}
              </dl>
            </section>}
            {[{ event: latestReturn, visible: activeReturn, title: t("Latest return feedback") },
              { event: latestRelease, visible: activeRelease, title: t("Latest release reason") }].map(({ event, visible, title }) =>
                event && !visible && <details key={event.id} className="historical-feedback">
                  <summary>{title}</summary>
                  <EventMeta event={event} />
                  <Markdown html={event.note} />
                </details>)}
            <Activity events={detail.events} activeClaim={activeClaim} hasSource={!!task.source}
              paging={paging} onLoadPage={onLoadPage} />
          </aside>
        </div>
      </LinkArea>
    </AppPage>
  );
}
