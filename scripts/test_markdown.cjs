const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  import { createRoot } from "react-dom/client";
  import { LocaleProvider, useI18n } from "/src/i18n.tsx";
  import { Markdown } from "/src/controls.tsx";
  import { DraftProvider } from "/src/drafts.tsx";
  import { RepairDecision } from "/src/defects.tsx";
  import { AgentProgress } from "/src/agent-activity.tsx";
  import "/src/styles.css";
  const root = createRoot(document.getElementById("root"));
  const blocks = ["note","tip","important","warning","caution"].map(kind =>
    '<blockquote class="markdown-alert-' + kind + '"><p>Example</p></blockquote>').join("");
  const tree = '<ul><li><input disabled type="checkbox" checked>Parent<ul><li><input disabled type="checkbox">Keyboard</li></ul></li></ul>';
  const note = '<p>Overview</p>' + blocks + tree + '<ul><li><input disabled type="checkbox" checked>Finished</li></ul>';
  function Fixture({ id, done }) {
    const { selectLanguage } = useI18n();
    window.selectLanguage = selectLanguage;
    const progress = { id, kind:"progress", note, checklist: {
      total:3, completed:done ? 3 : 2, unfinished_html:done ? "" : tree
    }};
    const detail = { active_claim_event_id:1, events:{items:[progress]},
      agent_activity:{ event_id:id, kind:"progress", state:"running", quiet_at:null, created_at:"2026-12-10T12:00:00Z" } };
    if (!done) return <AgentProgress detail={detail}/>;
    const report = '<h1>Report</h1><p>Proof<sup class="footnote-reference"><a href="#sb-note-1">1</a></sup></p>' +
      '<h1>Details</h1><div id="sb-note-1" class="footnote-definition"><p>Local note</p></div>';
    return <>
      <AgentProgress detail={{...detail, handoff_summary: {agent:"Writer", comment_id: 12, revision: 3,
        created_at:"2026-12-10T12:00:00Z", needs_review:true, body:"<strong>Recheck the run</strong>"}}} />
      <div id="first"><Markdown html={report}/></div>
      <div id="second"><Markdown html={report}/></div>
      <Markdown html={'<p><a href="signoff://task/55">Local task</a></p><pre><code class="language-mermaid">graph LR\\nA-->B</code></pre>'} />
    </>;
  }
  window.show = (id, done = false) => root.render(<LocaleProvider previous="zh-CN"><Fixture id={id} done={done}/></LocaleProvider>);
  window.showRepair = status => {
    const preview = async (name, args) => {
      if (name !== "ui_preview_markdown" || args.source !== "**Still broken**") throw Error(name);
      return {html: "<p><strong>Still broken</strong></p>", checklist: []};
    };
    window.repair = null;
    root.render(<LocaleProvider previous="en">
      <DraftProvider tool={preview} scope="test-repair" restored={false}>
        <RepairDecision key={status} defect={{id: status === "closed" ? 1 : 2, status, edit_revision: 1}}
          tool={preview} openLink={async () => {}} pending={false} onAction={action => window.repair = action} />
      </DraftProvider>
    </LocaleProvider>);
  };
  window.show(2);
`, async page => {
  await page.setViewportSize({width:340,height:780});
  const note = page.locator(".agent-progress");
  const headings = note.locator(".markdown-alert-heading");
  const filter = note.getByRole("button", {name:"只看未完成"});
  await note.getByText("执行清单 2/3").waitFor();
  assert.deepEqual(await headings.evaluateAll(nodes => nodes.map(n => n.lastChild.textContent)),
    ["说明", "提示", "重要事项", "警告", "注意事项"]);
  assert.equal(await note.getByRole("alert").count(), 0);
  assert(await note.evaluate(el => el.scrollWidth <= el.clientWidth));
  await filter.focus();
  await page.keyboard.press("Space");
  await note.getByText("Overview").waitFor({state:"hidden"});
  assert.equal(await filter.getAttribute("aria-pressed"), "true");
  assert.match(await note.innerText(), /Parent[\s\S]*Keyboard/);
  assert.doesNotMatch(await note.innerText(), /Finished/);
  assert.equal(await note.locator("input:disabled").count(), 2);
  await filter.click();
  await note.getByText("Finished").waitFor();
  await filter.click();
  await page.evaluate(() => window.show(3));
  await note.getByText("Overview").waitFor();
  assert.equal(await filter.getAttribute("aria-pressed"), "false");
  await page.evaluate(() => window.selectLanguage("en"));
  await note.getByText("Steps 2/3").waitFor();
  assert.deepEqual(await headings.evaluateAll(nodes => nodes.map(n => n.lastChild.textContent)),
    ["Note","Tip","Important","Warning","Caution"]);
  await page.evaluate(() => window.show(4, true));
  await note.getByText("Steps 3/3").waitFor();
  assert.equal(await note.getByRole("button").count(), 0);
  await page.getByText(/The task changed after this handoff/).waitFor();
  await page.getByText("Agent handoff · revision 3").waitFor();
  const first = page.locator("#first"), second = page.locator("#second");
  for (const card of [first, second]) await card.getByRole("button", {name:"Toggle section Details"}).click();
  const ref = second.getByRole("button", {name:"Footnote 1"});
  await ref.press("Enter");
  await second.getByText("Local note").waitFor();
  assert.equal(await first.getByText("Local note").isVisible(), false);
  await second.getByRole("button", {name:"Back to citation"}).click();
  assert(await ref.evaluate(element => document.activeElement === element));
  await page.getByText("Local task").waitFor();
  assert.equal(await page.locator('a[href^="signoff://"]').count(), 0);
  await page.getByText("This host could not load the offline renderer.").waitFor();
  await page.locator(".md-diagram pre").getByText(/A-->B/).waitFor();
  for (const [status, kind] of [["awaiting_verification", "return"], ["closed", "reopen"]]) {
    await page.evaluate(s => window.showRepair(s), status);
    await page.locator("summary").filter({hasText: status === "closed" ? "Reopen defect" : "Verification failed"}).click();
    const form = page.locator(".defect-return");
    await form.locator('textarea[name="reason"]').fill("**Still broken**");
    await form.getByRole("button", {name: "Preview"}).click();
    await form.locator("strong").filter({hasText: "Still broken"}).waitFor();
    await form.locator('button[type="submit"]').click();
    assert.deepEqual(await page.evaluate(() => window.repair), {kind, reason: "**Still broken**"});
  }
  console.log("Checklist filtering, refresh, keyboard, narrow layout, localized alerts and repair previews passed.");
}).catch(error => { console.error(error); process.exitCode = 1; });
