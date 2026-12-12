import { useRef } from "react";
import { isPriority, priorityLabels, type Priority } from "./contract";
import { Choice } from "./controls";
import { useI18n } from "./i18n";
import { ClearIcon } from "./icons";

export function PriorityField({ value, onChange }: { value: Priority; onChange: (value: Priority) => void }) {
  const { t } = useI18n();
  return <Choice label={t("Priority")} value={value}
    options={Object.entries(priorityLabels).map(([value, label]) => ({ value, label: t(label) }))}
    onChange={(value) => { if (isPriority(value)) onChange(value); }} />;
}

export function TaskDateField({ name, initial }: { name: "planned_date" | "due_date"; initial?: string }) {
  const { t } = useI18n();
  const input = useRef<HTMLInputElement>(null);
  const planned = name === "planned_date";
  const clear = t(planned ? "Clear planned date" : "Clear due date");
  return <div className="task-date-field">
    <label className="field">{t(planned ? "Planned date (optional)" : "Due date (optional)")}
      <input ref={input} type="date" name={name} min="0001-01-01" max="9999-12-31"
        defaultValue={initial} />
    </label>
    <button type="button" className="clear-task-date" aria-label={clear} title={clear}
      onClick={() => {
        if (!input.current?.value) return;
        input.current.value = "";
        input.current.dispatchEvent(new Event("input", { bubbles: true }));
      }}>
      <ClearIcon />
    </button>
  </div>;
}
