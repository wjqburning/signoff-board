import { CriterionText, Outcome, criteriaChanged, outcomeLabels, verificationChanged, verificationChecks } from "./verification-checks";
import { EvidenceDelta, FeedbackComparison } from "./round-comparison";
import { DraftSlot, useDraftForm, useInitialDraft } from "./drafts";
import { useId, useLayoutEffect, useRef, useState, type FormEvent } from "react";
import { TaskCommentItem } from "./task-comments";
import { Choice, Markdown } from "./controls";
import { MarkdownField } from "./markdown-field";
import { MarkdownDiff } from "./markdown-diff";
import { DeliveryRecords, type DeliveryEditor } from "./delivery-records";
import { useI18n } from "./i18n";
import { CheckIcon, ChevronDownIcon, ReturnIcon } from "./icons";
import {
  errorMessage, type DetailView, type Event, type OpenLink, type RenderedHtml, type ReviewDraft,
  type TaskDetail, type Tool,
} from "./contract";
import type { DetailPage, DetailProps } from "./task-detail-types";
import { EventMeta } from "./task-event-meta";

function Evidence({ references, sources, added }: { references: RenderedHtml[]; sources: RenderedHtml[]; added?: number[] }) {
  const { t } = useI18n();
  const expected = new Set<string>();
  const links = new Map<string, string>();
  const parser = new DOMParser();
  function extract(html: RenderedHtml) {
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

function criteriaSource(criteria: string[]) {
  return criteria.map((text, index) => `${index + 1}. ${text.replaceAll("\n", "\n    ")}`).join("\n");
}

export function RequirementsSnapshot({ event, detail }: { event: Event; detail: TaskDetail }) {
  const { t } = useI18n();
  const start = event.execution_snapshot;
  const brief = start ?? event.verification_brief;
  const description = start ? event.execution_description_html : event.verification_description_html;
  const criteria = start?.criteria ?? event.verification_criteria;
  const rendered = start ? event.execution_criteria_html : event.verification_criteria_html;
  return <details className="verification-snapshot">
    <summary>{t(start ? "Execution snapshot" : "Verification snapshot")}</summary>
    {brief ? <>
      <strong>{brief.title}</strong>
      {description && <Markdown html={description} />}
    </> : <p className="muted">{t("Only the criteria were recorded for this earlier verification.")}</p>}
    {criteria && criteria.length > 0 && <ol>{criteria.map((text, index) => <li key={index}>
      <CriterionText text={text} html={rendered?.[index]} />
    </li>)}</ol>}
    {brief && brief.description !== detail.raw_description &&
      <MarkdownDiff label={t("Compare with current description")} before={brief.description} after={detail.raw_description} />}
    {criteria && criteriaChanged(criteria, detail.task.criteria) &&
      <MarkdownDiff label={t("Compare with current criteria")} before={criteriaSource(criteria)} after={criteriaSource(detail.task.criteria)} />}
  </details>;
}

export function Verification({ event, criterion, deliveryEditor, detail, tool, comparison }: {
  comparison?: TaskDetail["comparison"];
  detail: TaskDetail; tool: Tool;
  event: Event; criterion?: string; deliveryEditor?: DeliveryEditor;
}) {
  const { t } = useI18n();
  if (!event.verification) return null;
  const criteria = event.verification_criteria ?? [];
  const deliveryNotes = Object.values(event.delivery_notes_html ?? {}).flatMap(notes =>
    [...notes.dependencies, ...notes.outstanding_issues]);
  const checks = verificationChecks(event.verification).filter(check => !criterion || check.criteria.some(number => criteria[number - 1] === criterion));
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
            {label === "Test results" ? <Markdown html={entries[index]} /> : <code>{line}</code>}
          </li>)}</ul>
        </section> : null)}
      {event.verification.deliveries?.length ? <DeliveryRecords key={event.id} taskId={detail.task.id} tool={tool} event={event}
        editor={deliveryEditor} deliveries={event.verification.deliveries} /> : null}
      <RequirementsSnapshot event={event} detail={detail} />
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

