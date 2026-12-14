import { AgentProgress, agentStateLabels } from "./agent-activity";
import { EvidenceDelta, FeedbackComparison } from "./round-comparison";
import { copyInstructions, HandoffNotice, PreparationPrompt, useAgent, useHandoff } from "./agents";
import { ComposerContext, QuoteButton, TaskCommentForm, TaskCommentItem, excerpt, type Composer } from "./task-comments";
import { TaskTags } from "./task-tags";
import { DraftSlot, useDraftForm, useInitialDraft } from "./drafts";
import { timeline, type TimelineDetail } from "./task-timeline";
import { EditRecord } from "./edit-history";
import { AttachmentList } from "./attachments";
import { useId, useLayoutEffect, useMemo, useRef, useState, type FormEvent, type ReactNode } from "react";
import { PlanButton, type PlanControls } from "./cards";
import { contextLink, Choice, Deadline, LinkArea, Markdown, PlannedDate, Time } from "./controls";
import { ArchiveTaskButtons, ArchiveTaskConfirmation, CancelTask, ReleaseClaim, TransferAgent, type ArchiveSelection } from "./detail-action";
import { MarkdownField } from "./markdown-field";
import { AppPage } from "./page";
import { DeliveryRecords, type DeliveryEditor } from "./delivery-records";
import { TaskGitLinks } from "./task-git-links";
import { TaskPlanning } from "./task-planning";
import { TaskRelationships } from "./task-relationships";
import { useI18n, type Message } from "./i18n";
import { CheckIcon, ChevronDownIcon, CloseIcon, EditIcon, PlayIcon, ReturnIcon, UndoIcon } from "./icons";
import {
  contextFields, errorMessage, isPersonalWork, isClosed, taskStatusLabel, priorityLabels, queueLabels, sourceLabels, type QueueKind,
  type CheckOutcome, type ActivitySource, type TimelineFilter, type DetailView, type Event, type OpenLink, type Page,
  type ReviewDraft, type TaskAction, type TaskDetail, type Tool,
} from "./contract";

export type DetailPage = ActivitySource | "history";

interface DetailProps {
  plan: PlanControls;
  today: string;
  tool: Tool;
  openLink: OpenLink;
  report: (message: string) => void;
  detail: TimelineDetail;
  view: DetailView;
  paging: DetailPage | null;
  onViewChanged: (change: Partial<DetailView>) => void;
  onLoadPage: (kind: DetailPage) => void;
  reviewDraft?: ReviewDraft;
  saveReviewDraft: (draft: ReviewDraft) => void;
  queueKind?: QueueKind;
  back: { label: string; onClick: () => void };
  onEdit: () => void;
  onAddSubtask: () => void;
  editorHasDraft: boolean;
  onOpenTask: (id: number) => void;
  onOpenDefect: (id: number) => void;
  actionPending: boolean;
  onActionPendingChange: (pending: boolean) => void;
  onTaskLeftList: (id: number) => Promise<void>;
  onTaskChanged: (resolved?: QueueKind) => Promise<void>;
}

export const outcomeLabels = {
  passed: "Passed", failed: "Failed", not_run: "Not run", blocked: "Blocked",
} as const satisfies Record<CheckOutcome, Message>;

function Outcome({ outcome, individual = false }: { outcome: CheckOutcome; individual?: boolean }) {
  const { t } = useI18n();
  const label = individual && outcome === "passed" ? "Pass" : individual && outcome === "failed" ? "Fail" : outcomeLabels[outcome];
  return <span className={"check-result " + outcome}>
    {outcome === "passed" && <CheckIcon className="icon icon-xs" />}
    {outcome === "failed" && <CloseIcon className="icon icon-xs" />}
    <span>{t(label)}</span>
  </span>;
}

function Evidence({ references, sources, added }: { references: string[]; sources: string[]; added?: number[] }) {
  const { t } = useI18n();
  const expected = new Set<string>();
  const links = new Map<string, string>();
  const parser = new DOMParser();
  function extract(html: string) {
    if (!html.includes("<a ")) return [];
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
      {references.map((html, index) => <div key={index}>
        {added?.includes(index + 1) && <span className="round-badge">{t("Added this round")}</span>}
        <Markdown html={html} />
      </div>)}
      {links.size > 0 && <ul>{Array.from(links, ([url, label]) => <li key={url}><a href={url}>{label}</a></li>)}</ul>}
    </section>
  );
}

