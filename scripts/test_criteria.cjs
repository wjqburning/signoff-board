const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  import { createRoot } from "react-dom/client";
  import { LocaleProvider } from "/src/i18n.tsx";
  import { DraftProvider, DraftSlot } from "/src/drafts.tsx";
  import { TaskEditor } from "/src/task-editor.tsx";
  import "/src/styles.css";
  const root = createRoot(document.getElementById("root"));
  const task = { id: 42, edit_revision: 3, title: "Review", status: "in_review", agent: "Agent",
    context: {}, criteria: ["[test] new\\nline", "**verify**"] };
  const tool = async (name, args) => {
    if (name === "ui_preview_markdown") {
      const input = '<input type="checkbox" disabled>';
      return { html: '<ul><li>' + input + '重复</li><li>' + input + '重复</li></ul>',
        checklist: [args.source.indexOf("[ ]"), args.source.lastIndexOf("[ ]")].map(
          offset => ({offset, checked:"[x]", unchecked:"[ ]"})) };
    }
    if (name === "ui_task_templates") {
      if (args.action.kind === "save") window.template = args.action.draft;
      return { items: window.template ? [{ id: 1, draft: window.template }] : [] };
    }
    if (name === "ui_edit_task") { window.saved = args; return task; }
    throw Error(name);
  };
  window.openEditor = (id, editing) => root.render(<LocaleProvider previous="en">
    <DraftProvider tool={tool} scope="test-criteria" restored={false}>
      <DraftSlot key={id} id={id}>
        <TaskEditor pageId="editor" detail={editing ? { task, raw_description: "", attachments: [] } : null}
          active projects={[]} availableTags={[]} tool={tool} saved={() => {}} onPendingChange={() => {}} />
      </DraftSlot>
    </DraftProvider>
  </LocaleProvider>);
  window.openEditor("task", true);
`, async page => {
  const original = ["[test] new\nline", "**verify**"];
  const rows = page.locator(".criterion-entry textarea");
  const values = () => rows.evaluateAll(elements => elements.map(el => el.value));
  await rows.nth(1).waitFor();
  assert.deepEqual(await values(), original);
  const source = "测试 👋\n\n- [ ] 重复\n- [ ] 重复";
  const description = page.locator('textarea[name="description"]');
  const button = name => page.getByRole("button", { name, exact: true });
  const boxes = page.getByRole("checkbox", {name:"重复"});
  await description.fill(source);
  await button("Preview").click();
  await boxes.first().waitFor();
  await description.evaluate(el => { el.value += " changed"; });
  await boxes.first().click();
  await page.getByText("The draft changed. Preview it again.").waitFor();
  assert.equal(await description.inputValue(), source + " changed");
  await button("Preview").click();
  await boxes.last().click();
  assert.equal(await page.evaluate(() => window.saved), undefined);
  await page.locator("#create-form").evaluate(form => form.requestSubmit());
  await page.waitForFunction(() => window.saved);
  const saved = await page.evaluate(() => window.saved);
  assert.deepEqual(saved.draft.criteria, original);
  assert.equal(saved.expected_revision, 3);
  assert.equal(saved.draft.description, source.replace(/\[ \] 重复$/, "[x] 重复 changed"));
  await page.evaluate(() => window.openEditor("new", false));
  await button("Create task").waitFor();
  await rows.first().fill(original[0]);
  await button("Add criterion").click();
  await rows.nth(1).fill(original[1]);
  assert.deepEqual(await values(), original);
  await description.fill(source);
  await button("Preview").click();
  await boxes.nth(1).click();
  assert.equal(await description.inputValue(), source.replace(/\[ \] 重复$/, "[x] 重复"));
  await boxes.first().focus();
  await page.keyboard.press("Space");
  assert.equal(await description.inputValue(), source.replaceAll("[ ]", "[x]"));
  assert(await boxes.first().evaluate(el => document.activeElement === el));
  await page.keyboard.press("Space");
  assert.equal(await description.inputValue(), source.replace(/\[ \] 重复$/, "[x] 重复"));
  await page.locator(".draft-notice").getByText("Draft saved locally").waitFor();
  await page.reload();
  await rows.nth(1).waitFor();
  await page.evaluate(() => window.openEditor("new", false));
  await button("Create task").waitFor();
  await page.getByText("Local draft restored").waitFor();
  assert.equal(await description.inputValue(), source.replace(/\[ \] 重复$/, "[x] 重复"));
  assert.deepEqual(await values(), original);
  await page.getByText("Task templates", {exact:true}).first().click();
  await page.getByLabel("Template name").fill("Multiline");
  await button("Save description and criteria").click();
  await button("Apply template").waitFor();
  assert.deepEqual(await page.evaluate(() => window.template.criteria), original);
  await button("Split by line").click();
  assert.deepEqual(await values(), ["[test] new", "line", "**verify**"]);
  await button("Apply template").click();
  await button("Replace description and criteria").click();
  assert.deepEqual(await values(), original);
  await button("Remove criterion 1").click();
  assert.deepEqual(await values(), [original[1]]);
  const bulk = Array.from({ length: 20 }, (_, i) => "Step " + (i + 1));
  await rows.first().fill(bulk.join("\n"));
  await button("Split by line").click();
  assert.deepEqual(await values(), bulk);
  assert(await button("Add criterion").isDisabled());
  await rows.first().fill("Step 1\n\n```text\nexample\n```");
  assert(await button("Split by line").isDisabled());
  assert.equal(await rows.count(), 20);
  await page.setViewportSize({ width: 360, height: 680 });
  assert(await page.locator(".criteria-editor").evaluate(el => el.scrollWidth <= el.clientWidth));
  console.log("Checklist edits, stale previews, multiline criteria, review edits, draft restoration, templates and 20-item boundary passed.");
}).catch(error => { console.error(error); process.exitCode = 1; });
