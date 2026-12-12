import { DraftSlot, useDraftForm, useInitialDraft } from "./drafts";
import { EditHistory } from "./edit-history";
import { AttachmentList, useAttachments } from "./attachments";
import { useCallback, useEffect, useImperativeHandle, useLayoutEffect, useRef, useState, type FormEvent, type Ref } from "react";
import { Choice, LinkArea, Markdown, Time } from "./controls";
import {
  severityLabels, errorMessage, type AttachmentChanges, type Defect, type DefectAction, type Severity, type DefectDraft, type DefectRoute, type DefectSummary, type DefectView, type OpenLink,
  type Page, type ProjectOverview, type DefectOrigin, type Tool,
} from "./contract";
import { DefectStatusFilter, FilterPanel } from "./filter-panel";
import { useI18n } from "./i18n";
import { DefectBadges, DefectCard } from "./cards";
import { EditIcon } from "./icons";
import { MarkdownField } from "./markdown-field";
import { FormActions, AppPage, Pagination } from "./page";

function isSeverity(value: string): value is Severity {
  return Object.hasOwn(severityLabels, value);
}

function SeverityChoice({ value, onChange }: {
  value: Severity | null;
  onChange: (severity: Severity) => void;
}) {
  const { t } = useI18n();
  return <Choice label={t("Severity")} value={value}
    options={[
      ...(value === null ? [{ value: "", label: t("Ungraded") }] : []),
      ...Object.entries(severityLabels).map(([value, label]) => ({ value, label: t(label) })),
    ]}
    onChange={(next) => { if (isSeverity(next)) onChange(next); }} />;
}

function DefectEditor({ defect, projects, defaultProject, tool, openLink, pending, onSave, onCancel }: {
  defect?: Defect;
  projects: ProjectOverview[];
  defaultProject: number | null;
  tool: Tool;
  openLink: OpenLink;
  pending: boolean;
  onSave: (draft: DefectDraft, readFiles: () => Promise<AttachmentChanges>, clear: () => void) => void;
  onCancel: () => void;
}) {
  const { t } = useI18n();
  const { snapshot } = useInitialDraft();
  const files = useAttachments(defect?.attachments ?? [], tool, pending, "defect");
  const [severity, setSeverity] = useState<Severity | null>(snapshot?.severity === undefined ? (defect ? defect.severity : "normal") : snapshot.severity);
  const [project, setProject] = useState(snapshot?.project === undefined ? (defect ? defect.project_id : defaultProject) : snapshot.project);
  const auto = useDraftForm({ choices: { severity, project, removed: files.removed, log: files.log }, added: files.added, pending });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (pending || auto.blocked) return;
    const data = new FormData(event.currentTarget);
    onSave({
      title: String(data.get("title") ?? ""),
      description: String(data.get("description") ?? ""),
      project_id: project,
      severity,
    }, files.changes, auto.clear);
  }

  return <form className="page-form defect-form" ref={auto.ref} onInput={auto.onInput} onSubmit={submit} onPaste={files.onPaste}>
    {auto.notice}
    <label className="field">{t("Title")}
      <input name="title" autoFocus defaultValue={snapshot?.fields.title ?? defect?.title} maxLength={160} required />
    </label>
    <MarkdownField name="description" label={t("Description (Markdown)")} tool={tool} openLink={openLink}
      defaultValue={snapshot?.fields.description ?? defect?.description} maxLength={16000} />
    {files.editor}
    <div className="task-planning-fields">
      <SeverityChoice value={severity} onChange={setSeverity} />
      <Choice label={t("Project")} value={project === null ? "" : String(project)}
        options={[{ value: "", label: t("No project") }, ...projects.filter(p => !p.archived || p.id === project).map((item) => ({
          value: String(item.id), label: item.name,
        }))]} onChange={(value) => setProject(value ? Number(value) : null)} />
    </div>
    <FormActions submitDisabled={auto.blocked} onCancel={onCancel} pending={pending} submitLabel={t(defect ? "Save changes" : "Record defect")} />
  </form>;
}

