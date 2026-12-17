import type { RenderedHtml } from "./contract";
import type { CheckOutcome, Event, TaskDetail } from "./contract";
import { Markdown } from "./controls";
import { CheckIcon, CloseIcon } from "./icons";
import { useI18n, type Message } from "./i18n";

export const outcomeLabels = {
  passed: "Passed", failed: "Failed", not_run: "Not run", blocked: "Blocked",
} as const satisfies Record<CheckOutcome, Message>;

export function Outcome({ outcome, individual = false }: { outcome: CheckOutcome; individual?: boolean }) {
  const { t } = useI18n();
  const label = individual && outcome === "passed" ? "Pass" : individual && outcome === "failed" ? "Fail" : outcomeLabels[outcome];
  return <span className={"check-result " + outcome}>
    {outcome === "passed" && <CheckIcon className="icon icon-xs" />}
    {outcome === "failed" && <CloseIcon className="icon icon-xs" />}
    <span>{t(label)}</span>
  </span>;
}

export function CriterionText({ text, html }: { text: string; html?: RenderedHtml }) {
  return html ? <Markdown html={html} inline={!text.includes("\n") && !text.includes("\r")} /> : text;
}

export function criteriaChanged(previous: string[], current: string[]) {
  return previous.length !== current.length || previous.some((text, index) => text !== current[index]);
}

export function separateCriteria({ task, latest_verification: latest }: TaskDetail) {
  return !latest?.verification || !latest.verification_criteria || criteriaChanged(latest.verification_criteria, task.criteria);
}

export function verificationChanged(detail: TaskDetail) {
  const brief = detail.latest_verification?.verification_brief;
  return separateCriteria(detail) || !!brief && (brief.title !== detail.task.title || brief.description !== detail.raw_description);
}

export function verificationChecks(result: NonNullable<Event["verification"]>) {
  return result.checks.map(check => "criteria" in check ? check : {
    criteria: [check.criterion], outcome: check.passed ? "passed" as const : "failed" as const, evidence: check.evidence,
  });
}
