const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  import "/src/styles.css";
  window.registerSignoffBoard = mount => window.mount = mount;
  await import("/src/main.tsx");
  const root = document.getElementById("root");
  const empty = { items: [], next_before_id: null };
  const group = { items: [], total: 0, page: 1, pages: 1 };
  const watch = { id: 11, revision: "first", title: "Upstream fix", priority: "high",
    url: "https://github.com/org/repo/issues/21", archived: false, converted_task_id: null };
  const task = { kind: "task", title: "Example task", id: 2, status: "planned", priority: "high",
    tags: [], criteria: [], edit_revision: 1, description: "", context: {} };
  const defect = { kind: "defect", title: "Example defect", id: 2, task_id: null, status: "needs_review",
    attachments: [], description: "", description_html: "", created_at: "2025-02-01T00:00:00Z",
    edit_revision: 1, possible_duplicates: [], merged_count: 0, severity: "minor", duplicate_of: null };
  let links = [];
  window.calls = [];
  window.board = window.mount({
    root, draftScope: "link-test", openLink: async url => { window.url = url; },
    previousView: { language: "en", scope: "dashboard", managementPage: "watchlist", lanePages: {}, archivePages: {} },
    tool: async (name, args) => {
      if (name === "ui_list_watch_items") return { ...group, total: 1,
        contributions: {author: 0, participant: 0, following: 1, dependency: 0,
          completed: 0, closed_issues: 0, merged_prs: 0, merged_mrs: 0, archive_ready: 0},
        items: [{ ...watch,
        link_count: links.length, provider: "github", repository: "org/repo", number: 21, is_pr: false, latest: null,
        fields: { title: watch.title, relation: "following", stage: "watching", priority: "high", reason: "" } }] };
      if (name === "ui_dashboard_snapshot") return { inbox_count: 0, tags: [], projects: [], planned: group, overdue: group,
        review: group, defects: group, interrupted: group, agent: group, activity: {} };
      if (name === "ui_get_defect") return defect;
      if (name === "ui_get_task") return { task: { ...task, id: args.task_id }, events: empty, comments: empty,
        attachments: [], git_links: [], return_items: [], relations: { parent: null, children: [], prerequisites: [] } };
      if (name === "ui_edit_history") return empty;
      if (name === "ui_global_search") return { items: [task, defect], has_more: false };
      if (name === "list_watch_links") return structuredClone({ watch: args.owner.watch ? watch : null,
        ...empty, items: links.filter(l => args.owner.watch === l.watch_id ||
          args.owner.task === l.task_id || args.owner.defect === l.defect_id) });
      if (name === "ui_update_watch_links") {
        if (args.watch_id !== 11 || args.revision !== watch.revision) throw Error("Wrong watch version");
        const a = args.action;
        window.calls.push(a);
        watch.revision += "X";
        if (a.kind === "unlink") {
          links = links.filter(l => l.id !== a.link_id);
          return { changed: true, task_id: null, defect_id: null };
        }
        if (a.kind === "convert") watch.converted_task_id = 3;
        const link = { id: window.calls.length, watch_id: 11, watch_title: watch.title, url: watch.url,
          task_id: a.kind === "convert" ? 3 : a.task_id ?? null, defect_id: a.defect_id ?? null,
          title: a.title ?? (a.task_id ? task.title : defect.title), converted: a.kind === "convert" };
        links.unshift(link);
        return { changed: true, ...link };
      }
      throw Error(name);
    },
  });
`, async page => {
  const button = name => page.getByRole("button", { name, exact: true });
  await button("Linked records").click();
  const search = page.getByRole("searchbox", { name: "Link an existing task or defect" });
  for (const kind of ["task", "defect"]) {
    await search.fill("#2");
    await page.locator(".watch-link-row").filter({ hasText: "Example " + kind }).getByRole("button", {name:"Link record"}).click();
    await button(kind === "task" ? "Task #2 · Example task" : "Defect #2 · Example defect").waitFor();
  }
  for (const name of ["Task #2 · Example task", "Defect #2 · Example defect"]) {
    await button(name).click();
    await page.locator("summary").filter({hasText:"Linked watch items"}).click();
    await page.getByRole("link", {name:"https://github.com/org/repo/issues/21"}).click();
    assert.equal(await page.evaluate(() => window.url), "https://github.com/org/repo/issues/21");
    await button("View watch item").click();
    await button(name).waitFor();
  }
  await page.locator(".watch-link-row").filter({ hasText: "Example defect" }).getByRole("button", {name:"Unlink"}).click();
  await button("Defect #2 · Example defect").waitFor({state:"detached"});
  await page.locator("summary").filter({hasText:"Convert to task"}).click();
  await page.locator("#watch-links form input").fill("x".repeat(161));
  assert.equal(await button("Create task").isDisabled(),true);
  await page.locator("#watch-links form input").fill("Create from issue");
  await button("Create task").click();
  await button("Back to linked records").click();
  await button("Task #3 · Create from issue").waitFor();
  assert.equal(await page.locator("#watch-links").getByText("Convert to task", {exact:true}).count(), 0);
  assert.equal(await page.getByText("Convert to task", {exact:true}).isVisible(), false);
  await button("Back to watchlist").click();
  await page.locator(".watch-item").waitFor();
  assert.deepEqual(await page.evaluate(() => window.calls), [
    {kind:"link_task",task_id:2}, {kind:"link_defect",defect_id:2}, {kind:"unlink",link_id:2},
    {kind:"convert",title:"Create from issue",project_id:null},
  ]);
  console.log("Watchlist task/defect links, return navigation, unlink and conversion passed.");
}).catch(error => { console.error(error); process.exitCode = 1; });
