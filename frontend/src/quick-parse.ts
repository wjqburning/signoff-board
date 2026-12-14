import type { Priority, ProjectOverview } from "./contract";

type Project = Pick<ProjectOverview, "name" | "id" | "archived">;

const weekdays = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
const dateToken = [
  "今天|明天|后天|\\d{1,3}天后|[下本这]?(?:周|星期)[一二三四五六日天]",
  String.raw`\b(?:today|tomorrow|(?:next |this )?(?:${weekdays.join("|")}))\b`,
  String.raw`(?:\d{4}[-/年])?\d{1,2}[-/月]\d{1,2}(?:日|号)?(?![\d./-])`,
].join("|");
// In “今天 截止周五”, the deadline marker belongs to the second date.
const datePattern = new RegExp(
  String.raw`(?:(截止(?:到|日期)?|到期|计划(?:于|执行日期|执行|日期)?|安排在|\bby\b|\bdue(?: on)?\b|\bon\b)\s*[:：]?\s*)?` +
  String.raw`(${dateToken})(\s*(?:(?:截止|到期)(?!到|日期|[:：]|\s*(?:${dateToken}))|之前|前完成|前(?!端)))?`,
  "gi",
);

// Treat civil dates as UTC midnights for arithmetic. The caller supplies local "today".
function calendarDate(token: string, today: string): string | null {
  const day = new Date(today + "T00:00:00Z");
  const absolute = /^(?:(\d{4})[-/年])?(\d{1,2})[-/月](\d{1,2})(?:日|号)?$/.exec(token);
  if (absolute) {
    const [, year, month, date] = absolute;
    const suffix = "-" + month.padStart(2, "0") + "-" + date.padStart(2, "0");
    const nextYear = suffix < today.slice(4) ? 1 : 0;
    const value = (year ?? String(day.getUTCFullYear() + nextYear)) + suffix;
    const parsed = new Date(value + "T00:00:00Z");
    return !value.startsWith("0000") && Number.isFinite(parsed.getTime()) && parsed.toISOString().startsWith(value) ? value : null;
  }

  let offset = 0;
  if (token === "明天" || token === "tomorrow") offset = 1;
  else if (token === "后天") offset = 2;
  else if (token.endsWith("天后")) offset = parseInt(token, 10);
  else if (token !== "今天" && token !== "today") {
    const weekday = weekdays.indexOf(token.replace(/^(next|this) /, ""));
    const target = weekday < 0 ? "一二三四五六日".indexOf(token.replace(/天$/, "日").slice(-1)) : weekday;
    offset = target - (day.getUTCDay() + 6) % 7;
    if (/^(下|next )/.test(token)) offset += 7;
    else if (!/^(本|这|this )/.test(token) && offset < 0) offset += 7;
  }
  day.setUTCDate(day.getUTCDate() + offset);
  return day.toISOString().slice(0, 10);
}

const lower = (letter: string) => letter.toLowerCase();

function takeProject(text: string, names: Project[]) {
  // Match a complete known name, including names with spaces, without treating it as a regexp.
  for (const match of text.matchAll(/(?:[@＠]|项目\s*[:：]|\bproject\s*:|在|为|给|\bin\s+|\bfor\s+)\s*/gi)) {
    if (match.index && /[\w.]/.test(text[match.index - 1])) continue;
    const rest = text.slice(match.index + match[0].length);
    const project = names.find(({ name }) => rest.slice(0, name.length).replace(/[A-Z]/g, lower) === name.replace(/[A-Z]/g, lower) &&
      /^(?:$|[\s,，。;；#＃]|项目)/.test(rest.slice(name.length)));
    if (!project) continue;
    const tail = rest.slice(project.name.length).replace(/^\s*项目(?:中|里)?/, "");
    return { text: text.slice(0, match.index) + " " + tail, id: project.id };
  }
  return { text, id: null };
}

const priorityPattern = /优先级\s*[:：]?\s*(?:普通|正常|高|中|低)|(?:高|中|普通|正常|低)优先级|紧急|加急|\b(?:p[0-3]|urgent|(?:high|normal|low)[ -]priority)\b/gi;

export function parseQuickTask(input: string, projects: Project[], today: string) {
  const names = projects.filter(p => !p.archived).sort((a, b) => b.name.length - a.name.length);
  const tags: string[] = [];
  let project: number | null = null;
  let priority: Priority | undefined;
  let planned = "";
  let due = "";
  // Keep links and inline code intact, even when they contain metadata-like words.
  const title = input.split(/(https?:\/\/[^\s]+|`[^`]*`)/gi).map((part, index) => {
    if (index % 2) return part;
    let text = part;
    if (project === null) {
      const found = takeProject(text, names);
      project = found.id;
      text = found.text;
    }
    return text
      .replace(/(?:标签|\btags?)\s*(?:[:：]|(?=[#＃]))\s*([^\s，,;；]+(?:[,，]\s*[^\s，,;；]+)*)/gi, (_, list: string) => {
        tags.push(...list.split(/[,，]\s*/).map(name => name.replace(/^[#＃]/, "")));
        return " ";
      })
      .replace(/[#＃]([\p{L}\p{N}_][\p{L}\p{M}\p{N}_-]*)/gu, (raw, tag: string, index: number, source: string) => {
        if (/^\d+$/.test(tag) || (index && /[\w/]/.test(source[index - 1]))) return raw;
        tags.push(tag);
        return " ";
      })
      .replace(priorityPattern, raw => {
        if (priority) return raw;
        priority = /高|紧急|加急|p[01]|urgent|high/i.test(raw) ? "high" : /低|p3|low/i.test(raw) ? "low" : "normal";
        return " ";
      })
      .replace(datePattern, (raw, prefix: string | undefined, token: string, suffix: string | undefined,
        index: number, source: string) => {
        if (!prefix && index && /^\d/.test(token) && /[\w./-]/.test(source[index - 1])) return raw;
        const date = calendarDate(token.toLowerCase(), today);
        const deadline = !!suffix || /^(截止|到期|due|by)/i.test(prefix ?? "");
        if (!date || (deadline ? due : planned)) return raw;
        if (deadline) due = date;
        else planned = date;
        return " ";
      })
      .replace(/\s+/g, " ");
  }).join("").trim().replace(/^[，,；;\s]+|[，,；;\s]+$/g, "");
  return { title, project, priority: priority ?? "normal", tags, planned, due };
}