function CriterionText({ text, html }: { text: string; html?: string }) {
  return html ? <Markdown html={html} inline /> : text;
}

function RequirementsSnapshot({ event }: { event: Event }) {
  const { t } = useI18n();
  const start = event.execution_snapshot;
  const brief = start ?? event.verification_brief;
  const description = start ? event.execution_description_html : event.verification_description_html;
  const criteria = start?.criteria ?? event.verification_criteria ?? [];
  const rendered = start ? event.execution_criteria_html : event.verification_criteria_html;
  return <details className="verification-snapshot">
    <summary>{t(start ? "Execution snapshot" : "Verification snapshot")}</summary>
    {brief ? <>
      <strong>{brief.title}</strong>
      {description && <Markdown html={description} />}
    </> : <p className="muted">{t("Only the criteria were recorded for this earlier verification.")}</p>}
    {criteria.length > 0 && <ol>{criteria.map((text, index) => <li key={index}>
      <CriterionText text={text} html={rendered?.[index]} />
    </li>)}</ol>}
  </details>;
}

function Verification({ event, criterion, deliveryEditor, taskId, tool, comparison }: {
  comparison?: TaskDetail["comparison"];
  taskId: number; tool: Tool;
  event: Event; criterion?: string; deliveryEditor?: DeliveryEditor;
}) {
  const { t } = useI18n();
  if (!event.verification) return null;
  const criteria = event.verification_criteria ?? [];
  const deliveryNotes = Object.values(event.delivery_notes_html ?? {}).flatMap(notes =>
    [...notes.dependencies, ...notes.outstanding_issues]);
  const checks = event.verification.checks.map(check => "criteria" in check ? check : {
    criteria: [check.criterion], outcome: check.passed ? "passed" as const : "failed" as const, evidence: check.evidence,
  }).filter(check => !criterion || check.criteria.some(number => criteria[number - 1] === criterion));
  return (
    <div className="verification">
      <Markdown html={event.note} />
      {comparison === undefined && event.verification.responses?.map(response =>
        <details key={response.item} className="verification-snapshot">
          <summary>{t("Return #{id} · feedback {item}", { id: response.return_id, item: response.item })}
            {" · "}{t(response.addressed ? "Agent reports addressed" : "Still open")}
            {response.criterion && " · " + t("Criterion {number}", { number: response.criterion })}</summary>
          <Markdown html={response.note} />
        </details>)}
      {([["Changed files", event.verification.files, comparison?.added_files],
        ["Git commits", event.verification.commits, comparison?.added_commits],
        ["Test results", event.tests_html, comparison?.added_tests]] as const).map(([label, entries, added]) => entries?.length ?
        <section key={label} className="change-summary"><h3>{t(label)}</h3>
          <ul>{entries.map((line, index) => <li key={index}>
            {added?.includes(index + 1) && <span className="round-badge">{t("Added this round")}</span>}
            {label === "Test results" ? <Markdown html={line} /> : <code>{line}</code>}
          </li>)}</ul>
        </section> : null)}
      {event.verification.deliveries?.length ? <DeliveryRecords key={event.id} taskId={taskId} tool={tool} event={event}
        editor={deliveryEditor} deliveries={event.verification.deliveries} /> : null}
      <RequirementsSnapshot event={event} />
      <ol className="verification-checks">
        {checks.map((check) => (
          <li className="verification-check" data-outcome={check.outcome} key={check.criteria[0]} value={check.criteria[0]}>
            <div className="check-heading">
              <div className="check-criteria">
                {check.criteria.map(number => <div className="check-title-row" key={number}>
                  <span className="check-number">{number}</span>
                  <div className="check-criterion">
                    <EvidenceDelta comparison={comparison} number={number} />
                    {event.verification?.defect_retest?.criterion === number &&
                      <strong className="round-badge">{t("Retested defect #{id}", { id: event.verification.defect_retest.defect_id })}</strong>}
                    <CriterionText text={criteria[number - 1] ?? t("Criterion {number}", { number })}
                      html={event.verification_criteria_html?.[number - 1]} />
                  </div>
                </div>)}
              </div>
              <Outcome outcome={check.outcome} individual />
            </div>
            <Markdown html={check.evidence} className="check-evidence" />
            {comparison?.previous_evidence.map(previous => {
              const matched = previous.current_criteria.filter(n => check.criteria.includes(n));
              return matched.length > 0 && <details key={matched[0]} className="verification-snapshot">
                <summary>{t("Previous evidence · {criteria}", { criteria: matched.map(n => "#" + n).join(", ") })}
                  {" · "}{t(outcomeLabels[previous.outcome])}</summary>
                <Markdown html={previous.evidence} />
              </details>;
            })}
          </li>
        ))}
      </ol>
      <Evidence added={comparison?.added_references} references={event.verification.references} sources={[event.note, ...checks.map((check) => check.evidence),
        ...(event.tests_html ?? []), ...deliveryNotes]} />
    </div>
  );
}

