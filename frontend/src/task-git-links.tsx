import { WorktreePanel } from "./worktree-status";
import { GitDeliveryPanel } from "./git-delivery-check";
import { TaskCommits } from "./task-commits";
import { useState } from "react";
import { EnvironmentChips } from "./controls";
import { errorMessage, isLocalRepository, worktreeApps, type GitAction, type GitSummary, type GitWorktree, type TaskDetail, type Tool, type WorktreeApp } from "./contract";
import { useI18n } from "./i18n";

function GitChangeSummary({ taskId, linkId, tool, pending, shortcuts }: {
  taskId: number; linkId: number; tool: Tool; pending: boolean; shortcuts: boolean;
}) {
  const { t, diagnostic } = useI18n();
  const [summary, setSummary] = useState<GitSummary>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [copy, setCopy] = useState<"done" | "manual">();
  const ids = { task_id: taskId, link_id: linkId };

  async function refresh() {
    setBusy(true);
    setError("");
    setCopy(undefined);
    try {
      setSummary(await tool("ui_git_summary", ids));
    } catch (cause) {
      setSummary(undefined);
      setError(errorMessage(cause));
    } finally {
      setBusy(false);
    }
  }

  async function open(app: WorktreeApp) {
    setBusy(true);
    setError("");
    try {
      await tool("ui_plan", { action: { kind: "open_worktree", ...ids, expected_head: summary?.head ?? null, app } });
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setBusy(false);
    }
  }

  async function copyCommand() {
    if (!summary) return;
    try {
      await navigator.clipboard.writeText(summary.diff_command);
      setCopy("done");
    } catch {
      setCopy("manual");
    }
  }

  return <div className="git-summary" aria-busy={busy}>
    <div className="actions">
      <button type="button" className="compact-button" disabled={pending || busy} onClick={() => void refresh()}>
        {t(summary ? "Refresh summary" : "View changes")}
      </button>
      {shortcuts && <div className="actions" role="group" aria-label={t("Open worktree")}>
        <span className="muted">{t("Open worktree")}</span>
        {worktreeApps.map(([app, label]) => <button className="compact-button" key={app} type="button"
          disabled={pending || busy} onClick={() => void open(app)}>{label}</button>)}
      </div>}
      {busy && <span className="muted" role="status">{t("Loading…")}</span>}
    </div>
    {summary && <>
      <span>{t("HEAD at last check")} <code>{summary.head}</code></span>
      <dl className="git-counts">
        <div><dt>{t("Commits")}</dt><dd>{summary.commits}</dd></div>
        <div><dt>{t("Files changed")}</dt><dd>{summary.files}</dd></div>
        <div><dt>{t("Lines added")}</dt><dd className="git-added">+{summary.insertions}</dd></div>
        <div><dt>{t("Lines deleted")}</dt><dd className="git-deleted">−{summary.deletions}</dd></div>
      </dl>
      {summary.binary_files > 0 && <span className="muted">{t("Binary files excluded from line counts · {count}", { count: summary.binary_files })}</span>}
      <span className={summary.dirty ? "git-dirty" : "muted"}>
        {t(summary.dirty ? "Uncommitted changes are excluded from these counts." : "Worktree clean")}
      </span>
      <div className="actions">
        <button type="button" className="compact-button" disabled={busy} onClick={() => void copyCommand()}>{t("Copy git diff")}</button>
        <span className="muted" role="status">{t(copy === "manual" ? "Clipboard unavailable. Copy the command below." :
          copy === "done" ? "Command copied" : "Run in this repository")}</span>
      </div>
      {copy === "manual" && <code className="git-command">{summary.diff_command}</code>}
    </>}
    {error && <span className="error" role="alert">{diagnostic(error)}</span>}
  </div>;
}

