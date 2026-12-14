import * as Select from "@radix-ui/react-select";
import { getNonce } from "get-nonce";
import { useId, type MouseEvent, type ReactNode } from "react";
import { environmentBranch, errorMessage, type OpenLink, type Project } from "./contract";
import { useI18n } from "./i18n";
import { CheckIcon, ChevronDownIcon } from "./icons";

export function EnvironmentChips({ project }: { project: Project }) {
  return project.target_environments.map(name => {
    const branch = environmentBranch(project, name);
    return <span key={name} className="card-chip">{name}{branch && " → " + branch}</span>;
  });
}

export interface ChoiceItem {
  value: string;
  label: string;
}

export function Choice({ label, value, options, onChange }: {
  label: string;
  value: string | null;
  options: ChoiceItem[];
  onChange: (value: string) => void;
}) {
  const id = useId();
  const encode = (value: string) => "value:" + value;
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      <Select.Root value={encode(value ?? "")} onValueChange={(next) => onChange(next.slice(6))}>
        <Select.Trigger id={id} className="choice" aria-label={label}>
          <Select.Value />
          <Select.Icon asChild><ChevronDownIcon className="chevron" /></Select.Icon>
        </Select.Trigger>
        <Select.Portal>
          <Select.Content className="choice-menu" position="popper" sideOffset={6} collisionPadding={12}>
            <Select.ScrollUpButton className="choice-scroll" aria-label="Scroll up">
              <ChevronDownIcon className="chevron chevron-up" />
            </Select.ScrollUpButton>
            <Select.Viewport nonce={getNonce()}>
              {options.map((option) => (
                <Select.Item className="choice-item" value={encode(option.value)} key={option.value}>
                  <Select.ItemText>{option.label}</Select.ItemText>
                  <Select.ItemIndicator className="choice-check" aria-hidden><CheckIcon className="icon icon-sm" /></Select.ItemIndicator>
                </Select.Item>
              ))}
            </Select.Viewport>
            <Select.ScrollDownButton className="choice-scroll" aria-label="Scroll down">
              <ChevronDownIcon className="chevron" />
            </Select.ScrollDownButton>
          </Select.Content>
        </Select.Portal>
      </Select.Root>
    </div>
  );
}

export function Markdown({ html, className = "", inline = false }: { html: string; className?: string; inline?: boolean }) {
  // Rust filters Markdown before returning HTML to either host.
  const Tag = inline ? "span" : "div";
  return <Tag className={`markdown ${className}`} dangerouslySetInnerHTML={{ __html: html }} />;
}

export function contextLink(value: string | null | undefined) {
  return value && /^(https?:\/\/|codex:\/\/threads\/)/i.test(value) ? value : null;
}

export function LinkArea({ children, openLink, report }: {
  children: ReactNode; openLink: OpenLink; report: (message: string) => void;
}) {
  const { t, diagnostic } = useI18n();
  async function click(event: MouseEvent<HTMLDivElement>) {
    if (event.defaultPrevented) return;
    const target = event.target;
    const link = target instanceof Element ? target.closest<HTMLAnchorElement>("a[href]") : null;
    if (!link) return;
    event.preventDefault();
    try {
      await openLink(link.href);
    } catch (error) {
      const message = errorMessage(error);
      report(link.protocol === "codex:" ? `${diagnostic(message)} ${t("Copy this chat link: {url}", { url: link.href })}` : message);
    }
  }
  return <div className="links" onClick={click}>{children}</div>;
}

export function Time({ timestamp }: { timestamp: string }) {
  const { formatTime } = useI18n();
  return <time dateTime={timestamp} title={timestamp}>{formatTime(timestamp)}</time>;
}

export function localCalendarDate(date = new Date()): string {
  return [
    String(date.getFullYear()).padStart(4, "0"),
    String(date.getMonth() + 1).padStart(2, "0"),
    String(date.getDate()).padStart(2, "0"),
  ].join("-");
}

const dateFormats = {
  en: new Intl.DateTimeFormat("en", { dateStyle: "medium", timeZone: "UTC" }),
  "zh-CN": new Intl.DateTimeFormat("zh-CN", { dateStyle: "medium", timeZone: "UTC" }),
};

export function PlannedDate({ date, today }: { date: string; today: string }) {
  const { t, locale } = useI18n();
  const formatted = dateFormats[locale].format(new Date(`${date}T00:00:00Z`));
  const label = t("Planned for {date}", { date: formatted });
  return <time className="card-chip task-plan" dateTime={date} title={label} data-today={date === today}>
    {date === today ? t("Today's plan") : label}
  </time>;
}

export function Deadline({ date, today, closed }: { date: string; today: string; closed: boolean }) {
  const { t, locale } = useI18n();
  const formatted = dateFormats[locale].format(new Date(`${date}T00:00:00Z`));
  const timing = closed || date > today ? undefined : date < today ? "overdue" : "due_today";
  const label = t("Due {date}", { date: formatted });
  return <time className="card-chip task-deadline" dateTime={date} data-timing={timing} title={label}>
    {timing === "due_today" ? t("Due today") : timing === "overdue" ? `${t("Overdue")} · ${formatted}` : label}
  </time>;
}
