// Exercise both conversation cards and the desktop review queue without a packaged build.
const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  document.getElementById("root").className = "";
  const group = {items:[], total:0, page:1, pages:1};
  const tasks = ["Integration","API","Client","Notes"].map((title,i) => ({
    draft:{title, description:"**Details**", criteria:["Check"]}, depends_on:i ? [] : [2,3]
  }));
  const proposal = id => ({
    id, tasks, stages:[[2,3,4],[1]], agent:"Agent", project_name:"Demo", project_id:1,
    request_id:"request-" + id, decision:null, task_ids:null,
    proposal_html:tasks.map(() => ({description:"<p><strong>Details</strong></p>", criteria:["Check"]})),
  });
  window.writes=[];
  window.registerSignoffBoard = mount => {
    window.start = async card => {
      window.board?.dispose();
      const batches = [proposal(7), { ...proposal(8), stages: [[1,2,3,4]],
        tasks: tasks.map(task => ({...task, depends_on: []})) }];
      window.board = mount({
        root:document.querySelector("#root"), draftScope:"batch",
        previousView:{scope:"dashboard", dashboardTab:"queue", dashboardPages:{queue:{page:1,kind:null,project_id:null}},language:"zh-CN"},
        card,
        async tool(name,args) {
          if (name==="ui_dashboard_snapshot") {
            const items = batches.filter(b => !b.decision).map(b => ({
              id:b.id,kind:"task_batch",decision_key:"task_batch:"+b.id,project_id:1,attention:false,blocked:false,
              title:"Preview " + b.id,preview:b.agent
            }));
            return {inbox_count:0, tags:[], projects:[{id:1,name:"Demo"}],planned:group,overdue:group,review:group,
              defects:group,interrupted:group,agent:group,activity:{},queue:{...group,items,total:items.length,
                next_index:0,kind:null,project_id:null}};
          }
          if (name==="ui_get_task_batch") return structuredClone(batches.find(b=>b.id===args.proposal_id));
          if (name!=="ui_plan") throw Error(name);
          window.writes.push(args.action);
          if (window.stale) throw Error("Task batch changed. Refresh the proposal.");
          const batch=batches.find(b=>b.id===args.action.proposal_id);
          batch.decision=args.action.accept ? "accepted" : "rejected";
          if(args.action.accept) batch.task_ids=[21,22,23,24];
          return {ok:true};
        }
      });
      await window.board.refresh();
    };
  };
  await import("/src/main.tsx");
  await window.start({kind:"task_batch",id:7});
`, async page => {
  const panel = page.locator(".batch-review");
  const approve = panel.getByRole("button", {name:"确认创建 4 个任务"});
  const reject = panel.locator(".actions button").last();
  await page.setViewportSize({width:360,height:820});
  await approve.waitFor();
  await panel.getByText(/普通步骤用 Markdown 清单记录/).waitFor();
  assert.match(await panel.locator(".batch-stage").first().innerText(), /#2 API · #3 Client/);
  assert.equal(await panel.locator(".proposal-text strong").count(), 4);
  await panel.locator("summary").click();
  assert.equal(await panel.locator(".graph-node").count(), 4);
  assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth), 360);
  assert.deepEqual(await page.evaluate(()=>window.writes), []);
  await approve.click();
  await panel.getByText("已创建 4 个任务").waitFor();
  assert.equal(await approve.count(), 0);
  assert.equal(await panel.getByText(/普通步骤用 Markdown 清单记录/).count(), 0);
  assert.deepEqual(await page.evaluate(()=>window.writes), [
    {kind:"decide_batch",proposal_id:7,request_id:"request-7",accept:true}
  ]);
  for (const card of [undefined,{kind:"queue"}]) {
    await page.evaluate(card=>window.start(card),card);
    await page.getByText("Preview 7").click();
    await approve.waitFor();
    await page.keyboard.press("Escape");
    await page.getByText("Preview 7").click();
    await page.evaluate(()=>window.stale=true);
    await approve.click();
    await page.getByText("提案已变更，请刷新后查看。").waitFor();
    await page.evaluate(()=>window.stale=false);
    await reject.click();
    await panel.getByText("#8 · Agent").waitFor();
    assert.equal(await panel.locator(".batch-stage, .dependency-graph").count(), 0);
    assert.equal(await panel.locator(".proposal-text strong").count(), 4);
    await approve.click();
    await panel.waitFor({state:"detached"});
    assert.equal(await page.locator(".queue-items button").count(), 0);
  }
  console.log("Task batch preview, dependencies, approvals, rejection, stale guard and queue advance passed.");
});
