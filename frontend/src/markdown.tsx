import { createContext, useContext, useLayoutEffect, useRef } from "react";
import type { RenderedHtml, Tool } from "./contract";
import { useI18n } from "./i18n";
import { showDiagram } from "./mermaid";
import { enhanceTables } from "./markdown-table";

export const MarkdownTools = createContext<Tool | null>(null);
type Translate = ReturnType<typeof useI18n>["t"];

const alertLabels = [
  ["note", "ⓘ", "Note"],
  ["tip", "✧", "Tip"],
  ["important", "◆", "Important"],
  ["warning", "⚠︎", "Warning"],
  ["caution", "⛔︎", "Caution"],
] as const;

function button(label: string, action: () => void) {
  const el = document.createElement("button");
  el.type = "button";
  el.className = "md-action";
  el.textContent = label;
  el.onclick = action;
  return el;
}

// Scope navigation to one rendered record. No URL fragments or document-wide ids.
function navigation(root: HTMLElement, t: Translate) {
  const headings = Array.from(root.querySelectorAll<HTMLElement>(":scope > :is(h1,h2,h3,h4,h5,h6)"));
  const sections = new Map<HTMLElement, HTMLButtonElement>();
  function update(reveal?: HTMLElement) {
    const folded: HTMLElement[] = [];
    for (const child of root.children) {
      if (!(child instanceof HTMLElement)) continue;
      const toggle = sections.get(child);
      if (toggle) {
        while (folded.length && folded[folded.length - 1].tagName >= child.tagName) folded.pop();
      }
      if (reveal && child.contains(reveal)) {
        for (const heading of folded) sections.get(heading)?.setAttribute("aria-expanded", "true");
        folded.length = 0;
        toggle?.setAttribute("aria-expanded", "true");
      }
      child.hidden = folded.length > 0;
      if (toggle?.getAttribute("aria-expanded") === "false") folded.push(child);
    }
  }
  function jump(target: HTMLElement) {
    update(target);
    update();
    if (target.tabIndex < 0) target.tabIndex = -1;
    target.focus({ preventScroll: true });
    target.scrollIntoView({ block: "nearest" });
  }

  if (headings.length > 1) {
    const outline = document.createElement("details");
    outline.className = "md-outline";
    const summary = document.createElement("summary");
    summary.textContent = t("Document outline");
    outline.append(summary);
    headings.forEach((heading, i) => {
      const title = heading.textContent?.trim() || "#" + (i + 1);
      const entry = button(title, () => jump(heading));
      entry.style.marginInlineStart = (Number(heading.tagName[1]) - 1) * .8 + "em";
      outline.append(entry);
      const toggle = button("", () => {
        toggle.setAttribute("aria-expanded", String(toggle.getAttribute("aria-expanded") !== "true"));
        update();
      });
      toggle.setAttribute("aria-label", t("Toggle section {title}", { title }));
      toggle.setAttribute("aria-expanded", "true");
      sections.set(heading, toggle);
      heading.prepend(toggle);
    });
    root.prepend(outline);
  }
  const notes = new Map<string, { node: HTMLElement; back: HTMLButtonElement; origin?: HTMLElement }>();
  for (const node of root.querySelectorAll<HTMLElement>(".footnote-definition[id]")) {
    const id = "#" + node.id;
    node.removeAttribute("id");
    const back = button(t("Back to citation"), () => {
      const origin = notes.get(id)?.origin;
      if (origin) jump(origin);
    });
    notes.set(id, { node, back });
    back.hidden = true;
    node.append(back);
  }
  for (const link of root.querySelectorAll<HTMLAnchorElement>(".footnote-reference a")) {
    const note = notes.get(link.getAttribute("href") ?? "");
    if (!note) { link.removeAttribute("href"); continue; }
    const ref = button(link.textContent ?? "", () => { note.origin = ref; note.back.hidden = false; jump(note.node); });
    ref.setAttribute("aria-label", t("Footnote {number}", { number: ref.textContent ?? "" }));
    link.replaceWith(ref);
  }
}

function references(root: HTMLElement, t: Translate, tool: Tool | null) {
  for (const link of root.querySelectorAll<HTMLAnchorElement>('a[href^="signoff://"]')) {
    const target = link.getAttribute("href")!;
    const label = link.textContent || target;
    if (!tool) { link.replaceWith(label); continue; }
    const result = document.createElement("span");
    result.role = "status";
    const lookup = button(label, async () => {
      lookup.disabled = true;
      try {
        const { label: title } = await tool("ui_record_label", { target });
        result.textContent = " · " + (title ?? t("Record unavailable"));
      } catch {
        result.textContent = " · " + t("Could not read reference. Try again.");
      } finally {
        lookup.disabled = false;
      }
    });
    lookup.title = target;
    link.replaceWith(lookup, result);
  }
}

export function Markdown({ html, className = "", inline = false }: { html: RenderedHtml; className?: string; inline?: boolean }) {
  const Tag = inline ? "span" : "div";
  const root = useRef<HTMLDivElement>(null);
  const tool = useContext(MarkdownTools);
  const { t, locale } = useI18n();
  useLayoutEffect(() => {
    const element = root.current!;
    // Only the Rust renderer can produce RenderedHtml. Keep local enhancements
    // intact across polling and leave draft checkbox nodes in their original order.
    element.innerHTML = html;
    if (html.includes("markdown-alert-")) {
      for (const [kind, symbol, label] of alertLabels) {
        for (const block of element.querySelectorAll("blockquote.markdown-alert-" + kind)) {
          const heading = document.createElement("strong");
          const icon = document.createElement("span");
          icon.setAttribute("aria-hidden", "true");
          icon.textContent = symbol;
          heading.className = "markdown-alert-heading";
          heading.append(icon, t(label));
          block.prepend(heading);
        }
      }
    }
    if (html.includes("signoff://")) references(element, t, tool);
    if (inline) return;
    if (html.includes("<table")) enhanceTables(element, locale, t);
    if (/<h[1-6]|footnote-/.test(html)) navigation(element, t);
    if (!html.includes("language-mermaid")) return;
    const abort = new AbortController();
    for (const code of element.querySelectorAll<HTMLElement>("pre > code.language-mermaid")) {
      showDiagram(code, tool, t, abort.signal);
    }
    return () => abort.abort();
  }, [html, locale, inline, tool]);
  return <Tag ref={root} className={`markdown ${className}`} />;
}
