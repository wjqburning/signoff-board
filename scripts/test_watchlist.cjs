const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  import "/src/styles.css";
  window.registerSignoffBoard = mount => window.mount = mount;
  await import("/src/main.tsx");
  const root = document.getElementById("root");
  const item = { id: 1, provider: "github", revision: "v1", number: 123, repository: "owner/repo", is_pr: true,
    url: "https://github.com/owner/repo/pull/123", archived: false, favorite: false,
    fields: { title: "Review this change", relation: "following", stage: "watching", priority: "normal", reason: "" } };
  let added = false;
  window.historyReads = [];
  const checks = { maintainer_reply: "https://github.com/owner/repo/pull/123#issuecomment-4",
    ci: "passed", review: "approved", conflicts: "clear", head_sha: "a".repeat(40), merge_sha: "b".repeat(40) };
  window.asMR = () => Object.assign(item, {provider: "codeup", url: "https://codeup.aliyun.com/owner/repo/merge_requests/123",
    latest: { ...item.latest, id: 5, state: "open", decision: {id: 8, question: "Review failed CI?", acknowledged_at: null},
      checks: { review: "changes_requested", conflicts: "conflicting", ci: "failed" } }});
  window.check = () => Object.assign(item, {summary_preview: "Fix landed <script>untrusted</script>",
    latest: { id: 4, state: "merged", checks, checked_at: "2025-01-02T11:00:00Z" }});
  window.writes = [];
  window.view = window.mount({
    root, draftScope: "watch-test", openLink: async url => { window.opened = url; },
    previousView: { language: "en", scope: "dashboard", lanePages: {}, archivePages: {} },
    tool: async (name, args) => {
      if (name === "ui_list_watch_items") {
        window.query = args;
        const hit = added && args.archived === item.archived && (!args.favorites_only || item.favorite) && args.is_pr !== false;
        const contributions = {author: 0, participant: 0, following: Number(added), dependency: 0,
          completed: 0, closed_issues: 0, merged_prs: 0, merged_mrs: 0, archive_ready: Number(!item.archived && item.latest?.state === "merged")};
        const result = { contributions, items: hit ? [structuredClone(item)] : [], total: Number(hit), page: 1, pages: 1 };
        if (args.query === "slow") return new Promise(resolve => window.finishOld = () => resolve(result));
        return result;
      }
      if (name === "ui_preview_markdown" && args.source === "**Reason**") {
        return {html: "<p><strong>Reason</strong></p>", checklist: []};
      }
      if (name === "ui_watch_history") {
        window.historyReads.push(args);
        const older = !!args.before_id;
        return {
          items: [{ id: older ? 3 : 4, agent: "Agent A", title: older ? "Original PR" : "Upstream title",
            checks: older ? {} : checks, changes: older ? [] : ["state", "review", "ci", "merge_sha"],
            state: older ? "draft" : "merged", observed_at: "2025-01-01T11:00:00Z",
            remote_updated_at: "2025-01-01T10:59:00Z", summary_html: "<p><strong>Verified evidence</strong></p>" }],
          next_before_id: older ? null : 4,
        };
      }
      if (name === "ui_update_watchlist") {
        const action = args.action;
        window.writes.push(action);
        if (action.kind === "add") {
          if (added) throw Error("Already on your watchlist. Check archived items too.");
          added = true;
          item.fields = action.fields;
          item.reason_html = "<p><strong>Reason</strong></p><pre><code>" + "trace".repeat(60) + "</code></pre>";
          return { ok: true };
        }
        if (action.revision !== item.revision) throw Error("Stale version");
        if (action.kind === "edit") item.fields = action.fields;
        if (action.kind === "favorite") item.favorite = action.favorite;
        if (action.kind === "archive") item.archived = action.archived;
        item.revision += "x";
        return { ok: true };
      }
      throw Error("Unexpected tool " + name);
    },
  });
