import { useInitialDraft } from "./drafts";
import { useEffect, useRef, useState, type ClipboardEvent } from "react";
import { errorMessage, type Attachment, type AttachmentChanges, type Tool } from "./contract";
import { useI18n } from "./i18n";
import { encode, MB, sizeLabel } from "./files";

const textLimit = 64 * 1024;

function validate(files: Array<File | Attachment>) {
  if (files.length > 12) return "Each record can have up to 12 attachments.";
  if (files.some((file) => file.size > 10 * MB)) return "Each attachment must be 10 MB or smaller.";
  if (files.reduce((sum, file) => sum + file.size, 0) > 20 * MB) return "Attachments cannot exceed 20 MB in total.";
  return "";
}

export function useAttachments(files: Attachment[], tool: Tool, pending: boolean, owner: "task" | "defect") {
  const { t, diagnostic } = useI18n();
  const picker = useRef<HTMLInputElement>(null);
  const { added: initial, snapshot } = useInitialDraft();
  const [added, setAdded] = useState<File[]>(initial ?? []);
  const [removed, setRemoved] = useState<number[]>(snapshot?.removed ?? []);
  const [log, setLog] = useState(snapshot?.log ?? "");
  const [error, setError] = useState("");
  const visible = files.filter((file) => !removed.includes(file.id));
  const editable = (file: Attachment) => owner === "defect" || file.defect_id === null;
  const owned = visible.filter(editable);

  function append(incoming: File[]) {
    if (pending) return;
    const problem = validate([...owned, ...added, ...incoming]);
    setError(problem);
    if (!problem) setAdded([...added, ...incoming]);
  }

  function onPaste(event: ClipboardEvent<HTMLFormElement>) {
    const files = Array.from(event.clipboardData.files);
    if (!files.length) return;
    event.preventDefault();
    append(files.map((file) => {
      if (!file.type.startsWith("image/") || (file.name && file.name !== "image.png")) return file;
      const extension = file.type.split("/")[1];
      return new File([file], "screenshot-" + Date.now() + "." + extension, { type: file.type });
    }));
  }

  async function changes(logName = "log-" + Date.now() + ".log"): Promise<AttachmentChanges> {
    const incoming = [...added];
    if (log.trim()) incoming.push(new File([log], logName, { type: "text/plain" }));
    const problem = validate([...owned, ...incoming]);
    if (problem) throw new Error(problem);
    const add = [];
    for (const file of incoming) add.push({ name: file.name, data: await encode(file) });
    return { add, remove: removed };
  }

  const editor = <fieldset className="attachments attachment-editor" disabled={pending}>
    <legend>{t("Attachments")}</legend>
    <div className="attachment-controls">
      <input type="file" multiple hidden ref={picker} onChange={(event) => {
        append(Array.from(event.currentTarget.files ?? []));
        event.currentTarget.value = "";
      }} />
      <button type="button" className="compact-button" onClick={() => picker.current?.click()}>{t("Add files")}</button>
      <span className="muted">{t("Paste a screenshot anywhere in this form. Up to 12 files, 10 MB each, 20 MB total.")}</span>
    </div>
    {error && <p className="error" role="alert">{diagnostic(error)}</p>}
    {visible.map((file) => <FileRow key={file.id} file={file} tool={tool} inherited={!editable(file)}
      remove={editable(file) ? () => { setRemoved([...removed, file.id]); setError(""); } : undefined} />)}
    {added.map((file, index) => <FileRow key={index + "-" + file.name} file={file} tool={tool}
      remove={() => { setAdded(added.filter((_, i) => i !== index)); setError(""); }} />)}
    {!!removed.length && <button type="button" className="compact-button" onClick={() => {
      setRemoved([]); setError("");
    }}>{t("Undo removals ({count})", { count: removed.length })}</button>}
    <details>
      <summary>{t(log.trim() ? "Log will be attached on save" : "Paste a log")}</summary>
      <textarea rows={5} aria-label={t("Paste a log")} value={log} placeholder={t("Paste the log text here.")}
        spellCheck={false} onChange={(event) => setLog(event.target.value)} />
    </details>
  </fieldset>;
  return { onPaste, changes, editor, added, removed, log };
}

