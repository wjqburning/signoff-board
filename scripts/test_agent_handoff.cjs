// The real dashboard and embedded status card share the same transfer confirmation.
const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  document.getElementById("root").className = "";
  const empty = { items: [], next_before_id: null };
  const group = { items: [], total: 0, page: 1, pages: 1 };
  const task = { id: 7, title: "Handoff demo", status: "in_progress", priority: "normal",
    agent: "Codex", tags: [], edit_revision: 3, description: "", criteria: ["Read", "Write"],
    context: { branch: "feature/" + "a".repeat(80) } };
  const meta = { actor: "Codex", created_at: "2026-12-10T12:00:00Z" };
  const latest = { ...meta, id: 10, kind: "agent_verification", note: "<p>Round two</p>",
    verification_outcome: "blocked", verification_criteria: task.criteria,
    verification_brief: { title: task.title, description: "" },
    verification: { references: [], commits: ["deadbeef"], checks: [
      { criterion: 1, passed: true, evidence: "Read succeeded" },
      { criteria: [2], outcome: "blocked", evidence: "<p>Write permission needed</p>" },
    ] } };
  const progress = { ...meta, id: 8, kind: "progress", note: "<p>Checked <strong>data</strong></p>" };
  const activity = { ...meta, event_id: 10, agent: task.agent, kind: latest.kind, quiet_at: null,
    state: "blocked", note: "Write permission needed", verification_outcome: "blocked" };
  const detail = { task, raw_description: "", earlier_progress: progress, active_claim_event_id: 6,
    agent_activity: activity, latest_verification: latest, events: { items: [latest], next_before_id: 10 },
    attachments: [], comments: empty, recurrence: null, proposal: null, git_links: [], return_items: [],
    comparison: null, relations: { parent: null, children: [], prerequisites: [] } };
  window.writes = [];
  window.detail = detail;
  window.registerSignoffBoard = mount => {
    window.start = async card => {
      window.board?.dispose();
      window.board = mount({
        root: document.querySelector("#root"), draftScope: "test-handoff",
        previousView: { scope: "dashboard", dashboardTab: "agent", language: "zh-CN" },
        card: card ? { kind: "agent_status" } : undefined,
        async tool(name, args) {
          if (name === "ui_dashboard_snapshot") {
            const section = activity.state === "interrupted" ? "interrupted" : "agent";
            return structuredClone({ inbox_count: 0, tags: [], projects: [], planned: group, overdue: group,
              review: group, defects: group, interrupted: group, agent: group, activity: { 7: activity },
              [section]: { ...group, items: [task], total: 1 } });
          }
          if (name === "ui_get_task") return structuredClone(detail);
          if (name === "ui_edit_history") return empty;
          window.writes.push({ name, args });
          if (name !== "ui_transfer_agent_task") throw Error(name);
          return { revision: 4, handoff: { kind: "opened" }, open_error: null };
        },
      });
      await window.board.refresh();
    };
  };
  await import("/src/main.tsx");
  await window.start(false);
`, async page => {
  const shortcut = page.getByRole("button", {name:"查看交接"});
  const panel = page.locator("#transfer-agent-panel");
  const summary = panel.locator(".handoff-summary");
  const confirm = panel.getByRole("button", {name:"确认转交"});
  const cancel = panel.getByRole("button", {name:"取消",exact:true});
  const writes = () => page.evaluate(() => window.writes);
  await shortcut.click();
  await summary.getByText("最后进度").waitFor();
  assert.equal(await summary.locator(".markdown strong").innerText(), "data");
  await summary.getByText("Write permission needed").waitFor();
  await summary.getByText(/该轮已通过的条件/).click();
  await summary.getByText("1. Read").waitFor();
  await summary.getByText(/Git/).click();
  await summary.getByText("deadbeef").waitFor();
  await page.setViewportSize({width: 390, height: 820});
  assert(await summary.evaluate(el => el.scrollWidth <= el.clientWidth));
  await cancel.click();
  await panel.waitFor({state:"detached"});
  assert.deepEqual(await writes(), []);
  await page.evaluate(async () => {
    Object.assign(window.detail.agent_activity, {state:"running", quiet_at:Date.now()+900});
    await window.start(true);
  });
  await page.locator('[data-agent-state=running]').waitFor();
  assert.equal(await shortcut.count(), 0);
  await shortcut.click();
  await summary.locator('[data-agent-state=unknown]').waitFor();
  await page.evaluate(async () => {
    window.detail.task.edit_revision++;
    await window.board.refresh();
  });
  await panel.getByRole("alert").waitFor();
  assert(await confirm.isDisabled());
  await cancel.click();
  await page.evaluate(async () => {
    const d = window.detail;
    Object.assign(d.agent_activity, {kind:"progress", state:"failed", event_id:11, quiet_at:null});
    d.events.items.unshift({ ...d.earlier_progress, id:11, progress_state:"failed", note:"New failure" });
    delete d.earlier_progress;
    d.task.criteria = ["Check the new requirement"];
    await window.start(false);
  });
  await shortcut.waitFor();
  // A report arriving between the dashboard snapshot and opening the task invalidates the shortcut.
  await page.evaluate(() => {
    const d = window.detail;
    d.agent_activity.event_id = d.events.items[0].id = 12;
  });
  await shortcut.click();
  await page.getByText("任务有更新，请核对最新进展后重新发起转交。").waitFor();
  assert.equal(await panel.count(), 0);
  await page.locator("#transfer-agent").click();
  await summary.getByText("New failure").waitFor();
  await summary.getByText("Check the new requirement").waitFor();
  assert.deepEqual(await writes(), []);
  await confirm.click();
  await panel.waitFor({state:"detached"});
  assert.equal((await writes()).length, 1);
  assert.equal((await writes())[0].args.transfer.claim_event_id, 6);
  assert.equal((await writes())[0].args.transfer.expected_event_id, 12);
  await page.evaluate(async () => {
    const d = window.detail;
    Object.assign(d.agent_activity, {kind:"released", state:"interrupted", event_id:13, quiet_at:null});
    Object.assign(d.task, {agent:null, status:"ready"});
    delete d.active_claim_event_id;
    d.latest_release = { id:13, kind:"released", actor:"Human", created_at:d.agent_activity.created_at, note:"Lost connection" };
    d.events.items.unshift(d.latest_release);
    await window.start(true);
  });
  await shortcut.click();
  await summary.getByText("此前领取的最后进度").waitFor();
  await summary.getByText("Lost connection").waitFor();
  await summary.getByText("待核对的验收条件").waitFor();
  assert.equal((await writes()).length, 1);
  await panel.locator("textarea[name=reason]").fill("Continue **carefully**");
  await confirm.click();
  await panel.waitFor({state:"detached"});
  assert.equal((await writes()).length, 2);
  const {name,args} = (await writes())[1];
  assert.equal(name,"ui_transfer_agent_task");
  assert.equal(args.transfer.expected_event_id,13);
  assert.equal(args.transfer.claim_event_id,undefined);
  assert.equal(args.transfer.expected_revision,4);
  assert.equal(args.transfer.reason,"Continue **carefully**");
  console.log("Dashboard and card handoff summary, timeout, stale guard, cancel and confirmation passed.");
}).catch(error => { console.error(error); process.exitCode = 1; });
