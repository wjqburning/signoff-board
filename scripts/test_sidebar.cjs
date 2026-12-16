const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  import "/src/styles.css";
  document.querySelector("#root").className = "";
  const project = { id: 2, name: "signoff-board", task_count: 0, favorite: true, archived: false,
    notes: "", default_branch: "main", target_environments: [], environment_branches: {}, completed_count: 0,
    unfinished_count: 0, overdue_count: 0, pending_defect_count: 0, notes_excerpt: "" };
  const empty = { items: [], next_before_id: null };
  window.calls = [];
  window.registerSignoffBoard = mount => {
    window.board = mount({
      root: document.querySelector("#root"), draftScope:"sidebar-test",
      previousView:{language:"en", scope:"board", lanePages:{}, archivePages:{}},
      async tool(name, args) {
        window.calls.push({name,args});
        if (name === "ui_board_snapshot") return {
          projects: [project, {...project,id:3,name:"Archived project",archived:true}, {...project,id:4,name:"Other project",favorite:false}],
          tags: [], agents: [], pending: {inbox:2, review:1, defects:0},
          lanes: ["planned","ready","in_progress","in_review","done"].map(status=>({status,page:empty}))
        };
        if (name === "ui_project_snapshot") return {
          project, notes_html:"", tags:[], tasks:empty, defects:empty, task_count:0, defect_count:0
        };
        throw Error(name);
      }
    });
  };
  await import("/src/main.tsx");
  await window.board.refresh();
`, async page => {
  const toggle = page.locator("#toggle-navigation");
  const nav = page.locator("#board-sidebar");
  const setWidth = async width => {
    await page.setViewportSize({width,height:820});
    await page.locator(width < 800 ? "dialog#board-sidebar" : "aside#board-sidebar").waitFor({state:"attached"});
    assert(await page.evaluate(()=>document.documentElement.scrollWidth <= innerWidth), "Overflow at "+width);
  };
  await setWidth(1380);
  await page.locator('aside[data-collapsed="false"]').waitFor();
  assert.deepEqual(await nav.locator(".board-navigation button").evaluateAll(nodes => nodes.map(node => node.id)),
    ["toggle-dashboard","toggle-queue","toggle-inbox","toggle-board","projects","defects","watchlist","toggle-agent","prompts","toggle-report"]);
  assert.deepEqual(await page.locator(".task-views button").allTextContents(),
    ["Board","Today","This week","Calendar","Archive","Custom views"]);
  assert.equal(await nav.locator(".favorite-projects button").count(),1);
  assert.equal(await nav.locator("#toggle-inbox .pending-count").textContent(),"2");
  await toggle.click();
  await page.locator('aside[data-collapsed="true"]').waitFor();
  await page.reload();
  await page.locator('aside[data-collapsed="true"]').waitFor();
  await nav.getByRole("button",{name:"Custom views"}).click();
  const manager = page.locator("#view-manager");
  await manager.getByLabel("View name").fill("My saved board");
  await manager.getByRole("button",{name:"Save current view"}).click();
  await manager.getByRole("button",{name:"Pin to navigation"}).click();
  await manager.getByRole("button",{name:"Unpin"}).waitFor();
  await page.keyboard.press("Escape");
  await manager.waitFor({state:"hidden"});
  await toggle.click();
  await nav.locator(".favorite-projects button").click();
  await page.locator("#project-detail-page").waitFor();
  assert.equal(await page.evaluate(()=>window.calls.at(-1).args.project_id),2);
  await nav.locator(".pinned-views button").click();
  await page.locator("#lanes").waitFor();
  for (const width of [1120,940,800,736,420,360,320]) await setWidth(width);
  assert.equal(await nav.isVisible(),false);
  await toggle.press("Enter");
  await nav.waitFor();
  assert(await page.evaluate(()=>document.activeElement.closest("#board-sidebar") !== null));
  await nav.getByRole("button",{name:"Custom views"}).click();
  await manager.waitFor();
  await page.keyboard.press("Escape");
  await manager.waitFor({state:"hidden"});
  assert(await nav.isVisible());
  await page.keyboard.press("Escape");
  await nav.waitFor({state:"hidden"});
  assert.equal(await page.evaluate(()=>document.activeElement.id),"toggle-navigation");
  await toggle.click();
  await nav.locator("#toggle-inbox").click();
  await nav.waitFor({state:"hidden"});
  await page.locator('.board-location h1').getByText("Inbox").waitFor();
  await toggle.click();
  await nav.locator(".pinned-views button").click();
  await nav.waitFor({state:"hidden"});
  await page.locator('#lanes[data-scope="board"]').waitFor();
  assert(await page.evaluate(()=>window.calls.every(c=>["ui_board_snapshot","ui_project_snapshot"].includes(c.name))));
  console.log("Sidebar shortcuts, persistence, drawer focus, and saved views passed.");
});
