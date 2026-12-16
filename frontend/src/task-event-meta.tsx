import { QuoteButton, excerpt } from "./task-comments";
import { Time } from "./controls";
import { useI18n, type Message } from "./i18n";
import { type Event } from "./contract";

export const activityLabels: Partial<Record<string, Message>> = {
  agent_verification: "Agent verification", created: "Created", claimed: "Claimed", progress: "Progress", approved: "Approved",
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

export function EventMeta({ event }: { event: Event }) {
  const { t } = useI18n();
  const label = activityLabels[event.kind];
  return <p className="detail-meta"><EventActor event={event} /> · <Time timestamp={event.created_at} />
    <QuoteButton source={() => ({ target: { event: event.id }, actor: event.actor, created_at: event.created_at,
      excerpt: excerpt(event.note) || (label ? t(label) : event.kind) })} />
  </p>;
}
