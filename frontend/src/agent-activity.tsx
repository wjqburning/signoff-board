import { useEffect, useReducer } from "react";
import { queueLabels, type AgentActivity, type AgentState, type TaskDetail } from "./contract";
import { Markdown, Time } from "./controls";
import { useI18n, type Message } from "./i18n";

export const agentStateLabels = {
  waiting_start: "Waiting to start", running: "Running", waiting_input: queueLabels.waiting_input,
  blocked: queueLabels.blocked, failed: queueLabels.failed, in_review: "Human Review",
  interrupted: "Interrupted", unknown: "Status unknown",
} satisfies Record<AgentState, Message>;

export function AgentSignal({ activity }: { activity: AgentActivity }) {
  const { t } = useI18n();
  // A quiet claim crosses the threshold without a database write.
  const [, tick] = useReducer(n => n + 1, 0);
  const deadline = activity.quiet_at;
  const state = deadline !== null && Date.now() >= deadline ? "unknown" : activity.state;
  useEffect(() => {
    if (deadline === null || state !== "running") return;
    const timer = window.setTimeout(tick, Math.max(0, deadline - Date.now()));
    return () => window.clearTimeout(timer);
  }, [deadline, state]);
  return <span className="agent-signal">
    {state !== "in_review" && <span className="card-chip" data-agent-state={state}>
      {t(activity.kind === "returned" ? "Returned" : activity.kind === "released" ? "Claim released" : agentStateLabels[state])}
    </span>}
    {(state === "waiting_start" || state === "interrupted") && <span>{activity.agent} ·</span>}
    <Time timestamp={activity.created_at} />
    {state === "unknown" && <strong>{t("No Agent update for 1h or more. Check progress.")}</strong>}
  </span>;
}

export function AgentProgress({ detail }: { detail: TaskDetail }) {
  const activity = detail.agent_activity;
  if (!activity) return null;
  const progress = detail.events.items.find(e => e.kind === "progress" && e.id === activity.event_id);
  return <section className="agent-progress">
    <AgentSignal activity={activity} />
    {progress ? <Markdown html={progress.note} /> : activity.state === "blocked" && <span>{activity.note}</span>}
  </section>;
}
