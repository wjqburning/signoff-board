import type { Commands } from "./contract";
import { memo, useId, useLayoutEffect, useRef, useState, type ChangeEventHandler } from "react";
import { LinkArea, Markdown } from "./controls";
import { errorMessage, type OpenLink, type Tool } from "./contract";
import { useI18n } from "./i18n";
import { EditIcon, EyeIcon } from "./icons";

// Keep native checkbox state and keyboard focus across autosave renders.
const PreviewBody = memo(Markdown);
type Preview = Commands["ui_preview_markdown"][1];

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
  const container = useRef<HTMLDivElement>(null);
  const previewSource = useRef("");
  const [preview, setPreview] = useState<"loading" | Preview | null>(null);
  const [message, setMessage] = useState("");

  function edit() {
    request.current++;
    setPreview(null);
    setMessage("");
  }

  useLayoutEffect(() => {
    const area = textarea.current;
    if (!area || !container.current || !preview || preview === "loading") return;
    const boxes = container.current.querySelectorAll<HTMLInputElement>('input[type="checkbox"]');
    if (boxes.length !== preview.checklist.length) return;
    boxes.forEach((box, index) => {
      const patch = preview.checklist[index];
      if (!patch) return;
      const item = box.parentElement;
      const label = item && Array.from(item.childNodes)
        .filter(node => !(node instanceof HTMLUListElement || node instanceof HTMLOListElement))
        .map(node => node.textContent).join("").trim();
      box.setAttribute("aria-label", label || t("Checklist item {number}", { number: index + 1 }));
      box.disabled = false;
      box.onchange = () => {
        const { offset, checked, unchecked } = patch;
        const before = box.checked ? unchecked : checked;
        const end = offset + before.length;
        if (area.value !== previewSource.current || area.value.slice(offset, end) !== before) {
          edit();
          setMessage("The draft changed. Preview it again.");
          return;
        }
        area.setRangeText(box.checked ? checked : unchecked, offset, end, "preserve");
        previewSource.current = area.value;
        area.dispatchEvent(new Event("input", { bubbles: true }));
      };
    });
    return () => boxes.forEach(box => { box.onchange = null; });
  }, [preview, t]);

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
    previewSource.current = source;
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
        defaultValue={defaultValue} placeholder={placeholder} onChange={onChange} hidden={preview !== null}
        onInput={event => { if (event.currentTarget.value !== previewSource.current) edit(); }} />
      <div ref={container} className="markdown-preview" id={`${id}-preview`} hidden={!preview}>
        {preview === "loading" ? <p role="status">{t("Loading…")}</p> : preview &&
          <LinkArea openLink={openLink} report={setMessage}><PreviewBody html={preview.html} /></LinkArea>}
      </div>
      {message && <p className="muted" role="status">{diagnostic(message)}</p>}
    </div>
  );
}
