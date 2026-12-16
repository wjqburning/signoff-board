import { TaskTemplates } from "./task-planning";
import { useDraftForm, useInitialDraft } from "./drafts";
import { useAttachments } from "./attachments";
import { useEffect, useState, type FormEvent } from "react";
import { Choice, type ChoiceItem } from "./controls";
import { useI18n } from "./i18n";
import { TagEditor, mergeTags } from "./task-tags";
import { PriorityField, TaskDateField } from "./task-fields";
import { BranchIcon } from "./icons";
import { MarkdownField } from "./markdown-field";
import { FormActions, AppPage } from "./page";
import {
  contextFields, errorMessage, sourceLabels,
  type Draft, type InitialStatus, type OpenLink, type Priority, type ProjectOverview, type Project, type Task, type TaskContext, type TaskDetail, type Tool,
} from "./contract";

function normalizeRepository(value: string): string {
  return value.trim().replace(/\/+$/, "").replace(/\.git$/i, "").toLowerCase();
}

export function TaskEditor({ pageId, backLabel, detail, parent, active, pending, onPendingChange, projects, availableTags, defaultProjectId, defaultPlannedDate, defaultDueDate, tool, openLink, close, saved }: {
  pageId: string;
  backLabel: string;
  detail: TaskDetail | null;
  parent?: Task;
  active: boolean;
  pending: boolean;
  onPendingChange: (pending: boolean) => void;
  projects: ProjectOverview[];
  availableTags: string[];
  defaultProjectId: number | null;
  defaultDueDate?: string;
  defaultPlannedDate?: string;
  tool: Tool;
  openLink: OpenLink;
  close: () => void;
  saved: (task: Task) => void;
}) {
  const { t, diagnostic } = useI18n();
  const { snapshot } = useInitialDraft();
  const fields = snapshot?.fields;
  const [error, setError] = useState("");
  const [previewing, setPreviewing] = useState(false);
  const [sourceFeedback, setSourceFeedback] = useState<{ message: string; error?: boolean }>();
  const task = detail?.task;
  const [criteria, setCriteria] = useState<string[]>(() => {
    if (snapshot?.criteria) return snapshot.criteria;
    // Old drafts used a single textarea. Recover the original boundaries when untouched.
    const legacy = fields?.criteria;
    if (legacy !== undefined && legacy !== task?.criteria.join("\n")) return legacy.split(/\r?\n/);
    return task?.criteria.length ? task.criteria : [""];
  });
  const entries = criteria.map(value => value.trim()).filter(Boolean);
  const files = useAttachments(detail?.attachments ?? [], tool, pending, "task");
  const title = task ? "Edit task" : parent ? "New subtask" : "New task";
  const [status, setStatus] = useState<InitialStatus>(snapshot?.status ?? "planned");
  const [priority, setPriority] = useState<Priority>(snapshot?.priority ?? task?.priority ?? "normal");
  const [tags, setTags] = useState(snapshot?.tags ?? task?.tags ?? []);
  const [tagInput, setTagInput] = useState(snapshot?.tagInput ?? "");
  const criteriaRequired = (task?.status ?? status) === "ready" || !!task?.agent;
  const initialProjectId = task || parent
    ? ((task ?? parent)?.project?.id ?? null)
    : (projects.some((p) => p.id === defaultProjectId) ? defaultProjectId : null);
  const [projectId, setProjectId] = useState<number | null>(snapshot?.project === undefined ? initialProjectId : snapshot.project);
  const auto = useDraftForm({ choices: { status, priority, tags, tagInput, criteria, project: projectId, removed: files.removed, log: files.log },
    added: files.added, pending });
  const formRef = auto.ref;

  const selectedProject = projectId === null
    ? null
    : projects.find((project) => project.id === projectId) ?? (task?.project?.id === projectId ? task.project : null);

  const projectOptions: ChoiceItem[] = [
    { value: "", label: t("No project") },
    ...projects.filter(p => !p.archived || p.id === projectId).map((project) => ({ value: String(project.id), label: project.name })),
  ];
  if (selectedProject && !projects.some((project) => project.id === selectedProject.id)) {
    projectOptions.push({ value: String(selectedProject.id), label: selectedProject.name });
  }

  useEffect(() => {
    if (active) formRef.current?.querySelector<HTMLElement>('input[name="title"]')?.focus({ preventScroll: true });
  }, [active]);

  async function previewSource(form: HTMLFormElement) {
    const sourceField = form.elements.namedItem("source_url");
    if (!(sourceField instanceof HTMLInputElement) || !sourceField.value.trim()) {
      setSourceFeedback({ message: "Enter a source link first.", error: true });
      sourceField instanceof HTMLInputElement && sourceField.focus();
      return;
    }
    const url = sourceField.value.trim();
    setPreviewing(true);
    setSourceFeedback(undefined);
    try {
      const preview = await tool("ui_preview_task_source", { url });
      if (!form.isConnected || sourceField.value.trim() !== url) return;
      sourceField.value = preview.source.url;
      for (const [name, value] of [
        ["title", preview.title], ["description", preview.description],
      ] as const) {
        const field = form.elements.namedItem(name);
        if (value && (field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement) && !field.value.trim()) {
          field.value = value;
          if (field instanceof HTMLTextAreaElement) field.dispatchEvent(new Event("input", { bubbles: true }));
        }
      }
      sourceField.dispatchEvent(new Event("input", { bubbles: true }));
      let matchedProject: Project | undefined;
      if (projectId === null && preview.repository) {
        const targetRepo = normalizeRepository(preview.repository);
        matchedProject = projects.find((project) => !project.archived && project.repository && normalizeRepository(project.repository) === targetRepo);
        if (matchedProject) setProjectId(matchedProject.id);
      }
      const baseNotice = preview.notice ?? t("{source} attached.", { source: t(sourceLabels[preview.source.kind]) });
      setSourceFeedback({
        message: matchedProject ? `${baseNotice} ${t("Matched project {project}.", { project: matchedProject.name })}` : baseNotice,
      });
    } catch (cause) {
      if (sourceField.value.trim() === url) setSourceFeedback({ message: errorMessage(cause), error: true });
    } finally {
      setPreviewing(false);
    }
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (pending || previewing || auto.blocked) return;
    onPendingChange(true);
    setError("");
    const data = new FormData(event.currentTarget);
    const text = (name: string) => String(data.get(name) ?? "");
    const optionalText = (name: string) => text(name).trim() || null;
    const context: TaskContext = {
      branch: optionalText("branch"), pr_url: optionalText("pr_url"), session_url: optionalText("session_url"),
    };
    const draft: Draft = {
      title: text("title"),
      description: text("description"),
      criteria: entries,
    };
    const taskTags = mergeTags(tags, tagInput);
    const schedule = { planned_date: optionalText("planned_date"), due_date: optionalText("due_date") };
    try {
      const attachments = await files.changes();
      const updated = task
        ? await tool("ui_edit_task", {
          attachments, task_id: task.id, expected_revision: task.edit_revision, draft,
          project_id: projectId, context, priority, tags: taskTags, schedule,
        })
        : await tool("ui_create_task", { ...draft, attachments, project_id: projectId, context, source_url: optionalText("source_url") ?? undefined,
          placement: { status, priority, tags: taskTags, parent_task_id: parent?.id, ...schedule } });
      auto.clear();
      saved(updated);
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      onPendingChange(false);
    }
  }

  return (
    <AppPage id={pageId} title={t(title)}
      back={{ label: backLabel, onClick: close, disabled: pending }}>
      <form id={active ? "create-form" : undefined} className="page-form" ref={formRef} onInput={auto.onInput} onSubmit={submit} onPaste={files.onPaste}>
        {auto.notice}
        {parent && <p className="subtask-parent">
          <span className="muted">{t("Parent task")}</span> <strong>#{parent.id} {parent.title}</strong>
        </p>}
        {!task && <div className="source-input">
          <div className="source-controls">
            <label className="field">{t("Source link (optional)")}
              <input name="source_url" defaultValue={fields?.source_url} maxLength={2000} placeholder={t("Codex chat, GitHub Issue or PR, or Codeup MR link")}
                onInput={() => setSourceFeedback(undefined)} />
            </label>
            <button type="button" disabled={pending || previewing} onClick={(event) => {
              if (event.currentTarget.form) void previewSource(event.currentTarget.form);
            }}>{t(previewing ? "Loading…" : "Use source")}</button>
          </div>
          {sourceFeedback && <p role={sourceFeedback.error ? "alert" : "status"}
            className={sourceFeedback.error ? "error" : "muted"}>{diagnostic(sourceFeedback.message)}</p>}
        </div>}
        {task?.in_inbox && <p className="muted">{t("Assign a project or date to move this task to Planning.")}</p>}
        {task?.status === "in_review" && <p className="muted">{t("Changing the criteria returns this task to Ready for a new verification.")}</p>}
        {task?.status === "in_progress" && task.agent && <p className="muted">{t("Changing the title, description or criteria will require the Agent to recheck before submitting.")}</p>}
        {task?.status === "done" && <p className="muted">{t("This task will stay done. Previous verification results will be preserved.")}</p>}
        <label className="field">{t("Title")}<input name="title" defaultValue={fields?.title ?? task?.title} maxLength={160} required /></label>
        <div className="task-planning-fields">
          {!task && <Choice label={t("Status")} value={status} options={[
            { value: "planned", label: t("Planning") }, { value: "ready", label: t("Ready") },
          ]} onChange={(value) => { if (value === "planned" || value === "ready") setStatus(value); }} />}
          <PriorityField value={priority} onChange={setPriority} />
        </div>
        <div className="task-planning-fields task-dates">
          <TaskDateField name="planned_date" initial={fields?.planned_date ?? (task ? task.planned_date : defaultPlannedDate)} />
          <TaskDateField name="due_date" initial={fields?.due_date ?? (task ? task.due_date : defaultDueDate)} />
        </div>
        <TagEditor choices={availableTags} tags={tags} input={tagInput}
          onChange={(names, text) => { setTags(names); setTagInput(text); }} />
        {!task && <TaskTemplates form={formRef} tool={tool} criteria={entries} applyCriteria={setCriteria} />}
        <MarkdownField label={t("Description (Markdown)")} name="description" tool={tool} openLink={openLink}
          defaultValue={fields?.description ?? detail?.raw_description} maxLength={16000} />
        <fieldset className="criteria-editor" disabled={pending}>
          <legend>{t(criteriaRequired ? "Acceptance criteria" : "Acceptance criteria (optional)")}</legend>
          {criteria.map((value, index) => {
            const lines = value.split(/\r?\n/).map(line => line.trim()).filter(Boolean);
            const label = t("Criterion {number}", { number: index + 1 });
            function replace(...items: string[]) {
              setCriteria([...criteria.slice(0, index), ...items, ...criteria.slice(index + 1)]);
            }
            return <div className="criterion-entry" key={index}>
              <span className="check-number">{index + 1}</span>
              <textarea aria-label={label} placeholder={t("One criterion, multiple lines of Markdown allowed")}
                value={value} rows={2} required={criteriaRequired && !entries.length && index === 0}
                onChange={event => replace(event.currentTarget.value)} />
              <div className="criterion-actions">
                {lines.length > 1 && <button type="button" className="compact-button"
                  disabled={criteria.length - 1 + lines.length > 20}
                  onClick={() => replace(...lines)}>{t("Split by line")}</button>}
                {criteria.length > 1 && <button type="button" className="compact-button"
                  aria-label={t("Remove criterion {number}", { number: index + 1 })}
                  onClick={() => replace()}>{t("Remove")}</button>}
              </div>
            </div>;
          })}
          <button type="button" className="compact-button" disabled={criteria.length >= 20}
            onClick={() => setCriteria([...criteria, ""])}>{t("Add criterion")}</button>
        </fieldset>
        {files.editor}
        <div className="project-picker-section">
          <Choice label={t("Project")} value={projectId === null ? "" : String(projectId)} options={projectOptions}
            onChange={(next) => setProjectId(next ? Number(next) : null)} />
          {selectedProject && (selectedProject.repository || selectedProject.default_branch) && (
            <div className="project-preview">
              {selectedProject.repository && <code className="project-preview-repo">{selectedProject.repository}</code>}
              {selectedProject.default_branch && (
                <span className="project-branch-chip">
                  <BranchIcon className="icon icon-xs" />
                  <span>{selectedProject.default_branch}</span>
                </span>
              )}
            </div>
          )}
          {!projects.length && <p className="muted project-hint">{t("No projects configured yet. Add one in Projects from the toolbar.")}</p>}
        </div>
        <details className="context-fields" open={task ? true : undefined}>
          <summary>{t("Branch and links")}</summary>
          {contextFields.map(([name, label]) => (
            <label className="field" key={name}>
              {t(label)}
              <input name={name} defaultValue={fields?.[name] ?? task?.context[name] ?? ""}
                placeholder={name === "branch" && selectedProject?.default_branch
                  ? t("Default: {branch}", { branch: selectedProject.default_branch })
                  : undefined}
                maxLength={name === "branch" ? 255 : 2000} />
            </label>
          ))}
        </details>
        {error && <p className="error" role="alert">{diagnostic(error)}</p>}
        <FormActions onCancel={close} pending={pending} submitDisabled={previewing || auto.blocked}
          submitLabel={t(task ? "Save changes" : "Create task")} />
      </form>
    </AppPage>
  );
}
