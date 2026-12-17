import { useEffect, useEffectEvent, useLayoutEffect, useRef, useState } from "react";
import { errorMessage, priorityLabels, type OpenLink, type Tool } from "./contract";
import {
  codeupStates, remoteStates, type AcknowledgeWatch, type WatchSummary, type RemoteChecks, watchRelations, watchStages, type WatchHistoryEntry, type WatchAction, type WatchItem, type WatchPage, type WatchQuery,
} from "./contracts/watchlist";
import { ciLabels } from "./contracts/delivery";
import { Choice, LinkArea, Markdown, Time } from "./controls";
import { MarkdownField } from "./markdown-field";
import { HistoryList } from "./edit-history";
import { DraftSlot, useDraftForm, useInitialDraft } from "./drafts";
import { FilterPanel } from "./filter-panel";
import { useI18n, type Message } from "./i18n";
import { ArchiveIcon, BookmarkIcon, EditIcon, EyeIcon } from "./icons";
import { AppPage, FormActions, PageButtons, EmptyState, PageError } from "./page";
import { PriorityField } from "./task-fields";

export const emptyWatchQuery: WatchQuery = {
  focus: undefined, query: "", repository: "", is_pr: null, stage: null, relation: null, archived: false, favorites_only: false, page: 1,
};

export type WatchEditor = "new" | WatchItem;

function WatchChoice<K extends string>({ label, labels, value, change, all }: {
  label: Message; labels: Record<K, Message>; value: K | null;
  change: (next: K) => void; all?: { label: Message; clear: () => void };
}) {
  const { t } = useI18n();
  const choices: { value: K; label: string }[] = [];
  for (const key in labels) choices.push({ value: key, label: t(labels[key]) });
  return <Choice label={t(label)} value={value}
    options={all ? [{ value: "", label: t(all.label) }, ...choices] : choices}
    onChange={next => {
      const selected = choices.find(option => option.value === next);
      if (selected) change(selected.value);
      else if (!next) all?.clear();
    }} />;
}

type Save = (action: WatchAction, clear?: () => void) => void;

function WatchForm({ item, pending, save, close, tool, openLink }: {
  tool: Tool; openLink: OpenLink;
  item?: WatchItem; pending: boolean; save: Save; close: () => void;
}) {
  const { t } = useI18n();
  const { snapshot } = useInitialDraft();
  const [stage, setStage] = useState(snapshot?.watch?.stage ?? item?.fields.stage ?? "watching");
  const [relation, setRelation] = useState(snapshot?.watch?.relation ?? item?.fields.relation ?? "following");
  const [priority, setPriority] = useState(snapshot?.priority ?? item?.fields.priority ?? "normal");
  const auto = useDraftForm({ pending, choices: { priority, watch: { stage, relation } } });
  return <form className="page-form" ref={auto.ref} onInput={auto.onInput} onSubmit={event => {
    event.preventDefault();
    if (pending || auto.blocked) return;
    const data = new FormData(event.currentTarget);
    const fields = { stage, relation, priority, title: String(data.get("title") ?? ""), reason: String(data.get("reason") ?? "") };
    save(item ? { kind: "edit", id: item.id, revision: item.revision, fields } :
      { kind: "add", url: String(data.get("url") ?? ""), fields }, auto.clear);
  }}>
    {auto.notice}
    <label className="field">
      <span>{t("GitHub issue, PR or Codeup MR URL")}</span>
      <input type="url" name="url" required maxLength={2000} autoFocus={!item} readOnly={!!item}
        defaultValue={item?.url ?? snapshot?.fields.url ?? ""} placeholder="https://github.com/owner/repo/issues/123" />
    </label>
    <label className="field">
      <span>{t("Title")}</span>
      <input name="title" required autoFocus={!!item} maxLength={300} defaultValue={snapshot?.fields.title ?? item?.fields.title ?? ""} />
    </label>
    <div className="actions planning-row">
      <WatchChoice label="Follow-up stage" labels={watchStages} value={stage} change={setStage} />
      <WatchChoice label="Relationship" labels={watchRelations} value={relation} change={setRelation} />
      <PriorityField value={priority} onChange={setPriority} />
    </div>
    <MarkdownField tool={tool} openLink={openLink} name="reason" maxLength={4000}
      label={t("Why are you watching this? (optional)")} defaultValue={snapshot?.fields.reason ?? item?.fields.reason} />
    <p className="muted">{t("Saved locally. No task or remote subscription is created.")}</p>
    <FormActions onCancel={close} submitDisabled={auto.blocked} pending={pending} submitLabel={t(item ? "Save changes" : "Add to watchlist")} />
  </form>;
}