function EarlierVerifications({ history, view, paging, onViewChanged, onLoadPage, taskId, tool }: {
  taskId: number; tool: Tool;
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
            <Verification event={event} taskId={taskId} tool={tool} criterion={criterion} />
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
  canceled: "Canceled", reopened: "Task reopened",
};

function EventActor({ event }: { event: Event }) {
  const { t } = useI18n();
  if (["claimed", "progress", "agent_verification"].includes(event.kind))
    return t("Agent") + " · " + event.actor;
  return event.actor === "Human" ? t("Human") : event.actor;
}

export function availableActions(task: TaskDetail["task"]) {
  const actions: TaskAction[] = [];
  if (task.in_inbox) actions.push("plan");
  if (task.status === "planned") actions.push("mark_ready", "start");
  if (task.status === "ready") actions.push("plan", "start");
  if (task.status === "in_progress" && isPersonalWork(task)) actions.push("complete");
  return actions;
}

export const taskActionLabels = {
  plan: "Move to planning", mark_ready: "Mark ready", start: "Start myself", complete: "Mark complete",
} as const satisfies Record<TaskAction, Message>;

function EventMeta({ event }: { event: Event }) {
  const { t } = useI18n();
  const label = activityLabels[event.kind];
  return <p className="detail-meta"><EventActor event={event} /> · <Time timestamp={event.created_at} />
    <QuoteButton source={() => ({ target: { event: event.id }, actor: event.actor, created_at: event.created_at,
      excerpt: excerpt(event.note) || (label ? t(label) : event.kind) })} />
  </p>;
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

const timelineFilters = [
  ["all", "All activity"], ["events", "Activity"], ["edits", "Edit history"], ["comments", "Comments"],
] as const satisfies ReadonlyArray<readonly [TimelineFilter, Message]>;

function Activity({ detail, tool, view, onViewChanged, paging, onLoadPage, onTaskChanged, report }:
  Pick<DetailProps, "detail" | "tool" | "view" | "onViewChanged" | "paging" | "onLoadPage" | "onTaskChanged" | "report">) {
  const { t, diagnostic } = useI18n();
  const filter = view.timelineFilter;
  const { edits, events, comments } = detail;
  const result = useMemo(() => "error" in edits ? edits : timeline({ edits, events, comments }, filter),
    [edits, events, comments, filter]);
  if ("error" in result) return <section className="activity">
    <h3>{t("Task timeline")}</h3>
    <p className="error" role="alert">{t("Could not load edit history.")} {diagnostic(result.error)}</p>
    <button type="button" onClick={() => void onTaskChanged().catch(cause => report(errorMessage(cause)))}>{t("Retry")}</button>
  </section>;
  const { items, more } = result;
  const activeClaim = detail.active_claim_event_id;
  const recentProgress = activeClaim === undefined ? undefined :
    detail.events.items.find(event => event.kind === "progress" && event.id > activeClaim);
  return (
    <section className="activity">
      <div className="timeline-heading">
        <h3>{t("Task timeline")}</h3>
        <div role="group" aria-label={t("Filter activity")}>
          {timelineFilters.map(([value, label]) => <button key={value} type="button" className="compact-button"
            aria-pressed={filter === value} onClick={() => onViewChanged({ timelineFilter: value })}>{t(label)}</button>)}
        </div>
      </div>
      {!items.length && <p className="muted">{t("No matching activity.")}</p>}
      <ol className="activity-timeline" role="list">
        {items.map(({ source, item }) => {
          const key = source + ":" + item.id;
          if (source === "comments") return <li className="timeline-event" data-kind="comment" key={key}>
            <TaskCommentItem comment={item} tool={tool} />
          </li>;
          if (source === "edits") return <li className="timeline-event" data-kind="edit" key={key}>
            <strong>{t("Task edited")}</strong>
            <EditRecord edit={item} collapsible />
          </li>;
          const event = item;
          const label = activityLabels[event.kind];
          return (
            <li className="timeline-event" data-kind={event.kind}
              data-outcome={event.verification_outcome} key={key}>
              <strong>{event.verification_outcome ? `${t("Agent verification")} · ${t(outcomeLabels[event.verification_outcome])}` :
                event.progress_state && event.progress_state !== "running" ? t(agentStateLabels[event.progress_state]) :
                event.kind === "marked_ready" && event.note ? t("Approved execution plan") :
                label ? t(label) : event.kind.replaceAll("_", " ")}</strong>
              <EventMeta event={event} />
              {event.execution_snapshot && <RequirementsSnapshot event={event} />}
              {event.verification
                ? <details><summary>{t("Checks and evidence")}</summary><Verification event={event} taskId={detail.task.id} tool={tool} /></details>
                : event.kind === "created" ? <p>{t(detail.task.source ? "Task created from a source link." : "Task created.")}</p>
                : event.note && (event === recentProgress || event.kind === "canceled" || event.kind === "marked_ready" ? <Markdown html={event.note} /> :
                  <details><summary>{t("View note")}</summary><Markdown html={event.note} /></details>)}
            </li>
          );
        })}
      </ol>
      {more && <button type="button" onClick={() => onLoadPage(more)} disabled={paging !== null}>
        {t(paging === more ? "Loading…" : filter === "comments" ? "Older comments" :
          filter === "edits" ? "Load earlier edits" : "Older activity")}
      </button>}
    </section>
  );
}

function Review({ id, verification, tool, openLink, report, after, draft, saveDraft, canCloseDefect }: {
  canCloseDefect: boolean;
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
    const decision = origin.value;
    if (decision !== "approve" && decision !== "approve_and_close" && decision !== "return") return;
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
        {canCloseDefect && <button type="submit" value="approve_and_close" disabled={pending || auto.blocked}>
          <CheckIcon /><span>{t("Approve and close defect")}</span>
        </button>}
        <button type="submit" value="return" className="danger return-button" disabled={pending || auto.blocked}>
          <ReturnIcon />
          <span>{t("Return")}</span>
        </button>
      </div>
    </form>
  );
}

function ContinueSession({ detail, chatUrl, tool, report }: {
  detail: TaskDetail; chatUrl: string; tool: Tool; report: DetailProps["report"];
}) {
  const { t } = useI18n();
  const [opening, setOpening] = useState(false);
  const [opened, setOpened] = useState(false);
  const [copied, setCopied] = useState(false);
  const native = chatUrl.startsWith("codex://threads/");
  const promptId = useId();
  const { task, active_claim_event_id: claim, latest_return: returned } = detail;
  const prompt = [
    t("Resume Signoff Board task #{task}. Use get_task to verify this session, edit_revision {revision} and latest event #{event}. Stop if anything differs.",
      { task: task.id, revision: task.edit_revision, event: detail.events.items[0].id }),
    claim === undefined
      ? t("Confirm Ready, no blockers and no reserved transfer. Use claim_task with a fresh UUID v4.")
      : t("Continue only with your existing claim for active_claim_event_id {claim}. Stop if you no longer have that claim.", { claim }),
    t("Read feedback, progress, handoff comments, Git context and evidence. Report with update_progress and verify all current criteria."),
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
        <span>{t(opening ? "Opening Codex…" : returned && !claim ? "Continue fixing" : "Resume session")}</span>
      </button>
      {opened && <p className="muted" role="status">{t("Review and send the draft in Codex.")}</p>}</>}
      {!native && <div className="actions">
        <button type="button" onClick={async () => setCopied(await copyInstructions(prompt))}>{t("Copy resume instructions")}</button>
        <a href={chatUrl}>{t("Open agent session")}</a>
      </div>}
      {copied && <p className="muted" role="status">{t("Copied. Paste into the agent chat.")}</p>}
      <details open={!native && !copied}>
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

export function LatestVerification({ detail, tool, openLink, report, onTaskChanged, reviewDraft, saveReviewDraft, deliveryEditor }:
  Pick<DetailProps, "tool" | "openLink" | "report" | "onTaskChanged" | "reviewDraft" | "saveReviewDraft"> & { detail: TaskDetail; deliveryEditor?: DeliveryEditor }) {
  const { t } = useI18n();
  const { task, latest_verification: latest } = detail;
  if (!latest?.verification || !latest.verification_outcome) return null;
  return <section className="detail-section latest-verification" data-outcome={latest.verification_outcome}>
    <div className="section-heading">
      <h3>{t("Latest verification")}</h3>
      <Outcome outcome={latest.verification_outcome} />
    </div>
    <EventMeta event={latest} />
    {(separateCriteria(detail) || (latest.verification_brief && (latest.verification_brief.title !== task.title ||
      latest.verification_brief.description !== detail.raw_description))) &&
      <p className="muted">{t("The task has changed. This result applies to the snapshot below.")}</p>}
    <FeedbackComparison detail={detail} event={latest} />
    <Verification event={latest} comparison={detail.comparison} taskId={task.id} tool={tool} deliveryEditor={deliveryEditor} />
    {task.status === "in_review" &&
      <DraftSlot key={latest.id} id={"review:" + task.id + ":" + latest.id}>
        {task.defect_id && <p className="muted">{t(detail.can_close_defect
          ? "Approve alone leaves the defect awaiting verification. Close it only after checking the retest evidence."
          : "No current retest for this defect. Approval leaves it awaiting verification.")}</p>}
        <Review canCloseDefect={detail.can_close_defect} id={task.id} verification={latest} tool={tool} openLink={openLink} report={report} after={onTaskChanged}
          draft={reviewDraft} saveDraft={saveReviewDraft} />
      </DraftSlot>}
  </section>;
}

export function TaskDetailsPage({ plan, detail, today, tool, openLink, report, back, onEdit, onAddSubtask, editorHasDraft, onOpenTask, onOpenDefect,
  queueKind, actionPending, onActionPendingChange, onTaskLeftList, onTaskChanged,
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
  const [detailAction, setDetailAction] = useState<ArchiveSelection | number | "cancel" | "transfer" | null>(null);
  const [composer, setComposer] = useState<Composer | null>(null);
  const archived = Boolean(task.archived_at);
  const closed = isClosed(task.status);
  const archiveSelection = detailAction !== null && typeof detailAction === "object" &&
    (archived ? detailAction.action !== "archive" : detailAction.action === "archive") ? detailAction : null;
  const canceling = !closed && detailAction === "cancel";
  const eventId = detail.events.items[0]?.id ?? null;
  const releasing = activeClaim !== undefined && detailAction === activeClaim;
  const blocked = relations.prerequisites.some((prerequisite) => prerequisite.status !== "done");
  const canDelegate = task.status === "ready" && !task.context.session_url && !task.requires_launch_id;
  const canTransfer = !archived && (activeClaim !== undefined || task.status === "ready" &&
    (!!task.context.session_url || detail.agent_activity?.state === "waiting_start"));
  const transferring = canTransfer && detailAction === "transfer";
  const personal = isPersonalWork(task);
  const actions = availableActions(task);
  const chatUrl = task.context.session_url;
  const activeReturn = latestReturn && !closed &&
    (!latest || latestReturn.id > latest.id) && (!latestRelease || latestReturn.id > latestRelease.id);
  const activeRelease = latestRelease && task.status === "ready" && (!latestReturn || latestRelease.id > latestReturn.id);
  const defectId = task.defect_id;
  const hasContext = Boolean(task.project || task.source || defectId || Object.values(task.context).some(Boolean));
  const heading = useRef<HTMLHeadingElement>(null);
  useLayoutEffect(() => { heading.current?.focus({ preventScroll: true }); }, []);

  async function advance(action: TaskAction | "reopen") {
    setMoving(true);
    setMoveError(undefined);
    try {
      await tool("ui_advance_task", { task_id: task.id, expected_revision: task.edit_revision, action });
      setDetailAction(null);
      await onTaskChanged(task.status === "ready" ? "interrupted" : undefined);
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
      await onTaskChanged();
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
        {(queueKind === "proposal" || (queueKind === "review" && task.status === "in_review")) &&
          <span className="card-chip">{t(queueLabels[queueKind])}</span>}
        <span className="task-status" data-status={task.archived_at ? "archived" : task.status}>
          <span className="status-dot" aria-hidden />
          <span>{t(taskStatusLabel(task, archived))}</span>
        </span>
        {task.agent && <span className="card-chip card-agent">{task.agent}</span>}
        {personal && <span className="card-chip card-agent">{t("Personal")}</span>}
        {blocked && <span className="card-chip blocked-chip">{t("Blocked")}</span>}
        <span className="card-chip card-priority" data-priority={task.priority}>{t(priorityLabels[task.priority ?? "normal"])}</span>
        <TaskTags tags={task.tags} />
        {task.planned_date && <PlannedDate date={task.planned_date} today={today} />}
        {task.due_date && <Deadline date={task.due_date} today={today} closed={closed} />}
        {task.archived_at && <span className="detail-meta"><Time timestamp={task.archived_at} /></span>}
      </div>}
      actions={<>
        {!closed && <PlanButton task={task} today={today}
          controls={{ ...plan, pending: plan.pending || moving || opening || editorHasDraft }} />}
        {canTransfer && <button id="transfer-agent" type="button" aria-expanded={transferring}
          aria-controls={transferring ? "transfer-agent-panel" : undefined} disabled={actionPending || moving || opening || blocked || editorHasDraft}
          onClick={() => setDetailAction(transferring ? null : "transfer")}>
          <ReturnIcon /><span>{t("Transfer to another agent")}</span>
        </button>}
        {activeClaim !== undefined && task.agent && <button id="release-claim" type="button" className="danger"
          aria-expanded={releasing} aria-controls={releasing ? "release-claim-panel" : undefined} disabled={actionPending}
          onClick={() => setDetailAction(releasing ? null : activeClaim)}>
          <UndoIcon />
          <span>{t("Release claim")}</span>
        </button>}
        {!closed && <button type="button" className="danger"
          aria-expanded={canceling} aria-controls={canceling ? "cancel-task-panel" : undefined}
          disabled={actionPending || moving || opening} onClick={() => setDetailAction(canceling ? null : "cancel")}>
          <CloseIcon /><span>{t("Cancel task")}</span>
        </button>}
        {!archived && task.status === "done" && defectId === undefined && <button type="button"
          disabled={actionPending || moving} onClick={() => void advance("reopen")}>
          <UndoIcon /><span>{t("Reopen task")}</span>
        </button>}
        {closed && <ArchiveTaskButtons task={task} selection={archiveSelection}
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
      {canceling && <DraftSlot key={task.id} id={"cancel:" + task.id} base={task.edit_revision + ":" + eventId}>
        <CancelTask task={task} eventId={eventId} tool={tool} openLink={openLink}
          pending={actionPending || moving || opening} onPendingChange={onActionPendingChange}
          onClose={() => setDetailAction(null)} report={report}
          after={() => queueKind ? onTaskChanged(queueKind) : onTaskLeftList(task.id)} />
      </DraftSlot>}
      {closed && archiveSelection &&
        <ArchiveTaskConfirmation key={archiveSelection.action} selection={archiveSelection} task={task} tool={tool}
          pending={actionPending} onPendingChange={onActionPendingChange} onClose={() => setDetailAction(null)}
          after={() => onTaskLeftList(task.id)} report={report} />}
      {transferring && eventId !== null && <DraftSlot key={task.id} id={"transfer:" + task.id} base={task.edit_revision + ":" + eventId}>
        <TransferAgent task={task} claim={activeClaim} eventId={eventId} handoff={handoff} tool={tool} openLink={openLink}
          pending={actionPending || moving || opening || blocked} onPendingChange={onActionPendingChange}
          onClose={() => setDetailAction(null)} after={() => onTaskChanged()} report={report} />
      </DraftSlot>}
      {releasing && task.agent && <DraftSlot key={activeClaim} id={"release:" + task.id + ":" + activeClaim}>
        <ReleaseClaim taskId={task.id} claimEventId={activeClaim} agent={task.agent}
          tool={tool} openLink={openLink} pending={actionPending} onPendingChange={onActionPendingChange}
          onClose={() => setDetailAction(null)} after={() => onTaskChanged(queueKind === "proposal" ? undefined : queueKind)} report={report} />
      </DraftSlot>}
      {moveError?.revision === task.edit_revision && <p className="error task-move-error" role="alert">{diagnostic(moveError.message)}</p>}
      {task.status === "planned" && !archived &&
        <PreparationPrompt kind="task" item={task} disabled={actionPending || moving || opening} />}
      {task.status === "ready" && <HandoffNotice task={task} result={handoff.result} />}
      <LinkArea openLink={openLink} report={report}>
        <ComposerContext.Provider value={archived ? null : composer}>
        <div className="detail-layout">
          <div className="detail-main">
            {detail.requirements_change && <p className="muted" role="status">
              {t("Requirements changed during this claim. The Agent must check the updated task before submitting.")}
            </p>}
            {activeReturn && <Feedback event={latestReturn} title={t("Latest return feedback")} />}
            {activeRelease && <Feedback event={latestRelease} title={t("Latest release reason")} />}
            <AgentProgress detail={detail} />
            {chatUrl && !blocked && !task.requires_launch_id && eventId !== null && (task.status === "ready" || activeClaim !== undefined) &&
              <section className="detail-section">
                <h3>{t("Resume session")}</h3>
                <ContinueSession key={task.edit_revision + ":" + eventId} detail={detail} chatUrl={chatUrl} tool={tool} report={report} />
              </section>}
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
            <TaskGitLinks key={JSON.stringify([task.id,task.project?.id,task.project?.repository,task.edit_revision])}
              detail={detail} tool={tool} pending={actionPending || moving || editorHasDraft} onOpenTask={onOpenTask}
              setPending={onActionPendingChange} after={onTaskChanged} />
            <TaskPlanning key={JSON.stringify(detail.recurrence)} detail={detail} today={today} tool={tool}
              pending={actionPending || moving} setPending={onActionPendingChange} after={onTaskChanged} report={report} />
            <TaskRelationships task={task} relations={relations} tool={tool} onOpenTask={onOpenTask}
              onAddSubtask={onAddSubtask} editorHasDraft={editorHasDraft} onTaskChanged={onTaskChanged} report={report} />
            <LatestVerification detail={detail} tool={tool} openLink={openLink} report={report} onTaskChanged={() => onTaskChanged("review")}
              deliveryEditor={!archived && task.agent && latest && (activeClaim === undefined || activeClaim < latest.id)
                ? { detail, tool, pending: actionPending || moving || editorHasDraft, setPending: onActionPendingChange,
                    refresh: () => onTaskChanged() } : undefined}
              reviewDraft={reviewDraft} saveReviewDraft={saveReviewDraft} />
            {latest?.verification &&
              <EarlierVerifications taskId={task.id} tool={tool} history={detail.earlier_verifications} view={view} paging={paging}
                onViewChanged={onViewChanged} onLoadPage={onLoadPage} />}
            {!archived && <TaskCommentForm ref={setComposer} taskId={task.id} tool={tool} openLink={openLink}
              after={() => {
                if (view.timelineFilter !== "comments") onViewChanged({ timelineFilter: "all" });
                return onTaskChanged().catch(cause => report(errorMessage(cause)));
              }} />}
            <Activity detail={detail} tool={tool} view={view} onViewChanged={onViewChanged}
              paging={paging} onLoadPage={onLoadPage} onTaskChanged={onTaskChanged} report={report} />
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
                        <dd><Markdown className="project-notes-text" html={detail.project_notes_html} /></dd>
                      </div>
                    )}
                  </>
                )}
                {contextFields.map(([key, label]) => {
                  const value = task.context[key];
                  if (!value) return null;
                  const href = contextLink(value);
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
          </aside>
        </div>
        </ComposerContext.Provider>
      </LinkArea>
    </AppPage>
  );
}
