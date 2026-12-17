import { diffArrays } from "diff";
import { useMemo, useState } from "react";
import { useI18n } from "./i18n";

interface Versions {
  before: string;
  after: string;
}

function lines(source: string) {
  return source ? source.split("\n") : [];
}

// Compare original text, never the rendered DOM or a filtered table. Bound
// the edit search for unrelated documents and keep both full sources readable.
export function MarkdownChanges({ before, after }: Versions) {
  const { t } = useI18n();
  const [showAll, setShowAll] = useState(false);
  const changes = useMemo(() => diffArrays(lines(before), lines(after), {
    maxEditLength: 512, timeout: 50,
  }), [before, after]);
  if (before === after) return <p className="muted">{t("Markdown source is unchanged.")}</p>;
  if (!changes) return <div className="md-diff">
    <p>{t("Too many changes for an inline comparison. Showing both sources.")}</p>
    <strong>{t("Before")}</strong><pre>{before}</pre>
    <strong>{t("After")}</strong><pre>{after}</pre>
  </div>;

  let added = 0, removed = 0, unchanged = 0;
  for (const change of changes) {
    if (change.added) added += change.count;
    else if (change.removed) removed += change.count;
    else unchanged += change.count;
  }
  return <div className="md-diff">
    <div className="md-diff-tools">
      <strong className="md-added">+{added} {t("Added lines")}</strong>
      <strong className="md-removed">−{removed} {t("Removed lines")}</strong>
      {unchanged > 0 && <button type="button" className="compact-button" aria-pressed={showAll}
        onClick={() => setShowAll(!showAll)}>{t("Show unchanged lines")}</button>}
    </div>
    <div className="md-diff-body">
      {changes.map((change, i) => {
        if (!showAll && !change.added && !change.removed)
          return <div key={i} className="md-skipped">{t("{count} unchanged lines", { count: change.count })}</div>;
        const prefix = change.added ? "+ " : change.removed ? "− " : "  ";
        return <pre key={i} className={change.added ? "md-added" : change.removed ? "md-removed" : ""}>
          {prefix + change.value.join("\n" + prefix)}
        </pre>;
      })}
    </div>
  </div>;
}

export function MarkdownDiff({ label, before, after }: Versions & { label: string }) {
  const [open, setOpen] = useState(false);
  return <details className="md-compare" onToggle={event => setOpen(event.currentTarget.open)}>
    <summary>{label}</summary>
    {open && <MarkdownChanges before={before} after={after} />}
  </details>;
}
