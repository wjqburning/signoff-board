import { useId, useRef, useState, type ChangeEventHandler } from "react";
import { LinkArea, Markdown } from "./controls";
import { errorMessage, type OpenLink, type Tool } from "./contract";
import { useI18n } from "./i18n";
import { EditIcon, EyeIcon } from "./icons";

interface Props {
  label: string;
  name: string;
  tool: Tool;
  openLink: OpenLink;
  maxLength: number;
  required?: boolean;
  placeholder?: string;
  defaultValue?: string;
  onChange?: ChangeEventHandler<HTMLTextAreaElement>;
}

export function MarkdownField({ label, name, tool, openLink, maxLength, required, placeholder, defaultValue, onChange }: Props) {
  const { t, diagnostic } = useI18n();
  const id = useId();
  const textarea = useRef<HTMLTextAreaElement>(null);
  const request = useRef(0);
  const [preview, setPreview] = useState<"loading" | { html: string } | null>(null);
  const [message, setMessage] = useState("");

  function edit() {
    request.current++;
    setPreview(null);
    setMessage("");
  }

  async function togglePreview() {
    if (preview) {
      edit();
      return;
    }
    const source = textarea.current?.value ?? "";
    if (!source.trim()) {
      setMessage("Nothing to preview.");
      return;
    }
    const pending = ++request.current;
    setMessage("");
    setPreview("loading");
    try {
      const result = await tool("ui_preview_markdown", { source });
      if (pending === request.current) setPreview(result);
    } catch (cause) {
      if (pending !== request.current) return;
      setPreview(null);
      setMessage(errorMessage(cause));
    }
  }

  return (
    <div className="field markdown-field">
      <div className="markdown-field-heading">
        <label htmlFor={id}>{label}</label>
        <button type="button" className="preview-toggle" aria-expanded={preview !== null} aria-controls={`${id}-preview`}
          onClick={() => void togglePreview()}>
          {preview ? <EditIcon className="icon icon-xs" /> : <EyeIcon className="icon icon-xs" />}
          <span>{t(preview ? "Edit" : "Preview")}</span>
        </button>
      </div>
      <textarea id={id} ref={textarea} name={name} maxLength={maxLength} required={required}
        defaultValue={defaultValue} placeholder={placeholder} onInput={edit} onChange={onChange} hidden={preview !== null} />
      <div className="markdown-preview" id={`${id}-preview`} hidden={!preview}>
        {preview === "loading" ? <p role="status">{t("Loading…")}</p> : preview &&
          <LinkArea openLink={openLink} report={setMessage}><Markdown html={preview.html} /></LinkArea>}
      </div>
      {message && <p className="muted" role="status">{diagnostic(message)}</p>}
    </div>
  );
}
