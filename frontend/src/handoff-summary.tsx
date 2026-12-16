import { AgentHandoff, AgentSignal, ProgressNote, latestProgress, useCurrentActivity } from "./agent-activity";
import { isLinkedCommit, type TaskDetail } from "./contract";
import { Markdown, Time } from "./controls";
import { useI18n } from "./i18n";
import { CriterionText, Outcome, verificationChanged, verificationChecks } from "./verification-checks";

function HandoffChecks({ detail }: { detail: TaskDetail }) {
  const { t } = useI18n();
  const { task, latest_verification: latest, active_claim_event_id: claim } = detail;
  const historical = latest && (claim === undefined || latest.id < claim ||
    !latest.verification_brief || verificationChanged(detail));
  const checks = latest?.verification ? verificationChecks(latest.verification) : [];
  const passed = checks.filter(check => check.outcome === "passed");
  const remaining = checks.filter(check => check.outcome !== "passed");

  function checklist(items: typeof checks) {
    return <ul className="handoff-checks">{items.map(check => <li key={check.criteria[0]}>
      <div>{check.criteria.map(number => <div key={number}>
        {number}. <CriterionText text={latest?.verification_criteria?.[number - 1] ?? t("Criterion {number}", { number })}
          html={latest?.verification_criteria_html?.[number - 1]} />
      </div>)}</div>
      <Outcome outcome={check.outcome} />
      {check.outcome !== "passed" && <Markdown html={check.evidence} />}
    </li>)}</ul>;
  }

  return <>
    {latest?.verification && <div>
      <strong>{t("Latest verification")} #{latest.id}</strong>
      <span className="detail-meta"> · {latest.actor} · <Time timestamp={latest.created_at} /></span>
      {historical && <p className="muted">{t("Earlier claim or requirements. Recheck the current criteria.")}</p>}
      <Markdown html={latest.note} />
      {remaining.length > 0 && <><strong>{t("Needs attention")}</strong>{checklist(remaining)}</>}
      {passed.length > 0 && <details>
        <summary>{t("Passed in this verification")} · {passed.reduce((n, check) => n + check.criteria.length, 0)}</summary>
        {checklist(passed)}
      </details>}
    </div>}
    {(!checks.length || historical) && (task.criteria.length
      ? <div><strong>{t("To verify")}</strong>
          <ol>{task.criteria.map((text, i) => <li key={i}><CriterionText text={text} html={detail.criteria_html?.[i]} /></li>)}</ol>
        </div>
      : <p className="muted">{t("No criteria recorded. Check the task description and progress.")}</p>)}
  </>;
}

export function HandoffSummary({ detail }: { detail: TaskDetail }) {
  const { t } = useI18n();
  const { task, active_claim_event_id: claim, latest_release: release, latest_return: returned, latest_verification: latest } = detail;
  const activity = useCurrentActivity(detail.agent_activity);
  const progress = latestProgress(detail);
  const deliveries = latest?.verification?.deliveries ?? [];
  const branches = new Set([...detail.git_links.map(link => link.branch), ...deliveries.map(d => d.source_branch)]);
  if (task.context.branch) branches.add(task.context.branch);
  const commits = new Set([...(latest?.verification?.commits ?? []), ...deliveries.flatMap(d => [...d.feature_commits, d.result_sha])]);
  for (const link of detail.git_links) {
    for (const commit of link.commits?.items ?? []) if (isLinkedCommit(commit)) commits.add(commit.sha);
  }
  const issues = Object.values(latest?.delivery_notes_html ?? {}).flatMap(notes => notes.outstanding_issues);
  return <section className="handoff-summary" tabIndex={-1} aria-label={t("Handoff summary")}>
    <h4>{t("Handoff summary")}</h4>
    <AgentHandoff detail={detail} />
    {activity && <AgentSignal activity={activity} />}
    {progress ? <div>
      <strong>{t(claim !== undefined && progress.id > claim ? "Latest progress" : "Last progress from a previous claim")}</strong>
      <span className="detail-meta"> · {progress.actor} · <Time timestamp={progress.created_at} /></span>
      <ProgressNote key={progress.id} progress={progress} />
    </div> : <p className="muted">{t("No progress update recorded.")}</p>}
    {returned && (!latest || returned.id > latest.id) &&
      <div><strong>{t("Latest return feedback")}</strong><Markdown html={returned.note} /></div>}
    {release && (!latest || release.id > latest.id) && (!returned || release.id > returned.id) &&
      <div><strong>{t("Latest release reason")}</strong><Markdown html={release.note} /></div>}
    {detail.requirements_change && <p>{t("Requirements changed during this claim. The Agent must check the updated task before submitting.")}</p>}
    <HandoffChecks detail={detail} />
    {issues.length > 0 && <div><strong>{t("Outstanding issues")}</strong>
      {issues.map((issue, i) => <Markdown key={i} html={issue} />)}
    </div>}
    {branches.size > 0 && <div><strong>{t("Branch")}</strong> <code>{[...branches].join(", ")}</code></div>}
    {commits.size > 0 && <details><summary>{t("Git commits")} · {commits.size}</summary>
      <ul>{[...commits].map(commit => <li key={commit}><code>{commit}</code></li>)}</ul>
    </details>}
  </section>;
}
