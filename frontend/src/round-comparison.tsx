import type { Event, RoundComparison, TaskDetail } from "./contract";
import { Markdown, Time } from "./controls";
import { useI18n, type Message } from "./i18n";

const changes = {
  new: "New criterion", changed: "Result or evidence changed", unchanged: "Same result and evidence",
  ambiguous: "Repeated criterion · compare manually",
} as const satisfies Record<RoundComparison["criteria"][number], Message>;

export function EvidenceDelta({ comparison, number }: { comparison?: RoundComparison | null; number: number }) {
  const { t } = useI18n();
  const change = comparison?.criteria[number - 1];
  return change && <span className="round-badge" data-change={change}>{t(changes[change])}</span>;
}

export function FeedbackComparison({ detail, event }: { detail: TaskDetail; event: Event }) {
  const { t } = useI18n();
  const { comparison, latest_return: feedback, return_items } = detail;
  const items = feedback && feedback.id < event.id ? return_items : [];
  const replies = new Map(event.verification?.responses?.filter(r => r.return_id === feedback?.id).map(r => [r.item, r]));
  if (!comparison && !items.length) return null;
  const unresolved = items.filter((_, index) => !replies.get(index + 1)?.addressed).length;
  return <section className="round-comparison">
    <div className="section-heading">
      <h4>{t(items.length ? "Changes since return" : "Changes since last verification")}</h4>
      {unresolved > 0 && <strong className="round-gap">{t("{count} unresolved or unanswered", { count: unresolved })}</strong>}
    </div>
    {comparison && <div className="muted">{t("Compared with verification #{id}", { id: comparison.baseline_id })}
      {" · "}<Time timestamp={comparison.baseline_at} /></div>}
    {items.map((html, index) => {
      const response = replies.get(index + 1);
      const n = response?.criterion;
      const check = n && event.verification?.checks.find(c => "criteria" in c ? c.criteria.includes(n) : c.criterion === n);
      return <article className="round-feedback" key={index}>
        <div className="round-caption">
          <strong>{t("Feedback #{item}", { item: index + 1 })}</strong>
          <span className={response?.addressed ? "muted" : "round-gap"}>{t(!response ? "No response this round" :
            response.addressed ? "Agent reports addressed" : "Still open")}</span>
        </div>
        <Markdown html={html} />
        {response && <Markdown html={response.note} className="round-response" />}
        {n && check && <details>
          <summary>{t("Criterion {number}", { number: n })} <EvidenceDelta comparison={comparison} number={n} /></summary>
          <Markdown html={check.evidence} />
        </details>}
      </article>;
    })}
    {comparison && (comparison.expired_criteria.length > 0 || comparison.expired_results.length > 0) &&
      <div className="round-gap">
        <strong>{t("Previous evidence no longer applies")}</strong>
        <ul>
          {comparison.expired_criteria.map((text, i) => <li key={i}>{text}</li>)}
          {comparison.expired_results.map((sha, i) => <li key={i}><code>{sha}</code></li>)}
        </ul>
      </div>}
  </section>;
}
