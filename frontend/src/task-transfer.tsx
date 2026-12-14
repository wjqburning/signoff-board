import { useRef, useState } from "react";
import { errorMessage, priorityLabels, type ImportPreview, type ProjectOverview, type TaskImportFile,
  type Tool, type TransferAction, type TransferFormat } from "./contract";
import { Choice } from "./controls";
import { MB, sizeLabel } from "./files";
import { useI18n } from "./i18n";
import { PageButtons } from "./page";

export interface TransferProps {
  projects: ProjectOverview[];
  onImported: () => Promise<void>;
}

const formats = [
  { value: "markdown", label: "Markdown" },
  { value: "json", label: "JSON" },
  { value: "csv", label: "CSV" },
] satisfies Array<{ value: TransferFormat; label: string }>;

function Rows({ preview, confirm, cancel }: {
  preview: ImportPreview; confirm: () => void; cancel: () => void;
}) {
  const { t } = useI18n();
  const [page, setPage] = useState(1);
  const size = 10;
  const skipped = preview.rows.filter(row => row.duplicate).length;
  const count = preview.rows.length - skipped;
  return <div className="transfer-preview">
    <strong role="status">{t("{count} to create in Planning · {skipped} duplicates to skip", { count, skipped })}</strong>
    {preview.rows.slice((page - 1) * size, page * size).map((row, index) =>
      <div key={index} className="backup-row">
        <div>
          <strong>{row.title}</strong>
          <span className="muted">{[row.project ?? t("No project"), t(priorityLabels[row.priority]),
            row.planned_date && t("Planned date") + " " + row.planned_date,
            row.due_date && t("Due date") + " " + row.due_date].filter(Boolean).join(" · ")}</span>
        </div>
        {row.duplicate && <span className="badge">{t("Skip duplicate")}</span>}
      </div>)}
    <PageButtons label={t("Import preview")} page={page}
      previous={page > 1 ? () => setPage(page - 1) : undefined}
      next={page * size < preview.rows.length ? () => setPage(page + 1) : undefined} />
    <div className="actions">
      <button type="button" onClick={cancel}>{t("Cancel")}</button>
      <button type="button" className="primary" disabled={!count} onClick={confirm}>{t("Confirm import")}</button>
    </div>
  </div>;
}

