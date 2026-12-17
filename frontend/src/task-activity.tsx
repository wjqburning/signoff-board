import { outcomeLabels } from "./verification-checks";
import { agentStateLabels, latestProgress } from "./agent-activity";
import { TaskCommentItem } from "./task-comments";
import { timeline } from "./task-timeline";
import { EditRecord } from "./edit-history";
import { useMemo } from "react";
import { Markdown } from "./controls";
import { useI18n, type Message } from "./i18n";
import { errorMessage, type TimelineFilter } from "./contract";
import type { DetailProps } from "./task-detail-types";
import { RequirementsSnapshot, Verification } from "./task-verification";
import { EventMeta, activityLabels } from "./task-event-meta";

const timelineFilters = [
  ["all", "All activity"], ["events", "Activity"], ["edits", "Edit history"], ["comments", "Comments"],
] as const satisfies ReadonlyArray<readonly [TimelineFilter, Message]>;

export function Activity({ detail, tool, view, onViewChanged, paging, onLoadPage, onTaskChanged, report }:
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
  const progress = latestProgress(detail);
  const recentProgress = activeClaim !== undefined && progress && progress.id > activeClaim ? progress : undefined;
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
              {event.execution_snapshot && <RequirementsSnapshot event={event} detail={detail} />}
              {event.verification
                ? <details><summary>{t("Checks and evidence")}</summary><Verification event={event} detail={detail} tool={tool} /></details>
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
