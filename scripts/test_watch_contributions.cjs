const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  import "/src/styles.css";
  window.registerSignoffBoard = mount => window.mount = mount;
  await import("/src/main.tsx");
  const item = (id, relation, archived) => ({
    id, revision: "rev" + id, provider: "github", number: id, repository: "team/repo",
    url: "https://github.com/team/repo/issues/" + id, is_pr: false, archived, favorite: false,
    fields: { title: "Issue " + id, relation, stage: "watching", priority: "normal", reason: "" },
    latest: { id: id + 10, state: "closed", checked_at: "2025-02-10T10:00:00Z", decision: null, checks: {} },
  });
  const mine = item(1, "author", true);
  const others = [item(2, "participant", false), item(3, "dependency", false)];
  window.writes = [];
  window.view = window.mount({
    root: document.getElementById("root"), draftScope: "watch-contributions",
    previousView: { language: "en", scope: "dashboard", managementPage: "watchlist", lanePages: {}, archivePages: {} },
    tool: async (name, args) => {
      if (name === "ui_list_watch_items") {
        window.query = args;
        window.reads = (window.reads ?? 0) + 1;
        const active = others.filter(i => !i.archived);
        const items = args.focus === "completed" ? [mine] : args.archived ? [mine, ...others.filter(i=>i.archived)] : active;
        return structuredClone({ items, total: items.length, page: 1, pages: 1,
          contributions: !args.include_contributions ? undefined : { author: 1, participant: 1, dependency: 1, following: 0,
            completed: 1, closed_issues: 1, merged_prs: 0, merged_mrs: 0, archive_ready: active.length } });
      }
      if (name !== "ui_update_watchlist") throw Error(name);
      window.writes.push(args.action);
      if (window.stale) throw Error("The selection changed. Nothing was archived. Refresh and try again.");
      for (const row of others) row.archived = true;
      return {ok:true};
    },
  });
`, async page => {
  const button = name => page.getByRole("button", { name });
  const summary = page.getByRole("region", { name: "Personal contributions" });
  await page.waitForFunction(() => window.query?.include_contributions === false);
  assert.equal(await summary.count(), 0);
  await button("Personal contributions").click();
  await page.waitForFunction(() => window.query?.include_contributions === true);
  await summary.getByText("Closed issues 1").waitFor();
  const reads = await page.evaluate(() => window.reads);
  await button("Personal contributions").click();
  await summary.waitFor({state:"hidden"});
  await button("Personal contributions").click();
  await summary.getByText("Closed issues 1").waitFor();
  assert.equal(await page.evaluate(() => window.reads), reads);
  await page.locator("#watch-filters").getByRole("textbox", {name:"Repository", exact:true}).fill("team/repo");
  await summary.getByText(/team\/repo/).waitFor();
  await button(/My completions 1/).click();
  await page.locator(".watch-item").getByText("Issue 1").waitFor();
  await page.locator(".watch-item").getByText("Archived").waitFor();
  assert.equal(await page.evaluate(() => window.query.repository), "team/repo");
  await button(/Ready to archive 2/).click();
  const archive = button(/Archive this page · 2/);
  const confirm = button(/Confirm archive · 2/);
  await archive.click();
  await page.setViewportSize({width:360,height:900});
  assert(await page.locator("#watch-page").evaluate(el => el.scrollWidth <= el.clientWidth + 1));
  await button("Cancel").click();
  assert.equal(await page.evaluate(()=>window.writes.length), 0);
  await page.evaluate(()=>window.stale=true);
  await archive.click();
  await confirm.click();
  await page.getByText(/Nothing was archived/).waitFor();
  assert.equal(await page.locator(".watch-item").count(), 2);
  await page.evaluate(()=>window.stale=false);
  await archive.click();
  await confirm.click();
  await button(/Ready to archive 0/).waitFor();
  assert.deepEqual(await page.evaluate(()=>window.writes[1]), {kind:"archive_page", items:[
    { id:2, revision:"rev2", snapshot_id:12 }, { id:3, revision:"rev3", snapshot_id:13 },
  ]});
  await button(/^Archived$/).click();
  await page.locator(".watch-item").getByText("Issue 3").waitFor();
  assert.equal(await page.locator(".watch-item").count(), 3);
  await button(/My completions 1/).waitFor();
  console.log("Watch contributions, archived completions, repository scope, narrow layout and page confirmation passed.");
}).catch(error => { console.error(error); process.exitCode = 1; });
