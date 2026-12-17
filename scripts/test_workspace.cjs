const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  import "/src/styles.css";
  const root = document.querySelector("#root");
  root.className = "";
  const time = "2026-12-15T02:20:00Z";
  const empty = { items: [], next_before_id: null };
  const group = { items: [], total: 0, page: 1, pages: 1 };
  const projects = [1,2].map(id => ({ id, name:id===1?"Signoff":"Demo", task_count:2, archived:false,
    favorite:false, default_branch:"main", notes:"", notes_excerpt:"", environment_branches:{},
    target_environments:[], completed_count:0, unfinished_count:2, overdue_count:0, pending_defect_count:2 }));
  const tasks = [7,8].map(id => ({ id, title:"Example task " + id, status:"planned", priority:"normal",
    project:projects[0].name, project_id:1, agent:null, edit_revision:1, tags:[], criteria:[], context:{} }));
  const defects = [3,4].map(id => ({id,title:"Issue " + id,status:"needs_review",severity:"normal",task_id:null,
    project_id:1,created_at:time,reporting_agent:null,edit_revision:3,attachments:[],possible_duplicates:[],
    merged_count:0,description:"",description_html:""}));
  const prompt = {id:42,name:"Review",project_id:null,version:1,revision:"r1",tags:[],category:"QA",
    variables:["module"],author:"Human",updated_at:time,archived:false,body:"Verify {{module}}"};
  const item = {kind:"review",id:7,decision_key:"review:7:10",title:tasks[0].title,project_id:1,preview:"Checked"};
  const event = {id:10,task_id:7,title:tasks[0].title,actor:"Codex",created_at:time,kind:"agent_verification"};
  window.calls = [];
  window.registerSignoffBoard = mount => {
    const host = {root, draftScope:"workspace",
      previousView:{scope:"dashboard",language:"en",lanePages:{},archivePages:{}},
      async tool(name,args) {
        window.calls.push({name,args});
        switch(name) {
          case "ui_board_revision": return {revision:window.done?2:1};
          case "ui_dashboard_snapshot": {
            const q = args.pages.queue;
            const review = window.done ? group : {...group,items:[{...tasks[0], status:"in_review",agent:"Codex"}],total:1};
            return {projects, tags:[], running:0, exceptions:0, waiting_input:0, inbox_count:0, watch_decisions:0, planned:group, overdue:group, review,
              activity:{},agent:group,interrupted:group,defects:group,
              recent:args.pages.recent?[window.done?{...event,id:11,actor:"Human",kind:"approved"}:event]:[],
              queue:q?{...group,...q,items:window.done?[]:[item],total:review.total,next_index:0}:null};
          }
          case "ui_board_snapshot": return {projects,tags:[],agents:[],pending:{inbox:0,review:1,defects:2},
            lanes:[{status:"planned",page:{...empty,items:tasks}}]};
          case "ui_get_task": {
            const task = {...tasks.find(t=>t.id===args.task_id),project:projects[0],description:"<p>Check the result</p>"};
            return {task,attachments:[],comments:empty,events:empty,git_links:[],return_items:[],raw_description:"",
              relations:{parent:null,children:task.id===7?[tasks[1]]:[],prerequisites:[]}};
          }
          case "ui_edit_history": return empty;
          case "ui_list_defects": return {...empty,items:defects};
          case "ui_get_defect": return defects.find(d=>d.id===args.defect_id);
          case "ui_project_snapshot": return {project:projects.find(p=>p.id===args.project_id),
            notes_html:"",tags:[],tasks:{...empty,items:tasks},defects:empty,task_count:2,defect_count:0};
          case "list_prompts": return {items:[prompt],has_more:false};
          case "get_prompt": return prompt;
          case "render_prompt": return {text:"Preview " + (args.task_id || args.defect_id || args.project_id) +
            " " + args.values.module,missing:[],project_id:args.project_id};
          case "get_work_report": return {start_date:args.date,end_date:args.date,totals:{completed:0,late:0,fixed:0,
            returns:0,execution_seconds:0,review_seconds:0,input_seconds:0},page:1,pages:1,items:[],markdown:"",agent_performance:[]};
          default: throw Error("Unexpected " + name);
        }
      }
    };
    window.board = mount(host);
    window.startCards = async () => {
      window.cards = ["queue","agent_status"].map(kind => {
        const root = document.createElement("div");
        root.id = "message-" + kind;
        document.body.append(root);
        return mount({...host,root,card:{kind}});
      });
      await window.pollAll();
    };
    window.pollAll = () => Promise.all([window.board,...window.cards].map(board => board.poll()));
  };
  await import("/src/main.tsx");
  await window.board.refresh();
