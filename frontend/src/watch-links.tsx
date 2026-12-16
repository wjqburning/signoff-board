import { useEffect, useState } from "react";
import {
  defectStatusLabels, errorMessage, priorityLabels, taskStatusLabel, type OpenLink,
  type Page, type Project, type SearchView, type Tool,
} from "./contract";
import type { LinkAction, WatchInfo, WatchLink } from "./contracts/watchlist";
import { Choice, LinkArea } from "./controls";
import { HistoryList } from "./edit-history";
import { useSearchResults } from "./global-search";
import { useI18n } from "./i18n";
import { AppPage, PageButtons } from "./page";

export function LinkedWatches({ owner, tool, openWatch }: {
  owner: { task: number } | { defect: number }; tool: Tool; openWatch?: (id: number) => void;
}) {
  const { t } = useI18n();
  return <HistoryList<WatchLink> title="Linked watch items" empty="No linked watch items." older="Load earlier links"
    read={before_id => tool("list_watch_links", { owner, before_id })}
    render={link => <article key={link.id}>
      <strong>{link.watch_title}</strong>
      <div className="actions">
        <a href={link.url}>{link.url}</a>
        {link.archived && <span className="card-chip">{t("Archived")}</span>}
        {openWatch && <button type="button" className="compact-button"
          onClick={() => openWatch(link.watch_id)}>{t("View watch item")}</button>}
      </div>
    </article>} />;
}

type Save = (action: LinkAction) => Promise<void>;

function LinkSearch({ tool, pending, save, links }: {
  tool: Tool; pending: boolean; save: Save; links: WatchLink[];
}) {
  const { t, diagnostic } = useI18n();
  const [view, setView] = useState<SearchView>({ query: "", page: 1 });
  const result = useSearchResults(tool, view, true, 0);
  const hits = result?.items.filter(hit => hit.kind !== "project");
  return <section className="detail-section">
    <label className="field">
      <span>{t("Link an existing task or defect")}</span>
      <input type="search" maxLength={160} value={view.query} placeholder={t("Search by title or #number")}
        onChange={event => setView({ query: event.currentTarget.value, page: 1 })} />
    </label>
    {view.query.trim() && (!result ? <p role="status">{t("Loading…")}</p> :
      result.error ? <p role="alert" className="error">{diagnostic(result.error)}</p> : <>
        {!hits?.length && <p className="muted">{t("No tasks or defects on this page.")}</p>}
        {hits?.map(hit => {
          const task = hit.kind === "task";
          const linked = links.some(link => (task ? link.task_id : link.defect_id) === hit.id);
          return <div className="watch-link-row" key={hit.kind + hit.id}>
            <div>
              <strong>{t(task ? "Task" : "Defect")} #{hit.id} · {hit.title}</strong>
              <div className="detail-meta">{hit.project && hit.project + " · "}
                {t(task ? taskStatusLabel(hit, hit.archived) : defectStatusLabels[hit.status])}</div>
            </div>
            <button type="button" disabled={pending || linked} onClick={() => void save(task ?
              { kind: "link_task", task_id: hit.id } : { kind: "link_defect", defect_id: hit.id })}>
              {t(linked ? "Already linked" : "Link record")}
            </button>
          </div>;
        })}
        <PageButtons label={t("Search results")} page={view.page}
          previous={view.page > 1 ? () => setView({ ...view, page: view.page - 1 }) : undefined}
          next={result.has_more ? () => setView({ ...view, page: view.page + 1 }) : undefined} />
      </>)}
  </section>;
}

