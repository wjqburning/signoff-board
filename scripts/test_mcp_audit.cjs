const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  import { createRoot } from "react-dom/client";
  import { LocaleProvider } from "/src/i18n.tsx";
  import { McpAuditHistory } from "/src/edit-history.tsx";
  import "/src/styles.css";
  const root = createRoot(document.getElementById("root"));
  window.requests = [];
  const tool = async (name, args) => {
    if (name !== "list_mcp_audit") throw Error(name);
    window.requests.push(JSON.parse(JSON.stringify(args)));
    if (args.task_id === 2) return { items: [], next_before_id: null };
    if (window.fail) throw Error("Read failed");
    const older = args.before_id === 2;
    return { items: [{
      id: older ? 1 : 2, task_id: 1, client: "Codex", agent: "Tester",
      tool: older ? "claim_task" : "patch_delivery_environments",
      outcome: older ? "updated" : "failed", resource: "task", resource_id: 1,
      fields: older ? ["status"] : [], created_at: "2026-01-01T00:00:00Z",
    }], next_before_id: older ? null : 2 };
  };
  window.render = (id, locale) => root.render(<LocaleProvider key={locale} previous={locale}>
    <McpAuditHistory taskId={id} tool={tool} />
  </LocaleProvider>);
  window.render(1, "zh-CN");
`, async page => {
  await page.setViewportSize({ width: 360, height: 760 });
  const summary = page.locator("summary");
  await page.getByText("MCP 操作审计").waitFor();
  assert.deepEqual(await page.evaluate(() => window.requests), []);
  await summary.click();
  await page.getByText("写入失败").waitFor();
  await page.getByText("加载更早的操作").click();
  await page.getByText("claim_task").waitFor();
  assert.deepEqual(await page.evaluate(() => window.requests), [{task_id: 1}, {task_id: 1, before_id: 2}]);
  assert.ok(await page.locator("details").evaluate(el => el.scrollWidth <= el.clientWidth));
  await page.evaluate(() => { window.fail = true; });
  await page.getByText("刷新").click();
  await page.getByRole("alert").waitFor();
  await page.evaluate(() => { window.fail = false; });
  await page.getByText("刷新").click();
  await page.getByRole("alert").waitFor({state: "detached"});
  assert.equal(await page.locator("article").count(), 1);
  await page.evaluate(() => window.render(2, "zh-CN"));
  await page.locator("details:not([open])").waitFor();
  await summary.click();
  await page.getByText("暂无 MCP 写入记录。").waitFor();
  assert.equal(await page.locator("article").count(), 0);
  await page.evaluate(() => window.render(1, "en"));
  await page.getByText("MCP audit trail").click();
  await page.getByText("Write failed").waitFor();
  console.log("MCP audit history passed");
}).catch(error => { console.error(error); process.exitCode = 1; });