`, async page => {
  const click = selector => page.locator(selector).click();
  const resize = async width => {
    await page.setViewportSize({width,height:810});
    // The same aside stays mounted while the media query changes its width.
    const sidebar = width < 800 ? "dialog#board-sidebar" : `aside#board-sidebar[data-collapsed="${width < 1120}"]`;
    await page.locator(sidebar).waitFor({state:"attached"});
    assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth), "Overflow at " + width);
  };
  const prompt = async (field, id) => {
    await click(".record-use");
    const dialog = page.locator(".record-prompts");
    const filters = dialog.locator("#prompt-filters");
    await filters.waitFor();
    assert(await filters.evaluate(form => {
      const last = form.querySelector(".clear-filters");
      const right = form.getBoundingClientRect().right - parseFloat(getComputedStyle(form).paddingRight);
      return Math.abs(right - last.getBoundingClientRect().right) < 2;
    }), "The prompt picker fills the filter row");
    await dialog.getByRole("button",{name:"Use prompt"}).click();
    await dialog.locator('[name="value:module"]').fill("tests");
    await dialog.getByRole("button",{name:"Generate preview"}).click();
    assert.equal(await dialog.getByLabel("Generated prompt").inputValue(),"Preview " + id + " tests");
    assert.equal(await page.evaluate(field=>window.calls.filter(c=>c.name==="render_prompt").at(-1).args[field],field),id);
    if (field === "task_id") {
      await dialog.getByRole("combobox",{name:"Project context"}).click();
      await dialog.getByRole("option",{name:"Demo",exact:true}).click();
      assert.equal(await dialog.getByLabel("Generated prompt").count(),0);
      assert.equal(await dialog.getByLabel("Task ID").inputValue(),"");
      await dialog.locator(".choice:focus").waitFor();
    }
    await page.keyboard.press("Escape");
    await dialog.waitFor({state:"detached"});
    await page.locator(".record-use").waitFor();
  };
  await page.locator("#recent-event-10").waitFor();
  for(const w of [320,390,800,1120,1440]) await resize(w);
  await click("#toggle-queue");
  await page.locator("#queue-review-7").waitFor();
  await page.getByRole("combobox",{name:"Project",exact:true}).click();
  await page.getByRole("option",{name:"Signoff",exact:true}).click();
  await click("#toggle-dashboard");
  await page.locator(".workspace-metrics strong").first().getByText("1").waitFor();
  assert.equal(await page.evaluate(()=>window.calls.at(-1).args.pages.queue.project_id),null);
  await page.evaluate(()=>window.startCards());
  const queued = page.locator("#message-queue #queue-review-7");
  const reviewing = page.locator('#message-agent_status [data-section="review"] [data-task-id="7"]');
  await queued.waitFor();
  await reviewing.waitFor();
  const queueCard = page.locator("#message-queue");
  for (const width of [720, 360]) {
    await queueCard.evaluate((el, width) => { el.style.width = width + "px"; }, width);
    const filters = await queueCard.getByRole("combobox").evaluateAll(controls =>
      controls.map(control => control.getBoundingClientRect().top));
    assert.equal(filters.length, 2);
    assert.equal(filters[0] === filters[1], width === 720, "Queue filter layout at " + width);
    assert(await queueCard.evaluate(el => el.scrollWidth <= el.clientWidth));
  }
  assert.equal(await page.locator('[id^="message-"] :is(#board-sidebar,.record-use)').count(),0);
  await page.evaluate(async()=>{ window.done=true; await window.pollAll(); });
  await queued.waitFor({state:"detached"});
  await reviewing.waitFor({state:"detached"});
  await page.locator("#message-agent_status").getByText("No tasks awaiting review.").waitFor();
  await page.evaluate(()=>window.cards.forEach(card=>card.dispose()));
  await page.locator("#recent-event-11").waitFor();
  assert.equal(await page.locator(".workspace-metrics strong").first().textContent(),"0");
  await click("#toggle-queue");
  await page.getByText("No pending items.").or(page.getByText("No items match these filters.")).waitFor();
  assert.equal(await page.evaluate(()=>window.calls.at(-1).args.pages.queue.project_id),1);
  await click("#toggle-agent");
  await page.locator("#dashboard-agent").waitFor();
  await click("#toggle-report");
  await page.waitForFunction(() => window.calls.some(c => c.name === "ui_dashboard_snapshot" && c.args.pages.view === "report"));
  await page.locator(".work-report input").fill("2026-12-11");
  await page.getByRole("combobox",{name:"Project",exact:true}).click();
  await page.getByRole("option",{name:"Signoff",exact:true}).click();
  await click("#toggle-board");
  await click("#toggle-report");
  await page.waitForFunction(()=>window.calls.at(-1).name==="get_work_report" &&
    window.calls.at(-1).args.date==="2026-12-11" && window.calls.at(-1).args.project_id===1);
  await click("#toggle-board");
  const query = page.locator("#filters input[type=search]");
  await page.keyboard.press("Control+f");
  await page.locator("#filters input[type=search]:focus").waitFor();
  await query.fill("Example");
  await click("#layout-list");
  assert.equal(await query.inputValue(),"Example");
  await click("#task-card-7");
  await page.locator(".record-index").waitFor();
  await prompt("task_id",7);
  await click("#related-task-8");
  await page.getByRole("heading",{name:"Example task 8",exact:true}).waitFor();
  await page.keyboard.press("Escape");
  await page.locator("#related-task-8:focus").waitFor();
  await click(".record-toggle");
  assert.equal(await page.locator(".record-index").count(),0);
  await click(".record-toggle");
  await click(".record-index button:last-child");
  await page.getByRole("heading",{name:"Example task 8",exact:true}).waitFor();
  assert.equal(await page.locator(".prompt-use").count(),0);
  await resize(390);
  assert(!await page.locator(".record-index").isVisible());
  await page.keyboard.press("Escape");
  await page.locator("#task-card-8:focus").waitFor();
  assert.equal(await query.inputValue(),"Example");
  await click(".task-views button:last-child");
  await page.locator("#view-manager").waitFor();
  await page.keyboard.press("Escape");
  await resize(1440);
  await click("#prompts");
  const row = page.locator(".prompt-item").first();
  await row.waitFor();
  assert(await page.locator("#layout-list").isVisible());
  for (const width of [1440, 810, 390]) {
    await resize(width);
    const name = await row.locator("strong").boundingBox();
    const actions = await row.locator(".project-item-actions").boundingBox();
    assert(width === 390 ? actions.y > name.y : actions.x >= name.x + name.width, "Prompt actions at " + width);
  }
  await resize(1440);
  await click("#layout-cards");
  await page.locator('[data-layout="cards"] .prompt-item').first().waitFor();
  await click("#layout-list");
  await click("#projects");
  await page.locator("#project-card-1").focus();
  await page.keyboard.press("Tab");
  const project = page.locator(".project-item").filter({has:page.locator("#project-card-1")});
  assert(await project.locator(":focus-visible").evaluate(el => getComputedStyle(el).outlineStyle !== "none"));
  assert.equal(await project.evaluate(el => getComputedStyle(el).outlineStyle), "none");
  await page.keyboard.press("Shift+Tab");
  assert(await project.evaluate(el => getComputedStyle(el).outlineStyle !== "none"));
  await click("#project-card-1");
  await prompt("project_id",1);
  await click("#defects");
  await resize(390);
  const filters = page.locator("#defect-filters");
  await filters.waitFor();
  assert.equal((await filters.locator(".clear-filters").boundingBox()).width,
    (await filters.locator(".filter-search").boundingBox()).width);
  await resize(1440);
  await click("#defect-card-3");
  await prompt("defect_id",3);
  await click(".record-index button:last-child");
  await page.getByRole("heading",{name:"Issue 4",exact:true}).waitFor();
  await page.keyboard.press("Escape");
  await page.locator("#defect-card-4:focus").waitFor();
  await click("#toggle-board");
  await page.keyboard.press("Control+n");
  const title = page.locator('input[name="title"]:visible');
  await title.fill("Unsubmitted draft");
  await click("#toggle-dashboard");
  await page.locator("#recent-event-11").waitFor();
  await click("#new-task");
  assert.equal(await title.inputValue(),"Unsubmitted draft");
  assert.deepEqual(await page.evaluate(()=>window.calls.filter(c=>![
    "ui_board_revision","ui_dashboard_snapshot","ui_board_snapshot","get_work_report","ui_edit_history","ui_get_task",
    "list_prompts","get_prompt","render_prompt","ui_list_defects","ui_get_defect","ui_project_snapshot"
  ].includes(c.name))),[]);
  console.log("Workspace navigation, queue and report filters, record panels, prompt context and focus passed.");
}).catch(error=>{console.error(error);process.exitCode=1;});
