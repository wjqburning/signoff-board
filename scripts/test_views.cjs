// Source-only checks for the WebView store. Requires Node 22.13+ and Chrome with Playwright.
const { chromium } = require("playwright");
const { readFileSync } = require("node:fs");
const { stripTypeScriptTypes } = require("node:module");
const { join } = require("node:path");

async function test() {
  const source = readFileSync(join(__dirname, "../frontend/src/saved-views.ts"), "utf8");
  const browser = await chromium.launch({ channel: "chrome", headless: true });
  try {
    const page = await browser.newPage();
    await page.route("http://localhost/**", route => route.fulfill({ contentType: "text/html", body: "" }));
    await page.goto("http://localhost/");
    await page.evaluate(async js => {
      const { openViews, transactViews, sameTarget } = await import(URL.createObjectURL(new Blob([js], { type: "text/javascript" })));
      const assert = (ok, message) => { if (!ok) throw new Error(message); };
      const target = { scope: "board", filters: { status: "ready",
        filters: { query: "fix", project_id: 3, tag: "web", agent: "Codex" } } };
      const db = await openViews("test");
      const [first] = await transactViews(db, { action: "create", name: "  Fix  ", target });
      assert(first.name === "Fix" && !first.favorite && !first.pinned, "new view defaults");
      target.filters.filters.query = "later";
      assert(first.target.filters.filters.query === "fix" && !sameTarget(first.target, target), "filter snapshot");
      assert(!sameTarget(first.target, { ...first.target, scope: "week" }), "scope");
      for (const key of ["tag", "agent", "project_id"]) {
        const changed = structuredClone(first.target);
        changed.filters.filters[key] = null;
        assert(!sameTarget(first.target, changed), key);
      }
      const project = { scope: "project-detail", projectId: 3, filters: { priority: "high", defect_status: "closed" } };
      assert(sameTarget(project, { ...project, filters: { defect_status: "closed", task_query: "", priority: "high" } }), "project filters");
      assert(!sameTarget(project, { ...project, projectId: 4 }), "project ID");
      const second = (await transactViews(db, { action: "create", name: "A", target: project }))[0];
      const other = await openViews("test");
      const duplicate = await transactViews(other, { action: "rename", id: second.id, name: " fIX " })
        .then(() => false, error => error.name === "ConstraintError");
      assert(duplicate, "case insensitive unique name");
      await Promise.all([transactViews(db, { action: "favorite", id: first.id, value: true }),
        transactViews(other, { action: "pinned", id: first.id, value: true })]);
      await transactViews(db, { action: "pinned", id: first.id, value: true });
      db.close();
      other.close();
      const reopened = await openViews("test");
      const [saved, remaining] = await transactViews(reopened);
      assert(saved.id === first.id && saved.favorite && saved.pinned && remaining.name === "A", "persistence and favorite order");
      assert(sameTarget(saved.target, first.target), "restored filters");
      const [renamed] = await transactViews(reopened, { action: "rename", id: first.id, name: "我的视图" });
      assert(renamed.name === "我的视图" && renamed.pinned, "rename keeps pin");
      const [unpinned] = await transactViews(reopened, { action: "pinned", id: first.id, value: false });
      assert(unpinned.favorite && !unpinned.pinned, "unpin independently");
      const deleted = await transactViews(reopened, { action: "delete", id: first.id });
      assert(deleted.length === 1 && deleted[0].id === second.id, "delete only the selected view");
      const separate = await openViews("separate");
      assert((await transactViews(separate)).length === 0, "isolated board");
      separate.close();
      reopened.close();
    }, stripTypeScriptTypes(source));
    console.log("Custom view storage and filter checks passed");
  } finally {
    await browser.close();
  }
}
test().catch(error => { console.error(error); process.exitCode = 1; });
