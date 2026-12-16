import { getNonce } from "get-nonce";
import type { Tool } from "./contract";
import type { useI18n } from "./i18n";

declare const __MERMAID_HASH__: string;
type Mermaid = typeof import("mermaid").default;
type Translate = ReturnType<typeof useI18n>["t"];
let renderer: Promise<Mermaid> | undefined;
let serial = 0;

async function load(tool: Tool) {
  let offset = 0;
  const parts: string[] = [];
  for (;;) {
    const chunk = await tool("ui_diagram_source", { offset });
    parts.push(chunk.script);
    if (chunk.next_offset === null) break;
    if (chunk.next_offset <= offset || chunk.next_offset > 5_000_000) throw new Error("Invalid diagram resource");
    offset = chunk.next_offset;
  }
  const source = parts.join("");
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(source));
  if (Array.from(new Uint8Array(digest), b => b.toString(16).padStart(2, "0")).join("") !== __MERMAID_HASH__) {
    throw new Error("Diagram resource mismatch");
  }
  const script = document.createElement("script");
  script.nonce = document.getElementById("signoff-boot")?.nonce ?? "";
  script.textContent = source;
  document.head.append(script);
  script.remove();
  const api = (window as Window & { mermaid?: Mermaid }).mermaid;
  if (!api) throw new Error("Renderer unavailable");
  api.initialize({ startOnLoad: false, securityLevel: "strict", htmlLabels: false, flowchart: { htmlLabels: false },
    theme: "neutral", suppressErrorRendering: true, maxTextSize: 5000, maxEdges: 100 });
  return api;
}

function restriction(text: string, t: Translate) {
  if (text.length > 5000 || text.split(/[\n;]/).length > 120) return t("Diagram exceeds the rendering limit.");
  if (!/^(?:(?:graph|flowchart)\s+(?:TB|TD|BT|RL|LR)|sequenceDiagram|stateDiagram(?:-v2)?)\s/.test(text)) {
    return t("Only flowcharts, sequence diagrams and state diagrams are supported.");
  }
  // No embedded configuration, markup, styles, resource references or interactions,
  // including directives after a semicolon and encoded HTML entities.
  if (/(?:%%\s*\{|@\s*\{|<(?![-<=>])|#\w+;|&|\\|\/\/|(?:https?|data|javascript|file|blob)\s*:|\b(?:click|links?|href|callback|call|style|classDef|linkStyle|cssClass|image|icon|url|accTitle|accDescr)(?=[\s:(]))/i.test(text)) {
    return t("Diagram contains unsupported links, markup or directives.");
  }
}

function external(value: string) {
  // Mermaid uses local gradients and arrow heads referenced by SVG fragment ids.
  return /@import|url\s*\(/i.test(value.replace(/url\(#[\w.-]+\)/g, ""));
}

function safeSvg(svg: string) {
  const node = new DOMParser().parseFromString(svg, "image/svg+xml").documentElement;
  if (!(node instanceof SVGSVGElement)) throw new Error("Unsupported SVG");
  const shapes = new Set(["svg", "style", "g", "path", "text", "tspan", "rect", "circle", "ellipse", "line",
    "polygon", "polyline", "title", "desc", "defs", "marker", "symbol", "filter", "feDropShadow",
    "linearGradient", "radialGradient", "stop", "clipPath", "mask", "pattern"]);
  for (const el of [node, ...node.querySelectorAll("*")]) {
    if (el.namespaceURI !== node.namespaceURI || !shapes.has(el.localName)) throw new Error("Unsupported SVG element");
    // The final SVG uses its scoped theme and presentation attributes only.
    el.removeAttribute("style");
    for (const { name, value } of el.attributes) {
      if (/^on|href$|^src$/i.test(name) || external(value)) throw new Error("External resource");
    }
    if (el.localName === "style") {
      if (external(el.textContent ?? "")) throw new Error("External stylesheet");
      el.setAttribute("nonce", getNonce() ?? "");
    }
  }
  node.setAttribute("width", String(Math.ceil(node.viewBox.baseVal.width)));
  node.setAttribute("height", String(Math.ceil(node.viewBox.baseVal.height)));
  return node;
}

export function showDiagram(code: HTMLElement, tool: Tool | null, t: Translate, signal: AbortSignal) {
  const pre = code.parentElement!;
  const source = code.textContent ?? "";
  const figure = document.createElement("figure");
  figure.className = "md-diagram";
  const notice = document.createElement("span");
  notice.role = "status";
  const toggle = document.createElement("button");
  const copy = document.createElement("button");
  const view = document.createElement("div");
  view.tabIndex = 0;
  view.hidden = toggle.hidden = true;
  toggle.type = copy.type = "button";
  copy.textContent = t("Copy diagram source");
  const feedback = document.createElement("span");
  feedback.role = "status";
  copy.onclick = async () => {
    try {
      await navigator.clipboard.writeText(source);
      feedback.textContent = t("Diagram source copied.");
    } catch {
      if (pre.hidden) toggle.click();
      feedback.textContent = t("Select the diagram source to copy it.");
    }
  };
  toggle.onclick = () => {
    pre.hidden = !pre.hidden;
    view.hidden = !pre.hidden;
    toggle.textContent = t(pre.hidden ? "View source" : "View diagram");
  };
  pre.replaceWith(figure);
  figure.append(toggle, copy, feedback, notice, view, pre);
  const text = source.trim() + "\n";
  const reason = restriction(text, t);
  if (reason || !tool || !window.IntersectionObserver) {
    notice.textContent = reason ?? t("This host could not load the offline renderer.");
    return;
  }
  const observer = new IntersectionObserver(async entries => {
    if (!entries.some(entry => entry.isIntersecting) || signal.aborted) return;
    observer.disconnect();
    let api: Mermaid;
    try {
      renderer ??= load(tool).catch(error => { renderer = undefined; throw error; });
      api = await renderer;
    } catch {
      notice.textContent = t("This host could not load the offline renderer.");
      return;
    }
    if (signal.aborted) return;
    const scratch = document.createElement("div");
    scratch.className = "md-measure";
    scratch.setAttribute("aria-hidden", "true");
    document.body.append(scratch);
    try {
      const { svg } = await api.render("sb-diagram-" + ++serial, text, scratch);
      if (signal.aborted) return;
      const diagram = safeSvg(svg);
      view.attachShadow({ mode: "open" }).append(diagram);
      toggle.hidden = false;
      pre.hidden = true;
      view.hidden = false;
      toggle.textContent = t("View source");
    } catch (error) {
      const reason = error instanceof Error ? error.message.slice(0, 180) : "";
      notice.textContent = t("Diagram rendering failed. Check syntax and size. {reason}", { reason });
    } finally {
      scratch.remove();
    }
  });
  observer.observe(figure);
  signal.addEventListener("abort", () => observer.disconnect(), { once: true });
}
