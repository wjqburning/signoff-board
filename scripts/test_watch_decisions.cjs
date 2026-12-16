// The standalone card, inline queue and desktop dashboard share the same acknowledgement.
const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  import "/src/styles.css";
  window.registerSignoffBoard = mount => window.mount = mount;
  await import("/src/main.tsx");
  const group = { items: [], total: 0, page: 1, pages: 1 };
  const time = "2025-04-05T01:00:00Z";
  const watch = id => ({
    id, revision: "rev" + id, title: "Watch " + id, provider: "github", is_pr: true, archived: false,
    url: "https://github.com/team/project/pull/" + id, decision_key: "watch:" + id + ":" + (id+20),
    latest: { id: id+10, title: "Upstream " + id, changes: ["decision","ci"], checks: { ci: "failed" },
      summary_html: "<p><strong>Checks failed</strong></p>", state: "open", agent: "Scout",
      checked_at: time, observed_at: time, remote_updated_at: null,
      decision: { id: id+20, question: "Retry " + id + "?", acknowledged_at: null } }
  });
  window.start = async card => {
    window.board?.dispose();
    const watches=[watch(3),watch(4)];
    window.writes=[];
    window.stale=false;
    window.board=window.mount({
      root:document.getElementById("root"), draftScope:"watch-decision", card,
      previousView:{scope:"dashboard", dashboardTab:card?"queue":"overview",language:"en",
        dashboardPages:card?{queue:{page:1,kind:null,project_id:null}}:{}},
      async tool(name,args) {
        if(name==="ui_dashboard_snapshot") {
          const q=args.pages.queue;
          const items=watches.filter(w=>w.decision_key).map(w=>({
            id:w.id,kind:"watch",title:w.title,decision_key:w.decision_key,preview:w.latest.decision.question,
            attention:true,blocked:false,project_id:null,
          }));
          return {recent:[],running:0,exceptions:0,waiting_input:0,inbox_count:0,watch_decisions:items.length,projects:[],tags:[],activity:{},
            planned:group,overdue:group,review:group,interrupted:group,defects:group,agent:group,
            queue:q?{...group,items,total:items.length,kind:q.kind,project_id:null,next_index:0}:null};
        }
        if(name==="ui_watch_summary")return structuredClone(watches.find(w=>w.id===args.watch_id));
        if(name!=="ui_update_watchlist")throw Error(name);
        const action=args.action;
        window.writes.push(action);
        if(window.stale)throw Error("Watch item changed. Refresh and try again.");
        const item=watches.find(w=>w.id===action.id);
        if(action.kind!=="acknowledge" || action.revision!==item.revision || action.snapshot_id!==item.latest.id ||
          action.decision_id!==item.latest.decision.id)throw Error("Invalid acknowledgement");
        item.latest.decision.acknowledged_at=time;
        item.decision_key=null;
        return {ok:true};
      }
    });
    await window.board.refresh();
  };
  await window.start({kind:"watch",id:3});
`, async page=>{
  await page.setViewportSize({width:360,height:820});
  const panel=page.locator(".watch-summary");
  const handle=panel.getByRole("button",{name:"Mark as handled"});
  await panel.locator(".markdown strong").getByText("Checks failed").waitFor();
  await panel.getByText("Retry 3?").waitFor();
  assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth),360);
  await handle.click();
  await panel.getByText(/Handled ·/).waitFor();
  assert.equal(await handle.count(),0);
  assert.deepEqual(await page.evaluate(()=>window.writes),[
    {kind:"acknowledge",id:3,revision:"rev3",snapshot_id:13,decision_id:23}
  ]);
  for(const card of [undefined,{kind:"queue"}]) {
    await page.evaluate(card=>window.start(card),card);
    if(!card) await page.getByRole("button",{name:/Watch decision.*2/}).click();
    await page.locator("#queue-watch-3").click();
    await handle.waitFor();
    await page.keyboard.press("Escape");
    await page.locator("#queue-watch-3").click();
    await page.evaluate(()=>window.stale=true);
    await handle.click();
    await page.getByText("Watch item changed. Refresh and try again.").waitFor();
    await panel.getByText("Retry 3?").waitFor();
    await page.evaluate(()=>window.stale=false);
    await handle.click();
    await panel.getByText("Retry 4?").waitFor();
    await handle.click();
    await panel.waitFor({state:"detached"});
    assert.equal(await page.locator(".queue-items button").count(),0);
  }
  console.log("Watch summary, Markdown, acknowledgement, stale protection and queue navigation passed.");
}).catch(error=>{console.error(error);process.exitCode=1;});
