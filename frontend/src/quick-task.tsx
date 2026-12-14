import { useState, type FormEvent } from "react";
import { errorMessage, type Commands, type Priority, type QuickTaskCard, type ProjectOverview, type Task, type Tool } from "./contract";
import { Choice, localCalendarDate } from "./controls";
import { useDraftForm, useInitialDraft } from "./drafts";
import { useI18n } from "./i18n";
import { AppPage, FormActions } from "./page";
import { parseQuickTask } from "./quick-parse";
import { PriorityField, TaskDateField } from "./task-fields";
import { TagEditor, mergeTags } from "./task-tags";

export function QuickTask({ projects, availableTags, tool, close, shortcutError, card, destination }: {
  destination?: "inbox" | "planned";
  card?: QuickTaskCard;
  projects: ProjectOverview[];
  availableTags: string[];
  tool: Tool;
  close: (created?: Task) => void;
  shortcutError?: string;
}) {
  const { t, diagnostic } = useI18n();
  const { snapshot } = useInitialDraft();
  const fields = snapshot?.fields;
  const [sentence, setSentence] = useState(fields?.sentence ?? card?.sentence ?? "");
  const [preview, setPreview] = useState({
    source: snapshot?.parsedSentence ?? "", title: fields?.title ?? "",
    planned: fields?.planned_date ?? "", due: fields?.due_date ?? "",
  });
  const [project, setProject] = useState(snapshot?.project ?? null);
  const [priority, setPriority] = useState<Priority>(snapshot?.priority ?? "normal");
  const [tags, setTags] = useState(snapshot?.tags ?? []);
  const [tagInput, setTagInput] = useState(snapshot?.tagInput ?? "");
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  const auto = useDraftForm({ choices: { project, priority, tags, tagInput, parsedSentence: preview.source }, pending });
  const active = projects.filter(p => !p.archived);
  const missingProject = project !== null && !active.some(p => p.id === project);
  const changed = sentence !== preview.source;
  const captureFirst = destination === "inbox" && !preview.source;
  const shortcut = document.documentElement.dataset.host === "desktop" && !shortcutError
    ? (navigator.userAgent.includes("Macintosh") ? "⌘⌥N" : "Ctrl+Alt+N") : null;

  function parse() {
    if (pending || !sentence.trim() || !changed) return;
    const result = parseQuickTask(sentence, projects, localCalendarDate());
    setPreview({ source: sentence, title: result.title, planned: result.planned, due: result.due });
    setProject(result.project);
    setPriority(result.priority);
    setTags(mergeTags([], result.tags.join(",")));
    setTagInput("");
    setError("");
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (pending || auto.blocked || missingProject || !preview.source || changed) return;
    const form = new FormData(event.currentTarget);
    const text = (key: string) => String(form.get(key) ?? "").trim();
    if (!text("title")) return setError("Title is required.");
    void save({
      title: text("title"), description: "", project_id: project,
      placement: { status: "planned", priority, tags: mergeTags(tags, tagInput),
        planned_date: text("planned_date") || null, due_date: text("due_date") || null },
    });
  }

  function capture() {
    const raw = sentence.trim();
    if (!raw || preview.source || pending || auto.blocked) return;
    const chars = Array.from(raw);
    const long = chars.length > 160;
    void save({
      title: long ? chars.slice(0, 159).join("") + "…" : raw,
      description: long ? raw : "", project_id: null,
      placement: { status: "inbox", priority: "normal", tags: [], planned_date: null, due_date: null },
    });
  }

  async function save(input: Pick<Commands["ui_create_task"][0], "title" | "description" | "project_id" | "placement">) {
    setPending(true);
    setError("");
    try {
      const task = await tool("ui_create_task", {
        ...input, card_request_id: card?.requestId, criteria: [],
        context: { branch: null, pr_url: null, session_url: null }, attachments: { add: [], remove: [] },
      });
      auto.clear();
      close(task);
    } catch (cause) {
      setError(errorMessage(cause));
      setPending(false);
    }
  }

  return <AppPage id="quick-task-page" title={t("Quick task")}
    titleAside={shortcut && <kbd className="card-chip">{shortcut}</kbd>}
    back={card ? undefined : { label: t("Back"), onClick: () => close(), disabled: pending }}>
    {shortcutError && <p role="alert" className="error">{t("Global shortcut unavailable.")} {shortcutError}</p>}
    <form className="page-form" ref={auto.ref} onInput={auto.onInput} onSubmit={submit}>
      {auto.notice}
      <fieldset disabled={pending}>
        <div className="source-input">
          <div className="source-controls quick-capture">
            <label className="field">{t("Describe a task")}
              <input id="quick-sentence" autoFocus={!card} name="sentence" maxLength={1000} autoComplete="off"
                value={sentence} onChange={event => setSentence(event.target.value)}
                placeholder={t("@project Fix login #bug high priority tomorrow due Friday")}
                onKeyDown={event => {
                  if (event.key !== "Enter" || event.nativeEvent.isComposing || event.keyCode === 229) return;
                  event.preventDefault();
                  if (captureFirst) capture();
                  else parse();
                }} />
            </label>
            {!preview.source && <button type="button" className={captureFirst ? "primary" : undefined} disabled={!sentence.trim() || auto.blocked}
              onClick={capture}>{t("Save to inbox")}</button>}
            <button type="button" className={preview.source || captureFirst ? undefined : "primary"} disabled={!changed || !sentence.trim()}
              onClick={parse}>{t(preview.source ? "Parse again" : "Preview")}</button>
          </div>
          <p className="muted" role="status">{t(captureFirst ? "Press Enter to save the original text. Preview to set a project or date first." :
            !preview.source ? "Save the original text to the inbox, or press Enter to preview task fields." :
            changed ? "Parse again to replace the fields below with the updated text." :
            "Check the fields before adding this task to Planning.")}</p>
        </div>
        {error && <p className="error" role="alert">{diagnostic(error)}</p>}
        {preview.source && <div className="quick-fields" key={preview.source}>
          <label className="field">{t("Title")}<input name="title" defaultValue={preview.title} maxLength={160} required /></label>
          <div className="task-planning-fields">
            <Choice label={t("Project")} value={project === null ? "" : String(project)}
              options={[{ value: "", label: t("No project") },
                ...active.map(p => ({ value: String(p.id), label: p.name }))]}
              onChange={value => setProject(value ? Number(value) : null)} />
            <PriorityField value={priority} onChange={setPriority} />
          </div>
          {missingProject && <p className="error" role="alert">{t("Select another project or choose No project.")}</p>}
          <div className="task-planning-fields task-dates">
            <TaskDateField name="planned_date" initial={preview.planned} />
            <TaskDateField name="due_date" initial={preview.due} />
          </div>
          <TagEditor choices={availableTags} tags={tags} input={tagInput}
            onChange={(names, value) => { setTags(names); setTagInput(value); }} />
          <FormActions onCancel={() => close()} pending={pending} submitLabel={t("Create task")}
            submitDisabled={changed || missingProject || auto.blocked} />
        </div>}
      </fieldset>
    </form>
  </AppPage>;
}
