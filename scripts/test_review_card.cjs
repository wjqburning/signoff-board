const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  document.getElementById("root").className = "";
  window.registerSignoffBoard = mount => window.mount = mount;
  await import("/src/main.tsx");
  window.calls = [];
  const created_at = "2026-12-16T10:00:00.000Z";
  const comments = { items: [2, 1].map(id => ({
    id, body: "<strong>Message " + id + "</strong>", created_at, attachments: [],
  })), next_before_id: null };
  window.show = async (count, n, status = "in_review", verificationId = n) => {
    const criteria = Array.from({length: n}, (_, index) => "Check " + (index + 1));
    const detail = {
      task: {id: 1, title: "Receipt", status, criteria, context: {}, priority:"normal"},
      relations: {prerequisites: []}, raw_description: "",
      comments, comments_since_verification: count, return_items: [],
      latest_verification: {
        id: n, created_at, kind: "agent_verification", actor: "Agent", note: "Done",
        verification_outcome: "passed", verification_criteria: criteria,
        verification_brief: {title: "Receipt", description: ""},
        verification: {references: [], checks: [{criteria: criteria.map((_, i) => i + 1),
          outcome: "passed", evidence: "Shared evidence"}]},
      },
    };
    window.detail = detail;
    window.board?.dispose();
    window.board = window.mount({
      root: document.getElementById("root"), draftScope: "test-review",
      previousView: {language:"en"}, card: {kind:"review", id:1, verificationId},
      async tool(name, args) {
        window.calls.push(name);
        if (name === "ui_get_task") return structuredClone(detail);
        if (name === "ui_board_revision") {
          if (!args.read_only) throw Error("Card polls must be read-only");
          return {revision: window.calls.length};
        }
        throw Error(name);
      },
    });
    await window.board.refresh();
  };
  await window.show(0, 15);
`, async page => {
  await page.setViewportSize({width: 360, height: 760});
  const button = name => page.getByRole("button", {name, exact: true});
  const draft = page.locator(".review-form textarea");
  await draft.fill("Check this point");
  assert.equal(await page.locator(".review-comments").count(), 0);
  await page.evaluate(() => {
    window.detail.comments_since_verification = 1;
    return window.board.poll();
  });
  const summary = page.locator(".review-comments summary");
  await page.getByText("New comments since submission · 1").waitFor();
  assert.equal(await page.locator(".task-comment").count(), 0);
  await summary.click();
  assert.equal(await draft.inputValue(), "Check this point");
  await page.getByText("Message 2").waitFor();
  assert.equal(await page.locator(".task-comment").count(), 1);
  assert.equal(await page.locator(".check-evidence").count(), 1);
  const clipped = () => page.locator(".review-evidence").evaluate(el => el.scrollHeight > el.clientHeight + 1);
  await button("Show all evidence").waitFor();
  assert(await clipped());
  await button("Show all evidence").click();
  await button("Collapse evidence").waitFor();
  assert(!await clipped());
  await button("Collapse evidence").click();
  await button("Show all evidence").waitFor();
  assert(await clipped());
  await page.evaluate(() => {
    window.detail.comments_since_verification = 3;
    window.detail.comments.next_before_id = 1;
    return window.board.poll();
  });
  await page.getByText("New comments since submission · 3").waitFor();
  await page.getByText("See the task timeline for older comments.").waitFor();
  assert.equal(await page.locator(".task-comment").count(), 2);
  assert.equal(await draft.inputValue(), "Check this point");
  await page.evaluate(() => window.show(0, 1, "done"));
  await page.locator(".review-comments").waitFor({state:"detached"});
  assert(!await clipped());
  assert.equal(await button("Show all evidence").count(), 0);
  const assertNoPoll = async () => assert.deepEqual(await page.evaluate(async () => {
    window.calls = [];
    await window.board.poll();
    return window.calls;
  }), []);
  await assertNoPoll();
  await page.evaluate(() => window.show(1, 2, "in_review", 1));
  await page.getByText("A newer verification exists. Open task details to review it.").waitFor();
  assert.equal(await page.locator(".review-form, .review-comments").count(), 0);
  await assertNoPoll();
  await page.evaluate(() => window.show(null, 1, "done"));
  await page.getByText("Recent comments · submission boundary unknown").click();
  await page.getByText("Message 1").waitFor();
  assert.equal(await page.locator(".task-comment").count(), 2);
  console.log("Review comment boundary and shared evidence expansion passed.");
}).catch(error => { console.error(error); process.exitCode = 1; });
