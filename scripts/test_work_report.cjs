const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  import { createRoot } from "react-dom/client";
  import { LocaleProvider } from "/src/i18n.tsx";
  import { ReportPanel } from "/src/work-report.tsx";
  import "/src/styles.css";
  const root = createRoot(document.getElementById("root"));
  const row = { agent: "Codex", completed: 1, approved_rounds: 1, reviewed_rounds: 3,
    pass_rate_pct: 33.3, returns: 2, rework_tasks: 1, retest_returns: 0, timed_rounds: 1, average_delivery_seconds: 0 };
  const retest = { agent: "LongAgent".repeat(12), completed: 0, approved_rounds: 0, reviewed_rounds: 0,
    pass_rate_pct: null, returns: 1, rework_tasks: 1, retest_returns: 1, timed_rounds: 0, average_delivery_seconds: null };
  window.render = (locale, empty) => {
    const data = { start_date: "2026-12-14", end_date: "2026-12-14", totals: { completed: 1, late: 0, fixed: 0, returns: 3,
      execution_seconds: 0, review_seconds: 0, input_seconds: 0 }, page: 1, pages: 1, items: [], markdown: "",
      agent_performance: empty ? [] : [row, retest] };
    root.render(<LocaleProvider key={locale} previous={locale}>
      <ReportPanel report={{ data }} reportView={{ period: "day", page: 1, project_id: null }}
        projects={[]} today={data.start_date} />
    </LocaleProvider>);
  };
  window.render("zh-CN", false);
`, async page => {
  const panel = page.locator(".agent-performance");
  await panel.getByText("Agent 效能统计").waitFor();
  const results = panel.locator(".agent-result");
  assert.equal(await results.count(), 2);
  assert.match(await results.first().innerText(), /33.3%\s*\(1\/3\)/);
  assert.match(await results.first().innerText(), /0:00:00/);
  assert.match(await results.last().innerText(), /其中复验退回 1 次/);
  assert.deepEqual(await results.last().locator("dd").allTextContents(), ["0", "—", "—", "1", "1 其中复验退回 1 次"]);
  for (const width of [1440, 880, 390]) {
    await page.setViewportSize({ width, height: 860 });
    assert(await panel.evaluate(el => el.scrollWidth <= el.clientWidth && el.getBoundingClientRect().right <= innerWidth));
  }
  await page.evaluate(() => window.render("en", false));
  await panel.getByText("Agent performance").waitFor();
  assert.match(await results.first().innerText(), /1 round\b/);
  await page.evaluate(() => window.render("zh-CN", true));
  await panel.getByText(/没有 Agent 验收/).waitFor();
  assert.equal(await results.count(), 0);
  console.log("Agent report metrics, missing samples, languages, empty state and responsive layout passed.");
}).catch(error => { console.error(error); process.exitCode = 1; });
