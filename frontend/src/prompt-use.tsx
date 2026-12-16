import { useState } from "react";
import { copyInstructions } from "./agents";
import { errorMessage, type Project, type Tool } from "./contract";
import type { Prompt, PromptContext, RenderRequest } from "./contracts/prompts";
import { Choice } from "./controls";
import { useI18n } from "./i18n";

export function PromptUse({ item, tool, projects, context }: {
  item: Prompt; tool: Tool; projects: Project[]; context: PromptContext;
}) {
  const { t, diagnostic } = useI18n();
  const initialProject = item.project_id ?? context.project_id;
  const [project, setProject] = useState(initialProject);
  const custom = item.variables.filter(v => !/^(project|task|defect)\./.test(v));
  const [missing, setMissing] = useState(custom);
  const [preview, setPreview] = useState<{ request: RenderRequest; preview: string }>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const key = { prompt_id: item.id, revision: item.revision };
  const needs = (name: string) => item.variables.some(v => v.startsWith(name + "."));
  function reset(contextChanged: boolean) {
    if (contextChanged) setMissing(custom);
    setPreview(undefined);
    setError("");
    setNotice("");
  }
  async function generate(form: HTMLFormElement) {
    if (busy) return;
    const data = new FormData(form);
    const request: RenderRequest = {
      ...key, project_id: project,
      task_id: Number(data.get("task")) || undefined,
      defect_id: Number(data.get("defect")) || undefined,
      values: Object.fromEntries(missing.map(v => [v, String(data.get("value:" + v) ?? "")])),
    };
    reset(false);
    setBusy(true);
    try {
      const result = await tool("render_prompt", request);
      if (result.text !== null) {
        setPreview({ request: { ...request, project_id: result.project_id ?? undefined }, preview: result.text });
      } else {
        setMissing([...new Set([...missing, ...result.missing.filter(v => !["project.id", "task.id", "defect.id"].includes(v))])]);
        setNotice(result.missing.includes("project.id")
          ? t("Choose a project and preview again.")
          : t("Fill in the missing values and preview again."));
      }
    } catch (cause) { setError(errorMessage(cause)); }
    finally { setBusy(false); }
  }

  async function usePreview(draft: boolean) {
    if (busy || !preview) return;
    setBusy(true);
    setNotice("");
    setError("");
    try {
      if (draft) {
        await tool("ui_open_prompt_draft", preview);
        setNotice(t("Review and send the draft in Codex."));
      } else {
        setNotice(t(await copyInstructions(preview.preview) ? "Prompt copied." :
          "Clipboard unavailable. Select the preview and copy it manually."));
      }
    } catch (cause) { setError(errorMessage(cause)); }
    finally { setBusy(false); }
  }

  return <form className="page-form prompt-use" onSubmit={event => { event.preventDefault(); void generate(event.currentTarget); }}>
    <details open={!preview}><summary>{t("Prompt (Markdown)")}</summary><pre>{item.body}</pre></details>
    <fieldset disabled={busy}>
      <div className="prompt-inputs">
        {item.project_id === null ? <Choice label={t("Project context")} value={String(project ?? "")}
          onChange={value => { setProject(Number(value) || undefined); reset(true); }}
          options={[{value:"", label:t("Infer from task or defect")}, ...projects.map(p => ({value:String(p.id), label:p.name}))]} />
          : <span>{t("Project context")} · {projects.find(p => p.id === project)?.name ?? "#" + project}</span>}
        {(needs("task") || context.task_id) && <label className="field"><span>{t("Task ID")}</span>
          <input key={"task:" + project} type="number" min="1" required={needs("task")} name="task" defaultValue={project === initialProject ? context.task_id : undefined} onInput={() => reset(true)} /></label>}
        {(needs("defect") || context.defect_id) && <label className="field"><span>{t("Defect ID")}</span>
          <input key={"defect:" + project} type="number" min="1" required={needs("defect")} name="defect" defaultValue={project === initialProject ? context.defect_id : undefined} onInput={() => reset(true)} /></label>}
      </div>
      {missing.map(key => <label key={key} className="field"><span>{key}</span>
        <textarea required rows={2} maxLength={16000} name={"value:" + key} onInput={() => reset(false)} />
      </label>)}
      <button className="compact-button" type="submit">{t("Generate preview")}</button>
    </fieldset>
    {preview && <>
      <label className="field"><span>{t("Generated prompt")}</span>
        <textarea readOnly rows={10} value={preview.preview} onFocus={event => event.currentTarget.select()} /></label>
      <span className="muted">{t("Review before sharing. This does not assign a task or send a message.")}</span>
      <div className="actions">
        <button type="button" className="primary" disabled={busy} onClick={() => void usePreview(false)}>{t("Copy prompt")}</button>
        <button type="button" disabled={busy} onClick={() => void usePreview(true)}>{t("Open Codex draft")}</button>
      </div>
    </>}
    {notice && <p role="status">{notice}</p>}
    {error && <p role="alert" className="error">{diagnostic(error)}</p>}
  </form>;
}
