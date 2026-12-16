import { useEffect, useReducer, useState } from "react";
import { queueLabels, type AgentActivity, type AgentState, type Event, type TaskDetail } from "./contract";
import { Markdown, Time } from "./controls";
import { useI18n, type Message } from "./i18n";

export const agentStateLabels = {
  waiting_start: "Waiting to start", running: "Running", waiting_input: queueLabels.waiting_input,
  blocked: queueLabels.blocked, failed: queueLabels.failed, in_review: "Human Review",
  interrupted: "Interrupted", unknown: "Status unknown",
} satisfies Record<AgentState, Message>;

export function useCurrentActivity(activity: AgentActivity | null | undefined) {
  // A quiet claim crosses the threshold without a database write.
  const [, tick] = useReducer(n => n + 1, 0);
  const deadline = activity?.quiet_at ?? null;
  const state = deadline !== null && Date.now() >= deadline ? "unknown" : activity?.state;
  useEffect(() => {
    if (deadline === null || state !== "running") return;
    const timer = window.setTimeout(tick, Math.max(0, deadline - Date.now()));
    return () => window.clearTimeout(timer);
  }, [deadline, state]);
  return activity && state === "unknown" ? { ...activity, state } : activity;
}

export function AgentSignal({ activity }: { activity: AgentActivity }) {
  const { t } = useI18n();
  const { state } = activity;
  return <span className="agent-signal">
    {state !== "in_review" && <span className="card-chip" data-agent-state={state}>
      {t(activity.kind === "returned" ? "Returned" : activity.kind === "released" ? "Claim released" : agentStateLabels[state])}
    </span>}
    {(state === "waiting_start" || state === "interrupted") && <span>{activity.agent} ·</span>}
    <Time timestamp={activity.created_at} />
    {state === "unknown" && <strong>{t("No Agent update for 1h or more. Check progress.")}</strong>}
  </span>;
}

export function latestProgress(detail: TaskDetail) {
  return detail.events.items.find(event => event.kind === "progress") ?? detail.earlier_progress;
}

export function ProgressNote({ progress }: { progress: Event }) {
  const { t } = useI18n();
  const [unfinished, setUnfinished] = useState(false);
  if (!progress.checklist) return <Markdown html={progress.note} />;
  const { completed, total, unfinished_html } = progress.checklist;
  return <div className="progress-checklist">
    <div className="checklist-heading">
      <strong>{t("Steps {completed}/{total}", { completed, total })}</strong>
      <progress aria-label={t("Execution checklist")} value={completed} max={total} />
      {completed < total && <button className="compact-button" type="button" aria-pressed={unfinished}
        onClick={() => setUnfinished(value => !value)}>{t("Unfinished only")}</button>}
    </div>
    <Markdown html={unfinished ? unfinished_html : progress.note} />
  </div>;
}

export function AgentHandoff({ detail: { handoff_summary: summary } }: { detail: TaskDetail }) {
  const { t } = useI18n();
  if (!summary) return null;
  return <section className="detail-section">
    <strong>{t("Agent handoff · revision {version}", { version: summary.revision })}</strong>
    <div className="detail-meta">{summary.agent} · <Time timestamp={summary.created_at} /> · {t("Comment #{id}", { id: summary.comment_id })}</div>
    {summary.needs_review && <strong className="warning">{t("The task changed after this handoff. Recheck the requirements and evidence.")}</strong>}
    <Markdown html={summary.body} />
  </section>;
}

export function AgentProgress({ detail }: { detail: TaskDetail }) {
  const activity = useCurrentActivity(detail.agent_activity);
  const progress = latestProgress(detail);
  return <>
    <AgentHandoff detail={detail} />
    {activity && <section className="agent-progress">
      <AgentSignal activity={activity} />
      {activity.state === "blocked" && progress?.id !== activity.event_id && <span>{activity.note}</span>}
      {progress && (progress.id === activity.event_id || progress.checklist) &&
        <ProgressNote key={progress.id} progress={progress} />}
    </section>}
  </>;
}
