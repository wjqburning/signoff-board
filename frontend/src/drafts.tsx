import { createContext, useContext, useEffect, useLayoutEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { errorMessage, type CommentQuote, type InitialStatus, type Priority, type Severity, type Tool } from "./contract";
import { useI18n } from "./i18n";

interface Choices {
  watch?: Pick<import("./contracts/watchlist").WatchFields, "stage" | "relation">;
  parsedSentence?: string;
  quote?: CommentQuote;
  project?: number | null;
  environmentRows?: { id: number; name: string; branch: string }[];
  status?: InitialStatus;
  priority?: Priority;
  tags?: string[];
  criteria?: string[];
  tagInput?: string;
  severity?: Severity | null;
  log?: string;
  removed?: number[];
}

interface Snapshot extends Choices {
  fields: Record<string, string>;
  base?: number | string;
  version: string;
}

interface Loaded {
  snapshot?: Snapshot;
  added?: File[];
}

type Storage = { db: IDBDatabase; report: (message: string) => void } | { error: string };
// Drafts and custom views share a board identifier but use separate local stores.
export const LocalBoardScope = createContext<string | null | undefined>(undefined);
const Database = createContext<Storage | null>(null);
const Current = createContext<Loaded & { id: string; base?: number | string; reset: () => void } | null>(null);

function openDatabase(scope: string, clear: boolean): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open("signoff-board.drafts." + scope, 2);
    request.onupgradeneeded = ({ oldVersion }) => {
      if (oldVersion === 1) {
        const cursor = request.transaction!.objectStore("forms").openCursor();
        cursor.onsuccess = () => {
          const row = cursor.result;
          if (!row) return;
          const snapshot: Snapshot = row.value;
          if ("codex_url" in snapshot.fields) {
            snapshot.fields.session_url = snapshot.fields.codex_url;
            delete snapshot.fields.codex_url;
            row.update(snapshot);
          }
          row.continue();
        };
        return;
      }
      request.result.createObjectStore("forms");
      request.result.createObjectStore("files");
    };
    request.onerror = () => reject(request.error);
    request.onsuccess = () => {
      const db = request.result;
      if (!clear) return resolve(db);
      const tx = db.transaction(["forms", "files"], "readwrite");
      tx.objectStore("forms").clear();
      tx.objectStore("files").clear();
      tx.oncomplete = () => resolve(db);
      tx.onabort = () => { db.close(); reject(tx.error); };
    };
  });
}

export function DraftProvider({ tool, scope, restored, children }: { tool: Tool; scope?: string; restored: boolean; children: ReactNode }) {
  const { t } = useI18n();
  const [failure, setFailure] = useState("");
  const [boardScope, setBoardScope] = useState<string>();
  const [storage, setStorage] = useState<Storage | null>(null);
  useEffect(() => {
    let disposed = false;
    let connection: IDBDatabase | undefined;
    const namespace = scope ? Promise.resolve(scope) : tool("ui_board_revision", {}).then(value => value.draft_scope);
    void namespace.then(draft_scope => {
      if (!draft_scope) throw new Error("Missing board identifier");
      if (!disposed) setBoardScope(draft_scope);
      return openDatabase(draft_scope, restored);
    }).then((db) => {
      if (disposed) db.close();
      else {
        connection = db;
        setStorage({ db, report: setFailure });
      }
    }).catch((cause: unknown) => setStorage({ error: errorMessage(cause) }));
    return () => { disposed = true; connection?.close(); };
  }, [tool, scope, restored]);
  return <Database.Provider value={storage}>
    {failure && <div className="error" role="alert">{failure} <button type="button" onClick={() => setFailure("")}>{t("Close")}</button></div>}
    <LocalBoardScope.Provider value={boardScope ?? (storage ? null : undefined)}>{children}</LocalBoardScope.Provider>
  </Database.Provider>;
}

function read(db: IDBDatabase, id: string): Promise<Loaded> {
  return new Promise((resolve, reject) => {
    const tx = db.transaction(["forms", "files"]);
    const form: IDBRequest<Snapshot | undefined> = tx.objectStore("forms").get(id);
    const files: IDBRequest<File[] | undefined> = tx.objectStore("files").get(id);
    tx.oncomplete = () => resolve({ snapshot: form.result, added: files.result });
    tx.onabort = () => reject(tx.error);
  });
}

// A keyed boundary reads only this form, including its files, before mounting uncontrolled inputs.
export function DraftSlot({ id, base, children }: { id: string; base?: number | string; children: ReactNode }) {
  const storage = useContext(Database);
  const { t } = useI18n();
  const [loaded, setLoaded] = useState<Loaded>();
  const [failure, setFailure] = useState("");
  const [generation, setGeneration] = useState(0);
  useEffect(() => {
    if (!storage || !("db" in storage)) return;
    let live = true;
    void read(storage.db, id).then((data) => { if (live) setLoaded(data); },
      (cause: unknown) => { if (live) setFailure(errorMessage(cause)); });
    return () => { live = false; };
  }, [storage, id]);
  if (!storage || ("db" in storage && !loaded && !failure)) return <p role="status">{t("Loading…")}</p>;
  const connection = failure ? { error: t("Could not read this draft.") + " " + failure } : storage;
  return <Database.Provider value={connection}>
    <Current.Provider key={generation} value={{ ...loaded, id, base, reset: () => {
      setLoaded({});
      setGeneration((value) => value + 1);
    } }}>{children}</Current.Provider>
  </Database.Provider>;
}