const changeLabels = {
  decision: "Decision request",
  title: "Title", state: "Remote state", summary: "Remote summary", remote_updated_at: "Upstream update",
  maintainer_reply: "Maintainer reply", head_sha: "Source commit", review: "Code review",
  conflicts: "Merge conflicts", ci: "CI", merge_sha: "Merge commit",
} as const satisfies Record<WatchHistoryEntry["changes"][number], Message>;

const reviewLabels = {
  approved: "Review approved", changes_requested: "Changes requested", pending: "Pending", unknown: "Unknown",
} as const;
const conflictLabels = { clear: "No conflicts", conflicting: "Conflicts found", unknown: "Unknown" } as const;

function CheckResults({ checks, isReview, merged }: { checks: RemoteChecks; isReview: boolean; merged: boolean }) {
  const { t } = useI18n();
  const reply = checks.maintainer_reply;
  const commit = (sha?: string) => sha && sha !== "unknown"
    ? <code title={sha}>{sha.slice(0, 10)}</code> : t("Unknown");
  return <div className="watch-checks">
    <span>{t("Maintainer reply")} · {!reply || reply === "unknown" ? t("Unknown") :
      reply === "none" ? t("No reply") : <a href={reply}>{t("Open reply")}</a>}</span>
    {isReview && <>
      <span data-alert={checks.review === "changes_requested"}>{t("Code review")} · {t(reviewLabels[checks.review ?? "unknown"])}</span>
      <span data-alert={checks.conflicts === "conflicting"}>{t("Merge conflicts")} · {t(conflictLabels[checks.conflicts ?? "unknown"])}</span>
      <span data-alert={checks.ci === "failed"}>{t("CI")} · {t(ciLabels[checks.ci ?? "unknown"])}</span>
      <span>{t("Source commit")} · {commit(checks.head_sha)}</span>
      {merged && <span>{t("Merge commit")} · {commit(checks.merge_sha)}</span>}
    </>}
  </div>;
}

interface DecisionControls {
  pending: boolean;
  acknowledge: (action: AcknowledgeWatch) => void;
}

function SnapshotEntry({ item, entry, pending, acknowledge }: DecisionControls & {
  item: WatchItem | WatchSummary; entry: WatchHistoryEntry;
}) {
  const { t } = useI18n();
  const states = item.provider === "codeup" ? codeupStates : remoteStates;
  const decision = entry.decision;
  const current = entry.id === item.latest?.id && !item.archived;
  return <article className="watch-snapshot">
    <div className="detail-meta">{entry.agent} · <Time timestamp={entry.observed_at} /></div>
    <strong>{entry.title}</strong>
    <div>{t(states[entry.state ?? "unknown"])}</div>
    {!!entry.changes.length && <div className="muted">{t("Changed fields")} · {entry.changes.map(field => t(changeLabels[field])).join(" · ")}</div>}
    <CheckResults checks={entry.checks} isReview={item.is_pr} merged={entry.state === "merged"} />
    {entry.remote_updated_at && <div className="muted">{t("Upstream update")} <Time timestamp={entry.remote_updated_at} /></div>}
    {entry.summary_html && <Markdown html={entry.summary_html} />}
    {decision && <div className="watch-decision">
      <strong>{t(current && !decision.acknowledged_at ? "Watch decision" : "Decision request")}</strong>
      <div>{decision.question}</div>
      {decision.acknowledged_at ? <span className="muted">{t("Handled")} · <Time timestamp={decision.acknowledged_at} /></span> :
        current && <>
          <span className="muted">{t("This clears the reminder locally. It does not reply, approve or merge.")}</span>
          <button type="button" className="primary" disabled={pending} onClick={() => acknowledge({
            kind: "acknowledge", id: item.id, revision: item.revision, snapshot_id: entry.id, decision_id: decision.id,
          })}>{t("Mark as handled")}</button>
        </>}
    </div>}
  </article>;
}

