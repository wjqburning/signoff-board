import { isLinkedCommit, type GitAction, type GitCommit, type GitLink } from "./contract";
import { useI18n, type Message } from "./i18n";

const states = {
  automatic: "Auto-linked", pending: "Needs confirmation", confirmed: "Manually linked", excluded: "Excluded",
} satisfies Record<GitCommit["state"], Message>;

const reasons = {
  target_branch: "Release or environment branch",
  branch_mismatch: "No exact task branch match",
  shared_branch: "Branch shared with another task",
  other_task: "Already linked to another task",
  unverified_base: "Branch creation point could not be verified",
  merge: "Merge commit",
  imported: "No direct commit recorded on this branch",
} satisfies Record<NonNullable<GitCommit["reason"]>, Message>;

export function TaskCommits({ link, pending, save }: {
  link: GitLink; pending: boolean; save?: (action: GitAction) => Promise<void>;
}) {
  const { t } = useI18n();
  const snapshot = link.commits;
  if (!snapshot && !save) return null;
  const action = { kind: "sync_git_commits", link_id: link.id } as const;
  const items = snapshot?.items ?? [];
  const review = items.filter(c => c.state === "pending");
  const linked = items.filter(isLinkedCommit);
  const excluded = items.filter(c => c.state === "excluded");

  function row(commit: GitCommit) {
    const { state, sha, subject, reason } = commit;
    const decide = (linked: boolean) => {
      if (snapshot && save) void save({ ...action, decision: { head: snapshot.head, sha, linked } });
    };
    return <li key={sha}>
      <div><code title={sha}>{sha.slice(0, 12)}</code> {subject}</div>
      <div className="actions">
        <span className="muted">{t(states[state])}{state === "pending" && reason && " · " + t(reasons[reason])}</span>
        {save && !isLinkedCommit(commit) && <button type="button" className="compact-button"
          disabled={pending} onClick={() => decide(true)}>{t("Confirm link")}</button>}
        {save && state !== "excluded" && <button type="button" className="compact-button"
          disabled={pending} onClick={() => decide(false)}>{t("Exclude")}</button>}
      </div>
    </li>;
  }

  return <section className="task-commits">
    <div className="section-heading">
      <strong>{t("Linked commits")}{snapshot && " · " + linked.length}</strong>
      {save && <button type="button" className="compact-button" disabled={pending}
        onClick={() => void save(action)}>{t("Sync commits")}</button>}
    </div>
    {snapshot ? <>
      <span className="muted">{t("Last synced HEAD")} <code>{snapshot.head}</code></span>
      {!items.length && <span className="muted">{t("No commits after the baseline.")}</span>}
      {review.length > 0 && <details open>
        <summary>{t("Needs confirmation")} · {review.length}</summary>
        <ul>{review.map(row)}</ul>
      </details>}
      {linked.length > 0 && <details>
        <summary>{t("Linked commits")} · {linked.length}</summary>
        <ul>{linked.map(row)}</ul>
      </details>}
      {excluded.length > 0 && <details>
        <summary>{t("Excluded")} · {excluded.length}</summary>
        <ul>{excluded.map(row)}</ul>
      </details>}
    </> : <span className="muted">{t("Save local commit IDs and titles. Uncertain matches need confirmation.")}</span>}
  </section>;
}
