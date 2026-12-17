const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  import { createRoot } from "react-dom/client";
  import { LocaleProvider } from "/src/i18n.tsx";
  import { DeliveryRecords } from "/src/delivery-records.tsx";
  import "/src/styles.css";
  const root = createRoot(document.getElementById("root"));
  const url = "https://github.com/team/repo/pull/7";
  const detail = {
    task: {id: 11, context: {pr_url: url}, source: {kind: "github_pull_request", url},
      project: {repository: "/repo", target_environments: ["beta"], environment_branches: {beta: "release"}}},
    git_links: [{id: 2, repository: "/repo"}],
  };
  window.calls = [];
  const tool = async (name, args) => { window.calls.push({name,args}); };
  const editor = {detail, tool, pending:false, setPending() {}, async refresh() {}};
  const item = {link_id:2, source_branch:"topic", push_status:"pushed", base_sha:"a".repeat(40),
    result_sha:"b".repeat(40), feature_commits:["b".repeat(40)]};
  const event = {id: 5, delivery_notes_html:{2:{outstanding_issues:["<p>Check staging</p>"],dependencies:[]}},
    delivery_reminders:[{link_id:2, kind:"rollback", verification_id:4}],
    delivery_reports:[{actor:"Agent", created_at:"2026-12-12T12:00:00Z",
      report:{kind:"rollback", link_id:2, request_id:"id", markdown:"<p>Rollback instructions</p>"}}]};
  window.render = (review_url, revision) => {
    const records = revision ? [{link_id:2, environment:"beta", revision, actor:"Human", updated_at:"2026-12-12T12:00:00Z",
      state:{source_branch:"topic",target_branch:"release",push_status:"pushed",merge_status:"unknown",deployment_status:"unknown"}}] : [];
    root.render(<LocaleProvider previous="en"><DeliveryRecords taskId={11} tool={tool} editor={editor}
      event={{...event,delivery_environments:records}} deliveries={[{...item,review_url}]} /></LocaleProvider>);
  };
  window.render("https://github.com/team/repo/pull/8");
`, async page => {
  await page.setViewportSize({width:360,height:820});
  await page.getByText("Check staging").waitFor();
  await page.getByText(/Recheck commits, dependencies and target/).waitFor();
  const commits = page.locator(".delivery-record > details").filter({hasText:"Result SHA"});
  await commits.getByText("bbbbbbbbbb", {exact:true}).waitFor();
  assert.equal(await commits.getByText("a".repeat(40), {exact:true}).isVisible(), false);
  await commits.locator("summary").click();
  await commits.getByText("a".repeat(40), {exact:true}).waitFor();
  const env = page.locator(".environment-list > summary");
  const report = page.locator(".delivery-report");
  assert.equal(await page.locator(".environment-row, .delivery-report .markdown").count(), 0);
  await report.locator("summary").click();
  await report.getByText("Rollback instructions").waitFor();
  await env.click();
  const button = name => page.getByRole("button",{name,exact:true});
  await button("Record delivery").click();
  const url = page.getByLabel("MR / PR URL (optional)");
  assert.equal(await url.inputValue(), "");
  await button("Use this round’s MR / PR").click();
  assert.equal(await url.inputValue(), "https://github.com/team/repo/pull/8");
  await env.click();
  await env.click();
  assert.equal(await url.inputValue(), "https://github.com/team/repo/pull/8");
  await url.fill("");
  await page.getByLabel("Feature or adaptation branch").fill("other");
  assert.equal(await button("Use this round’s MR / PR").count(), 0);
  await page.evaluate(() => window.render(null, 1));
  await button("Reload record").waitFor();
  assert.equal(await button("Save delivery").count(), 0);
  await button("Reload record").click();
  await button("Use task MR / PR").waitFor();
  assert.equal(await button("Use task MR / PR").count(), 1);
  await button("Use task MR / PR").click();
  assert.equal(await url.inputValue(), "https://github.com/team/repo/pull/7");
  assert.deepEqual(await page.evaluate(() => window.calls), []);
  await button("Save delivery").click();
  const calls = await page.evaluate(() => window.calls);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].name, "ui_plan");
  const {kind, update} = calls[0].args.action;
  assert.equal(kind, "set_delivery_environment");
  assert.deepEqual([update.task_id, update.verification_id, update.link_id, update.expected_revision], [11,5,2,1]);
  assert.equal(update.state.review_url, "https://github.com/team/repo/pull/7");
  assert.equal(update.state.deployment_status, "unknown");
  console.log("Delivery summary, reminders, lazy evidence, link reuse, draft and revision guard passed.");
});
