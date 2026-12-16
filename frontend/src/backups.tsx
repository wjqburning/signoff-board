import { useEffect, useRef, useState } from "react";
import { errorMessage, type BackupAction, type BackupReply, type Tool } from "./contract";
import { encode, sizeLabel } from "./files";
import { useI18n } from "./i18n";
import { PageButtons } from "./page";

export interface BackupProps {
  tool: Tool;
  onPendingChange: (pending: boolean) => void;
  onRestored: (safety: string) => void;
}

const kinds = { auto: "Automatic backup", manual: "Manual backup", import: "Imported backup", safety: "Before restore" } as const;
const chunkSize = 384 * 1024;

type Listing = Extract<BackupReply, { kind: "list" }>;
type Preview = Extract<BackupReply, { kind: "preview" }> & { id: string };

export function BackupSettings({ tool, onPendingChange, onRestored }: BackupProps) {
  const { t, diagnostic, formatTime } = useI18n();
  const [list, setList] = useState<Listing>();
  const [preview, setPreview] = useState<Preview>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const picker = useRef<HTMLInputElement>(null);
  const cancel = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    let active = true;
    void tool("ui_backup", { action: { kind: "list" } }).then((result) => {
      if (active && result.kind === "list") setList(result);
    }).catch((cause: unknown) => { if (active) setError(errorMessage(cause)); });
    return () => { active = false; };
  }, [tool]);

  useEffect(() => {
    if (!preview) return;
    cancel.current?.focus();
    function escape(event: KeyboardEvent) {
      if (event.key === "Escape" && !event.defaultPrevented && !event.isComposing && !document.querySelector(".choice-menu")) {
        event.preventDefault();
        setPreview(undefined);
      }
    }
    window.addEventListener("keydown", escape);
    return () => window.removeEventListener("keydown", escape);
  }, [preview]);

  async function importFile(file: File) {
    if (!file.size) throw new Error("The backup is missing or damaged.");
    const checksum = /-([a-f0-9]{64})\.sqlite3$/i.exec(file.name)?.[1].toLowerCase();
    let token: string | undefined;
    for (let offset = 0; offset < file.size; offset += chunkSize) {
      const data = await encode(file.slice(offset, offset + chunkSize));
      const last = offset + chunkSize >= file.size;
      const reply: BackupReply = await tool("ui_backup", {
        action: { kind: "import", data, offset, last, token, checksum },
      });
      if (last && reply.kind === "saved") return reply;
      if (reply.kind !== "chunk") break;
      token = reply.token;
      setMessage(t("Importing {percent}%", { percent: Math.floor(100 * (offset + chunkSize) / file.size) }));
    }
    throw new Error("The backup is missing or damaged.");
  }

  async function run(action: Exclude<BackupAction, { kind: "import" }> | File) {
    if (busy) return;
    setBusy(true);
    onPendingChange(true);
    setError("");
    setMessage("");
    setPreview(undefined);
    try {
      const reply = action instanceof File ? await importFile(action) : await tool("ui_backup", { action });
      switch (reply.kind) {
        case "list":
          setList(reply);
          break;
        case "preview":
          if (!(action instanceof File) && action.kind === "preview") setPreview({ ...reply, id: action.id });
          break;
        case "saved": {
          setMessage(t(action instanceof File ? "Imported. Your board is unchanged." : "Backup saved."));
          const updated = await tool("ui_backup", { action: { kind: "list" } });
          if (updated.kind === "list") setList(updated);
          break;
        }
        case "exported":
          setMessage(t("Saved to Downloads as {file}", { file: reply.name }));
          break;
        case "restored":
          onRestored(reply.safety);
          break;
      }
    } catch (cause) {
      setMessage("");
      setError(errorMessage(cause));
    } finally {
      setBusy(false);
      onPendingChange(false);
    }
  }

  const locked = busy || !!preview;
  return <section className="settings-section backup-settings" aria-labelledby="backup-title" aria-busy={busy}>
    <div className="lane-header">
      <h3 id="backup-title">{t("Backup and restore")}</h3>
      {list && <button type="button" role="switch" aria-label={t("Automatic backup")} aria-checked={list.automatic}
        disabled={locked} onClick={() => void run({ kind: "automatic", enabled: !list.automatic })}>
        {t("Automatic backup")} · {t(list.automatic ? "On" : "Off")}
      </button>}
    </div>
    <p className="muted">{t("Back up every 24 hours while the board is running. Keep the latest 7 automatic backups and all other copies.")}</p>
    <div className="backup-tools">
      <button type="button" className="primary" disabled={locked || !list} onClick={() => void run({ kind: "create" })}>{t("Back up now")}</button>
      <button type="button" disabled={locked || !list} onClick={() => void run({ kind: "export" })}>{t("Export current data")}</button>
      <button type="button" disabled={locked || !list} onClick={() => picker.current?.click()}>{t("Import backup")}</button>
      <input ref={picker} hidden type="file" accept=".sqlite3,.sqlite,.db" onChange={(event) => {
        const file = event.currentTarget.files?.[0];
        event.currentTarget.value = "";
        if (file) void run(file);
      }} />
      <button type="button" disabled={locked || (!list && !error)} onClick={() => void run({ kind: "list" })}>{t("Refresh")}</button>
    </div>
    <p className="muted">{t("Exports include attachments and are not encrypted. Import only trusted snapshots from the same database version.")}</p>
    {list?.error && <p className="error" role="alert">{t("Automatic backup failed.")} {diagnostic(list.error)}</p>}
    {error && <p className="error" role="alert">{diagnostic(error)}</p>}
    <div role="status">{message || (busy ? t("Processing backup…") : "")}</div>
    {list && !list.items.length && <p className="muted">{t("No backups yet.")}</p>}
    {list?.items.map((item) =>
      <div className="backup-row" key={item.id}>
        <div>
          <strong>{t(kinds[item.kind])}</strong>
          <span className="muted">{formatTime(new Date(item.timestamp).toISOString())} · {sizeLabel(item.bytes)} · {item.fingerprint}</span>
        </div>
        <button type="button" disabled={locked} onClick={() => void run({ kind: "export", id: item.id })}>{t("Export")}</button>
        <button type="button" disabled={locked} onClick={() => void run({ kind: "preview", id: item.id })}>{t("Preview restore")}</button>
        {preview?.id === item.id && <div className="backup-confirm">
          <strong>{t("{projects} projects · {tasks} tasks · {defects} defects · {attachments} attachments · {watch_items} watched items · {prompts} prompts", preview.counts)}</strong>
          <p>{t("Pause Agents and close other board windows. Restoring saves a safety copy, replaces all board data and discards unsaved drafts.")}</p>
          <div className="actions">
            <button type="button" ref={cancel} onClick={() => setPreview(undefined)}>{t("Cancel")}</button>
            <button type="button" className="danger-solid" onClick={() => void run({ kind: "restore", token: preview.token })}>{t("Confirm restore")}</button>
          </div>
        </div>}
      </div>)}
    {list && !locked && <PageButtons label={t("Backup history")} page={list.page}
      previous={list.page > 1 ? () => void run({ kind: "list", page: list.page - 1 }) : undefined}
      next={list.more ? () => void run({ kind: "list", page: list.page + 1 }) : undefined} />}
  </section>;
}
