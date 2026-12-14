import { useState } from "react";
import { errorMessage, gitEvidenceLabel, type GitDeliveryCheck, type Tool } from "./contract";
import { useI18n } from "./i18n";

export function GitDeliveryPanel({ taskId, linkId, verificationId, tool, pending }: {
  taskId: number; linkId: number; verificationId?: number; tool: Tool; pending: boolean;
}) {
  const { t, diagnostic } = useI18n();
  const [check, setCheck] = useState<GitDeliveryCheck>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  async function compare() {
    setBusy(true);
    setError("");
    setCheck(undefined);
    try {
      setCheck(await tool("ui_check_git_delivery", {
        task_id: taskId, link_id: linkId, verification_id: verificationId ?? null,
      }));
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setBusy(false);
    }
  }

  return <div className="git-check" aria-busy={busy}>
    <div className="actions">
      <button type="button" className="compact-button" disabled={busy || pending} onClick={() => void compare()}>
        {t(verificationId === undefined ? "Check environment branches" : "Check this delivery")}
      </button>
      {busy && <span role="status" className="muted">{t("Checking local branches…")}</span>}
      {check && <span className="muted">{check.source_branch} · <code title={check.base_sha}>{check.base_sha.slice(0, 8)}</code>
        {" → "}<code title={check.head}>{check.head.slice(0, 8)}</code></span>}
    </div>
    {error && <span className="error" role="alert">{diagnostic(error)}</span>}
    {check && <div className="git-check-results" aria-live="polite">
      {check.targets.map(target => <div key={target.environment} className="git-check-row">
        <div><strong>{target.environment}</strong> {target.branch && <code>{target.branch}</code>}
          {target.kind === "compared" && <span className="muted" title={target.target_sha}> · {target.target_sha.slice(0, 8)}</span>}
        </div>
        {target.kind === "unavailable" ? <span className="muted">{diagnostic(target.reason)}</span> : <>
          <div>
            <strong>{t(gitEvidenceLabel(check, target))}</strong>
            <div className="muted">{t("{included} original + {equivalent} equivalent / {total} commits", {
              included: target.included, equivalent: target.equivalent, total: check.commits,
            })}</div>
          </div>
          <span className={target.differing_files ? "git-dirty" : "muted"}>
            {check.files ? t("{different} of {total} paths differ", { different: target.differing_files, total: check.files })
              : t("No net path changes")}
          </span>
        </>}
      </div>)}
      <div className="muted">{t("Local refs only. Fetch in your Git client before checking. This does not change merge or deployment records.")}</div>
      {check.targets.some(target => target.kind === "compared" && target.differing_files > 0) &&
        <div className="git-dirty">{t("Review differing paths for adaptations, rollbacks or later edits.")}</div>}
    </div>}
  </div>;
}
