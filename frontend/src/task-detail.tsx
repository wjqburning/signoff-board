import { CriterionText, separateCriteria } from "./verification-checks";
import { AgentProgress } from "./agent-activity";
import { copyInstructions, HandoffNotice, PreparationPrompt, useAgent, useHandoff } from "./agents";
import { ComposerContext, TaskCommentForm, type Composer } from "./task-comments";
import { TaskTags } from "./task-tags";
import { DraftSlot } from "./drafts";
import { McpAuditHistory } from "./edit-history";
import { AttachmentList } from "./attachments";
import { useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { PlanButton } from "./cards";
import { contextLink, Choice, Deadline, LinkArea, Markdown, PlannedDate, Time } from "./controls";
import {
  ArchiveTaskButtons, ArchiveTaskConfirmation, CancelTask, ReleaseClaim, TransferAgent,
  type ArchiveSelection,
} from "./detail-action";
import { RecordPage } from "./record-page";
import { TaskGitLinks } from "./task-git-links";
import { TaskPlanning } from "./task-planning";
import { LinkedWatches } from "./watch-links";
import { TaskRelationships } from "./task-relationships";
import { useI18n } from "./i18n";
import { CloseIcon, EditIcon, PlayIcon, ReturnIcon, UndoIcon } from "./icons";
import {
  contextFields, errorMessage, isPersonalWork, isClosed, taskStatusLabel, priorityLabels,
  queueLabels, sourceLabels, type Event, type TaskAction, type TaskDetail, type Tool,
} from "./contract";
import type { DetailProps } from "./task-detail-types";
import { availableActions, taskActionLabels } from "./task-actions";
import { LatestVerification, EarlierVerifications } from "./task-verification";
import { EventMeta } from "./task-event-meta";
import { Activity } from "./task-activity";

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

export function TaskDetailsPage({ plan, detail, transferEventId, today, tool, openLink, report, back, onEdit, onAddSubtask, editorHasDraft, onOpenTask, onOpenDefect, onOpenWatch,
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
  const [composer, setComposer] = useState<Composer | null>(null);
  const archived = Boolean(task.archived_at);
  const closed = isClosed(task.status);
  const eventId = detail.events.items[0]?.id ?? null;
  const blocked = relations.prerequisites.some((prerequisite) => prerequisite.status !== "done");
  const [detailAction, setDetailAction] = useState<ArchiveSelection | number | "cancel" | "transfer" | null>(() =>
    transferEventId === eventId && transferEventId === detail.agent_activity?.event_id && !blocked && !editorHasDraft ? "transfer" : null);
  const archiveSelection = detailAction !== null && typeof detailAction === "object" &&
    (archived ? detailAction.action !== "archive" : detailAction.action === "archive") ? detailAction : null;
  const canceling = !closed && detailAction === "cancel";
  const releasing = activeClaim !== undefined && detailAction === activeClaim;
  const canTransfer = !archived && (activeClaim !== undefined || task.status === "ready" &&
    (!!task.context.session_url || detail.agent_activity?.state === "waiting_start" || detail.agent_activity?.state === "interrupted"));
  const canDelegate = task.status === "ready" && !canTransfer && !task.requires_launch_id;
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
    <RecordPage record={{ task_id: task.id, project_id: task.project?.id }} id="task-detail-page" title={task.title} titleRef={heading} back={{ ...back, disabled: actionPending }}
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
      {transferEventId !== undefined && transferEventId !== detail.agent_activity?.event_id && !transferring &&
        <p role="status">{t("The task changed. Review the latest progress before transferring.")}</p>}
      {transferring && eventId !== null && <DraftSlot key={task.id} id={"transfer:" + task.id} base={task.edit_revision + ":" + eventId}>
        <TransferAgent detail={detail} eventId={eventId} handoff={handoff} tool={tool} openLink={openLink}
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
            {!(transferring && eventId !== null) && <AgentProgress detail={detail} />}
            <LatestVerification detail={detail} tool={tool} openLink={openLink} report={report} onTaskChanged={() => onTaskChanged("review")}
              deliveryEditor={!archived && task.agent && latest && (activeClaim === undefined || activeClaim < latest.id)
                ? { detail, tool, pending: actionPending || moving || editorHasDraft, setPending: onActionPendingChange,
                    refresh: () => onTaskChanged() } : undefined}
              reviewDraft={reviewDraft} saveReviewDraft={saveReviewDraft} />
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
            <LinkedWatches owner={{ task: task.id }} tool={tool} openWatch={onOpenWatch} />
            <TaskRelationships task={task} relations={relations} tool={tool} onOpenTask={onOpenTask}
              onAddSubtask={onAddSubtask} editorHasDraft={editorHasDraft} onTaskChanged={onTaskChanged} report={report} />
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
            <McpAuditHistory taskId={task.id} tool={tool} />
          </div>
          <aside className="detail-sidebar">
            {hasContext && <section className="detail-section context-card">
              <h3>{t("Project and links")}</h3>
              <dl className="task-context">
                {defectId !== undefined && <div className="context-row" data-field="defect">
                  <dt>{t("Source defect")}</dt>
                  <dd><button type="button" id="open-task-defect" onClick={() => onOpenDefect(defectId)}>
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
    </RecordPage>
  );
}
