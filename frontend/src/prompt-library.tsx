import { useEffect, useState } from "react";
import { errorMessage, type Project, type OpenLink, type Tool } from "./contract";
import type { Prompt, PromptAction, PromptContext, PromptPage, PromptQuery, PromptSummary } from "./contracts/prompts";
import { Choice, Time } from "./controls";
import { DraftSlot, useDraftForm, useInitialDraft } from "./drafts";
import { FilterPanel } from "./filter-panel";
import { useI18n } from "./i18n";
import { MarkdownField } from "./markdown-field";
import { MarkdownChanges } from "./markdown-diff";
import { AppPage, FormActions, PageButtons, EmptyState, PageError } from "./page";
import { mergeTags, TaskTags } from "./task-tags";
import { PromptUse } from "./prompt-use";

export type PromptView = { kind: "list" } | { kind: "create"; source?: Prompt } |
  { kind: "edit" | "use"; item: Prompt } | { kind: "history"; item: PromptSummary; page: number };

interface Props {
  picker?: boolean;
  tool: Tool; openLink: OpenLink; projects: Project[]; context: PromptContext; version: number;
  view: PromptView; setView: (view: PromptView) => void;
  pending: boolean; setPending: (pending: boolean) => void;
}

type Save = (action: PromptAction, clear?: () => void) => void;
const defaults: PromptQuery = { query: "", category: "", tag: "", favorites_only: false, archived: false, page: 1 };

function PromptEditor({ item, project, editing, projects, tool, openLink, pending, save, close }: {
  item?: Prompt; project?: number; editing: boolean; save: Save; close: () => void;
} & Pick<Props, "projects" | "tool" | "openLink" | "pending">) {
  const { t } = useI18n();
  const { snapshot } = useInitialDraft();
  const [scope, setScope] = useState(snapshot ? snapshot.project ?? null : item ? item.project_id : project ?? null);
  const auto = useDraftForm({ pending, choices: { project: scope } });
  return <form className="page-form prompt-editor" ref={auto.ref} onInput={auto.onInput} onSubmit={event => {
    event.preventDefault();
    if (pending || auto.blocked) return;
    const data = new FormData(event.currentTarget);
    const field = (name: string) => String(data.get(name) ?? "");
    const draft = { project_id: scope, name: field("name"), category: field("category"), tags: mergeTags([], field("tags")), body: field("body") };
    save(editing && item ? { kind: "edit", prompt_id: item.id, revision: item.revision, draft } : { kind: "create", draft }, auto.clear);
  }}>
    {auto.notice}
    <label className="field"><span>{t("Prompt name")}</span>
      <input name="name" required autoFocus maxLength={120} defaultValue={snapshot?.fields.name ??
        (item && !editing ? t("Copy of {name}", {name:item.name}) : item?.name)} /></label>
    <div className="prompt-inputs">
      <Choice label={t("Scope")} value={String(scope ?? "")} onChange={v => setScope(Number(v) || null)}
        options={[{value:"",label:t("Global")}, ...projects.map(p => ({value:String(p.id), label:p.name}))]} />
      <label className="field"><span>{t("Category")}</span>
        <input name="category" maxLength={48} required defaultValue={snapshot?.fields.category ?? item?.category} /></label>
      <label className="field"><span>{t("Tags")}</span>
        <input name="tags" placeholder={t("Separate tags with commas")} defaultValue={snapshot?.fields.tags ?? item?.tags.join(", ")} /></label>
    </div>
    <MarkdownField tool={tool} openLink={openLink} label={t("Prompt (Markdown)")} name="body" required maxLength={16000}
      defaultValue={snapshot?.fields.body ?? item?.body} />
    <div className="muted">{t("Add variables with double braces. Custom values are filled in before use.")}</div>
    <div className="prompt-tokens">{["project.id","project.name","project.path","project.repository","project.base_branch",
      "task.id","task.title","task.description","task.criteria","task.branch","defect.id","defect.title","defect.description"].map(v =>
      <code key={v}>{"{{" + v + "}}"}</code>)}</div>
    <FormActions pending={pending} onCancel={close} submitDisabled={auto.blocked} submitLabel={t(editing ? "Save changes" : "Create prompt")} />
  </form>;
}

