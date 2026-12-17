import { GitDeliveryPanel } from "./git-delivery-check";
import { useState, type ReactNode } from "react";
import { Choice, Markdown, Time } from "./controls";
import { ciLabels } from "./contracts/delivery";
import { projectEnvironments, taskReviewLinks, errorMessage, type ReportRecord, type RoundAudit, type EnvironmentRecord, type EnvironmentObservation, type EnvironmentState, type Event, type GitDelivery, type TaskDetail, type Tool } from "./contract";
import { useI18n, type Message } from "./i18n";

const pushLabels = {
  not_pushed: "Not pushed", partial: "Partially pushed", pushed: "Pushed", unknown: "Push status unknown",
} as const satisfies Record<GitDelivery["push_status"], Message>;

const mergeLabels = {
  unknown: "Merge unknown", not_merged: "Not merged", merged: "Merged",
} as const satisfies Record<EnvironmentState["merge_status"], Message>;
const deploymentLabels = {
  unknown: "Deployment unknown", not_deployed: "Not deployed", deployed: "Deployed",
} as const satisfies Record<EnvironmentState["deployment_status"], Message>;

export interface DeliveryEditor {
  detail: TaskDetail;
  tool: Tool;
  pending: boolean;
  setPending: (pending: boolean) => void;
  refresh: () => Promise<void>;
}

function RoundEvidence({ item, verificationId, taskId, tool }: {
  item: GitDelivery; verificationId: number; taskId: number; tool: Tool;
}) {
  const { t, diagnostic } = useI18n();
  const [audit, setAudit] = useState<RoundAudit>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function inspect() {
    setBusy(true);
    setAudit(undefined);
    setError("");
    try {
      setAudit(await tool("ui_audit_verification", {
        task_id: taskId, link_id: item.link_id, verification_id: verificationId,
      }));
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setBusy(false);
    }
  }
  return <section className="round-evidence" aria-busy={busy}>
    {item.ci?.length ? <>
      <strong>{t("CI reported by the agent · remote status not verified")}</strong>
      {item.ci.map((run, index) => <div key={index} className="actions">
        <a href={run.url} title={run.url}>{run.name}</a>
        <code title={run.commit}>{run.commit.slice(0, 8)}</code>
        <span>{t(ciLabels[run.status])}</span>
        {run.commit !== item.result_sha && <strong className="error">{t("CI tested a different commit")}</strong>}
      </div>)}
    </> : <span className="muted">{t("No CI evidence reported")}</span>}
    <div className="actions">
      <button className="compact-button" type="button" disabled={busy} onClick={() => void inspect()}>
        {t(busy ? "Checking local branches…" : "Check commits and CI")}
      </button>
    </div>
    {error && <span className="error" role="alert">{t("Unable to verify this round.")} {diagnostic(error)}</span>}
    {audit && <div className="git-check-results" role="status">
      <span>{t("Verified commits in this round: {count}", { count: audit.verified_commits })}</span>
      <span className={audit.head === audit.result_sha ? "muted" : "git-dirty"}>
        {t(audit.head === audit.result_sha ? "HEAD matches this round" : audit.includes_result
          ? "New commits since submission" : "HEAD no longer contains this result")}
        {" · "}<code title={audit.head}>{audit.head.slice(0, 8)}</code>
        {" · "}{t("{count} paths changed", { count: audit.changed_paths })}
      </span>
      {audit.dirty && <span className="git-dirty">{t("Uncommitted changes are excluded from these counts.")}</span>}
      {audit.reported_ci_runs > 0 && <span>{t("{matching} of {total} CI jobs tested this commit, {passing} passed", {
        matching: audit.ci_matching_result, total: audit.reported_ci_runs, passing: audit.ci_passing_on_result,
      })}</span>}
    </div>}
  </section>;
}

const reportLabels = {
  rollback: "Rollback report", dependencies: "Dependency check",
} as const satisfies Record<ReportRecord["report"]["kind"], Message>;

// Keep an opened editor mounted when collapsed so its draft and revision survive.
function DeliveryDetails({ className, summary, children }: {
  className: string; summary: ReactNode; children: ReactNode;
}) {
  const [seen, setSeen] = useState(false);
  return <details className={className} onToggle={event => { if (event.currentTarget.open) setSeen(true); }}>
    <summary>{summary}</summary>
    {seen && children}
  </details>;
}