function DefectList({ view, result, projects, onChange, onSearch }: {
  view: DefectView;
  result?: DefectResult;
  projects: ProjectOverview[];
  onChange: (next: DefectView) => void;
  onSearch: () => void;
}) {
  const { t, diagnostic } = useI18n();
  const { status, severity, query, cursors } = view;
  const page = result && "page" in result ? result.page : undefined;
  const nextCursor = page?.next_before_id;

  return <>
    <FilterPanel id="defect-filters" scope="defects" label={t("Filter defects")} searchLabel={t("Search defects")}
      placeholder={t("Search by title or defect number")} query={query}
      onQuery={(next) => onChange({ ...view, query: next, cursors: [] })}
      onSubmit={onSearch} canClear={status !== "needs_review" || !!severity || Boolean(query)}
      onClear={() => onChange({ ...view, status: "needs_review", severity: undefined, query: "", cursors: [] })}>
      <DefectStatusFilter value={status} onChange={(status) => onChange({ ...view, status, cursors: [] })} />
      <Choice label={t("Severity")} value={severity ?? ""}
        options={[{ value: "", label: t("All severities") },
          ...Object.entries(severityLabels).map(([value, label]) => ({ value, label: t(label) }))]}
        onChange={(value) => onChange({ ...view, severity: isSeverity(value) ? value : undefined, cursors: [] })} />
    </FilterPanel>
    {!result && <p className="muted" role="status">{t("Loading…")}</p>}
    {result && "error" in result && <p className="error" role="alert">{diagnostic(result.error)}</p>}
    {page?.items.length === 0 && <p className="lane-empty" role="status">
      {t(query || severity ? "No matching defects." : status === "converted" ? "No converted defects." :
        status === "needs_review" ? "No defects awaiting review." : "No matching defects.")}
    </p>}
    {page && page.items.length > 0 && <ul className="defect-list" role="list">
      {page.items.map((item) => {
        const project = projects.find(({ id }) => id === item.project_id);
        return <li key={item.id}>
          <DefectCard item={item} context={{ projectName: project?.name }}
            onOpen={() => onChange({ ...view, route: { kind: "detail", id: item.id } })} />
        </li>;
      })}
    </ul>}
    <Pagination label={t("Defect pages")} cursors={cursors} nextCursor={nextCursor}
      onChange={(next) => onChange({ ...view, cursors: next })} />
  </>;
}

interface DecisionProps {
  pending: boolean;
  onAction: (action: DefectAction, clear?: () => void) => void;
}

function VerifyDefect({ pending, onAction, closed }: DecisionProps & { closed: boolean }) {
  const { t } = useI18n();
  const { snapshot } = useInitialDraft();
  const auto = useDraftForm({ pending });
  return <>
    {!closed && <><p>{t("The task is complete. Verify the fix before closing this defect.")}</p>
    <div><button type="button" className="primary" onClick={() => onAction({ kind: "verify" }, auto.clear)}>
      {t("Verify and close")}
    </button></div></>}
    <details open={snapshot ? true : undefined}>
      <summary>{t(closed ? "Reopen defect" : "Verification failed")}</summary>
      <form className="defect-return" ref={auto.ref} onInput={auto.onInput} onSubmit={(event) => {
        event.preventDefault();
        const reason = String(new FormData(event.currentTarget).get("reason") ?? "");
        if (!pending && !auto.blocked) onAction({ kind: closed ? "reopen" : "return", reason }, auto.clear);
      }}>
        {auto.notice}
        <label className="field">{t("What still needs fixing?")}
          <textarea name="reason" defaultValue={snapshot?.fields.reason} required maxLength={8000} />
        </label>
        <p className="muted">{t("Returning the task also removes it from the archive if archived.")}</p>
        <div><button type="submit" disabled={auto.blocked} className="danger">{t(closed ? "Reopen defect" : "Return for repair")}</button></div>
      </form>
    </details>
  </>;
}

