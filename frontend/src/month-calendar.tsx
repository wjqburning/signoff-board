import type { CalendarDay } from "./contract";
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

export function MonthCalendar({ selected, today, days, onSelect }: {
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
  const counts = new Map(days.map(({ date, count }) => [date, count]));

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
    <div className="month-grid">
      {weekdays.map((day) => <span key={day.getUTCDate()} className="month-weekday">{format.weekday.format(day)}</span>)}
      {Array.from({ length: cells }, (_, index) => {
        const day = index - leading + 1;
        if (day < 1 || day > daysInMonth) return <span key={index} className="month-padding" aria-hidden />;
        const date = `${month}-${String(day).padStart(2, "0")}`;
        const count = counts.get(date) ?? 0;
        const label = t(count === 1 ? "{date}, 1 task due" : "{date}, {count} tasks due", {
          date: format.date.format(new Date(`${date}T00:00:00Z`)), count,
        });
        return <button key={index} type="button" className="month-day" data-date={date}
          data-overdue={count > 0 && date < today ? "true" : undefined}
          aria-label={label} aria-current={date === today ? "date" : undefined}
          aria-pressed={date === selected} onClick={() => onSelect(date)}>
          <span>{day}</span>
          {count > 0 && <span className="month-count" aria-hidden>{count > 99 ? "99+" : count}</span>}
        </button>;
      })}
    </div>
  </section>;
}