function DeliveryReports({ event, linkId }: { event: Event; linkId: number }) {
  const { t } = useI18n();
  const records = event.delivery_reports?.filter(entry => entry.report.link_id === linkId).reverse();
  const reminders = event.delivery_reminders?.filter(item => item.link_id === linkId);
  if (!records?.length && !reminders?.length) return null;
  return <section className="delivery-reports">
    {reminders?.map(item => <div className="git-dirty" role="status" key={JSON.stringify([item.kind, item.environment])}>
      <strong>{t(reportLabels[item.kind])} · {item.environment ?? t("Entire branch")}</strong>
      <div>{item.verification_id === event.id
        ? t("Target changed. Recheck the report against the current baseline.")
        : t("Report from round #{id}. Recheck commits, dependencies and target before relying on it.", { id: item.verification_id })}</div>
    </div>)}
    {records?.length ? <>
      <span className="muted">{t("Agent reports · deployment status tracked separately")}</span>
      {records.map(({report, actor, created_at, target_branch, target_base_sha}) =>
        <DeliveryDetails className="delivery-report" key={report.request_id} summary={<>
          <strong>{t(reportLabels[report.kind])} · {report.environment ?? t("Entire branch")}</strong>
          <span className="muted"> · {actor} · <Time timestamp={created_at} /></span>
        </>}>
          <Markdown html={report.markdown} />
          {report.rollback_sha && <div>{t("Revert commit")} <code>{report.rollback_sha}</code></div>}
          {report.environment && <div className="muted">{t("Target at reporting time")} · {target_branch && <code>{target_branch} </code>}
            {target_base_sha ? <code>{target_base_sha}</code> : t("Baseline unknown")}</div>}
        </DeliveryDetails>)}
    </> : null}
  </section>;
}

export function DeliveryRecords({ event, deliveries, editor, taskId, tool }: {
  taskId: number; tool: Tool; event: Event;
  deliveries: GitDelivery[]; editor?: DeliveryEditor;
}) {
  const { id: verificationId, delivery_notes_html: notes, delivery_environments: environmentRecords = [] } = event;
  const { t } = useI18n();
  return <section className="delivery-records">
    <h3>{t("Agent delivery · verification #{id}", { id: verificationId })}</h3>
    {deliveries.map(item => <article className="delivery-record" key={item.link_id}>
      <div className="actions">
        <strong>{item.source_branch}</strong>
        <span className="card-chip">{t(pushLabels[item.push_status])}</span>
        {item.review_url && <a href={item.review_url} title={item.review_url}>{t("Open MR / PR")}</a>}
      </div>
      {item.suggested_target && <span>{t("Suggested target")} <code>{item.suggested_target}</code></span>}
      <details>
        <summary>{t("Result SHA")} <code title={item.result_sha}>{item.result_sha.slice(0, 10)}</code>
          {" · "}{item.feature_commits.length ? t("Feature commits") + " · " + item.feature_commits.length
            : t("No feature commits reported")}</summary>
        <div>{t("Base SHA")} <code>{item.base_sha}</code></div>
        <div>{t("Result SHA")} <code>{item.result_sha}</code></div>
        {item.feature_commits.length > 0 &&
          <ol>{item.feature_commits.map(sha => <li key={sha}><code>{sha}</code></li>)}</ol>}
      </details>
      {([["Dependencies", notes?.[item.link_id]?.dependencies],
        ["Outstanding issues", notes?.[item.link_id]?.outstanding_issues]] as const)
        .map(([label, entries]) => entries?.length ?
          <div key={label}><strong>{t(label)}</strong>
            <ul>{entries.map((note, index) => <li key={index}><Markdown html={note} /></li>)}</ul>
          </div> : null)}
      <DeliveryReports event={event} linkId={item.link_id} />
      <RoundEvidence item={item} verificationId={verificationId} taskId={taskId} tool={tool} />
      <EnvironmentRows verificationId={verificationId} item={item} editor={editor}
        observations={event.environment_observations?.filter(entry => entry.link_id === item.link_id)}
        records={environmentRecords.filter(record => record.link_id === item.link_id)} />
    </article>)}
  </section>;
}