export function TaskGitLinks({ detail, tool, pending, setPending, after, onOpenTask }: {
  detail: TaskDetail; tool: Tool; pending: boolean; onOpenTask: (id: number) => void;
  setPending: (pending: boolean) => void; after: () => Promise<void>;
}) {
  const { t, diagnostic } = useI18n();
  const { task, git_links: links } = detail;
  const project = task.project;
  const repo = project?.repository;
  const local = isLocalRepository(repo);
  const [trees, setTrees] = useState<GitWorktree[]>();
  const [selected, setSelected] = useState<GitWorktree>();
  const [base, setBase] = useState("");
  const [error, setError] = useState("");
  const [removing, setRemoving] = useState<number>();
  const [loading, setLoading] = useState(false);
  const sourcePR = task.source?.kind === "github_pull_request" || task.source?.kind === "codeup_merge_request" ? task.source.url : null;
  const review = task.context.pr_url;
  if (!links.length && !sourcePR && !review && (!project || task.archived_at)) return null;

  function reset() {
    setTrees(undefined);
    setSelected(undefined);
    setBase("");
    setRemoving(undefined);
    setError("");
  }

  async function discover() {
    reset();
    setLoading(true);
    try {
      const { items } = await tool("ui_git_worktrees", { task_id: task.id });
      setTrees(items);
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setLoading(false);
    }
  }

  async function save(change: GitAction) {
    setPending(true);
    setError("");
    try {
      await tool("ui_plan", { action: { ...change, task_id: task.id, expected_revision: task.edit_revision } });
      reset();
      await after();
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setPending(false);
    }
  }

  return <section className="detail-section git-links">
    <div className="section-heading">
      <h3>{t("Git branches")}</h3>
      {!task.archived_at && local && <button type="button" disabled={pending || loading} onClick={() => void discover()}>
        {t(loading ? "Loading…" : trees ? "Refresh worktrees" : "Link branch")}
      </button>}
    </div>
    {project && <div className="git-environments">
      {project.default_branch && <span>{t("Release branch")} <code>{project.default_branch}</code></span>}
      <EnvironmentChips project={project} />
    </div>}
    {(sourcePR || review) && <div className="actions">
      {sourcePR && <a href={sourcePR} title={sourcePR}>{t(task.source?.kind === "codeup_merge_request" ? "Open Codeup MR" : "Open GitHub PR")}</a>}
      {review && review !== sourcePR && <a href={review} title={review}>{t("Open MR / PR")}</a>}
    </div>}
    {project && local && links.some(link => link.repository === repo) &&
      <WorktreePanel projectId={project.id} taskId={task.id} tool={tool} onOpenTask={onOpenTask} />}
    {links.map(link => <article className="git-link" key={link.id}>
      <div className="section-heading">
        <strong>{link.branch}</strong>
        {!task.archived_at && removing !== link.id && <button type="button" className="compact-button" disabled={pending || loading}
          onClick={() => { reset(); setRemoving(link.id); }}>{t("Unlink")}</button>}
      </div>
      {link.repository !== repo && <span className="muted">{t("The repository, worktree or branch changed. Check the task link.")} {t("Linked repository")} <code>{link.repository}</code></span>}
      <code>{link.worktree}</code>
      <span>{t("Base SHA")} <code>{link.base_sha}</code></span>
      <TaskCommits link={link} pending={pending || loading} save={local && link.repository === repo && !task.archived_at ? save : undefined} />
      <GitChangeSummary taskId={task.id} linkId={link.id} tool={tool} pending={pending} shortcuts={detail.worktree_shortcuts} />
      {project && link.repository === repo && project.target_environments.length > 0 &&
        <GitDeliveryPanel key={project.updated_at} taskId={task.id} linkId={link.id} tool={tool} pending={pending} />}
      {!task.archived_at && removing === link.id && <div className="actions">
        <span className="muted">{t("Removing the branch link also removes its commit links. Git files, branches and verification evidence stay intact.")}</span>
        <button type="button" disabled={pending} onClick={reset}>{t("Cancel")}</button>
        <button type="button" className="danger" disabled={pending}
          onClick={() => void save({ kind: "unlink_git", link_id: link.id })}>{t("Confirm unlink")}</button>
      </div>}
    </article>)}
    {project && !task.archived_at && !local && <p className="muted">{t("Set a local repository first.")}</p>}
    {trees && repo && <fieldset disabled={pending} className="git-selector">
      <legend>{t("Choose an existing worktree")}</legend>
      <code>{repo}</code>
      {!trees.length && <p className="muted">{t("No worktrees with a checked-out branch found.")}</p>}
      {trees.map(tree => {
        const linked = links.some(link => link.repository === repo && link.branch === tree.branch);
        return <label key={tree.path} className="git-choice">
          <input type="radio" name="git-worktree" checked={selected === tree} disabled={linked}
            onChange={() => { setSelected(tree); setBase(""); setError(""); }} />
          <span><strong>{tree.branch}</strong> · {tree.head.slice(0, 10)} {linked && t("Already linked")}
            <code>{tree.path}</code></span>
        </label>;
      })}
      {selected && <label className="field">
        <span>{t("Base SHA at branch creation")}</span>
        <input value={base} onChange={event => setBase(event.target.value)} spellCheck={false}
          placeholder={t("Leave blank to read Git’s branch creation record")} />
        <small>{t("If the record is missing, enter the full original commit SHA. The current HEAD is not used as a fallback.")}</small>
      </label>}
      <div className="actions">
        <button type="button" onClick={reset}>{t("Cancel")}</button>
        <button type="button" className="primary" disabled={!selected}
          onClick={() => selected && void save({ kind: "link_git", repository: repo, worktree: selected, base_sha: base.trim() || null })}>
          {t("Confirm link")}
        </button>
      </div>
    </fieldset>}
    {error && <p className="error" role="alert">{diagnostic(error)}</p>}
  </section>;
}
