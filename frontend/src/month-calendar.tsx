import { useState, type ReactNode } from "react";
import type { CalendarDay, CalendarMove, TaskSummary } from "./contract";
import { useI18n } from "./i18n";
import { ChevronDownIcon } from "./icons";

function calendarFormats(locale: "en" | "zh-CN") {
  return {
    month: new Intl.DateTimeFormat(locale, { year: "numeric", month: "long", timeZone: "UTC" }),
    weekday: new Intl.DateTimeFormat(locale, { weekday: "short", timeZone: "UTC" }),
    date: new Intl.DateTimeFormat(locale, { dateStyle: "full", timeZone: "UTC" }),
  };
}

const formats = { en: calendarFormats("en"), "zh-CN": calendarFormats("zh-CN") };
const monday = new Date("2024-01-01T00:00:00Z");
const weekdays = Array.from({ length: 7 }, (_, index) => {
  const date = new Date(monday);
  date.setUTCDate(1 + index);
  return date;
});

type ScheduledTask = Pick<TaskSummary, "id" | "title" | "edit_revision">;
const fields = ["planned_date", "due_date"] as const;

function DateHandle({ task, field, date, disabled, onClick, children }: {
  task: ScheduledTask; field: CalendarMove["field"]; date: string; disabled: boolean;
  onClick: () => void; children: ReactNode;
}) {
  const { t } = useI18n();
  const label = t(field === "planned_date" ? "Planned for {date}" : "Due {date}", { date }) + " · #" + task.id + " " + task.title;
  return <button type="button" className="calendar-handle" data-movable={!disabled || undefined}
    data-field={field} data-from={date} data-task-id={task.id} data-revision={task.edit_revision}
    title={label} aria-label={label} disabled={disabled} onClick={onClick}>{children}</button>;
}

export type Reschedule = (source: CalendarMove, date: string) => Promise<boolean>;

export function CalendarDates({ task, pending, onMove }: {
  task: TaskSummary; pending: boolean; onMove: Reschedule;
}) {
  const { t } = useI18n();
  const [editing, setEditing] = useState<CalendarMove | null>(null);
  if (editing) {
    const stale = task.edit_revision !== editing.expected_revision;
    return <form className="calendar-edit" onKeyDown={event => {
      if (event.key === "Escape" && !event.nativeEvent.isComposing) {
        event.preventDefault();
        setEditing(null);
      }
    }} onSubmit={async event => {
      event.preventDefault();
      if (pending || stale) return;
      const date = String(new FormData(event.currentTarget).get("date"));
      if (date === editing.from || await onMove(editing, date)) setEditing(null);
    }}>
      <label className="field">{t(editing.field === "planned_date" ? "Planned date" : "Due date")}
        <input type="date" name="date" autoFocus required min="0001-01-01" max="9999-12-31" defaultValue={editing.from} />
      </label>
      {stale && <p role="alert">{t("The task was edited elsewhere. Reopen it before editing.")}</p>}
      <button type="button" className="compact-button" onClick={() => setEditing(null)}>{t("Cancel")}</button>
      <button type="submit" className="compact-button primary" disabled={pending || stale}>{t("Save changes")}</button>
    </form>;
  }
  return <div className="calendar-dates">
    {fields.map(field => {
      const date = task[field];
      if (!date) return null;
      return <DateHandle key={field} task={task} field={field} date={date} disabled={pending}
        onClick={() => setEditing({ task_id: task.id, expected_revision: task.edit_revision, field, from: date })}>
        {t(field === "planned_date" ? "Planned for {date}" : "Due {date}", { date })}
      </DateHandle>;
    })}
  </div>;
}

export function MonthCalendar({ selected, today, days, onSelect, dropDate, disabled }: {
  dropDate: string | null;
  disabled: boolean;
  selected: string;
  today: string;
  days: CalendarDay[];
  onSelect: (date: string) => void;
}) {
  const { t, locale } = useI18n();
  const format = formats[locale];
  const month = selected.slice(0, 7);
  const first = new Date(`${month}-01T00:00:00Z`);
  const title = format.month.format(first);
  const leading = (first.getUTCDay() + 6) % 7;
  const last = new Date(first);
  last.setUTCMonth(last.getUTCMonth() + 1, 0);
  const daysInMonth = last.getUTCDate();
  const cells = Math.ceil((leading + daysInMonth) / 7) * 7;
  const schedule = new Map(days.map(day => [day.date, day]));

  function changeMonth(offset: number) {
    const next = new Date(first);
    next.setUTCMonth(next.getUTCMonth() + offset);
    onSelect(next.toISOString().slice(0, 10));
  }

  return <section className="month-calendar" aria-label={title}>
    <header className="month-header">
      <h2 aria-live="polite">{title}</h2>
      <div className="actions">
        <button type="button" className="month-arrow" aria-label={t("Previous month")} title={t("Previous month")}
          disabled={month === "0001-01"} onClick={() => changeMonth(-1)}>
          <ChevronDownIcon className="icon month-prev" />
        </button>
        <button type="button" onClick={() => onSelect(today)}>{t("Go to today")}</button>
        <button type="button" className="month-arrow" aria-label={t("Next month")} title={t("Next month")}
          disabled={month === "9999-12"} onClick={() => changeMonth(1)}>
          <ChevronDownIcon className="icon month-next" />
        </button>
      </div>
    </header>
    <div className="month-legend">
      <span data-field="planned_date">{t("Planned date")}</span>
      <span data-field="due_date">{t("Due date")}</span>
      <span>{t("Drag a marker to another day or click a date on a task to reschedule.")}</span>
    </div>
    <div className="month-grid">
      {weekdays.map((day) => <span key={day.getUTCDate()} className="month-weekday">{format.weekday.format(day)}</span>)}
      {Array.from({ length: cells }, (_, index) => {
        const day = index - leading + 1;
        if (day < 1 || day > daysInMonth) return <span key={index} className="month-padding" aria-hidden />;
        const date = `${month}-${String(day).padStart(2, "0")}`;
        const entry = schedule.get(date);
        const label = t("{date}, planned {planned}, due {due}", {
          date: format.date.format(new Date(`${date}T00:00:00Z`)),
          planned: entry?.planned?.count ?? 0, due: entry?.due?.count ?? 0,
        });
        return <div key={date} className="month-cell" data-date={date}
          data-drop={date === dropDate || undefined} data-overdue={date < today && !!entry?.due || undefined}>
          <button type="button" className="month-day" data-date={date} aria-label={label}
            aria-current={date === today ? "date" : undefined} aria-pressed={date === selected}
            onClick={() => onSelect(date)}>{day}</button>
          {entry && <div className="month-markers">
            {fields.map(field => {
              const marker = field === "planned_date" ? entry.planned : entry.due;
              if (!marker) return null;
              return <DateHandle key={field} task={marker} field={field} date={date}
                disabled={disabled} onClick={() => onSelect(date)}>
                <span className="marker-title">{marker.title}</span>
                <span className="marker-count">{marker.count > 99 ? "99+" : marker.count}</span>
              </DateHandle>;
            })}
          </div>}
        </div>;
      })}
    </div>
  </section>;
}
