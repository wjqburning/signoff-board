import { useEffect, useState } from "react";
import { AttachmentList } from "./attachments";
import { DefectBadges } from "./cards";
import {
  errorMessage, type Defect, type DefectSummary, type MatchReason, type OpenLink, type Page, type ProjectOverview, type Tool,
} from "./contract";
import { LinkArea, Markdown, Time } from "./controls";
import { useI18n, type Message } from "./i18n";
import { Pagination } from "./page";

const reasons = {
  title: "Similar title", description: "Similar description", path: "Matching file path", frame: "Shared stack frame",
} as const satisfies Record<MatchReason, Message>;

interface Props {
  defect: Defect;
  tool: Tool;
  openLink: OpenLink;
  report: (message: string) => void;
  projects: ProjectOverview[];
  pending: boolean;
  onOpen: (id: number) => void;
  onMerge: (original: Defect) => void;
}

function Evidence({ item, tool, openLink, report }: Pick<Props, "tool" | "openLink" | "report"> & { item: Defect }) {
  return <>
    {item.description_html && <LinkArea openLink={openLink} report={report}>
      <Markdown html={item.description_html} />
    </LinkArea>}
    <AttachmentList files={item.attachments} tool={tool} owner="defect" />
  </>;
}

function MergedReports({ defect, tool, onOpen, pending }: Pick<Props, "defect" | "tool" | "onOpen" | "pending">) {
  const { t, diagnostic } = useI18n();
  const [cursors, setCursors] = useState<number[]>([]);
  const [result, setResult] = useState<Page<DefectSummary> | string>();
  useEffect(() => {
    let active = true;
    setResult(undefined);
    void tool("ui_list_defects", { duplicate_of: defect.id, status: "duplicate", before_id: cursors.at(-1) })
      .then(page => { if (active) setResult(page); }, cause => { if (active) setResult(errorMessage(cause)); });
    return () => { active = false; };
  }, [defect.id, cursors, tool]);
  return <section className="detail-section">
    <h3>{t("Merged reports")} · {defect.merged_count}</h3>
    {!result ? <p role="status">{t("Loading…")}</p> : typeof result === "string" ? <>
      <p className="error" role="alert">{diagnostic(result)}</p>
      <button type="button" onClick={() => setCursors([...cursors])}>{t("Retry")}</button>
    </> : <>
      {result.items.map(item => <button type="button" className="duplicate-row" key={item.id} disabled={pending}
        onClick={() => onOpen(item.id)}>
        <strong>#{item.id} {item.title}</strong>
        <span className="detail-meta">{item.reporting_agent ?? t("Recorded by you")} · <Time timestamp={item.created_at} /></span>
      </button>)}
      <Pagination label={t("Merged reports")} cursors={cursors} nextCursor={result.next_before_id} onChange={setCursors} />
    </>}
  </section>;
}

export function DefectEvidence(props: Props) {
  const { defect, tool, projects, pending, onOpen, onMerge } = props;
  const { t, diagnostic } = useI18n();
  const [selected, setSelected] = useState<number>();
  const [comparison, setComparison] = useState<Defect | string>();
  const canMerge = defect.status === "needs_review" && !defect.merged_count;

  useEffect(() => {
    if (!selected) return;
    let active = true;
    void tool("ui_get_defect", { defect_id: selected }).then(
      item => { if (active) setComparison(item); },
      cause => { if (active) setComparison(errorMessage(cause)); },
    );
    return () => { active = false; };
  }, [selected, tool]);

  function select(id?: number) {
    setSelected(id);
    setComparison(undefined);
  }

  const original = typeof comparison === "object" && comparison.id === selected ? comparison : undefined;
  const invalidOriginal = original && (original.id === defect.id || original.duplicate_of !== null);
  return <>
    {canMerge && <fieldset className="defect-matches" disabled={pending}>
      {defect.possible_duplicates.length > 0 && <>
        <h3>{t("Possible duplicates")}</h3>
        {defect.possible_duplicates.map(item => <button key={item.id} type="button" className="duplicate-row"
          aria-pressed={selected === item.id} onClick={() => select(selected === item.id ? undefined : item.id)}>
          <strong>#{item.id} {item.title}</strong>
          {item.match_reasons.map(key => <span className="card-chip" key={key}>{t(reasons[key])}</span>)}
          <span>{t(selected === item.id ? "Close comparison" : "Compare")}</span>
        </button>)}
      </>}
      <details>
        <summary>{t("Mark as duplicate")}</summary>
        <form className="defect-duplicate" onSubmit={event => {
          event.preventDefault();
          const id = Number(new FormData(event.currentTarget).get("original_id"));
          if (!pending && id !== selected && Number.isSafeInteger(id)) select(id);
        }}>
          <label className="field">{t("Original defect number")}
            <input name="original_id" type="number" min="1" max={Number.MAX_SAFE_INTEGER} required />
          </label>
          <button type="submit">{t("Compare")}</button>
        </form>
      </details>
      {selected && <section className="duplicate-comparison">
        <div className="section-heading">
          <h3>{t("Compare reports")}</h3>
          <button type="button" onClick={() => select()}>{t("Close comparison")}</button>
        </div>
        {!comparison && <p role="status">{t("Loading…")}</p>}
        {typeof comparison === "string" && <p className="error" role="alert">{diagnostic(comparison)}</p>}
        {original && (invalidOriginal
          ? <p className="error" role="alert">{t("Choose another report that is not a duplicate.")}</p>
          : <>
            <div className="duplicate-pair">
              {[defect, original].map(item => <article key={item.id}>
                <div className="detail-meta">{t(item.id === defect.id ? "Current report" : "Original defect")}</div>
                <h4>#{item.id} {item.title}</h4>
                <div className="detail-status">
                  <DefectBadges item={item} />
                  <span>{projects.find(project => project.id === item.project_id)?.name ?? t("No project")}</span>
                  <span>{item.reporting_agent ?? t("Recorded by you")}</span>
                  <Time timestamp={item.created_at} />
                </div>
                <Evidence {...props} item={item} />
              </article>)}
            </div>
            <p className="muted">{t("The original keeps its status and task. This report and its files stay available under Merged reports. You can undo the merge.")}</p>
            <div className="actions">
              <button type="button" onClick={() => onOpen(original.id)}>{t("Open defect {defect}", { defect: "#" + original.id })}</button>
              <button type="button" className="primary" onClick={() => onMerge(original)}>
                {t("Merge #{source} into #{target}", { source: defect.id, target: original.id })}
              </button>
            </div>
          </>)}
      </section>}
    </fieldset>}
    {defect.duplicate_of !== null && <div>
      <button type="button" disabled={pending} onClick={() => { if (defect.duplicate_of !== null) onOpen(defect.duplicate_of); }}>
        {t("Original defect {defect}", { defect: "#" + defect.duplicate_of })}
      </button>
    </div>}
    {(!canMerge || !original || invalidOriginal) && <Evidence {...props} item={defect} />}
    {defect.merged_count > 0 && <MergedReports key={defect.merged_count} {...props} />}
  </>;
}
