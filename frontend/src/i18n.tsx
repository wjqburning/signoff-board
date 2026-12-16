import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import { prompts } from "./zh-CN/prompts";
import { watchlist } from "./zh-CN/watchlist";
import { common } from "./zh-CN/common";
import { settings } from "./zh-CN/settings";
import { defects } from "./zh-CN/defects";
import { dashboard } from "./zh-CN/dashboard";
import { planning } from "./zh-CN/planning";
import { projects } from "./zh-CN/projects";
import { tasks } from "./zh-CN/tasks";
import { verification } from "./zh-CN/verification";
import { agents } from "./zh-CN/agents";

export type LanguagePreference = "system" | "zh-CN" | "en";
type Locale = Exclude<LanguagePreference, "system">;
const languageKey = "signoff-board.language";

const chinese = {
  ...common,
  ...watchlist,
  ...prompts,
  ...settings,
  ...defects,
  ...dashboard,
  ...planning,
  ...projects,
  ...tasks,
  ...verification,
  ...agents,
} as const;

export type Message = keyof typeof chinese;
type Values = Record<string, string | number>;

function systemLocale(): Locale {
  return /^zh(?:-|$)/i.test(navigator.language) ? "zh-CN" : "en";
}

function isPreference(value: unknown): value is LanguagePreference {
  return value === "system" || value === "zh-CN" || value === "en";
}

function savedPreference(): LanguagePreference {
  try {
    const saved = localStorage.getItem(languageKey);
    if (isPreference(saved)) return saved;
  } catch {
    // Embedded App hosts may disallow local storage.
  }
  return "system";
}

const dateFormats = {
  en: new Intl.DateTimeFormat("en", { dateStyle: "medium", timeStyle: "short" }),
  "zh-CN": new Intl.DateTimeFormat("zh-CN", { dateStyle: "medium", timeStyle: "short" }),
};

interface I18n {
  locale: Locale;
  preference: LanguagePreference;
  selectLanguage: (value: string) => void;
  t: (message: Message, values?: Values) => string;
  diagnostic: (message: string) => string;
  formatTime: (timestamp: string | number) => string;
}

const LocaleContext = createContext<I18n | null>(null);

export function LocaleProvider({ previous, children }: { previous?: LanguagePreference; children: ReactNode }) {
  const [preference, setPreference] = useState(() => previous ?? savedPreference());
  const [system, setSystem] = useState(systemLocale);
  const locale = preference === "system" ? system : preference;

  useEffect(() => {
    const update = () => setSystem(systemLocale());
    window.addEventListener("languagechange", update);
    return () => window.removeEventListener("languagechange", update);
  }, []);

  useEffect(() => {
    document.documentElement.lang = locale;
    document.title = locale === "zh-CN" ? chinese["Signoff Board"] : "Signoff Board";
  }, [locale]);

  function selectLanguage(value: string) {
    if (!isPreference(value)) return;
    setPreference(value);
    try { localStorage.setItem(languageKey, value); } catch { /* The active board still remembers it. */ }
  }

  function t(message: Message, values?: Values): string {
    const translation = locale === "zh-CN" ? chinese[message] : message;
    return values ? translation.replace(/\{(\w+)\}/g, (placeholder, key: string) => String(values[key] ?? placeholder)) : translation;
  }

  function diagnostic(message: string): string {
    if (locale === "en") return message;
    if (Object.hasOwn(chinese, message)) return t(message as Message);
    const task = /^Task (\d+): (.+)$/.exec(message);
    if (task) return `第 ${task[1]} 个任务：${Object.hasOwn(chinese, task[2]) ? t(task[2] as Message) : task[2]}`;
    const markdown = /^Invalid Markdown task on line (\d+)\.$/.exec(message);
    if (markdown) return `第 ${markdown[1]} 行的 Markdown 任务格式有误。`;
    for (const key of ["Could not open the Codex chat: {detail}", "Could not open a new Codex draft: {detail}"] as const) {
      const prefix = key.slice(0, -"{detail}".length);
      if (message.startsWith(prefix)) return t(key, { detail: message.slice(prefix.length) });
    }
    return message;
  }

  return <LocaleContext.Provider value={{ locale, preference, selectLanguage, t, diagnostic,
    formatTime: (timestamp) => dateFormats[locale].format(new Date(timestamp)) }}>
    {children}
  </LocaleContext.Provider>;
}

export function useI18n(): I18n {
  const value = useContext(LocaleContext);
  if (!value) throw new Error("Missing board locale provider.");
  return value;
}
