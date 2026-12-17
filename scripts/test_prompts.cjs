const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  import "/src/styles.css";
  window.registerSignoffBoard = mount => window.mount = mount;
  await import("/src/main.tsx");
  Object.defineProperty(navigator, "clipboard", {value: {writeText: async text => window.copied = text}});
  let prompt;
  window.actions = [];
  window.mount({
    root: document.getElementById("root"), draftScope: "prompt-test",
    previousView: {language:"en", scope:"dashboard", managementPage:"prompts", promptContext:{task_id:7}, lanePages:{}, archivePages:{}},
    tool: async (name, args) => {
      if (name === "list_prompts") {
        const match = prompt && prompt.archived === args.archived && (!args.favorites_only || prompt.favorite);
        return {items: match ? [structuredClone(prompt)] : [], has_more:false};
      }
      if (name === "ui_preview_markdown") return {html:"<strong>Review</strong>", checklist:[]};
      if (name === "get_prompt") return {...prompt, variables:["task.id","module","task.branch"],
        body:args.version===1 ? window.originalBody : prompt.body, version:args.version ?? prompt.version};
      if (name === "list_prompt_versions") return {items:[prompt, {...prompt, version:1}],has_more:false};
      if (name === "ui_manage_prompt") {
        const a = args.action;
        window.actions.push(a);
        if (a.kind === "create") prompt = {...a.draft, id:12, version:1, author:"Human", favorite:false, archived:false, updated_at:"2025-02-01T00:00:00Z"};
        else if (a.revision !== prompt.revision) throw Error("Stale write");
        else if (a.kind === "favorite") prompt.favorite = a.favorite;
        else if (a.kind === "archive") prompt.archived = a.archived;
        else prompt = {...prompt,...a.draft, version:prompt.version+1};
        if (a.kind === "create") window.originalBody = prompt.body;
        prompt.revision = "r"+window.actions.length;
        return structuredClone(prompt);
      }
      if (name === "render_prompt") {
        if (args.task_id === 8 && !args.values["task.branch"]) return {text:null, missing:["task.branch"], project_id:3};
        return {text:"Review #"+args.task_id+" "+args.values.module+" "+(args.values["task.branch"] ?? "main"), missing:[], project_id:3};
      }
      if (name === "ui_open_prompt_draft") { window.draft = args; return {opened:true}; }
      throw Error(name);
    },
  });
`, async page => {
  const click = name => page.locator("#prompt-page").getByRole("button", {name, exact:true}).click();
  const input = name => page.locator("#prompt-page [name='"+name+"']");
  const layout = async width => {
    await page.setViewportSize({width, height:800});
    assert(await page.locator("#prompt-page").evaluate(el => el.scrollWidth <= el.clientWidth+1));
  };
  await page.locator("#new-prompt").click();
  await input("name").fill("Review");
  await input("category").fill("Quality");
  await input("tags").fill("CI, git");
  await input("body").fill("Review #{{task.id}} {{module}} {{task.branch}}");
  await click("Preview");
  await page.locator(".markdown-preview strong").waitFor();
  await click("Create prompt");
  await page.locator(".prompt-item").waitFor();
  assert.deepEqual(await page.evaluate(() => window.actions[0].draft), {
    project_id:null, name:"Review", category:"Quality", tags:["CI","git"], body:"Review #{{task.id}} {{module}} {{task.branch}}"
  });
  await layout(360);
  await click("Favorite");
  await click("Unfavorite");
  await click("Use prompt");
  assert.equal(await input("task").inputValue(), "7");
  await input("value:module").fill("api {{literal}}");
  await click("Generate preview");
  const preview = page.getByLabel("Generated prompt");
  assert.equal(await preview.inputValue(), "Review #7 api {{literal}} main");
  await layout(360);
  await click("Copy prompt");
  assert.equal(await page.evaluate(() => window.copied), "Review #7 api {{literal}} main");
  await input("task").fill("8");
  assert.equal(await preview.count(), 0);
  await click("Generate preview");
  await input("value:task.branch").fill("fix");
  assert.equal(await input("value:module").inputValue(), "api {{literal}}");
  await click("Generate preview");
  assert.equal(await page.evaluate(() => window.draft), undefined);
  await click("Open Codex draft");
  assert.equal(await page.evaluate(() => window.draft.preview), "Review #8 api {{literal}} fix");
  assert.equal(await page.evaluate(() => window.draft.request.project_id), 3);
  await click("Back to prompts");
  await layout(1360);
  await click("Duplicate prompt");
  assert.equal(await input("name").inputValue(), "Copy of Review");
  await click("Cancel");
  await click("Edit");
  await input("name").fill("First review");
  await input("body").fill("Updated {{module}}");
  await click("Save changes");
  await click("Version history");
  await page.getByText("View version",{exact:true}).last().click();
  const number = page.getByRole("spinbutton", {name:"Compare v1 with"});
  assert.equal(await number.inputValue(), "2");
  await number.fill("1");
  assert(await page.getByRole("button",{name:"Compare Markdown source"}).isDisabled());
  await number.fill("2");
  await click("Compare Markdown source");
  assert.equal(await page.locator("pre.md-added").textContent(),"+ Updated {{module}}");
  assert.match(await page.locator("pre.md-removed").textContent(),/Review #/);
  await click("Restore this version");
  await click("Archive");
  await page.getByText("No matching prompts.").waitFor();
  await page.locator("#prompt-page").getByRole("button",{name:"Archived",exact:true}).click();
  await click("Unarchive prompt");
  assert.deepEqual(await page.evaluate(() => window.actions.map(a=>a.kind)),
    ["create","favorite","favorite","edit","restore","archive","archive"]);
});
