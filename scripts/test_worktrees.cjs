// Use the actual project page and Git section without touching a user's repository.
const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  import { createRoot } from "react-dom/client";
  import { LocaleProvider } from "/src/i18n.tsx";
  import { ProjectDetailsPage } from "/src/project-detail.tsx";
  import { TaskGitLinks } from "/src/task-git-links.tsx";
  import "/src/styles.css";
  const root = createRoot(document.getElementById("root"));
  const project = { id: 4, name: "Signoff Board", repository: "/workspace/signoff", target_environments: [] };
  const view = { id: 4, filters: {}, tasks: [], defects: [] };
  const data = { project, tags: [], tasks: { items: [] }, defects: { items: [] }, task_count: 0, defect_count: 0 };
  const detail = { task: { id: 12, context: {}, project }, git_links: [
    { id: 2, repository: project.repository, worktree: "/workspace/search", branch: "feature/search", base_sha: "a".repeat(40) }
  ] };
  const checkout = { kind: "present", branch: "feature/search", head: "fa5ebc12", dirty: true, main: false, configured: false, locked: false };
  const tasks = [
    { id: 12, title: "增加搜索接口", status: "in_progress", agent: "Codex", branches: ["feature/search"] },
    { id: 15, title: "搜索联调", status: "in_review", agent: "Antigravity", branches: ["feature/ui"] }
  ];
  window.calls = [];
  const tool = async (name, args) => {
    if (name !== "ui_worktree_status") throw Error(name);
    window.calls.push(args);
    if (window.fail) throw Error("Offline");
    if (args.page) return { items: [{ path: "/workspace/gone", checkout: { kind: "missing" },
      tasks: [tasks[1]], active_count: 1, task_count: 1 }], has_more: false };
    const row = { checkout, path: "/workspace/search", tasks, active_count: 2, task_count: 2 };
    return { items: args.task_id ? [row] : [row, {
      checkout: { ...checkout, branch: "feature/reports", dirty: false }, path: "/workspace/reports",
      tasks: [{ id: 8, title: "生成周报", status: "done", branches: ["feature/reports"] }],
      active_count: 0, task_count: 1, retained: true
    }], has_more: !args.task_id };
  };
  const open = id => window.opened = id;
  window.render = task => root.render(<LocaleProvider previous="zh-CN">
    {task ? <TaskGitLinks detail={detail} tool={tool} onOpenTask={open} />
      : <ProjectDetailsPage data={data} controls={{}} view={view} loaded={view} tool={tool} onTask={open} />}
  </LocaleProvider>);
  window.render(false);
`, async page => {
  const panel = page.locator(".worktree-panel");
  const summary = panel.locator("summary");
  await summary.waitFor();
  assert.deepEqual(await page.evaluate(() => window.calls), []);
  await summary.click();
  await panel.getByText(/工作树仍保留/).waitFor();
  for (const label of ["分支已切换", "有未提交改动", "Antigravity", "Codex", "共用此目录"]) {
    assert((await panel.innerText()).includes(label));
  }
  await panel.getByRole("button", { name: /搜索联调/ }).press("Enter");
  assert.equal(await page.evaluate(() => window.opened), 15);
  await panel.getByText("下一页").click();
  await panel.getByText(/目录失效/).waitFor();
  await page.evaluate(() => { window.fail = true; });
  await panel.getByText("刷新").click();
  await panel.getByText("Offline").waitFor();
  assert.equal(await panel.locator(".worktree-row").count(), 0);
  await page.evaluate(() => { window.fail = false; });
  await panel.getByText("刷新").click();
  await panel.getByText("上一页").click();
  await panel.getByText(/工作树仍保留/).waitFor();
  await page.evaluate(() => window.render(true));
  await panel.getByText("工作树状态").click();
  await panel.getByText(/共用此目录/).waitFor();
  assert(await panel.getByRole("button", { name: /增加搜索接口/ }).isDisabled());
  assert.deepEqual(await page.evaluate(() => window.calls.at(-1)), { project_id: 4, task_id: 12, page: 0 });
  await page.setViewportSize({ width: 390, height: 840 });
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  console.log("Project and task worktree status, alerts, navigation, paging, refresh and narrow layout passed.");
}).catch(error => { console.error(error); process.exitCode = 1; });