function DefectDecisions({ defect, pending, onAction }: DecisionProps & { defect: Defect }) {
  const { t } = useI18n();
  return <fieldset className="defect-decisions" disabled={pending}>
    {defect.status === "needs_review" && <>
      <h3>{t("Triage")}</h3>
      <div className="actions">
        <button type="button" onClick={() => onAction({ kind: "defer" })}>{t("Defer")}</button>
        <button type="button" onClick={() => onAction({ kind: "ignore" })}>{t("Ignore")}</button>
        <button type="button" onClick={() => onAction({ kind: "false_positive" })}>{t("False positive")}</button>
      </div>
      <details>
        <summary>{t("Mark as duplicate")}</summary>
        <form className="defect-duplicate" onSubmit={(event) => {
          event.preventDefault();
          const original_id = Number(new FormData(event.currentTarget).get("original_id"));
          if (!pending && Number.isSafeInteger(original_id)) onAction({ kind: "duplicate", original_id });
        }}>
          <label className="field">{t("Original defect number")}
            <input name="original_id" type="number" min="1" max={Number.MAX_SAFE_INTEGER} required />
          </label>
          <button type="submit">{t("Mark as duplicate")}</button>
        </form>
      </details>
    </>}
    {defect.task_id === null && defect.status !== "needs_review" &&
      <div><button type="button" onClick={() => onAction({ kind: "restore" })}>{t("Restore to Needs review")}</button></div>}
    {(defect.status === "awaiting_verification" || defect.status === "closed") &&
      <DraftSlot id={"repair:" + defect.id} base={defect.edit_revision}>
        <VerifyDefect closed={defect.status === "closed"} pending={pending} onAction={onAction} />
      </DraftSlot>}
    {defect.task_id !== null && <SeverityChoice value={defect.severity}
      onChange={(severity) => onAction({ kind: "set_severity", severity })} />}
  </fieldset>;
}

type DefectResult = { page: Page<DefectSummary> } | { defect: Defect } | { error: string };

export interface DefectsHandle {
  refresh: () => Promise<void>;
  canRefresh: () => boolean;
}