export function useInitialDraft() {
  const current = useContext(Current);
  if (!current) throw new Error("Missing draft slot");
  return current;
}

// A comment can use its local draft version as a retry-safe request ID.
// Embedded hosts may provide getRandomValues but lack secure-context randomUUID.
function draftVersion() {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 15) | 64;
  bytes[8] = (bytes[8] & 63) | 128;
  const hex = Array.from(bytes, byte => byte.toString(16).padStart(2, "0")).join("");
  return [hex.slice(0, 8), hex.slice(8, 12), hex.slice(12, 16), hex.slice(16, 20), hex.slice(20)].join("-");
}

export function useDraftForm({ choices = {}, added, pending, onDiscard }: {
  choices?: Choices; added?: File[]; pending?: boolean; onDiscard?: () => void;
} = {}) {
  const { t } = useI18n();
  const storage = useContext(Database);
  const initial = useInitialDraft();
  const { id, base, snapshot, reset } = initial;
  const ref = useRef<HTMLFormElement>(null);
  const persistedVersion = useRef(snapshot?.version);
  const currentVersion = useRef(snapshot?.version);
  const storedFiles = useRef(initial.added);
  const sequence = useRef(0);
  const [state, setState] = useState(snapshot ? "restored" : "empty");
  const [error, setError] = useState(storage && "error" in storage ? storage.error : "");
  const [confirm, setConfirm] = useState(false);
  const stale = !!snapshot && snapshot.base !== base;
  const conflict = state === "conflict";

  function write(next?: Snapshot, discard = false) {
    if (!storage || !("db" in storage) || conflict) return;
    const request = ++sequence.current;
    setState(next ? "saving" : "clearing");
    setConfirm(false);
    const failed = (cause: unknown) => {
      if (request !== sequence.current) return;
      const message = errorMessage(cause);
      if (!next && !discard) storage.report(t("Submitted, but the local draft could not be cleared.") + " " + message);
      else if (!ref.current) storage.report(t("Draft not saved.") + " " + message);
      else {
        setState("failed");
        setError(message);
      }
    };
    try {
      // Transactions on these stores run in order, including the final delete after submit.
      const tx = storage.db.transaction(["forms", "files"], "readwrite");
      const forms = tx.objectStore("forms");
      const files = tx.objectStore("files");
      const previous: IDBRequest<Snapshot | undefined> = forms.get(id);
      let changed = false;
      previous.onsuccess = () => {
        if (previous.result?.version !== persistedVersion.current) {
          changed = true;
          return;
        }
        try {
          if (next) {
            forms.put(next, id);
            if (added && added !== storedFiles.current) files.put(added, id);
          } else {
            forms.delete(id);
            files.delete(id);
          }
        } catch (cause) {
          tx.abort();
          failed(cause);
        }
      };
      tx.onabort = () => { if (tx.error) failed(tx.error); };
      tx.oncomplete = () => {
        if (changed) {
          if (!ref.current) storage.report(t("This draft changed in another window. Reopen the form before continuing."));
          return setState("conflict");
        }
        persistedVersion.current = next?.version;
        storedFiles.current = added;
        if (request !== sequence.current) return;
        setState(next ? "saved" : "empty");
        setError("");
        if (discard) {
          onDiscard?.();
          reset();
        }
      };
    } catch (cause) {
      failed(cause);
    }
  }

  function save() {
    if (!ref.current || stale || conflict || pending) return;
    const fields: Record<string, string> = {};
    new FormData(ref.current).forEach((value, name) => {
      if (typeof value === "string") fields[name] = value;
    });
    currentVersion.current = draftVersion();
    write({ ...choices, fields, base, version: currentVersion.current });
  }

  // Custom selects and pasted attachments do not dispatch form input events.
  const options = JSON.stringify(choices);
  const previous = useRef({ options, added });
  useLayoutEffect(() => {
    if (previous.current.options !== options || previous.current.added !== added) save();
    previous.current = { options, added };
  });

  const problem = conflict ? t("This draft changed in another window. Reopen the form before continuing.")
    : stale ? t("The original record changed. Copy your draft before discarding it to load the latest version.")
    : error ? t("Draft not saved.") + " " + error : "";
  const notice = <div className="draft-notice">
    {problem ? <span className="error" role="alert">{problem}</span> :
      <span role="status">{t(state === "restored" ? "Local draft restored" : state === "saved" ? "Draft saved locally"
        : state === "saving" ? "Saving draft…" : "Drafts are saved automatically on this device.")}</span>}
    {state !== "empty" && !conflict && <button type="button" className="compact-button" disabled={pending || state === "clearing"}
      onBlur={() => setConfirm(false)} onClick={() => confirm ? write(undefined, true) : setConfirm(true)}>
      {t(confirm ? "Confirm discard" : "Discard draft")}
    </button>}
  </div>;
  function onInput(event: FormEvent<HTMLFormElement>) {
    const input = event.target;
    if ((input instanceof HTMLInputElement || input instanceof HTMLTextAreaElement) && input.name) save();
  }

  return {
    ref, onInput, notice, blocked: stale || conflict || state === "clearing",
    requestId: () => currentVersion.current ??= draftVersion(),
    clear: () => write(),
  };
}