function EnvironmentRows({ verificationId, item, records, editor, observations }: {
  observations?: EnvironmentObservation[];
  verificationId: number; item: GitDelivery; records: EnvironmentRecord[]; editor?: DeliveryEditor;
}) {
  const { t } = useI18n();
  const project = editor?.detail.task.project;
  const linked = editor?.detail.git_links.some(link => link.id === item.link_id && link.repository === project?.repository);
  const targets = new Map(linked && project ? projectEnvironments(project).map(row => [row.name, row.branch]) : []);
  const saved = new Map(records.map(record => [record.environment, record]));
  const names = new Set([...targets.keys(), ...saved.keys()]);
  if (!names.size) return null;
  return <DeliveryDetails className="environment-list" summary={
    <>{t("Delivery by environment")} · {t("{count} of {total} recorded", { count: saved.size, total: names.size })}</>
  }>
    {editor && project && targets.size > 0 && <GitDeliveryPanel key={JSON.stringify([project.updated_at, verificationId, records])}
      taskId={editor.detail.task.id} linkId={item.link_id} verificationId={verificationId} tool={editor.tool} pending={editor.pending} />}
    {Array.from(names, environment => <EnvironmentRow key={environment} environment={environment}
      observations={observations?.filter(entry => entry.update.environment === environment)}
      record={saved.get(environment)} verificationId={verificationId} item={item}
      defaultBranch={targets.get(environment) || null} editor={targets.has(environment) ? editor : undefined} />)}
  </DeliveryDetails>;
}

function StatusChoice<K extends string>({ label, labels, value, onChange }: {
  label: Message; labels: Record<K, Message>; value: K; onChange: (value: K) => void;
}) {
  const { t } = useI18n();
  const options: { value: K; label: string }[] = [];
  for (const key in labels) options.push({ value: key, label: t(labels[key]) });
  return <Choice label={t(label)} value={value} options={options} onChange={next => {
    const selected = options.find(option => option.value === next);
    if (selected) onChange(selected.value);
  }} />;
}

function EnvironmentHistory({ entries }: { entries: EnvironmentObservation[] }) {
  const { t } = useI18n();
  return <details className="environment-history">
    <summary>{t("Agent updates")} · {entries.length}</summary>
    {entries.slice().reverse().map(({ request_id, revision, agent, created_at, update: { evidence }, state }) =>
      <article className="round-evidence" key={request_id}>
        <div className="muted">{agent} · <Time timestamp={created_at} /> · {t("Revision {number}", { number: revision })}</div>
        {evidence && <Markdown html={evidence} />}
        <div>{t(pushLabels[state.push_status])} · {t(mergeLabels[state.merge_status])} · {t(deploymentLabels[state.deployment_status])}</div>
        <div><code>{state.source_branch}</code>{state.target_branch && <> → <code>{state.target_branch}</code></>}</div>
        <div>{state.target_base_sha ? <>{t("Target base SHA")} <code>{state.target_base_sha}</code></> : t("Baseline unknown")}</div>
        {state.merge_sha && <div>{t("Merge SHA")} <code>{state.merge_sha}</code></div>}
        {state.review_url && <a href={state.review_url} title={state.review_url}>{t("Open MR / PR")}</a>}
      </article>)}
  </details>;
}

