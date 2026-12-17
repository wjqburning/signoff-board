const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  import { createRoot } from "react-dom/client";
  import { LocaleProvider } from "/src/i18n.tsx";
  import { useState } from "react";
  import { ReportPanel, useWorkReport } from "/src/work-report.tsx";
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

  window.requests = [];
  async function tool(name, args) {
    window.requests.push({name, args});
    if (name === "list_prompts") return { items: [
      { id: 1, name: "周报", project_id: null, revision: "global" },
      { id: 2, name: "周报", project_id: 7, revision: "local" },
    ], has_more: false };
    if (name === "get_prompt") return {id: args.prompt_id, variables: ["date"]};
    if (name === "render_prompt") return {text: window.missing ? null : "Custom week " + args.values.date};
    if (name !== "get_work_report") throw Error(name);
    if (window.hold) await new Promise(resolve => { window.resume = resolve; });
    if (args.after) return {items:[{kind:"defect",id:5,title:"Repair",resource_uri:"signoff://defect/5"}]};
    return {start_date:args.date,end_date:args.date,totals:{completed:1,late:0,returns:0,fixed:1,
      execution_seconds:0,review_seconds:0,input_seconds:0},page:args.page,pages:2,agent_performance:[row],
      items:[{kind:"task",id:9,title:"Deploy",resource_uri:"signoff://task/9"}],
      markdown:args.include_markdown ? "# Export" : undefined};
  }
  function Reports() {
    const [view, setView] = useState({period:"week", project_id:7, page:1});
    const [dashboard, refresh] = useState({});
    window.refresh = () => { window.hold = true; refresh({}); };
    const today = "2026-12-14";
    const report = useWorkReport(tool, dashboard, today, view);
    window.go = page => setView(v => ({...v,page}));
    return <ReportPanel report={report} reportView={view} today={today} projects={[{id:7,name:"Orchid"}]} onReportView={setView} />;
  }
  window.testReports = () => root.render(<LocaleProvider previous="en"><Reports /></LocaleProvider>);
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
  await page.evaluate(() => window.testReports());
  await page.locator("#report-task-9").waitFor();
  assert.deepEqual(await page.evaluate(() => window.requests.map(r => r.args.include_markdown)), [undefined]);
  await page.evaluate(() => window.go(2));
  await page.locator("#report-defect-5").waitFor();
  assert.equal(await page.evaluate(() => window.requests.at(-1).args.after), "signoff://task/9");
  await page.evaluate(() => window.go(1));
  await page.locator("#report-task-9").waitFor();
  assert.equal(await page.evaluate(() => window.requests.length), 2);
  const copy = page.getByRole("button", {name:"Copy report request"});
  await copy.click();
  const text = await page.locator(".report-copy textarea").first().inputValue();
  assert.match(text, /Custom week 2026-12-14/);
  assert.doesNotMatch(text, /include_markdown/);
  assert.equal(await page.evaluate(() => window.requests.at(-1).args.revision), "local");
  await page.evaluate(() => window.missing = true);
  await copy.click();
  await page.getByText(/Check the daily or weekly template/).waitFor();
  await page.getByText("Markdown draft", {exact:true}).click();
  assert.equal(await page.getByLabel("Markdown draft").inputValue(), "# Export");
  assert.equal(await page.evaluate(() => window.requests.filter(r => r.name === "get_work_report" && r.args.include_markdown).length), 1);
  await page.evaluate(() => window.refresh());
  await page.waitForFunction(() => !!window.resume);
  assert.equal(await page.locator(".report-copy").count(), 0);
  await page.evaluate(() => { window.hold = false; window.resume(); });
  await page.locator("#report-task-9").waitFor();
  assert.equal(await page.locator(".report-copy textarea").count(), 0);
  assert.deepEqual(await page.evaluate(() => window.requests.at(-1).args),
    {period:"week", project_id:7, date:"2026-12-14", locale:"en", page:1});
  console.log("Report metrics, on-demand export, template selection, pagination and responsive layout passed.");
}).catch(error => { console.error(error); process.exitCode = 1; });
