// Source-only graph checks with the task relationship controls and an isolated tool.
const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  import { createRoot } from "react-dom/client";
  import { LocaleProvider } from "/src/i18n.tsx";
  import { TaskRelationships } from "/src/task-relationships.tsx";
  import "/src/styles.css";
  const root = createRoot(document.getElementById("root"));
  window.calls = [];
  const tool = async (name, args) => {
    window.calls.push([name, args]);
    if (window.calls.length === 1) throw Error("Offline");
    return window.graph;
  };
  window.renderTask = () => root.render(<LocaleProvider previous="zh-CN">
    <TaskRelationships task={{ ...window.graph.tasks[0] }} tool={tool}
      relations={{ parent: null, prerequisites: [], children: [] }}
      onOpenTask={id => window.opened = id} />
  </LocaleProvider>);
`, async page => {
  await page.evaluate(() => {
    const node = (id, title, parent_id, prerequisite_ids, status = "ready") =>
      ({ id, title, status, parent_id, prerequisite_ids, blocked: prerequisite_ids.length > 0 });
    window.graph = { tasks: [
      node(1, "发布新版", null, [3, 4]),
      node(2, "确认接口方案", 1, [], "in_review"),
      node(3, "实现接口", 1, [2]),
      node(4, "联调并验证客户端", 1, [2, 5]),
      node(5, "准备测试数据", null, [], "done"),
    ], critical: [{ task_id: 2, affected: 3 }], truncated: false };
    window.renderTask();
  });
  const summary = page.locator(".dependency-graph summary");
  await summary.waitFor();
  assert.deepEqual(await page.evaluate(() => window.calls), []);
  await summary.click();
  await page.getByText("重试", { exact: true }).click();
  const charts = page.locator(".graph-scroll");
  await charts.nth(1).waitFor();
  assert.equal(await charts.first().locator(".graph-node").count(), 5);
  assert.equal(await charts.first().locator('g[data-inactive="true"]').count(), 1);
  assert.equal(await charts.last().locator("g").count(), 3);
  assert.equal(await page.locator(".graph-roots strong").innerText(), "影响 3 项");
  await charts.first().getByRole("button", { name: /实现接口/ }).press("Enter");
  assert.equal(await page.evaluate(() => window.opened), 3);
  await page.locator(".graph-roots button").click();
  assert.equal(await page.evaluate(() => window.opened), 2);
  await page.setViewportSize({ width: 390, height: 720 });
  await page.evaluate(() => {
    window.graph.truncated = true;
    window.graph.tasks[1].status = "canceled";
    window.graph.tasks[1].title = "a".repeat(240);
    window.renderTask();
  });
  await page.getByText(/仅展示/).waitFor();
  await page.getByText(/已取消的前置/).waitFor();
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await page.evaluate(() => {
    window.graph = { ...window.graph, tasks: [window.graph.tasks[0]], critical: [], truncated: false };
    window.renderTask();
  });
  await page.getByText("还没有关联任务。").waitFor();
  assert.equal(await charts.count(), 0);
  assert.deepEqual(await page.evaluate(() => window.calls),
    Array(4).fill(["get_task_graph", { task_id: 1 }]));
  console.log("Graph loading, retry, both diagrams, navigation, refresh, narrow layout and empty state passed.");
}).catch(error => { console.error(error); process.exitCode = 1; });
