import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { defectStatusLabels, errorMessage, taskStatusLabel, type SearchHit, type SearchView, type Tool } from "./contract";
import { useI18n } from "./i18n";
import { BoardIcon, BugIcon, FolderIcon, SearchIcon } from "./icons";
import { AppPage, PageButtons, EmptyState, PageError } from "./page";

const types = {
  task: { Icon: BoardIcon, label: "Tasks" },
  project: { Icon: FolderIcon, label: "Projects" },
  defect: { Icon: BugIcon, label: "Defects" },
} as const;

export function searchHitId(kind: SearchHit["kind"], id: number) {
  return `search-${kind}-${id}`;
}

export function useSearchResults(tool: Tool, view: SearchView, active: boolean, version: number) {
  const [result, setResult] = useState<{ view: SearchView; items: SearchHit[]; has_more: boolean; error?: string }>();
  const current = result?.view === view ? result : undefined;
  const query = view.query.trim();

  useEffect(() => {
    if (!active || !query) return;
    let cancelled = false;
    const timer = window.setTimeout(async () => {
      try {
        const data = await tool("ui_global_search", { query, page: view.page });
        if (!cancelled) setResult({ view, ...data });
      } catch (cause) {
        if (!cancelled) setResult({ view, items: [], has_more: false, error: errorMessage(cause) });
      }
    }, 160);
    return () => { cancelled = true; window.clearTimeout(timer); };
  }, [active, view, query, tool, version]);

  return current;
}

export function GlobalSearch({ active, view, version, tool, onChange, onBack, onOpen }: {
  active: boolean;
  view: SearchView;
  version: number;
  tool: Tool;
  onChange: (view: SearchView) => void;
  onBack: () => void;
  onOpen: (hit: SearchHit) => void;
}) {
  const { t } = useI18n();
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const query = view.query.trim();
  const current = useSearchResults(tool, view, active, version);

  function handleKey(event: KeyboardEvent<HTMLDivElement>) {
    if (event.nativeEvent.isComposing || event.altKey || event.metaKey || event.ctrlKey || event.shiftKey) return;
    const hits = Array.from(list.current?.querySelectorAll("button") ?? []);
    if (!hits.length || (event.target !== input.current && !hits.some((hit) => hit === event.target))) return;
    if (event.key === "Enter" && event.target === input.current) {
      event.preventDefault();
      hits[0].click();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const index = hits.findIndex((hit) => hit === event.target);
      if (index === 0 && event.key === "ArrowUp") input.current?.focus();
      else if (index < 0 && event.key === "ArrowUp") hits.at(-1)?.focus();
      else hits[index + (event.key === "ArrowDown" ? 1 : -1)]?.focus();
    }
  }

  function go(page: number) {
    onChange({ ...view, page });
    input.current?.focus();
    window.scrollTo(0, 0);
  }

  return <AppPage id="search-page" title={t("Global search")} back={{ label: t("Back"), onClick: onBack }}
    titleAside={<span className="muted">{t("↑ ↓ Navigate · Enter Open · Esc Back")}</span>}>
    <div className="global-search-content" onKeyDown={handleKey}>
      <label className="filter-search search-box">
        <SearchIcon className="icon search-icon" />
        <input id="global-query" ref={input} type="search" maxLength={160} autoComplete="off"
          placeholder={t("Search tasks, projects and defects")} aria-label={t("Global search")} aria-keyshortcuts="Meta+k Control+k Meta+f Control+f"
          value={view.query} onChange={(event) => onChange({ query: event.target.value, page: 1 })} />
      </label>
      {!query ? <p className="muted">{t("Search by title, description, repository or #number.")}</p>
        : !current ? <p className="muted" role="status">{t("Loading…")}</p>
        : current.error ? <PageError message={current.error} />
        : <>
          <div ref={list} className="search-hits">
            {!current.items.length && <EmptyState>{t("No matching tasks, projects or defects.")}</EmptyState>}
            {current.items.map((hit) => {
              const { Icon, label } = types[hit.kind];
              const id = searchHitId(hit.kind, hit.id);
              const context = hit.kind === "project" ? hit.repository : hit.project;
              return <button type="button" key={id} id={id} className="card search-hit" onClick={() => onOpen(hit)}>
                <Icon className="grid-card-icon" />
                <span>
                  <strong className="card-title">{hit.title}</strong>
                  <span className="card-meta">
                    <span>{t(label)} #{hit.id}</span>
                    {hit.kind === "task" && <span className="card-chip">
                      {t(taskStatusLabel(hit, hit.archived))}
                    </span>}
                    {hit.kind === "defect" && <span className="card-chip">{t(defectStatusLabels[hit.status])}</span>}
                    {context && <span>{context}</span>}
                  </span>
                </span>
              </button>;
            })}
          </div>
          <PageButtons label={t("Global search")} page={view.page}
            previous={view.page > 1 ? () => go(view.page - 1) : undefined}
            next={current.has_more ? () => go(view.page + 1) : undefined} />
        </>}
    </div>
  </AppPage>;
}