function PromptComparison({ selected, latest, tool }: { selected: Prompt; latest: number; tool: Tool }) {
  const { t } = useI18n();
  const [version, setVersion] = useState(String(selected.version === latest ? latest - 1 : latest));
  const [other, setOther] = useState<Prompt>();
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [before, after] = other && other.version < selected.version ? [other, selected] : [selected, other];
  return <div className="prompt-comparison">
    <form className="md-diff-tools" onSubmit={async event => {
      event.preventDefault();
      if (loading || Number(version) === selected.version) return;
      setLoading(true);
      setError("");
      try {
        setOther(await tool("get_prompt", { prompt_id: selected.id, version: Number(version) }));
      } catch (cause) { setError(errorMessage(cause)); }
      finally { setLoading(false); }
    }}>
      <label>{t("Compare v{version} with", { version: selected.version })}
        <input type="number" min={1} max={latest} required disabled={loading} value={version}
          onChange={event => { setVersion(event.target.value); setOther(undefined); setError(""); }} />
      </label>
      <button type="submit" className="compact-button" disabled={loading || !!other || Number(version) === selected.version}>
        {t(loading ? "Loading…" : "Compare Markdown source")}
      </button>
    </form>
    {error && <PageError message={error} />}
    {after && <><strong>v{before.version} → v{after.version}</strong>
      <MarkdownChanges before={before.body} after={after.body} /></>}
  </div>;
}

