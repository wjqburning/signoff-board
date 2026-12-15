import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import { errorMessage, type AgentLaunch, type TransferDetails, type AgentClient, type Commands, type Handoff, type LaunchMode, type Tool } from "./contract";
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

function McpConnections({ tool }: { tool: Tool }) {
  const { t, diagnostic, formatTime } = useI18n();
  const [data, setData] = useState<Commands["ui_mcp_diagnostics"][1]>();
  const [error, setError] = useState<string>();

  useEffect(() => {
    let closed = false;
    let busy = false;
    async function refresh() {
      if (document.hidden || busy) return;
      busy = true;
      try {
        const result = await tool("ui_mcp_diagnostics", {});
        if (!closed) {
          setData(result);
          setError(undefined);
        }
      } catch (cause) {
        if (!closed) {
          setData(undefined);
          setError(errorMessage(cause));
        }
      } finally { busy = false; }
    }
    void refresh();
    const timer = window.setInterval(refresh, 5000);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      closed = true;
      clearInterval(timer);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [tool]);

  return <section className="mcp-connections" aria-labelledby="mcp-title">
    <div className="actions">
      <h4 id="mcp-title">{t("MCP connections")}</h4>
      {data && <span className="muted">{t("Desktop {version} · {count} connected", {
        version: data.desktop_version, count: data.connections.length })}</span>}
    </div>
    {error ? <p className="error" role="alert">{diagnostic(error)}</p> :
      !data ? <p className="muted">{t("Loading…")}</p> :
      !data.connections.length ? <p className="muted">{t("No connections detected for this board. Check the MCP path and restart the client. Older helpers may not report connections.")}</p> :
      data.connections.map(({ client, active_ms }) => <div key={client.pid} className="mcp-connection">
        <div>
          <strong><bdi>{client.name}</bdi> <bdi>{client.version}</bdi></strong>
          <div className="muted">signoff-mcp {client.server_version} · PID {client.pid}</div>
        </div>
        <div>
          <div>{t("Last activity {time}", { time: formatTime(active_ms) })}</div>
          <div className="muted">{t("Connected {time}", { time: formatTime(client.connected_ms) })}</div>
        </div>
        {client.server_version !== data.desktop_version &&
          <p className="error">{t("MCP and desktop versions differ. Update the helper and restart this client.")}</p>}
      </div>)}
  </section>;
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
    {document.documentElement.dataset.host === "desktop" ? <>
      <McpSetup key={client.value} client={client.value} tool={tool} />
      <McpConnections tool={tool} />
    </> :
      <p className="muted">{t("Use the desktop app to configure MCP clients.")}</p>}
  </section>;
}

export async function copyInstructions(prompt: string) {
  try {
    await navigator.clipboard.writeText(prompt);
    return true;
  } catch {
    // Restricted hosts still get a selectable prompt.
    return false;
  }
}

export function useHandoff(tool: Tool) {
  const { locale } = useI18n();
  const { client, mode } = useAgent();
  const [override, setOverride] = useState<Client>();
  const selected = override ?? client;
  const [result, setResult] = useState<{ revision: number; id: number; handoff: Handoff; copied: boolean; error: string | null }>();
  const method = override ? modeFor(override) : mode;
  async function start(task: { id: number; edit_revision: number }, transfer?: TransferDetails) {
    setResult(undefined);
    const launch: AgentLaunch = { task_id: task.id, expected_revision: task.edit_revision,
      locale, mode: method === "open" ? { open: selected.value } : { copy: selected.value } };
    const { revision, handoff, open_error } = transfer
      ? await tool("ui_transfer_agent_task", { transfer: { ...launch, ...transfer } })
      : { revision: task.edit_revision, handoff: await tool("ui_start_agent_task", launch), open_error: null };
    const copied = handoff.kind === "prompt" && await copyInstructions(handoff.prompt);
    setResult({ revision, id: task.id, handoff, copied, error: open_error });
  }
  function select(value: string) {
    setOverride(clientFor(value));
    setResult(undefined);
  }
  return { selected, method, select, start, result };
}

export function HandoffNotice({ result, task }: {
  result: ReturnType<typeof useHandoff>["result"]; task: { id: number; edit_revision: number };
}) {
  const { t, diagnostic } = useI18n();
  if (!result || result.id !== task.id || result.revision !== task.edit_revision) return null;
  if (result.handoff.kind === "draft") return <p className="muted" role="status">{t("Send the draft in Codex to link this chat to the task.")}</p>;
  return <>
    {result.error && <p className="error" role="alert">{t("Transfer saved. Open the client manually.")} {diagnostic(result.error)}</p>}
    <PromptNotice prompt={result.handoff.prompt} copied={result.copied} />
  </>;
}

export function PromptNotice({ prompt, copied, label }: { prompt: string; copied: boolean; label?: string }) {
  const { t } = useI18n();
  return <div className="handoff-notice">
    <p role="status">{t(copied ? "Copied. Paste into the agent chat." : "Select and copy the instructions below.")}</p>
    <details open={!copied}><summary>{label ?? t("Task instructions")}</summary>
      <textarea aria-label={label ?? t("Task instructions")} value={prompt} rows={5} readOnly onFocus={e => e.currentTarget.select()} />
    </details>
  </div>;
}

export function PreparationPrompt({ kind, item, disabled }: {
  kind: "task" | "defect"; item: { id: number; edit_revision: number }; disabled: boolean;
}) {
  const { t } = useI18n();
  const [result, setResult] = useState<{ prompt: string; copied: boolean }>();
  const target = t(kind === "task" ? "Planning task #{id}" : "Pending defect #{id}", { id: item.id });
  const prompt = t("Read {target} in Signoff Board. Stop if edit_revision is no longer {revision}. Propose a Markdown plan with prepare_task. Keep existing criteria and prerequisites, adding only what is needed. Ask for confirmation through MCP. On approval, reread the returned task, claim it if unblocked, work within scope and show the review card after verification. If blocked, report what is missing. Never create a replacement or bypass confirmation.",
    { target, revision: item.edit_revision });
  return <div className="preparation-prompt">
    <div className="actions">
      <button type="button" disabled={disabled}
        onClick={async () => setResult({ prompt, copied: await copyInstructions(prompt) })}>
        {t(kind === "defect" ? "Copy repair request" : "Copy preparation request")}
      </button>
      <span className="muted">{t(kind === "defect"
        ? "Send to your agent. Confirm the plan to convert this defect and make the repair Ready."
        : "Send to your agent. Confirm the plan to make this task Ready.")}</span>
    </div>
    {result?.prompt === prompt && <PromptNotice prompt={prompt} copied={result.copied} />}
  </div>;
}