export function TaskTransfer({ tool, projects, onPendingChange, onImported }: TransferProps & {
  tool: Tool; onPendingChange: (busy: boolean) => void;
}) {
  const { t, diagnostic } = useI18n();
  const [importing, setImporting] = useState(false);
  const [scope, setScope] = useState("");
  const [destination, setDestination] = useState("match");
  const [format, setFormat] = useState<TransferFormat>("markdown");
  const [after, setAfter] = useState<number>();
  const [archives, setArchives] = useState(false);
  const [file, setFile] = useState<File>();
  const [preview, setPreview] = useState<{ data: ImportPreview; file: TaskImportFile }>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const picker = useRef<HTMLInputElement>(null);
  const choices = projects.filter(p => !importing || !p.archived).map(p => ({ value: String(p.id), label: p.name }));

  function reset() {
    setAfter(undefined);
    setError("");
    setMessage("");
    setPreview(undefined);
  }

  async function read(input: File): Promise<TransferAction> {
    if (input.size > 5 * MB) throw new Error(t("Use a smaller selection or split the file (1,000 tasks and 5 MB maximum)."));
    const extension = input.name.split(".").pop()?.toLowerCase();
    const type = extension === "md" || extension === "markdown" ? "markdown" : extension;
    if (type !== "markdown" && type !== "json" && type !== "csv") throw new Error(t("Select a Markdown, JSON or CSV file."));
    const bytes = await input.arrayBuffer();
    let text: string;
    try { text = new TextDecoder("utf-8", { fatal: true }).decode(bytes); }
    catch { throw new Error(t("Save the file as UTF-8 and try again.")); }
    return { kind: "preview", file: { text, format: type,
      destination: destination === "match" || destination === "unassigned" ? destination : { project: Number(destination) } } };
  }

  async function run(request: TransferAction | File) {
    if (busy) return;
    setBusy(true);
    onPendingChange(true);
    setError("");
    setMessage("");
    try {
      const action = request instanceof File ? await read(request) : request;
      const result = await tool("ui_task_transfer", { action });
      if (result.kind === "preview" && action.kind === "preview") {
        setPreview({ data: result, file: action.file });
      } else if (result.kind === "exported") {
        setAfter(result.next_after_id ?? undefined);
        setMessage(t("Exported {count} tasks to Downloads as {file}", { count: result.count, file: result.name }));
      } else if (result.kind === "imported") {
        setPreview(undefined);
        setFile(undefined);
        setMessage(t("Created {count} tasks in Planning · {skipped} skipped", { count: result.count, skipped: result.skipped }));
        await onImported();
      }
    } catch (cause) {
      setPreview(undefined);
      setError(errorMessage(cause));
    } finally {
      setBusy(false);
      onPendingChange(false);
    }
  }

  return <section className="settings-section task-transfer" aria-labelledby="transfer-title" aria-busy={busy}>
    <div className="lane-header">
      <h3 id="transfer-title">{t("Task import and export")}</h3>
      <div className="report-period">
        {[false, true].map(mode => <button type="button" key={String(mode)} disabled={busy}
          aria-pressed={mode === importing} onClick={() => { if (mode !== importing) { reset(); setImporting(mode); } }}>
          {t(mode ? "Import" : "Export")}
        </button>)}
      </div>
    </div>
    <p className="muted">{t("Markdown, JSON or CSV · UTF-8 · Up to 1,000 tasks and 5 MB per file. Use backups for attachments and history.")}</p>
    <div inert={busy} className="transfer-content">
      {importing ? <>
        <p className="muted">{t("Create Planning tasks only. Original statuses are for reference. Skip matching titles in the same project, including archived tasks and duplicates within the file.")}</p>
        <div className="transfer-fields">
          <Choice label={t("Import destination")} value={destination} onChange={value => { reset(); setDestination(value); }}
            options={[{ value: "match", label: t("Match project names") }, { value: "unassigned", label: t("No project") }, ...choices]} />
          <div className="backup-tools">
            <input ref={picker} hidden type="file" accept=".md,.markdown,.json,.csv" onChange={event => {
              const selected = event.currentTarget.files?.[0];
              event.currentTarget.value = "";
              if (selected) { reset(); setFile(selected); }
            }} />
            <button type="button" onClick={() => picker.current?.click()}>{t("Choose file")}</button>
            {file && <span>{file.name} · {sizeLabel(file.size)}</span>}
          </div>
          {!preview && <button type="button" disabled={!file} onClick={() => file && void run(file)}>{t("Preview import")}</button>}
        </div>
        {preview && <Rows preview={preview.data} cancel={reset} confirm={() =>
          void run({ kind: "import", token: preview.data.token, file: preview.file })} />}
      </> : <>
        <p className="muted">{t("Files contain unencrypted task text, criteria, tags, dates, priority, project and status.")}</p>
        <div className="transfer-fields">
          <Choice label={t("Project")} value={scope} onChange={value => { reset(); setScope(value); }}
            options={[{ value: "", label: t("All projects") }, ...choices]} />
          <Choice label={t("Export format")} value={format} options={formats} onChange={value => {
            const selected = formats.find(item => item.value === value);
            if (selected) { reset(); setFormat(selected.value); }
          }} />
          <button type="button" onClick={() => void run({ kind: "export", format,
            project_id: scope ? Number(scope) : null, include_archived: archives, ...(after ? { after_id: after } : {}) })}>{t(after ? "Export next batch" : "Export tasks")}</button>
        </div>
        {after && <p role="status">{t("More tasks are available. Export the next batch to a separate file.")}</p>}
        <label className="transfer-archive"><input type="checkbox" checked={archives}
          onChange={event => { reset(); setArchives(event.target.checked); }} />{t("Include archived tasks")}</label>
      </>}
    </div>
    {error && <p className="error" role="alert">{diagnostic(error)}</p>}
    {(message || busy) && <div role="status">{busy ? t("Processing tasks…") : message}</div>}
  </section>;
}