export function WatchSummaryPanel({ item, ...controls }: DecisionControls & { item: WatchSummary }) {
  const { t } = useI18n();
  return <section className="watch-summary">
    <div className="detail-meta">
      <a href={item.url}>{item.url}</a>
      {item.archived && <span className="card-chip">{t("Archived")}</span>}
      {item.latest && <span>{t("Last checked")} <Time timestamp={item.latest.checked_at} /></span>}
    </div>
    {item.title !== item.latest?.title && <strong>{item.title}</strong>}
    {item.latest ? <SnapshotEntry item={item} entry={item.latest} {...controls} /> : <p>{t("No snapshots yet.")}</p>}
  </section>;
}

function WatchHistory({ item, tool, ...controls }: DecisionControls & { item: WatchItem; tool: Tool }) {
  const { t } = useI18n();
  const { latest } = item;
  const states = item.provider === "codeup" ? codeupStates : remoteStates;
  if (!latest) return null;
  return <div className="watch-history">
    <div className="detail-meta">
      <strong>{t(states[latest.state ?? "unknown"])}</strong>
      <span>{t("Last checked")} <Time timestamp={latest.checked_at} /></span>
    </div>
    {!item.archived && latest.decision && !latest.decision.acknowledged_at &&
      <div className="watch-question"><strong>{t("Watch decision")}</strong> · {latest.decision.question}</div>}
    {item.summary_preview && <div className="watch-preview">{t("Remote summary")} · {item.summary_preview}</div>}
    <CheckResults checks={latest.checks} isReview={item.is_pr} merged={latest.state === "merged"} />
    <HistoryList<WatchHistoryEntry> key={latest.id + "-" + (latest.decision?.acknowledged_at ?? "")} title="Watch history"
      empty="No snapshots yet." older="Load earlier snapshots"
      read={before_id => tool("ui_watch_history", { watch_id: item.id, before_id })}
      render={entry => <SnapshotEntry key={entry.id} item={item} entry={entry} {...controls} />} />
  </div>;
}

function WatchCard({ item, tool, pending, edit, save, openLinks }: {
  openLinks: (id: number) => void;
  item: WatchItem; tool: Tool; pending: boolean; edit: () => void; save: Save;
}) {
  const { t } = useI18n();
  const { id, revision, archived, favorite, fields } = item;
  return <li className="project-item watch-item">
    <div className="grid-card-header">
      <EyeIcon className="grid-card-icon" />
      <strong>{fields.title}</strong>
      <span className="card-chip">{item.provider === "codeup" ? "MR" : item.is_pr ? "PR" : "Issue"} #{item.number}</span>
    </div>
    <div className="watch-context">
      <a href={item.url} className="watch-repository">{item.repository}</a>
    </div>
    <div className="card-meta">
      {archived && <span className="card-chip">{t("Archived")}</span>}
      <span className="card-chip" data-stage={fields.stage}>{t(watchStages[fields.stage])}</span>
      <span className="card-chip">{t(watchRelations[fields.relation])}</span>
      <span className="card-chip">{t(priorityLabels[fields.priority])}</span>
    </div>
    <WatchHistory item={item} tool={tool} pending={pending} acknowledge={save} />
    {item.reason_html && <details className="watch-reason">
      <summary>{t("Reason for watching")}</summary>
      <Markdown html={item.reason_html} />
    </details>}
    <div className="project-item-actions">
      <button type="button" className="compact-button" disabled={pending} onClick={() => openLinks(id)}>
        {t("Linked records")}{item.link_count > 0 && <span className="lane-count">{item.link_count}</span>}
      </button>
      {!archived && <>
        <button type="button" className="compact-button" disabled={pending} aria-pressed={favorite}
          onClick={() => save({ kind: "favorite", id, revision, favorite: !favorite })}>
          <BookmarkIcon className="icon icon-xs" />{t(favorite ? "Unfavorite" : "Favorite")}
        </button>
        <button type="button" className="compact-button" disabled={pending} onClick={edit}>
          <EditIcon className="icon icon-xs" />{t("Edit")}
        </button>
      </>}
      <button type="button" className="compact-button" disabled={pending}
        onClick={() => save({ kind: "archive", id, revision, archived: !archived })}>
        <ArchiveIcon className="icon icon-xs" />{t(archived ? "Restore to watchlist" : "Archive")}
      </button>
    </div>
  </li>;
}