export function EarlierVerifications({ detail, view, paging, onViewChanged, onLoadPage, tool }: {
  detail: TaskDetail; tool: Tool;
  view: DetailView;
  paging: DetailPage | null;
  onViewChanged: DetailProps["onViewChanged"];
  onLoadPage: DetailProps["onLoadPage"];
}) {
  const { t } = useI18n();
  const panelId = useId();
  const { historyOpen: open, criterion } = view;
  const history = detail.earlier_verifications;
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
            <Verification event={event} detail={detail} tool={tool} criterion={criterion} />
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

function ReviewComments({ detail, tool }: { detail: TaskDetail; tool: Tool }) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const { comments, comments_since_verification: count } = detail;
  if (count === 0 || !comments.items.length) return null;
  const visible = Math.min(count ?? comments.items.length, comments.items.length);
  const hasOlder = comments.next_before_id != null && (count == null || count > visible);
  return <details className="review-comments" onToggle={event => setOpen(event.currentTarget.open)}>
    <summary>{count == null ? t("Recent comments · submission boundary unknown") :
      t("New comments since submission · {count}", { count })}</summary>
    {open && comments.items.slice(0, visible).map(comment =>
      <TaskCommentItem key={comment.id} comment={comment} tool={tool} />)}
    {hasOlder && <p className="muted">{t("See the task timeline for older comments.")}</p>}
  </details>;
}

function ReviewEvidence(props: Parameters<typeof Verification>[0]) {
  const { t } = useI18n();
  const container = useRef<HTMLDivElement>(null);
  const [overflow, setOverflow] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const id = useId();
  useLayoutEffect(() => {
    const panel = container.current;
    const content = panel?.firstElementChild;
    if (!panel || !content || !panel.closest(".conversation-card")) return;
    const measure = () => setOverflow(panel.scrollHeight > panel.clientHeight + 1);
    const observer = new ResizeObserver(measure);
    observer.observe(panel);
    observer.observe(content);
    measure();
    return () => observer.disconnect();
  }, []);
  return <>
    <div id={id} ref={container} className="review-evidence" data-expanded={expanded}>
      <Verification {...props} />
    </div>
    {(overflow || expanded) && <button className="compact-button" type="button"
      aria-controls={id} aria-expanded={expanded} onClick={() => setExpanded(!expanded)}>
      {t(expanded ? "Collapse evidence" : "Show all evidence")}
    </button>}
  </>;
}

export function LatestVerification({ detail, tool, openLink, report, onTaskChanged, reviewDraft, saveReviewDraft, deliveryEditor }:
  Pick<DetailProps, "tool" | "openLink" | "report" | "onTaskChanged" | "reviewDraft" | "saveReviewDraft"> & { detail: TaskDetail; deliveryEditor?: DeliveryEditor }) {
  const { t } = useI18n();
  const { task, latest_verification: latest } = detail;
  if (!latest?.verification || !latest.verification_outcome) return null;
  return <section key={latest.id} className="detail-section latest-verification" data-outcome={latest.verification_outcome}>
    <div className="section-heading">
      <h3>{t("Latest verification")}</h3>
      <Outcome outcome={latest.verification_outcome} />
    </div>
    <EventMeta event={latest} />
    {verificationChanged(detail) &&
      <p className="muted">{t("The task has changed. This result applies to the snapshot below.")}</p>}
    <FeedbackComparison detail={detail} event={latest} />
    <ReviewComments detail={detail} tool={tool} />
    <ReviewEvidence event={latest} comparison={detail.comparison} detail={detail} tool={tool} deliveryEditor={deliveryEditor} />
    {task.status === "in_review" &&
      <DraftSlot id={"review:" + task.id + ":" + latest.id}>
        {task.defect_id && <p className="muted">{t(detail.can_close_defect
          ? "Approve alone leaves the defect awaiting verification. Close it only after checking the retest evidence."
          : "No current retest for this defect. Approval leaves it awaiting verification.")}</p>}
        <Review canCloseDefect={detail.can_close_defect} id={task.id} verification={latest} tool={tool} openLink={openLink} report={report} after={onTaskChanged}
          draft={reviewDraft} saveDraft={saveReviewDraft} />
      </DraftSlot>}
  </section>;
}
