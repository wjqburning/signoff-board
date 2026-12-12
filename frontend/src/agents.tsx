import { createContext, useContext, useState, type ReactNode } from "react";
import { errorMessage, type AgentClient, type Commands, type Handoff, type LaunchMode, type Tool } from "./contract";
import { Choice } from "./controls";
import { useI18n } from "./i18n";

const clients: { value: AgentClient; label: string; launch?: "draft" | "terminal" | "editor" }[] = [
  { value: "codex", label: "Codex", launch: "draft" },
  { value: "claude_code", label: "Claude Code", launch: "terminal" },
  { value: "cursor", label: "Cursor", launch: "editor" },
  { value: "gemini_cli", label: "Gemini CLI", launch: "terminal" },
  { value: "antigravity", label: "Antigravity", launch: "editor" },
  { value: "other", label: "Other MCP client" },
];
type Client = typeof clients[number];
const key = "signoff-board.agent";
function preference(name: string) {
  try { return localStorage.getItem(name); }
  catch { return null; }
}
function clientFor(value: string | null) {
  return clients.find(client => client.value === value) ?? clients[0];
}
function modeFor(client: Client): LaunchMode {
  const saved = preference(key + "." + client.value);
  if (!client.launch || saved === "copy") return "copy";
  return client.launch === "draft" || saved === "open" ? "open" : "copy";
}

const Preferences = createContext<{
  client: Client; mode: LaunchMode; select: (id: string) => void; selectMode: (mode: string) => void;
} | null>(null);

export function AgentProvider({ children }: { children: ReactNode }) {
  const { t } = useI18n();
  const [client, setClient] = useState(() => clientFor(preference(key)));
  const [mode, setMode] = useState(() => modeFor(client));
  const [failed, setFailed] = useState(false);
  function save(name: string, value: string) {
    try { localStorage.setItem(name, value); setFailed(false); }
    catch { setFailed(true); }
  }
  function select(id: string) {
    const next = clientFor(id);
    setClient(next);
    setMode(modeFor(next));
    save(key, next.value);
  }
  function selectMode(value: string) {
    if (value !== "copy" && (value !== "open" || !client.launch)) return;
    setMode(value);
    save(key + "." + client.value, value);
  }
  return <Preferences.Provider value={{ client, mode, select, selectMode }}>
    {failed && <p className="error" role="alert">{t("Agent preferences could not be saved on this device.")}</p>}
    {children}
  </Preferences.Provider>;
}

export function useAgent() {
  const value = useContext(Preferences);
  if (!value) throw new Error("AgentProvider missing");
  const { t } = useI18n();
  const options = clients.map(({ value, label }) => ({ value, label: value === "other" ? t("Other MCP client") : label }));
  return { ...value, options };
}

function McpSetup({ client, tool }: { client: AgentClient; tool: Tool }) {
  const { t, diagnostic } = useI18n();
  const [preview, setPreview] = useState<Commands["ui_agent_setup"][1]>();
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState(false);
  const [error, setError] = useState("");
  async function configure(install: boolean) {
    setBusy(true);
    setError("");
    try {
      setPreview(await tool("ui_agent_setup", { client, install }));
      setDone(install);
    } catch (cause) { setError(errorMessage(cause)); }
    finally { setBusy(false); }
  }
  return <>
    {!preview && <div className="actions"><button type="button" disabled={busy}
      onClick={() => void configure(false)}>{t("Preview MCP setup")}</button></div>}
    {preview && <>
      <label className="field">{t("MCP configuration")}
        <textarea value={preview.config} rows={7} readOnly onFocus={e => e.currentTarget.select()} />
      </label>
      {preview.target && !done && <>
        <p className="muted">{t("Register Signoff Board for this user in {target}. Existing entries are preserved.", { target: preview.target })}</p>
        <div className="actions"><button type="button" disabled={busy} onClick={() => void configure(true)}>
          {t("Configure MCP")}</button></div>
      </>}
      {done && <p role="status">{t("MCP configured. Restart the client to connect.")}</p>}
    </>}
    {error && <p className="error" role="alert">{diagnostic(error)}</p>}
  </>;
}

export function AgentSettings({ tool }: { tool: Tool }) {
  const { t } = useI18n();
  const { client, mode, select, selectMode, options } = useAgent();
  const launch = client.launch;
  return <section className="settings-section" aria-labelledby="agent-settings">
    <h3 id="agent-settings">{t("Agent management")}</h3>
    <div className="agent-preferences">
      <Choice label={t("Default agent")} value={client.value} options={options} onChange={select} />
      <Choice label={t("Handoff method")} value={mode} onChange={selectMode} options={[
        { value: "copy", label: t("Copy instructions") },
        ...launch ? [{ value: "open", label: launch === "draft" ? t("Open unsent draft") :
          t("Open {app} and copy instructions (macOS)", { app: launch === "terminal" ? t("Terminal") : client.label }) }] : [],
      ]} />
    </div>
    <p className="muted">{t(launch === "draft" && mode === "open" ? "Send the draft in Codex to link this chat to the task." :
      launch === "draft" ? "Paste the instructions into Codex to link the current session." :
      mode === "copy" ? "Paste into an MCP client. It can link an HTTP(S) session URL before claiming." :
      "Requires a local project folder on macOS. Paste the instructions into your agent. No command runs automatically.")}</p>
    {document.documentElement.dataset.host === "desktop" ? <McpSetup key={client.value} client={client.value} tool={tool} /> :
      <p className="muted">{t("Use the desktop app to configure MCP clients.")}</p>}
  </section>;
}

export function useHandoff(tool: Tool) {
  const { locale } = useI18n();
  const { client, mode } = useAgent();
  const [override, setOverride] = useState<Client>();
  const selected = override ?? client;
  const [result, setResult] = useState<{ revision: number; id: number; handoff: Handoff; copied: boolean }>();
  async function start(task: { id: number; edit_revision: number }) {
    setResult(undefined);
    const method = override ? modeFor(override) : mode;
    const handoff = await tool("ui_start_agent_task", { task_id: task.id, expected_revision: task.edit_revision,
      locale, mode: method === "open" ? { open: selected.value } : { copy: selected.value } });
    let copied = false;
    if (handoff.kind === "prompt") {
      try { await navigator.clipboard.writeText(handoff.prompt); copied = true; }
      catch { /* The read-only prompt below remains selectable in restricted hosts. */ }
    }
    setResult({ revision: task.edit_revision, id: task.id, handoff, copied });
  }
  function select(value: string) {
    setOverride(clientFor(value));
    setResult(undefined);
  }
  return { selected, select, start, result };
}

export function HandoffNotice({ result, task }: {
  result: ReturnType<typeof useHandoff>["result"]; task: { id: number; edit_revision: number };
}) {
  const { t } = useI18n();
  if (!result || result.id !== task.id || result.revision !== task.edit_revision) return null;
  if (result.handoff.kind === "draft") return <p className="muted" role="status">{t("Send the draft in Codex to link this chat to the task.")}</p>;
  return <div className="handoff-notice">
    <p role="status">{t(result.copied ? "Copied. Paste into the agent chat." : "Select and copy the instructions below.")}</p>
    <details open={!result.copied}><summary>{t("Task instructions")}</summary>
      <textarea aria-label={t("Task instructions")} value={result.handoff.prompt} rows={5} readOnly onFocus={e => e.currentTarget.select()} />
    </details>
  </div>;
}