`, async page => {
  const button = name => page.getByRole("button", { name, exact: true });
  await page.locator("#watchlist").click();
  await page.getByText(/Follow a GitHub issue/).waitFor();
  await page.locator("#new-watch").click();
  await page.locator('input[name="url"]').fill("https://github.com/owner/repo/pull/123/files");
  await page.locator('input[name="title"]').fill("Review this change");
  await page.locator('textarea[name="reason"]').fill("**Reason**");
  await button("Preview").click();
  await page.locator(".markdown-preview strong").waitFor();
  await page.locator('#watch-page button[type=submit]').click();
  const card = page.locator(".watch-item");
  await card.getByText("Review this change").waitFor();
  assert.deepEqual(await page.evaluate(() => window.writes[0]), {
    kind: "add", url: "https://github.com/owner/repo/pull/123/files",
    fields: { title: "Review this change", relation: "following", stage: "watching", priority: "normal", reason: "**Reason**" },
  });
  assert.equal(await card.locator(".watch-reason").getAttribute("open"), null);
  await card.getByText("Reason for watching").click();
  await card.locator("strong").filter({hasText: "Reason"}).waitFor();
  await card.getByRole("link").click();
  assert.equal(await page.evaluate(() => window.opened), "https://github.com/owner/repo/pull/123");
  await page.locator("#layout-list").click();
  await page.locator('[data-layout="list"] .watch-item').waitFor();
  for (const width of [360, 730, 810, 1040, 1440]) {
    await page.setViewportSize({ width, height: 800 });
    assert(await card.locator("pre").evaluate(el => el.scrollWidth > el.clientWidth && getComputedStyle(el).overflowX === "auto"),
      "Wide log scrolls within the note at " + width);
    assert(await card.locator(".grid-card-header strong").evaluate(el => el.clientWidth >= 120),
      "Watch title squeezed at " + width);
    assert.equal(await page.locator("#watch-page").evaluate(el => el.scrollWidth <= el.clientWidth + 1), true, "width " + width);
  }
  assert.equal(await card.locator(".watch-history").count(), 0);
  await page.evaluate(() => window.check());
  await button("Favorite").click();
  await button("Unfavorite").waitFor();
  await card.getByText("Merged on GitHub").waitFor();
  await card.getByText("Remote summary · Fix landed <script>untrusted</script>").waitFor();
  assert.equal(await card.locator(".watch-preview script").count(), 0);
  assert.deepEqual(await page.evaluate(() => window.historyReads), []);
  await card.getByText("CI · Passed").waitFor();
  await card.getByText("bbbbbbbbbb").waitFor();
  await card.getByText("Open reply").click();
  assert.equal(await page.evaluate(() => window.opened), "https://github.com/owner/repo/pull/123#issuecomment-4");
  await card.getByText("Watch history").click();
  await card.locator(".markdown strong").filter({ hasText: "Verified evidence" }).waitFor();
  await card.getByText("Review this change").waitFor();
  await card.getByText("Upstream title").waitFor();
  await button("Load earlier snapshots").click();
  await card.getByText("Original PR").waitFor();
  await card.getByText("Changed fields · Remote state · Code review · CI · Merge commit").waitFor();
  await card.getByText("CI · Unknown").waitFor();
  assert.deepEqual(await page.evaluate(() => window.historyReads.map(a => [a.watch_id, a.before_id ?? null])), [[1, null], [1, 4]]);
  await card.getByText("Watch history").click();
  await button("Edit").click();
  await page.locator('input[name="title"]').fill("Updated title");
  await page.getByRole("combobox", { name: "Follow-up stage" }).click();
  await page.getByRole("option", { name: "In code review" }).click();
  await button("Save changes").click();
  await card.getByText("In code review").waitFor();
  await card.getByText("Updated title").waitFor();
  await card.getByRole("button", { name: "Archive", exact: true }).click();
  await page.getByText(/Follow a GitHub issue/).waitFor();
  await button("Archived").click();
  await card.locator(".card-meta").getByText("Archived").waitFor();
  await button("Restore to watchlist").click();
  await page.getByText("No archived watch items.").waitFor();
  await page.evaluate(() => window.asMR());
  await button("Archived").click();
  await card.waitFor();
  await card.getByText("MR #123").waitFor();
  await card.getByText("Open on Codeup").waitFor();
  await card.locator(".watch-question").getByText(/Review failed CI/).waitFor();
  assert.equal(await card.locator(".watch-history details[open]").count(), 0);
  assert.equal(await page.evaluate(() => window.historyReads.length), 2);
  assert.equal(await card.locator('.watch-checks [data-alert="true"]').count(), 3);
  await card.getByText("Maintainer reply · Unknown").waitFor();
  await page.setViewportSize({ width: 360, height: 800 });
  assert.equal(await page.locator("#watch-page").evaluate(el => el.scrollWidth <= el.clientWidth + 1), true);
  await page.setViewportSize({ width: 1440, height: 800 });
  await page.locator('#watch-filters input[name="query"]').fill("slow");
  await page.waitForFunction(() => !!window.finishOld);
  await page.getByRole("combobox", { name: "Item type" }).click();
  await page.getByRole("option", { name: "Issue", exact: true }).click();
  await page.locator('#watch-filters input[name="query"]').fill("#123");
  await page.getByText("No matching watch items.").waitFor();
  await page.evaluate(() => window.finishOld());
  assert.equal(await card.count(), 0);
  await page.locator("#watch-filters .clear-filters").click();
  await card.waitFor();
  await page.locator("#new-watch").click();
  await page.locator('input[name="url"]').fill("https://github.com/owner/repo/pull/123");
  await page.locator('input[name="title"]').fill("Duplicate");
  await page.locator('#watch-page button[type=submit]').click();
  await page.getByText(/Already on your watchlist/).waitFor();
  await page.keyboard.press("Escape");
  await card.waitFor();
  await page.locator("#new-watch").click();
  await page.getByText("Local draft restored").waitFor();
  assert.equal(await page.locator('input[name="title"]').inputValue(), "Duplicate");
  assert.deepEqual(await page.evaluate(() => window.writes.map(x => x.kind)), ["add", "favorite", "edit", "archive", "archive", "add"]);
  console.log("Watchlist navigation, layouts, paged Markdown history, personal updates, filters, stale reads and draft recovery passed.");
}).catch(error => { console.error(error); process.exitCode = 1; });