function EnvironmentRow({ environment, record, verificationId, item, editor, observations, defaultBranch }: {
  defaultBranch: string | null;
  observations?: EnvironmentObservation[];
  environment: string; record?: EnvironmentRecord; verificationId: number; item: GitDelivery; editor?: DeliveryEditor;
}) {
  const { t, diagnostic } = useI18n();
  const [draft, setDraft] = useState<{ revision: number; state: EnvironmentState }>();
  const [error, setError] = useState("");
  const saved = record?.state;
  const revision = record?.revision ?? 0;
  const stale = draft && draft.revision !== revision;
  const state = draft?.state;
  const reviewLinks = editor && state && !state.review_url && state.source_branch === item.source_branch
    ? item.review_url ? [item.review_url] : taskReviewLinks(editor.detail.task).map(link => link.url)
    : [];

  function edit() {
    setError("");
    setDraft({ revision, state: saved ?? {
      source_branch: item.source_branch, target_branch: defaultBranch, target_base_sha: null, review_url: null, merge_sha: null,
      push_status: "unknown", merge_status: "unknown", deployment_status: "unknown",
    } });
  }
  function change(patch: Partial<EnvironmentState>) {
    setDraft(current => current && { ...current, state: { ...current.state, ...patch } });
  }
  async function save() {
    if (!editor || editor.pending || !draft || stale) return;
    editor.setPending(true);
    setError("");
    try {
      await editor.tool("ui_plan", { action: { kind: "set_delivery_environment", update: {
        task_id: editor.detail.task.id, verification_id: verificationId, link_id: item.link_id, environment,
        expected_revision: draft.revision, state: draft.state,
      } } });
      setDraft(undefined);
      await editor.refresh();
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      editor.setPending(false);
    }
  }

  return <div className="environment-row">
    <div className="actions">
      <strong>{environment}</strong>
      {!saved && defaultBranch && <code>{defaultBranch}</code>}
      {saved ? <>
        <span className="card-chip" data-complete={saved.push_status === "pushed"}>{t(pushLabels[saved.push_status])}</span>
        <span className="card-chip" data-complete={saved.merge_status === "merged"}>{t(mergeLabels[saved.merge_status])}</span>
        <span className="card-chip" data-complete={saved.deployment_status === "deployed"}>{t(deploymentLabels[saved.deployment_status])}</span>
        {!saved.target_base_sha && <span className="muted">{t("Baseline unknown")}</span>}
        {saved.review_url && <a href={saved.review_url} title={saved.review_url}>{t("Open MR / PR")}</a>}
      </> : <span className="muted">{t("Not reported")}</span>}
      {editor && !draft && <button type="button" className="compact-button" disabled={editor.pending}
        onClick={edit}>{t(saved ? "Edit delivery" : "Record delivery")}</button>}
    </div>
    {saved && record && <details>
      <summary><code>{saved.source_branch}</code>{saved.target_branch && <> → <code>{saved.target_branch}</code></>}</summary>
      {saved.target_base_sha && <div>{t("Target base SHA")} <code>{saved.target_base_sha}</code></div>}
      {saved.merge_sha && <div>{t("Merge SHA")} <code>{saved.merge_sha}</code></div>}
      <div className="muted">{record.actor === "Human" ? t("Human") : record.actor} · <Time timestamp={record.updated_at} /></div>
    </details>}
    {observations?.length ? <EnvironmentHistory entries={observations} /> : null}
    {editor && state && <form onSubmit={event => { event.preventDefault(); void save(); }}>
      <fieldset disabled={editor.pending}>
        <div className="environment-fields">
          <label className="field">{t("Feature or adaptation branch")}<input required value={state.source_branch}
            onChange={event => change({ source_branch: event.target.value })} /></label>
          <label className="field">{t("Target branch (optional)")}<input value={state.target_branch ?? ""}
            onChange={event => change({ target_branch: event.target.value || null })} /></label>
        </div>
        <label className="field">{t("Target base SHA (optional)")}<input value={state.target_base_sha ?? ""} placeholder={t("Baseline unknown")} spellCheck={false}
          onChange={event => change({ target_base_sha: event.target.value.trim() || null })} /></label>
        <label className="field">{t("MR / PR URL (optional)")}<input type="url" value={state.review_url ?? ""}
          onChange={event => change({ review_url: event.target.value || null })} /></label>
        {reviewLinks.map(url => <div className="actions" key={url}>
          <button type="button" className="compact-button" onClick={() => change({ review_url: url })}>
            {t(item.review_url ? "Use this round’s MR / PR" : "Use task MR / PR")}
          </button>
          <a href={url}>{url}</a>
        </div>)}
        <div className="environment-fields">
          <StatusChoice label="Push status" labels={pushLabels} value={state.push_status}
            onChange={push_status => change({ push_status })} />
          <StatusChoice label="Merge status" labels={mergeLabels} value={state.merge_status}
            onChange={merge_status => change({ merge_status })} />
          <StatusChoice label="Deployment status" labels={deploymentLabels} value={state.deployment_status}
            onChange={deployment_status => change({ deployment_status })} />
        </div>
        {(state.merge_status === "merged" || state.merge_sha) && <label className="field">{t("Merge SHA (optional)")}
          <input value={state.merge_sha ?? ""} spellCheck={false}
            onChange={event => change({ merge_sha: event.target.value.trim() || null })} /></label>}
        <span className="muted">{t("Records status only. No Git or deployment actions will run.")}</span>
        {stale && <span role="alert">{t("Environment delivery changed. Refresh before saving.")}</span>}
        <div className="actions">
          <button type="button" onClick={() => { setDraft(undefined); setError(""); }}>{t("Cancel")}</button>
          {stale ? <button key="reload" type="button" onClick={edit}>{t("Reload record")}</button>
            : <button key="save" type="submit" className="primary">{t("Save delivery")}</button>}
        </div>
      </fieldset>
    </form>}
    {error && !stale && <div className="actions" role="alert">
      <span>{diagnostic(error)}</span>
      {editor && <button type="button" className="compact-button" disabled={editor.pending}
        onClick={() => void editor.refresh().catch(cause => setError(errorMessage(cause)))}>{t("Refresh")}</button>}
    </div>}
  </div>;
}
