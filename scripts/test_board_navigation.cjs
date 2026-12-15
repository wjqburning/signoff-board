const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

// Resolve the real detail hooks' reads out of order without relying on a network delay.
testBoard(`
  import { createRoot } from "react-dom/client";
  import { useTaskDetail } from "/src/use-task-detail.ts";
  import { usePageNavigation, useRestorePosition } from "/src/page-navigation.ts";
  const root = document.getElementById("root");
  const pending = new Map();
  const empty = { items: [], next_before_id: null };
  const host = { root, tool(name, { task_id }) {
    if (name === "ui_edit_history") return Promise.resolve(empty);
    if (name !== "ui_get_task" && name !== "ui_list_task_comments") throw Error(name);
    return new Promise((resolve, reject) => pending.set(task_id, { resolve, reject }));
  }};
  window.finish = id => pending.get(id).resolve({ task: { id }, comments: { items: [{ id }], next_before_id: id } });
  window.fail = id => pending.get(id).reject(Error("obsolete request"));
  window.failures = [];
  const report = message => { if (message) window.failures.push(message); };
  function Board() {
    const task = useTaskDetail(host, report);
    const nav = usePageNavigation(host, () => {}, () => {}, report);
    useRestorePosition(nav.pendingRestore, nav.activePage, !!task.detail);
    window.openTask = id => {
      nav.showPage("task-detail", { top: 350, left: 0 }, "target");
      return task.loadTask(id);
    };
    window.closeTask = () => { task.closeTask(); nav.showPage(null); };
    window.loadOlder = () => task.loadDetailPage("comments");
    window.busy = () => task.detailBusy();
    return task.detail ? <div style={{ height: 2000 }}><button id="target">{task.detail.task.id}</button></div> : null;
  }
  createRoot(root).render(<Board />);
`, async page => {
  await page.waitForFunction(() => window.openTask);
  await page.evaluate(async () => {
    window.first = window.openTask(1);
    const second = window.openTask(2);
    window.finish(2);
    await second;
  });
  await page.waitForFunction(() => document.activeElement?.id === "target" && scrollY === 350);
  assert.equal(await page.locator("#target").textContent(), "2");
  await page.evaluate(async () => {
    window.finish(1);
    await window.first;
    const older = window.loadOlder();
    window.third = window.openTask(3);
    window.fail(2);
    await older;
  });
  assert.equal(await page.evaluate(() => window.busy()), true);
  await page.evaluate(async () => {
    window.closeTask();
    window.finish(3);
    await window.third;
  });
  await page.waitForFunction(() => !document.getElementById("target") && scrollY === 0);
  assert.deepEqual(await page.evaluate(() => [window.busy(), window.failures]), [false, []]);
  console.log("Detail navigation, stale responses, paging, focus and scroll restoration passed.");
});
