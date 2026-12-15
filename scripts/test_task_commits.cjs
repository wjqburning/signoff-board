// Exercise the task detail controls with an isolated board transport.
const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  import { createRoot } from "react-dom/client";
  import { LocaleProvider } from "/src/i18n.tsx";
  import { TaskGitLinks } from "/src/task-git-links.tsx";
  import { HandoffSummary } from "/src/handoff-summary.tsx";
  import "/src/styles.css";
  const root = createRoot(document.getElementById("root"));
  const repo = "/example/project";
  const link = { id: 12, repository: repo, worktree: repo, branch: "feature/topic", base_sha: "1".repeat(40) };
  const task = { id: 7, edit_revision: 2, context: {}, criteria: [], project: { id: 1, repository: repo,
    target_environments: [], environment_branches: {} } };
  const detail = { task, git_links: [link], events: {items:[]} };
  window.writes = [];
  async function tool(name, {action}) {
    if (name !== "ui_plan") throw Error(name);
    window.writes.push(action);
    if (window.stale) throw Error("HEAD changed. Sync commits again.");
    if (!action.decision) {
      link.commits = { head: "b".repeat(40), items: [
        {sha:"b".repeat(40), state:"pending", subject:"<em>Merge</em>", reason:"merge"},
        {sha:"a".repeat(40), state:"automatic", subject:"test".repeat(30)},
      ]};
    } else {
      const item = link.commits.items.find(c => c.sha === action.decision.sha);
      item.state = action.decision.linked ? "confirmed" : "excluded";
    }
    task.edit_revision++;
  }
  window.render = (archived = false) => {
    task.archived_at = archived ? "2026-12-16" : undefined;
    root.render(<LocaleProvider previous="zh-CN">
      <TaskGitLinks key={task.edit_revision} detail={detail} tool={tool} setPending={() => {}} after={async () => window.render()} />
      <HandoffSummary detail={detail} />
    </LocaleProvider>);
  };
  window.render();
`, async page => {
  const commits = page.locator(".task-commits");
  const handoff = page.locator(".handoff-summary");
  const click = text => commits.getByRole("button", {name:text, exact:true}).click();
  const writes = () => page.evaluate(() => window.writes);
  await page.setViewportSize({width: 360, height: 820});
  await commits.waitFor();
  assert.deepEqual(await writes(), []);
  await click("同步提交");
  assert.deepEqual((await writes())[0], {kind:"sync_git_commits", task_id:7, link_id:12, expected_revision:2});
  await commits.getByText(/合并提交/).waitFor();
  assert.equal(await commits.locator("em").count(), 0);
  assert(!(await handoff.textContent()).includes("b".repeat(40)));
  assert((await handoff.textContent()).includes("a".repeat(40)));
  await page.evaluate(() => window.stale = true);
  await click("确认关联");
  await page.getByRole("alert").filter({ hasText: "请重新同步提交" }).waitFor();
  assert(!(await handoff.textContent()).includes("b".repeat(40)));
  await page.evaluate(() => window.stale = false);
  await click("确认关联");
  await commits.getByText("已关联提交 · 2").first().waitFor();
  assert((await handoff.textContent()).includes("b".repeat(40)));
  assert.deepEqual((await writes()).at(-1).decision, {sha:"b".repeat(40), head:"b".repeat(40), linked:true});
  await commits.locator("summary").click();
  assert(await commits.evaluate(el => el.scrollWidth <= el.clientWidth));
  await commits.getByRole("button",{name:"排除"}).first().click();
  await commits.getByText("已排除 · 1").waitFor();
  assert.equal((await writes()).at(-1).decision.linked, false);
  await page.evaluate(() => window.render(true));
  await commits.getByText("同步提交").waitFor({state:"detached"});
  assert.equal(await commits.locator("button").count(),0);
  console.log("Commit sync, manual decisions, stale state, handoff, narrow layout and archive passed.");
}).catch(error => { console.error(error); process.exitCode = 1; });