function WatchContributions({ result, query, change, pending, save }: {
  result: WatchPage; query: WatchQuery; change: (next: Partial<WatchQuery>) => void;
  pending: boolean; save: Save;
}) {
  const { t } = useI18n();
  const { contributions: counts, items } = result;
  const [confirming, setConfirming] = useState<WatchItem[]>();
  if (!counts) return null;
  const select = (focus: WatchQuery["focus"]) => change({
    ...emptyWatchQuery, repository: query.repository, focus: query.focus === focus ? undefined : focus,
  });
  const entries = query.focus === "archive_ready" ? items.flatMap(({ id, revision, latest }) =>
    latest ? [{ id, revision, snapshot_id: latest.id }] : []) : [];
  return <section className="watch-contributions" aria-label={t("Personal contributions")}>
    <div className="watch-totals">
      <strong>{t("Personal contributions")}</strong>
      <span>{query.repository.trim() || t("All repositories")} · {t("Includes archives")}</span>
      <span>{t(watchRelations.author)} {counts.author}</span>
      <span>{t(watchRelations.participant)} {counts.participant}</span>
      <span>{t(watchRelations.following)} {counts.following}</span>
      <span>{t(watchRelations.dependency)} {counts.dependency}</span>
    </div>
    <div className="watch-totals">
      <button type="button" className="compact-button" aria-pressed={query.focus === "completed"}
        onClick={() => select("completed")}>{t("My completions")} <strong>{counts.completed}</strong></button>
      <span>{t("Closed issues")} {counts.closed_issues}</span>
      <span>{t("Merged PRs")} {counts.merged_prs}</span>
      <span>{t("Merged MRs")} {counts.merged_mrs}</span>
      <button type="button" className="compact-button" aria-pressed={query.focus === "archive_ready"}
        onClick={() => select("archive_ready")}>{t("Ready to archive")} <strong>{counts.archive_ready}</strong></button>
    </div>
    {query.focus === "completed" && <span>{t("Only issues I opened that closed and PRs or MRs I opened that merged count.")}</span>}
    {query.focus === "archive_ready" && <div className="watch-totals">
      <span>{t("Closed or merged items opened by others, excluding pending decisions.")}</span>
      {entries.length > 0 && entries.length === items.length && (confirming === items ? <>
        <span>{t("Archive all items on this page locally?")}</span>
        <button type="button" disabled={pending} onClick={() => setConfirming(undefined)}>{t("Cancel")}</button>
        <button type="button" className="primary" disabled={pending}
          onClick={() => { setConfirming(undefined); save({ kind: "archive_page", items: entries }); }}>
          {t("Confirm archive")} · {entries.length}
        </button>
      </> : <button type="button" className="compact-button" disabled={pending} onClick={() => setConfirming(items)}>
        <ArchiveIcon className="icon icon-xs" />{t("Archive this page")} · {entries.length}
      </button>)}
    </div>}
  </section>;
}