export function PromptLibrary({ picker, tool, projects, openLink, context, view, setView, pending, setPending, version }: Props) {
  const { t } = useI18n();
  const [query, setQuery] = useState<PromptQuery>({ ...defaults, project_id: picker ? context.project_id ?? 0 : context.project_id });
  const [rows, setRows] = useState<PromptPage>();
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [selected, setSelected] = useState<Prompt>();
  const [mutation, setMutation] = useState(0);
  const history = view.kind === "history" ? view : null;
  const page = history?.page ?? query.page;
  const key = (item: PromptSummary) => ({prompt_id:item.id, revision:item.revision});
  useEffect(() => {
    if (view.kind !== "list" && view.kind !== "history") return;
    let live = true;
    const timer = window.setTimeout(async () => {
      try {
        const result = view.kind === "history"
          ? await tool("list_prompt_versions", {prompt_id:view.item.id, page:view.page})
          : await tool("list_prompts", query);
        if (!live) return;
        if (!result.items.length && page > 1 && view.kind === "list") {
          setQuery({...query, page:page - 1});
          return;
        }
        setRows(result);
        setError("");
      } catch (cause) { if (live) setError(errorMessage(cause)); }
    }, query.query || query.tag || query.category ? 180 : 0);
    return () => { live=false; window.clearTimeout(timer); };
  }, [tool, query, view, version, mutation, page]);

  function navigate(next: PromptView) {
    setSelected(undefined);
    setError("");
    setNotice("");
    setRows(undefined);
    setView(next);
    if (!picker) window.scrollTo(0,0);
  }
  function change(patch: Partial<PromptQuery>) {
    setError("");
    setNotice("");
    setRows(undefined);
    setQuery({...query,page:1,...patch});
  }
  const close = () => navigate({kind:"list"});
  async function run(work: () => Promise<void>) {
    if (pending) return;
    setPending(true);
    setError("");
    setNotice("");
    try { await work(); } catch (cause) { setError(errorMessage(cause)); }
    finally { setPending(false); }
  }
  function open(item: PromptSummary, kind: "use" | "edit" | "duplicate" | "version") {
    void run(async () => {
      const prompt = await tool("get_prompt", {prompt_id:item.id,version:kind==="version" ? item.version : undefined});
      if (kind === "version") setSelected(prompt);
      else if (kind === "duplicate") navigate({kind:"create",source:prompt});
      else navigate({kind,item:prompt});
    });
  }
  const save: Save = (action, clear) => void run(async () => {
    const result = await tool("ui_manage_prompt",{action});
    clear?.();
    if (view.kind !== "list") {
      if (action.kind === "create" || action.kind === "edit") setQuery({...defaults,project_id:result.project_id ?? undefined});
      close();
      setNotice(t(action.kind==="restore" ? "Prompt restored." : "Prompt saved."));
    } else {
      setRows(undefined);
      setMutation(value => value+1);
    }
  });
  const title = view.kind === "list" ? t("Prompt library") : view.kind === "use" ? view.item.name :
    view.kind === "edit" ? t("Edit prompt") : view.kind === "create" ? t(view.source ? "Duplicate prompt" : "New prompt") :
    t("Version history") + " · " + view.item.name;
  const editor = view.kind === "create" ? view.source : view.kind === "edit" ? view.item : undefined;
  const go = (page:number) => history ? navigate({...history,page}) : change({page});
  return <AppPage id="prompt-page" title={title} back={view.kind === "list" ? undefined : {label:t("Back to prompts"), onClick:close, disabled:pending}}
    titleAside={view.kind === "list" && <>
      <button className="compact-button" aria-pressed={query.favorites_only} onClick={() => change({favorites_only:!query.favorites_only})}>{t("Favorites only")}</button>
      {!picker && <button className="compact-button" aria-pressed={query.archived} onClick={() => change({archived:!query.archived})}>{t("Archived")}</button>}
    </>}>
    {error && <PageError message={error} />}
    {notice && <p role="status">{notice}</p>}
    {view.kind === "list" && <FilterPanel id="prompt-filters" scope="prompts" label={t("Prompt filters")} searchLabel={t("Search prompts")}
      placeholder={t("Name, category, tag or content")} query={query.query} onQuery={query=>change({query})} onSubmit={()=>change({})}
      canClear={!!(query.query || query.tag || query.category || (!picker && query.project_id !== undefined) || query.favorites_only)}
      onClear={()=>change({...defaults,project_id:picker ? context.project_id ?? 0 : undefined,archived:query.archived})}>
      {!picker && <Choice label={t("Project and global prompts")} value={String(query.project_id ?? "")}
        options={[{value:"",label:t("All scopes")},{value:"0",label:t("Global")},...projects.map(p=>({value:String(p.id),label:p.name}))]}
        onChange={v=>change({project_id:v ? Number(v) : undefined})} />}
      <label className="field"><span>{t("Category")}</span><input maxLength={48} value={query.category} onChange={e=>change({category:e.target.value})}/></label>
      <label className="field"><span>{t("Tag")}</span><input maxLength={32} value={query.tag} onChange={e=>change({tag:e.target.value})}/></label>
    </FilterPanel>}
    {(view.kind === "edit" || view.kind === "create") && <DraftSlot id={"prompt:" + (view.kind === "create" && editor ? "duplicate" : view.kind) + ":" + (editor?.id ?? query.project_id ?? "new")} base={editor?.revision}>
      <PromptEditor item={editor} editing={view.kind==="edit"} project={query.project_id || undefined} projects={projects}
        openLink={openLink} tool={tool} pending={pending} save={save} close={close} />
    </DraftSlot>}
    {view.kind === "use" && <PromptUse tool={tool} item={view.item} projects={projects} context={{
      ...(query.project_id && query.project_id !== context.project_id ? {} : context),
      project_id: query.project_id || undefined,
    }} />}
    {(view.kind==="list" || history) && (!rows ? !error && <p role="status">{t("Loading…")}</p> :
      !rows.items.length ? <EmptyState>{t("No matching prompts.")}</EmptyState> : <>
        <ul className={history ? "prompt-history" : "project-list"} role="list">
          {rows.items.map(row => <li key={row.id + "-" + row.version} className="project-item prompt-item">
            <strong>{row.name}</strong>
            <div className="card-meta">
              <span className="card-chip">{row.project_id === null ? t("Global") : projects.find(p=>p.id===row.project_id)?.name ?? "#" + row.project_id}</span>
              <span className="card-chip">{row.category}</span>
              <TaskTags tags={row.tags} />
            </div>
            <div className="muted">v{row.version} · {row.author} · <Time timestamp={row.updated_at}/></div>
            <div className="project-item-actions">
              {history ? <button disabled={pending} onClick={()=>open(row,"version")}>{t("View version")}</button> : <>
                {!row.archived && <>
                  <button className="compact-button primary" disabled={pending} onClick={()=>open(row,"use")}>{t("Use prompt")}</button>
                </>}
                {!picker && <>
                {!row.archived && <>
                  <button className="compact-button" disabled={pending} onClick={()=>open(row,"edit")}>{t("Edit")}</button>
                  <button className="compact-button" disabled={pending} aria-pressed={row.favorite}
                    onClick={()=>save({kind:"favorite", ...key(row),favorite:!row.favorite})}>{t(row.favorite?"Unfavorite":"Favorite")}</button>
                </>}
                <button className="compact-button" disabled={pending} onClick={()=>open(row,"duplicate")}>{t("Duplicate prompt")}</button>
                <button className="compact-button" disabled={pending} onClick={()=>navigate({kind:"history",item:row,page:1})}>{t("Version history")}</button>
                <button className="compact-button" disabled={pending}
                  onClick={()=>save({kind:"archive",...key(row),archived:!row.archived})}>{t(row.archived?"Unarchive prompt":"Archive")}</button>
                </>}
              </>}
            </div>
            {history && selected?.version === row.version && <>
              <pre>{selected.body}</pre>
              {history.item.version > 1 &&
                <PromptComparison selected={selected} latest={history.item.version} tool={tool} />}
              {!history.item.archived && row.version !== history.item.version && <>
                <span className="muted">{t("Restoring creates a new version and keeps the current scope.")}</span>
                <button disabled={pending} onClick={()=>save({kind:"restore", ...key(history.item),version:row.version})}>{t("Restore this version")}</button>
              </>}
            </>}
          </li>)}
        </ul>
        <PageButtons label={title} page={page} previous={page>1?()=>go(page-1):undefined} next={rows.has_more?()=>go(page+1):undefined}/>
      </>)}
  </AppPage>;
}