export function Defects({ view, pageId, viewRef, active, pending, projects, defaultProject, tool, openLink, onChange, onTask, onBackToOrigin, onPendingChange, onChanged }: {
  view: DefectView;
  pageId: string;
  viewRef: Ref<DefectsHandle>;
  active: boolean;
  pending: boolean;
  projects: ProjectOverview[];
  defaultProject: number | null;
  tool: Tool;
  openLink: OpenLink;
  onChange: (next: DefectView) => void;
  onTask: (id: number) => void;
  onBackToOrigin: (origin: DefectOrigin) => void;
  onPendingChange: (pending: boolean) => void;
  onChanged: () => void;
}) {
  const { t, diagnostic } = useI18n();
  const { route } = view;
  const [data, setData] = useState<{ view: DefectView; result: DefectResult }>();
  const [failure, setFailure] = useState<{ route: DefectRoute; message: string }>();
  const request = useRef<{ view: DefectView; promise: Promise<void> } | undefined>(undefined);
  const loadedEdit = useRef<DefectView | undefined>(undefined);
  const lastQuery = useRef(view.query);
  const queuedQuery = useRef<number | undefined>(undefined);
  const heading = useRef<HTMLHeadingElement>(null);
  const formOpen = route.kind === "create" || route.kind === "edit";

  const refresh = useCallback(async () => {
    window.clearTimeout(queuedQuery.current);
    queuedQuery.current = undefined;
    if (!active || route.kind === "create" || (route.kind === "edit" && loadedEdit.current === view)) return;
    if (request.current?.view === view) return request.current.promise;
    const response: Promise<DefectResult> = "id" in route
      ? tool("ui_get_defect", { defect_id: route.id }).then((defect) => ({ defect }))
      : tool("ui_list_defects", {
        status: view.status, severity: view.severity, query: view.query.trim(), before_id: view.cursors.at(-1),
      }).then((page) => ({ page }));
    const promise = response.catch((cause: unknown) => ({ error: errorMessage(cause) })).then((result) => {
      if (request.current?.promise === promise) {
        if (route.kind === "edit" && "defect" in result) loadedEdit.current = view;
        setData({ view, result });
        request.current = undefined;
      }
    });
    request.current = { view, promise };
    return promise;
  }, [active, route, tool, view]);

  useEffect(() => {
    if (!active) return;
    const typing = route.kind === "list" && view.query !== "" && view.query !== lastQuery.current;
    lastQuery.current = view.query;
    if (typing) queuedQuery.current = window.setTimeout(() => void refresh(), 180);
    else void refresh();
    return () => {
      window.clearTimeout(queuedQuery.current);
      queuedQuery.current = undefined;
      if (request.current?.view === view) request.current = undefined;
    };
  }, [active, refresh, route, view]);

  useLayoutEffect(() => {
    if (active && !formOpen) heading.current?.focus({ preventScroll: true });
  }, [active, formOpen, route]);

  useImperativeHandle(viewRef, () => ({
    refresh,
    canRefresh: () => !pending && !formOpen && queuedQuery.current === undefined,
  }));

  function go(next: DefectRoute) {
    setFailure(undefined);
    onChange({ ...view, route: next });
  }

  function report(message: string) {
    setFailure({ route, message });
  }

  async function run(action: () => Promise<void>) {
    onPendingChange(true);
    setFailure(undefined);
    try {
      await action();
      onChanged();
    } catch (cause) {
      report(errorMessage(cause));
    } finally {
      onPendingChange(false);
    }
  }

  const result = data?.view === view ? data.result : undefined;
  const defect = result && "defect" in result ? result.defect : undefined;
  const currentProject = projects.find((project) => project.id === defect?.project_id);
  const readError = result && "error" in result ? result.error : "";
  const writeError = failure?.route === route ? failure.message : "";
  const title = route.kind === "create" ? t("New defect") :
    route.kind === "edit" ? t("Edit defect") : defect?.title ?? t("Defects");

  if (route.kind === "list") {
    return <AppPage id={pageId} label={t("Defects")}>
      <DefectList view={view} projects={projects} result={result} onChange={onChange} onSearch={() => void refresh()} />
    </AppPage>;
  }

  const previousDefect = route.kind === "detail" ? route.fromDuplicate : undefined;
  const origin = route.kind === "edit" || previousDefect ? undefined : view.origin;
  const draftId = defect ? "defect:edit:" + defect.id : origin?.page === "project-detail" ? "defect:project:" + origin.project.id : "defect:new";
  function decide(item: Defect, action: DefectAction, clear?: () => void) {
    if (pending) return;
    void run(async () => {
      const updated = await tool("ui_defect_action", {
        defect_id: item.id, expected_revision: item.edit_revision, action,
      });
      clear?.();
      // An older poll must not replace the result of this decision.
      request.current = undefined;
      setData({ view, result: { defect: updated } });
    });
  }

  function back() {
    if (previousDefect) return go({ kind: "detail", id: previousDefect });
    if (origin) {
      if (route.kind === "create") onChange({ ...view, route: { kind: "list" }, origin: undefined });
      return onBackToOrigin(origin);
    }
    go(route.kind === "edit" ? { ...route, kind: "detail" } : { kind: "list" });
  }

  return <AppPage id={pageId} title={title} titleRef={heading}
    back={{ label: t(route.kind === "edit" || previousDefect ? "Back to defect" : origin?.page === "card" ? "Back to card" : origin?.page === "search" ? "Back to search" : origin?.page === "dashboard" ? "Back to dashboard" : origin ? "Back to project" : "Back to defects"), onClick: back, disabled: pending }}
    actions={route.kind === "detail" && defect && <>
      <button type="button" disabled={pending} onClick={() => go({ ...route, kind: "edit", id: defect.id })}>
        <EditIcon />{t("Edit defect")}
      </button>
      {defect.status === "needs_review" && <button type="button" className="primary" disabled={pending} onClick={() => void run(async () => {
        const task = await tool("ui_convert_defect", { defect_id: defect.id, expected_revision: defect.edit_revision });
        setData(undefined);
        onTask(task.id);
      })}>{t("Convert to task")}</button>}
    {defect.task_id !== null && <button id="open-defect-task" disabled={pending} type="button" className={defect.status === "awaiting_verification" ? undefined : "primary"} onClick={() => {
      if (defect.task_id !== null) onTask(defect.task_id);
    }}>{t("Open task {task}", { task: `#${defect.task_id}` })}</button>}
    </>}>
    {(writeError || readError) && <p className="error" role="alert">{diagnostic(writeError || readError)}</p>}
    {!result && route.kind !== "create" && <p className="muted" role="status">{t("Loading…")}</p>}
    {route.kind === "detail" && defect && <section className="defect-detail">
      <div className="detail-status">
        <span className="task-id">#{defect.id}</span>
        <DefectBadges item={defect} />
        <span className="card-chip">{defect.reporting_agent
          ? t("Agent report · {agent}", { agent: defect.reporting_agent }) : t("Recorded by you")}</span>
        {currentProject && <span className="card-chip card-project">{currentProject.name}</span>}
        <span className="detail-meta"><Time timestamp={defect.created_at} /></span>
      </div>
      {defect.possible_duplicates.length > 0 && <section className="detail-section">
        <h3>{t("Possible duplicates")}</h3>
        <div className="actions">{defect.possible_duplicates.map(item =>
          <button key={item.id} type="button" disabled={pending}
            onClick={() => go({ kind: "detail", id: item.id, fromDuplicate: defect.id })}>
            #{item.id} {item.title}
          </button>)}</div>
      </section>}
      {defect.duplicate_of !== null && <div>
        <button type="button" disabled={pending} onClick={() => {
          if (defect.duplicate_of !== null) go({ kind: "detail", id: defect.duplicate_of, fromDuplicate: defect.id });
        }}>{t("Original defect {defect}", { defect: `#${defect.duplicate_of}` })}</button>
      </div>}
      {defect.description_html && <LinkArea openLink={openLink} report={report}>
        <Markdown html={defect.description_html} />
      </LinkArea>}
      <AttachmentList files={defect.attachments} tool={tool} owner="defect" />
      <EditHistory key={defect.id + ":" + defect.edit_revision} tool={tool} target={{ defect: defect.id }} />
      <DefectDecisions key={defect.id} defect={defect} pending={pending} onAction={(action, clear) => decide(defect, action, clear)} />
    </section>}
    {(route.kind === "create" || (route.kind === "edit" && defect)) &&
      <DraftSlot key={draftId} id={draftId} base={defect?.edit_revision}>
        <DefectEditor defect={defect} projects={projects} defaultProject={defaultProject}
          tool={tool} openLink={openLink} pending={pending}
          onCancel={back}
          onSave={(draft, readFiles, clear) => void run(async () => {
            const attachments = await readFiles();
            const saved = defect
              ? await tool("ui_edit_defect", { attachments, defect_id: defect.id, expected_revision: defect.edit_revision, draft })
              : await tool("ui_create_defect", { attachments, draft });
            clear();
            const next = { ...route, kind: "detail", id: saved.id } as const;
            if (route.kind === "create" && origin?.page === "project-detail" && saved.project_id === origin.project.id) {
              onChange({ ...view, route: next, origin: {
                ...origin, project: { ...origin.project, defects: [] },
              } });
            } else go(next);
          })} />
      </DraftSlot>}
  </AppPage>;
}