export function AttachmentList({ files, tool, owner }: {
  files: Attachment[];
  tool: Tool;
  owner: "task" | "defect";
}) {
  const { t } = useI18n();
  if (!files.length) return null;
  return <section className="attachments detail-section">
    <h3>{t("Attachments")} · {files.length}</h3>
    {files.map((file) => <FileRow key={file.id} file={file} tool={tool}
      inherited={owner === "task" && file.defect_id !== null} />)}
  </section>;
}

function FileRow({ file, tool, inherited, remove }: {
  file: File | Attachment;
  tool: Tool;
  inherited?: boolean;
  remove?: () => void;
}) {
  const { t, diagnostic } = useI18n();
  const [preview, setPreview] = useState(false);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState("");
  const [error, setError] = useState("");
  const image = /\.(png|jpe?g|webp|gif|bmp|avif)$/i.test(file.name);
  const text = /\.(log|txt|md|jsonl?|csv|xml|ya?ml|toml|diff|patch|out|trace)$/i.test(file.name);

  async function download(id: number) {
    setSaving(true);
    setError("");
    setSaved("");
    try {
      const result = await tool("ui_export_attachment", { attachment_id: id });
      setSaved(result.name);
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setSaving(false);
    }
  }

  return <div className="attachment-item">
    <div className="attachment-controls">
      <span className="attachment-name">{file.name}</span>
      {inherited && <span className="card-chip">{t("From defect")}</span>}
      <span className="muted">{sizeLabel(file.size)}</span>
      {(image || text) && <button type="button" className="compact-button" aria-expanded={preview}
        onClick={() => setPreview(!preview)}>{t(preview ? "Hide preview" : "Preview")}</button>}
      {"id" in file && <button type="button" className="compact-button" disabled={saving}
        onClick={() => void download(file.id)}>{t("Save to Downloads")}</button>}
      {remove && <button type="button" className="compact-button danger" onClick={remove}
        aria-label={t("Remove {file}", { file: file.name })}>{t("Remove")}</button>}
    </div>
    {error && <p role="alert" className="error">{diagnostic(error)}</p>}
    {saved && <p role="status" className="muted">{t("Saved to Downloads as {file}", { file: saved })}</p>}
    {preview && <FilePreview file={file} tool={tool} image={image} />}
  </div>;
}

function FilePreview({ file, tool, image }: { file: File | Attachment; tool: Tool; image: boolean }) {
  const { t, diagnostic } = useI18n();
  const canvas = useRef<HTMLCanvasElement>(null);
  const [text, setText] = useState("");
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  const id = "id" in file ? file.id : undefined;
  const local = file instanceof File ? file : undefined;
  useEffect(() => {
    let active = true;
    async function load() {
      let blob: Blob;
      if (local) blob = local;
      else if (id !== undefined) {
        const { data } = await tool("ui_read_attachment", { attachment_id: id, limit: image ? file.size : textLimit });
        if (!active) return;
        const decoded = atob(data);
        const bytes = new Uint8Array(decoded.length);
        for (let i = 0; i < decoded.length; i++) bytes[i] = decoded.charCodeAt(i);
        blob = new Blob([bytes]);
      } else return;
      if (!image) {
        const value = await blob.slice(0, textLimit).text();
        if (active) setText(value);
        return;
      }
      // Draw decoded pixels only. Never embed uploaded documents or run their scripts.
      const bitmap = await createImageBitmap(blob);
      try {
        if (!active || !canvas.current) return;
        const target = canvas.current;
        const scale = Math.min(1, 4096 / Math.max(bitmap.width, bitmap.height));
        target.width = Math.max(1, Math.round(bitmap.width * scale));
        target.height = Math.max(1, Math.round(bitmap.height * scale));
        const context = target.getContext("2d");
        if (!context) throw new Error("Cannot display this image.");
        context.drawImage(bitmap, 0, 0, target.width, target.height);
      } finally {
        bitmap.close();
      }
    }
    void load().catch((cause: unknown) => {
      if (active) setError(errorMessage(cause));
    }).finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [local, id, image, file.size, tool]);
  if (error) return <p className="error" role="alert">{diagnostic(error)}</p>;
  return <>
    {loading && <p role="status" className="muted">{t("Loading…")}</p>}
    {image ? <canvas ref={canvas} role="img" aria-label={file.name} hidden={loading} /> :
      !loading && <><pre>{text}</pre>{file.size > textLimit && <span className="muted">{t("Preview limited to the first 64 KB.")}</span>}</>}
  </>;
}
