import { DraftSlot, useDraftForm, useInitialDraft } from "./drafts";
import { useState } from "react";
import { EnvironmentChips, LinkArea } from "./controls";
import { environmentBranch, errorMessage, type ProjectAction, type OpenLink, type Project, type ProjectOverview, type ProjectDraft, type Tool } from "./contract";
import { useI18n } from "./i18n";
import { BranchIcon, EditIcon, FolderIcon, TrashIcon } from "./icons";
import { MarkdownField } from "./markdown-field";
import { FormActions, AppPage } from "./page";

export type ProjectPageMode = "list" | "create" | { editing: Project };

export function ProjectInfo({ project }: { project: Project }) {
  const { t } = useI18n();
  const repo = project.repository;
  return <>
    <div className="project-item-repo">
      {repo ? (/^https?:\/\//i.test(repo) ? <a href={repo} title={repo}>{repo}</a> : <code>{repo}</code>)
        : <span className="muted">{t("No repository configured")}</span>}
    </div>
    {project.default_branch && (
      <span className="project-branch-chip">
        <BranchIcon className="icon icon-xs" />
        <span>{project.default_branch}</span>
      </span>
    )}
    {project.target_environments.length > 0 && <div className="git-environments">
      <span className="muted">{t("Target environments")}</span>
      <EnvironmentChips project={project} />
    </div>}
  </>;
}

export function ProjectCardHeader({ project, focusId, disabled, onOpen }: {
  project: Project;
  focusId: string;
  disabled?: boolean;
  onOpen: (id: number) => void;
}) {
  const { t } = useI18n();
  return <button type="button" className="grid-card-header project-open" id={focusId}
    disabled={disabled} onClick={() => onOpen(project.id)}>
    <FolderIcon className="grid-card-icon" />
    <strong>{project.name}</strong>
    <span className="card-chip">{t("{count} tasks", { count: project.task_count })}</span>
  </button>;
}

export function ProjectMetrics({ project }: { project: ProjectOverview }) {
  const { t } = useI18n();
  return <dl className="project-metrics">
    <div><dt>{t("Unfinished tasks")}</dt><dd>{project.unfinished_count}</dd></div>
    <div><dt>{t("Pending defects")}</dt><dd>{project.pending_defect_count}</dd></div>
    <div><dt>{t("Overdue tasks")}</dt>
      <dd className={project.overdue_count > 0 ? "overdue-total" : undefined}>{project.overdue_count}</dd>
    </div>
  </dl>;
}

export function ProjectProgress({ project }: { project: ProjectOverview }) {
  const { t } = useI18n();
  const total = project.completed_count + project.unfinished_count;
  const percent = total ? Math.round(project.completed_count * 100 / total) : 0;
  return <label className="completion"><progress max="100" value={percent} />
    {project.completed_count}/{total} · {percent}% {t("Done")}</label>;
}

export function ProjectTools({ project, pending, apply }: {
  project: ProjectOverview; pending: boolean; apply: (action: ProjectAction) => void;
}) {
  const { t } = useI18n();
  const project_id = project.id;
  return <div className="project-tools">
    <ProjectProgress project={project} />
    <div className="actions">
      <button className="compact-button" type="button" disabled={pending} aria-pressed={project.favorite}
        onClick={() => apply({ kind: "favorite", project_id, value: !project.favorite })}>
        {project.favorite ? "★ " : "☆ "}{t(project.favorite ? "Unfavorite" : "Favorite")}</button>
      <button className="compact-button" type="button" disabled={pending}
        onClick={() => apply({ kind: "archive_project", project_id, value: !project.archived })}>
        {t(project.archived ? "Restore project" : "Archive project")}</button>
    </div>
    {project.repository_shortcuts && <details>
      <summary>{t("Open repository")}</summary>
      <div className="actions">{([["finder", "Finder"], ["terminal", t("Terminal")], ["editor", "VS Code"], ["codex", "Codex"], ["cursor", "Cursor"], ["antigravity", "Antigravity"]] as const)
        .map(([app, label]) => <button key={app} className="compact-button" type="button" disabled={pending}
          onClick={() => apply({ kind: "open_repository", project_id, app })}>{label}</button>)}</div>
    </details>}
  </div>;
}

export function Projects({ showArchived, setShowArchived, projects, mode, onModeChange, onOpen, pending, onPendingChange, tool, openLink, onChanged, report }: {
  showArchived: boolean; setShowArchived: (show: boolean) => void;
  projects: ProjectOverview[];
  mode: ProjectPageMode;
  onModeChange: (next: ProjectPageMode) => void;
  onOpen: (projectId: number) => void;
  pending: boolean;
  onPendingChange: (pending: boolean) => void;
  tool: Tool;
  openLink: OpenLink;
  onChanged: (change?: { deletedProjectId?: number }) => Promise<void>;
  report: (message: string) => void;
}) {
  const { t, diagnostic } = useI18n();
  const [deleting, setDeleting] = useState<Project | null>(null);
  const [failure, setFailure] = useState<{ mode: ProjectPageMode; message: string }>();
  const visible = projects.filter(project => showArchived || !project.archived);
  const editingProject = typeof mode === "object" ? mode.editing : null;
  const draftId = editingProject ? "project:edit:" + editingProject.id : "project:new";
  const error = failure?.mode === mode ? failure.message : "";

  function changeMode(next: ProjectPageMode) {
    setDeleting(null);
    setFailure(undefined);
    onModeChange(next);
    window.scrollTo(0, 0);
  }

  async function run(action: () => Promise<void>) {
    if (pending) return;
    onPendingChange(true);
    setFailure(undefined);
    try {
      await action();
    } catch (cause) {
      setFailure({ mode, message: errorMessage(cause) });
    } finally {
      onPendingChange(false);
    }
  }

  function submitForm(draft: ProjectDraft, clear: () => void) {
    void run(async () => {
      if (editingProject) {
        await tool("ui_update_project", { project_id: editingProject.id, expected_updated_at: editingProject.updated_at, ...draft });
      } else {
        await tool("ui_create_project", draft);
      }
      clear();
      changeMode("list");
      await onChanged();
    });
  }

  function confirmDelete(project: Project) {
    void run(async () => {
      await tool("ui_delete_project", { project_id: project.id, expected_updated_at: project.updated_at });
      setDeleting(null);
      await onChanged({ deletedProjectId: project.id });
    });
  }

  return (
    <AppPage id="project-page" title={t(mode === "list" ? "Project management" : editingProject ? "Edit project" : "New project")}
      titleAside={mode === "list" && <><span className="lane-count">{visible.length}</span>
        <button className="compact-button" type="button" aria-pressed={showArchived}
          onClick={() => setShowArchived(!showArchived)}>{t(showArchived ? "Hide archived projects" : "Show archived projects")}</button></>}
      back={mode !== "list" ? { label: t("Back to projects"), onClick: () => changeMode("list"), disabled: pending } : undefined}>
      {error && <p className="error" role="alert">{diagnostic(error)}</p>}
      {mode === "list" ? (
        visible.length === 0 ? <p className="lane-empty" role="status">{t(projects.length ? "All projects are archived." : "No projects yet.")}</p> : (
          <LinkArea openLink={openLink} report={report}>
            <ul className="project-list" role="list">
              {visible.map((project) => {
                const confirming = deleting?.id === project.id && deleting.updated_at === project.updated_at;
                return (
                  <li className="project-item" key={project.id}>
                    <ProjectCardHeader project={project} focusId={`project-card-${project.id}`} disabled={pending} onOpen={onOpen} />
                    <ProjectMetrics project={project} />
                    <div className="project-summary">
                      <ProjectInfo project={project} />
                      {project.notes_excerpt && <p className="project-item-notes">{project.notes_excerpt}</p>}
                    </div>
                    <ProjectTools project={project} pending={pending} apply={action => void run(async () => {
                      await tool("ui_plan", { action });
                      if (action.kind !== "open_repository") await onChanged();
                    })} />
                    <div className="project-item-actions">
                      <button type="button" className="compact-button" onClick={() => changeMode({ editing: project })} disabled={pending}>
                        <EditIcon className="icon icon-xs" />
                        <span>{t("Edit")}</span>
                      </button>
                      <button type="button" className="compact-button danger" disabled={pending} aria-expanded={confirming}
                        onClick={() => { setFailure(undefined); setDeleting(confirming ? null : project); }}>
                        <TrashIcon className="icon icon-xs" />
                        <span>{t("Delete")}</span>
                      </button>
                    </div>
                    {confirming && (
                      <div className="project-delete-confirm" role="region" aria-label={t("Delete project")}>
                        <p>
                          {project.task_count > 0
                            ? t("Delete {name}? {count} linked tasks will keep their history and become unassigned.", { name: project.name, count: project.task_count })
                            : t("Delete {name}?", { name: project.name })}
                        </p>
                        <div className="actions">
                          <button type="button" className="compact-button" disabled={pending}
                            onClick={() => setDeleting(null)}>{t("Cancel")}</button>
                          <button type="button" className="compact-button danger-solid" disabled={pending}
                            onClick={() => confirmDelete(project)}>{t("Confirm delete")}</button>
                        </div>
                      </div>
                    )}
                  </li>
                );
              })}
            </ul>
          </LinkArea>
        )
      ) : (
        <DraftSlot key={draftId} id={draftId} base={editingProject ? JSON.stringify([
          editingProject.name, editingProject.repository, editingProject.default_branch, editingProject.notes, editingProject.target_environments,
          editingProject.environment_branches,
        ]) : undefined}>
          <ProjectEditor tool={tool} openLink={openLink} editingProject={editingProject} pending={pending} onSubmit={submitForm} close={() => changeMode("list")} />
        </DraftSlot>
      )}
    </AppPage>
  );
}

function ProjectEditor({ editingProject, pending, onSubmit, close, tool, openLink }: {
  tool: Tool;
  openLink: OpenLink;
  editingProject: Project | null;
  pending: boolean;
  onSubmit: (draft: ProjectDraft, clear: () => void) => void;
  close: () => void;
}) {
  const { t } = useI18n();
  const { snapshot } = useInitialDraft();
  const [environmentRows, setRows] = useState(() => snapshot?.environmentRows ??
    editingProject?.target_environments.map((name, id) => ({
      id, name, branch: environmentBranch(editingProject, name) ?? "",
    })) ?? []);
  const auto = useDraftForm({ pending, choices: { environmentRows } });
  function changeRow(id: number, change: { name: string } | { branch: string }) {
    setRows(rows => rows.map(row => row.id === id ? { ...row, ...change } : row));
  }
  return (
    <form className="page-form" ref={auto.ref} onInput={auto.onInput} onSubmit={(event) => {
      event.preventDefault();
      if (auto.blocked || pending) return;
      const data = new FormData(event.currentTarget);
      const text = (name: string) => String(data.get(name) ?? "");
      onSubmit({
        name: text("name"),
        repository: text("repository").trim() || null,
        default_branch: text("default_branch").trim() || null,
        target_environments: environmentRows.map(row => row.name.trim()),
        environment_branches: Object.fromEntries(environmentRows.filter(row => row.branch.trim())
          .map(row => [row.name.trim(), row.branch.trim()])),
        notes: text("notes"),
      }, auto.clear);
    }}>
      {auto.notice}
      <label className="field">
        <span>{t("Project name")}</span>
        <input name="name" defaultValue={snapshot?.fields.name ?? editingProject?.name ?? ""} maxLength={120} required autoFocus />
      </label>
      <label className="field">
        <span>{t("Repository path or URL (optional)")}</span>
        <input name="repository" defaultValue={snapshot?.fields.repository ?? editingProject?.repository ?? ""} maxLength={2000}
          placeholder="/path/to/repository or https://github.com/org/repo" />
      </label>
      <label className="field">
        <span>{t("Default release branch (optional)")}</span>
        <input name="default_branch" defaultValue={snapshot?.fields.default_branch ?? editingProject?.default_branch ?? ""} maxLength={255}
          placeholder="main" />
      </label>
      <fieldset className="project-environments" disabled={pending}>
        <legend>{t("Environment branches")}</legend>
        <span className="muted">{t("New deliveries use these target branches. Existing records keep their original branches.")}</span>
        {environmentRows.map(row => <div className="project-environment" key={row.id}>
          <label className="field">
            <span>{t("Environment name")}</span>
            <input value={row.name} required maxLength={64} placeholder="beta"
              onChange={event => changeRow(row.id, { name: event.target.value })} />
          </label>
          <label className="field">
            <span>{t("Target branch (optional)")}</span>
            <input value={row.branch} maxLength={1024} spellCheck={false} placeholder="origin/beta"
              onChange={event => changeRow(row.id, { branch: event.target.value })} />
          </label>
          <button type="button" className="compact-button" aria-label={t("Remove environment {name}", { name: row.name })}
            onClick={() => setRows(rows => rows.filter(item => item.id !== row.id))}>{t("Remove")}</button>
        </div>)}
        <button type="button" className="compact-button" disabled={environmentRows.length >= 32}
          onClick={() => setRows(rows => [...rows, { id: (rows.at(-1)?.id ?? -1) + 1, name: "", branch: "" }])}>
          {t("Add environment")}
        </button>
      </fieldset>
      <MarkdownField label={t("Project notes and acceptance standards (optional, Markdown)")} name="notes" tool={tool} openLink={openLink}
        defaultValue={snapshot?.fields.notes ?? editingProject?.notes ?? ""} maxLength={4000}
        placeholder={t("Include tests, build steps, conventions, completion criteria and sources.")} />
      <FormActions onCancel={close} submitDisabled={auto.blocked} pending={pending} submitLabel={t(editingProject ? "Save project" : "Create project")} />
    </form>
  );
}
