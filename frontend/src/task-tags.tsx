import { useId, useRef } from "react";
import { Choice } from "./controls";
import { useI18n } from "./i18n";
import { CloseIcon, PlusIcon } from "./icons";

export function TagFilter({ tags, value, onChange }: {
  tags: string[];
  value?: string | null;
  onChange: (tag: string | null) => void;
}) {
  const { t } = useI18n();
  // Keep a removable selection if the last matching task was just edited or moved.
  const names = value && !tags.includes(value) ? [value, ...tags] : tags;
  return <Choice label={t("Tag")} value={value ?? null} onChange={name => onChange(name || null)}
    options={[{ value: "", label: t("All tags") }, ...names.map(name => ({ value: name, label: name }))]} />;
}

export function TaskTags({ tags }: { tags: string[] }) {
  return tags.map(tag => <span className="card-chip task-tag" key={tag}>{tag}</span>);
}

// Match the board's SQLite NOCASE comparison without changing the spelling of a label.
function tagKey(name: string) {
  return name.replace(/[A-Z]/g, letter => letter.toLowerCase());
}

export function mergeTags(tags: string[], input: string): string[] {
  const names = new Map(tags.map(name => [tagKey(name), name]));
  for (const part of input.split(/[,，]/)) {
    const name = part.trim();
    if (name && !names.has(tagKey(name))) names.set(tagKey(name), name);
  }
  return Array.from(names.values());
}

export function TagEditor({ choices, tags, input, onChange }: {
  choices: string[];
  tags: string[];
  input: string;
  onChange: (tags: string[], input: string) => void;
}) {
  const { t } = useI18n();
  const id = useId();
  const field = useRef<HTMLInputElement>(null);
  const selected = new Set(tags.map(tagKey));
  function add() {
    onChange(mergeTags(tags, input), "");
    field.current?.focus();
  }

  return <div className="field">
    <label htmlFor={id}>{t("Tags")}</label>
    <div className="tag-entry">
      <input ref={field} id={id} value={input} list={id + "-suggestions"} autoComplete="off"
        placeholder={t("Enter tags separated by commas, or choose an existing tag")}
        onChange={event => onChange(tags, event.target.value)}
        onKeyDown={event => {
          if (event.key !== "Enter" || event.nativeEvent.isComposing || event.keyCode === 229) return;
          event.preventDefault();
          add();
        }} />
      <datalist id={id + "-suggestions"}>
        {choices.filter(name => !selected.has(tagKey(name))).map(name => <option key={name} value={name} />)}
      </datalist>
      <button type="button" disabled={!input.trim()} onClick={add}><PlusIcon />{t("Add tag")}</button>
    </div>
    {tags.length > 0 && <div className="card-meta">
      {tags.map(tag => <button key={tag} className="card-chip task-tag" type="button"
        aria-label={t("Remove tag {tag}", { tag })}
        onClick={() => { onChange(tags.filter(name => name !== tag), input); field.current?.focus(); }}>
        {tag}<CloseIcon className="icon icon-xs" />
      </button>)}
    </div>}
  </div>;
}
