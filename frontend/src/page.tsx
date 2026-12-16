import { useEffect, useRef, type ReactNode, type Ref } from "react";
import { ChevronDownIcon, RefreshIcon } from "./icons";
import { useI18n } from "./i18n";

export function EmptyState({ children }: { children: ReactNode }) {
  return <p className="lane-empty" role="status">{children}</p>;
}

export function PageError({ message, retry }: { message: string; retry?: () => void }) {
  const { t, diagnostic } = useI18n();
  return <p role="alert" className="error board-error">{diagnostic(message)}
    {retry && <button type="button" onClick={retry}>{t("Retry")}</button>}
  </p>;
}

export function CardFrame({ title, refresh, pending, children }: {
  title: string; refresh: () => Promise<void>; pending: boolean; children: ReactNode;
}) {
  const { t } = useI18n();
  return <article id="card-root" tabIndex={-1} className="conversation-card">
    <header><span>{t("Signoff Board")} · {title}</span>
      <button className="icon-button" type="button" disabled={pending} aria-label={t("Refresh")} title={t("Refresh")}
        onClick={() => void refresh()}><RefreshIcon /></button>
    </header>
    {children}
  </article>;
}

export function AppPage({ id, title, label, titleRef, titleAside, meta, actions, back, children }: {
  id: string;
  title?: string;
  label?: string;
  titleRef?: Ref<HTMLHeadingElement>;
  titleAside?: ReactNode;
  meta?: ReactNode;
  actions?: ReactNode;
  back?: { label: string; onClick: () => void; disabled?: boolean };
  children: ReactNode;
}) {
  const titleId = id + "-title";
  const backButton = useRef<HTMLButtonElement>(null);
  const hasBack = Boolean(back);

  useEffect(() => {
    if (!hasBack) return;

    function onEscape(event: KeyboardEvent) {
      if (event.key !== "Escape" || event.defaultPrevented || event.isComposing || event.repeat ||
        event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;

      const button = backButton.current;
      // Pages can stay mounted with their drafts while a different page is visible.
      if (!button?.isConnected || button.disabled || button.closest("[hidden], [inert]") ||
        document.querySelector(".choice-menu, dialog[open]")) return;

      event.preventDefault();
      button.click();
    }

    window.addEventListener("keydown", onEscape);
    return () => window.removeEventListener("keydown", onEscape);
  }, [hasBack]);

  return <main id={id} className="app-page" aria-labelledby={title ? titleId : undefined}
    aria-label={title ? undefined : label}>
    {title && <header className="page-header">
      {back && <div className="page-navigation">
        <button ref={backButton} type="button" className="page-back" aria-keyshortcuts="Escape"
          disabled={back.disabled} onClick={back.onClick}>
          <ChevronDownIcon className="icon icon-xs back-chevron" />
          {back.label}
        </button>
      </div>}
      <div className="page-heading">
        <div className="page-title">
          <h2 id={titleId} ref={titleRef} tabIndex={titleRef ? -1 : undefined}>{title}</h2>
          {titleAside}
        </div>
        {meta}
      </div>
      {actions && <div className="actions">{actions}</div>}
    </header>}
    {children}
  </main>;
}

export function FormActions({ onCancel, submitLabel, pending, submitDisabled, danger }: {
  onCancel: () => void;
  submitLabel: string;
  pending: boolean;
  submitDisabled?: boolean;
  danger?: boolean;
}) {
  const { t } = useI18n();
  return <div className="actions form-actions">
    <button type="button" onClick={onCancel} disabled={pending}>{t("Cancel")}</button>
    <button type="submit" className={danger ? "danger-solid" : "primary"} disabled={pending || submitDisabled}>{submitLabel}</button>
  </div>;
}

export function Pagination({ label, cursors, nextCursor, onChange }: {
  label: string;
  cursors: number[];
  nextCursor?: number | null;
  onChange: (next: number[]) => void;
}) {
  return <PageButtons label={label} page={cursors.length + 1}
    previous={cursors.length ? () => onChange(cursors.slice(0, -1)) : undefined}
    next={nextCursor != null ? () => onChange([...cursors, nextCursor]) : undefined} />;
}

export function PageButtons({ label, page, previous, next }: {
  label: string; page: number; previous?: () => void; next?: () => void;
}) {
  const { t } = useI18n();
  if (!previous && !next) return null;
  return <nav className="pagination" aria-label={label}>
    <button type="button" disabled={!previous} onClick={previous}>{t("Previous page")}</button>
    <span aria-live="polite">{t("Page {number}", { number: page })}</span>
    <button type="button" disabled={!next} onClick={next}>{t("Next page")}</button>
  </nav>;
}
