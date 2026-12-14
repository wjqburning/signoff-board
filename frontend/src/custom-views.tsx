import { useContext, useEffect, useRef, useState } from "react";
import { errorMessage } from "./contract";
import { LocalBoardScope } from "./drafts";
import { useI18n } from "./i18n";
import { BookmarkIcon, PinIcon } from "./icons";
import { openViews, sameTarget, transactViews, type SavedView, type ViewChange, type ViewTarget } from "./saved-views";

const labels = {
  board: "Board", inbox: "Inbox", today: "Today", week: "This week", calendar: "Calendar", archive: "Archive",
  defects: "Defects", queue: "Review queue", "project-detail": "Project details",
} as const;

export function CustomViews({ target, disabled, onApply }: {
  target: ViewTarget | null;
  disabled: boolean;
  onApply: (target: ViewTarget) => void;
}) {
  const { t, diagnostic } = useI18n();
  const scope = useContext(LocalBoardScope);
  const [views, setViews] = useState<SavedView[]>([]);
  const [open, setOpen] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [name, setName] = useState("");
  const [editing, setEditing] = useState<number>();
  const [deleting, setDeleting] = useState<number>();
  const [database, setDatabase] = useState<IDBDatabase>();
  const toggle = useRef<HTMLButtonElement>(null);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!scope) return;
    let disposed = false;
    let db: IDBDatabase | undefined;
    function refresh() {
      if (db) void transactViews(db).then(items => {
        if (!disposed) setViews(items);
      }).catch(cause => { if (!disposed) setError(errorMessage(cause)); });
    }
    void openViews(scope).then(connection => {
      if (disposed) return connection.close();
      db = connection;
      setDatabase(connection);
      refresh();
    }).catch(cause => { if (!disposed) setError(errorMessage(cause)); });
    window.addEventListener("focus", refresh);
    return () => {
      disposed = true;
      db?.close();
      window.removeEventListener("focus", refresh);
    };
  }, [scope]);

  function reset() {
    setEditing(undefined);
    setDeleting(undefined);
    setName("");
  }

  function close() {
    reset();
    setOpen(false);
    toggle.current?.focus();
  }

  async function change(change: ViewChange) {
    if (pending || !database) return;
    setPending(true);
    setError("");
    try {
      setViews(await transactViews(database, change));
      if (change.action === "create" || change.action === "rename" || change.action === "delete") reset();
    } catch (cause) {
      setError(cause instanceof DOMException && cause.name === "ConstraintError"
        ? "A view with this name already exists." : errorMessage(cause));
    } finally {
      setPending(false);
    }
  }

  function apply(view: SavedView) {
    close();
    onApply(view.target);
  }

  const active = (view: SavedView) => !!target && sameTarget(target, view.target);
  const busy = disabled || pending;
  return <div className="custom-views" onKeyDown={event => {
    if (open && event.key === "Escape" && !event.nativeEvent.isComposing) {
      event.preventDefault();
      close();
    }
  }}>
    <nav aria-label={t("Custom views")} className="view-shortcuts">
      <button ref={toggle} type="button" className="board-view-button" disabled={busy}
        aria-controls="view-manager" aria-expanded={open} onClick={() => open ? close() : setOpen(true)}>
        <BookmarkIcon />{t("Custom views")}
      </button>
      <div className="pinned-views">
        {views.filter(view => view.pinned).map(view =>
          <button key={view.id} type="button" className="board-view-button" disabled={busy}
            title={view.name} aria-pressed={active(view)} onClick={() => apply(view)}>
            <PinIcon /><span>{view.name}</span>
          </button>)}
      </div>
    </nav>
    {open && <section id="view-manager" aria-label={t("Manage views")}>
      {(target || editing !== undefined) ? <form className="view-save" onSubmit={event => {
        event.preventDefault();
        if (!name.trim() || busy) return;
        if (editing !== undefined) void change({ action: "rename", id: editing, name });
        else if (target) void change({ action: "create", name, target });
      }}>
        <label className="field">{t("View name")}
          <input autoFocus ref={input} required maxLength={64} value={name} disabled={busy}
            onChange={event => setName(event.target.value)} />
        </label>
        {editing === undefined && target && <span className="muted">{t(labels[target.scope])}</span>}
        <button type="submit" className="primary" disabled={busy || !name.trim() || !database}>
          {t(editing === undefined ? "Save current view" : "Save changes")}
        </button>
        {editing !== undefined && <button type="button" disabled={busy} onClick={reset}>{t("Cancel")}</button>}
      </form> : <p className="muted">{t("Open a filterable page to save a view.")}</p>}
      {error && <p role="alert" className="error">{diagnostic(error)}</p>}
      {!error && !database && <p role="status">{t(scope === null ? "Local view storage is unavailable." : "Loading…")}</p>}
      {!error && database && !views.length && <p className="muted">{t("No saved views yet.")}</p>}
      {views.map(view => <div key={view.id} className="view-row" role="group" aria-label={view.name}>
        <button type="button" className="board-view-button view-name" aria-pressed={active(view)}
          disabled={busy} onClick={() => apply(view)}>
          <strong>{view.name}</strong><span className="muted">{t(labels[view.target.scope])}</span>
        </button>
        {deleting === view.id ? <>
          <span>{t("Delete {name}?", { name: view.name })}</span>
          <button type="button" className="danger" disabled={busy}
            onClick={() => void change({ action: "delete", id: view.id })}>{t("Confirm delete")}</button>
          <button type="button" disabled={busy} onClick={() => setDeleting(undefined)}>{t("Cancel")}</button>
        </> : <>
          <button type="button" disabled={busy} aria-pressed={view.favorite}
            onClick={() => void change({ action: "favorite", id: view.id, value: !view.favorite })}>
            {view.favorite ? "★ " : "☆ "}{t(view.favorite ? "Unfavorite" : "Favorite")}
          </button>
          <button type="button" disabled={busy} aria-pressed={view.pinned}
            onClick={() => void change({ action: "pinned", id: view.id, value: !view.pinned })}>
            <PinIcon />{t(view.pinned ? "Unpin" : "Pin to navigation")}
          </button>
          <button type="button" disabled={busy} onClick={() => {
            setDeleting(undefined);
            setEditing(view.id);
            setName(view.name);
            input.current?.focus();
          }}>{t("Rename")}</button>
          <button type="button" disabled={busy} className="danger"
            onClick={() => setDeleting(view.id)}>{t("Delete")}</button>
        </>}
      </div>)}
    </section>}
  </div>;
}