export function Watchlist({ tool, openLink, version, query, setQuery, editor, setEditor, pending, setPending, openLinks }: {
  openLinks: (id: number) => void;
  tool: Tool; openLink: OpenLink; version: number; query: WatchQuery; setQuery: (query: WatchQuery) => void;
  editor: WatchEditor | null; setEditor: (editor: WatchEditor | null) => void;
  pending: boolean; setPending: (value: boolean) => void;
}) {
  const { t } = useI18n();
  const [result, setResult] = useState<WatchPage>();
  const [expanded, setExpanded] = useState(false);
  const contributions = expanded || !!query.focus;
  const [error, setError] = useState("");
  const [reload, setReload] = useState(0);
  // Only the next list read needs to know whether the panel is open.
  const includeContributions = useEffectEvent(() => contributions);
  const position = useRef(0);
  const editing = editor !== null;
  const item = editor && editor !== "new" ? editor : undefined;

  useLayoutEffect(() => {
    if (editing) {
      position.current = window.scrollY;
      window.scrollTo(0, 0);
    } else if (position.current) window.scrollTo(0, position.current);
    setError("");
  }, [editing]);

  useEffect(() => {
    if (editing) return;
    setError("");
    let live = true;
    const timer = window.setTimeout(() => {
      void tool("ui_list_watch_items", { ...query, include_contributions: includeContributions() }).then(page => {
        if (live) setResult(page);
      }, (cause: unknown) => {
        if (live) {
          setResult(undefined);
          setError(errorMessage(cause));
        }
      });
    }, query.query || query.repository ? 180 : 0);
    return () => { live = false; window.clearTimeout(timer); };
  }, [query, editing, version, tool, reload]);

  function change(next: Partial<WatchQuery>) {
    setError("");
    setResult(undefined);
    setQuery({ ...query, page: 1, ...next });
  }

  async function save(action: WatchAction, clear?: () => void) {
    if (pending) return;
    setPending(true);
    setError("");
    try {
      await tool("ui_update_watchlist", { action });
      clear?.();
      if (action.kind === "add") {
        position.current = 0;
        change(emptyWatchQuery);
      } else if (action.kind !== "edit") {
        setResult(undefined);
        setReload(value => value + 1);
      }
      setEditor(null);
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setPending(false);
    }
  }

  const filtered = !!(query.focus || query.query || query.repository || query.is_pr !== null || query.stage || query.relation || query.favorites_only);
  const close = () => setEditor(null);
  return <AppPage id="watch-page" title={t(!editing ? "Watchlist" : item ? "Edit watch item" : "Add to watchlist")}
    back={editing ? { label: t("Back to watchlist"), onClick: close, disabled: pending } : undefined}
    titleAside={!editing && <>
      {result && <span className="lane-count">{result.total}</span>}
      <button type="button" className="compact-button" aria-pressed={query.favorites_only}
        onClick={() => change({ favorites_only: !query.favorites_only })}>{t("Favorites only")}</button>
      <button type="button" className="compact-button" aria-pressed={query.archived}
        onClick={() => change({ archived: !query.archived, focus: undefined })}>{t("Archived")}</button>
    </>}>
    {error && <PageError message={error} />}
    {editing ? <DraftSlot key={item?.id ?? "new"} id={item ? "watch:edit:" + item.id : "watch:new"} base={item?.revision}>
      <WatchForm item={item} tool={tool} openLink={openLink} pending={pending} save={save} close={close} />
    </DraftSlot> : <>
      <FilterPanel id="watch-filters" scope="watchlist" label={t("Watchlist filters")} searchLabel={t("Search watchlist")}
        query={query.query} placeholder={t("Title, repository or #number")} onQuery={query => change({ query })}
        canClear={filtered} onClear={() => change({ ...emptyWatchQuery, archived: query.archived })} onSubmit={() => change({})}>
        <label className="field">
          <span>{t("Repository")}</span>
          <input maxLength={2000} value={query.repository} placeholder="owner/repo" onChange={event => change({ repository: event.currentTarget.value })} />
        </label>
        <Choice label={t("Item type")} value={query.is_pr === null ? "" : query.is_pr ? "pr" : "issue"}
          options={[{ value: "", label: t("All types") }, { value: "issue", label: "Issue" }, { value: "pr", label: "PR / MR" }]}
          onChange={value => change({ is_pr: value ? value === "pr" : null })} />
        <WatchChoice label="Follow-up stage" labels={watchStages} value={query.stage} change={stage => change({ stage })}
          all={{ label: "All stages", clear: () => change({ stage: null }) }} />
        <WatchChoice label="Relationship" labels={watchRelations} value={query.relation} change={relation => change({ relation })}
          all={{ label: "All relationships", clear: () => change({ relation: null }) }} />
      </FilterPanel>
      <button type="button" className="compact-button" aria-expanded={contributions} disabled={pending}
        onClick={() => {
          setExpanded(!contributions);
          if (query.focus) change({ focus: undefined });
          else if (!contributions && !result?.contributions) setReload(value => value + 1);
        }}>{t("Personal contributions")}</button>
      {contributions && result && <WatchContributions result={result} query={query} change={change} save={save} pending={pending} />}
      {!result ? !error && <p role="status">{t("Loading…")}</p> : result.total === 0 ?
        <EmptyState>{t(filtered ? "No matching watch items." : query.archived ?
          "No archived watch items." : "Follow a GitHub issue, PR or Codeup MR here without creating a task.")}</EmptyState> :
        <LinkArea openLink={openLink} report={setError}>
          <ul className="project-list" role="list">
            {result.items.map(row => <WatchCard key={row.id} openLinks={openLinks} item={row} tool={tool} pending={pending} edit={() => setEditor(row)} save={save} />)}
          </ul>
          <PageButtons label={t("Watchlist")} page={result.page}
            previous={result.page > 1 ? () => change({ page: result.page - 1 }) : undefined}
            next={result.page < result.pages ? () => change({ page: result.page + 1 }) : undefined} />
        </LinkArea>}
    </>}
  </AppPage>;
}