function ConvertWatch({ watch, projects, pending, save }: {
  watch: WatchInfo; projects: Project[]; pending: boolean; save: Save;
}) {
  const { t } = useI18n();
  const [title, setTitle] = useState(watch.title);
  const [project, setProject] = useState("");
  const tooLong = Array.from(title.trim()).length > 160;
  return <details className="detail-section">
    <summary>{t("Convert to task")}</summary>
    <form onSubmit={event => {
      event.preventDefault();
      if (pending || tooLong || !title.trim()) return;
      void save({ kind: "convert", title, project_id: project ? Number(project) : null });
    }}>
      <p className="muted">{t("Create a Planning task with the original source link.")} · {t(priorityLabels[watch.priority])}</p>
      <label className="field"><span>{t("Title")}</span>
        <input required value={title} onChange={event => setTitle(event.currentTarget.value)} />
      </label>
      {tooLong && <p className="error">{t("Shorten the task title to 160 characters.")}</p>}
      <Choice label={t("Project")} value={project} onChange={setProject}
        options={[{ value: "", label: t("No project") }, ...projects.map(p => ({ value: String(p.id), label: p.name }))]} />
      <button className="primary" disabled={pending || tooLong || !title.trim()} type="submit">{t("Create task")}</button>
    </form>
  </details>;
}

export function WatchLinksPage({ id, tool, openLink, projects, pending, setPending, version, refresh, back, openTask, openDefect }: {
  id: number; tool: Tool; openLink: OpenLink; projects: Project[]; pending: boolean; setPending: (value: boolean) => void;
  version: number; refresh: () => void; back: () => void; openTask: (id: number) => void; openDefect: (id: number) => void;
}) {
  const { t, diagnostic } = useI18n();
  const [data, setData] = useState<Page<WatchLink> & { watch: WatchInfo | null }>();
  const [cursors, setCursors] = useState<number[]>([]);
  const [error, setError] = useState("");
  const watch = data?.watch;
  useEffect(() => {
    let active = true;
    void tool("list_watch_links", { owner: { watch: id }, before_id: cursors.at(-1) }).then(page => {
      if (!active) return;
      setData(page);
      setError("");
    }, (err: unknown) => {
      if (active) setError(errorMessage(err));
    });
    return () => { active = false; };
  }, [tool, id, cursors, version]);

  async function save(action: LinkAction) {
    if (pending || !watch) return;
    setPending(true);
    setError("");
    try {
      const result = await tool("ui_update_watch_links", { watch_id: id, revision: watch.revision, action });
      if (action.kind === "convert" && result.task_id !== null) {
        openTask(result.task_id);
        refresh();
      } else {
        setCursors([]);
        setData(undefined);
      }
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setPending(false);
    }
  }

  const next = data?.next_before_id;
  return <AppPage id="watch-links" title={watch?.title ?? t("Linked records")}
    back={{ label: t("Back to watchlist"), onClick: back, disabled: pending }}>
    {error && <p role="alert" className="error">{diagnostic(error)}</p>}
    {!data && !error && <p role="status">{t("Loading…")}</p>}
    {data && watch && <div className="watch-link-content">
      <LinkArea openLink={openLink} report={setError}><a href={watch.url}>{watch.url}</a></LinkArea>
      <section className="detail-section">
        <h3>{t("Linked records")}</h3>
        {!data.items.length && <p className="muted">{t("No linked tasks or defects.")}</p>}
        {data.items.map(link => <div className="watch-link-row" key={link.id}>
          <button type="button" disabled={pending} onClick={() => link.task_id !== null ?
            openTask(link.task_id) : openDefect(link.defect_id)}>
            {t(link.task_id !== null ? "Task" : "Defect")} #{link.task_id ?? link.defect_id} · {link.title}
          </button>
          {link.converted && <span className="card-chip">{t("Created from this watch item")}</span>}
          {!watch.archived && <button type="button" className="compact-button" disabled={pending}
            onClick={() => void save({ kind: "unlink", link_id: link.id })}>{t("Unlink")}</button>}
        </div>)}
        <PageButtons label={t("Linked records")} page={cursors.length + 1}
          previous={cursors.length ? () => setCursors(cursors.slice(0, -1)) : undefined}
          next={next ? () => setCursors([...cursors, next]) : undefined} />
      </section>
      {watch.archived ? <p className="muted">{t("Restore the watch item before changing links.")}</p> : <>
        {!watch.converted_task_id && <ConvertWatch key={watch.revision} watch={watch} projects={projects} pending={pending} save={save} />}
        <LinkSearch tool={tool} pending={pending} links={data.items} save={save} />
      </>}
    </div>}
  </AppPage>;
}
