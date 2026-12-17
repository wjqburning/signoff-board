const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  import { createRoot } from "react-dom/client";
  import { LocaleProvider } from "/src/i18n.tsx";
  import { Markdown } from "/src/markdown.tsx";
  import { MarkdownField } from "/src/markdown-field.tsx";
  import { MarkdownChanges } from "/src/markdown-diff.tsx";
  import { RequirementsSnapshot } from "/src/task-verification.tsx";
  import { EditRecord } from "/src/edit-history.tsx";
  import "/src/styles.css";

  const table = '<table><thead><tr><th>Task</th><th>Cost</th></tr></thead><tbody>' +
    ['<strong>Test 10</strong>', 'Test 2', '检查 🐈', 'Test 1', 'Empty'].map((name, i) =>
      '<tr><td>'+name+'</td><td>'+["10.5","2","-1","2",""][i]+'</td></tr>').join("") + '</tbody></table>';
  const before = "same\\n**旧**\\nsame";
  const after = "same\\n<script>bad</script>🐈\\nsame";
  const detail = {raw_description:after, task:{criteria:["a\\nb","new"]}};
  const original = {title:"Test",description:before,criteria:["a\\nb","old"]};
  const root = createRoot(document.getElementById("root"));
  window.submits = 0;
  window.edits = 0;
  root.render(<LocaleProvider previous="en">
    <form onSubmit={e=>{e.preventDefault(); window.submits++}} onInput={()=>window.edits++}>
      <MarkdownField label="Draft" name="body" defaultValue="Unchanged draft" maxLength={16000}
        tool={async()=>({html:table,checklist:[]})} openLink={()=>{}}/>
    </form>
    <div id="other"><Markdown html={table}/></div>
    <EditRecord edit={{actor:"Human",created_at:"2026-12-01",id:1,changes:[
      {field:"description",before,after}, {field:"priority",before:"normal",after:"high"}
    ]}}/>
    <RequirementsSnapshot detail={detail} event={{execution_snapshot:original}}/>
    <RequirementsSnapshot detail={detail} event={{verification_criteria:original.criteria}}/>
    <div id="same"><MarkdownChanges before={before} after={before}/></div>
    <div id="large"><MarkdownChanges before={"old\\n".repeat(600)} after={"new\\n".repeat(600)}/></div>
  </LocaleProvider>);
`, async page => {
  await page.setViewportSize({width:350,height:790});
  await page.getByRole("button",{name:"Preview",exact:true}).click();
  const form = page.locator("form");
  const sort = form.getByRole("button",{name:"Sort by Cost"});
  const visible = () => form.locator("tbody tr:visible td:first-child").allTextContents();
  const original = ["Test 10","Test 2","检查 🐈","Test 1","Empty"];
  await sort.press("Enter");
  assert.deepEqual(await visible(),["检查 🐈","Test 2","Test 1","Test 10","Empty"]);
  assert.equal(await form.locator("th").last().getAttribute("aria-sort"),"ascending");
  await sort.click();
  assert.deepEqual(await visible(),["Test 10","Test 2","Test 1","检查 🐈","Empty"]);
  await sort.click();
  assert.deepEqual(await visible(),original);
  const filter = form.getByRole("searchbox");
  await filter.fill("tEsT");
  await filter.press("Enter");
  await form.getByRole("button",{name:"Sort by Task"}).click();
  assert.deepEqual(await visible(),["Test 1","Test 2","Test 10"]);
  await filter.fill("🐈");
  assert.deepEqual(await visible(),["检查 🐈"]);
  await filter.fill("missing");
  assert.equal(await form.locator("output").textContent(),"0 of 5 rows");
  assert.deepEqual(await page.locator("#other tbody tr:visible td:first-child").allTextContents(),original);
  await form.getByRole("button",{name:"Reset table"}).click();
  assert.deepEqual(await visible(),original);
  assert.equal(await form.locator("td strong").textContent(),"Test 10");
  assert.deepEqual(await page.evaluate(()=>[window.submits,window.edits]),[0,0]);
  await form.getByRole("button",{name:"Edit",exact:true}).click();
  assert.equal(await form.locator("textarea").inputValue(),"Unchanged draft");

  const edit = page.locator(".edit-change .md-compare");
  assert.equal(await edit.count(),1);
  await edit.locator("summary").click();
  assert.equal(await edit.locator("pre.md-removed").textContent(),"− **旧**");
  assert.equal(await edit.locator("pre.md-added").textContent(),"+ <script>bad</script>🐈");
  assert.equal(await edit.locator("script").count(),0);
  await edit.getByRole("button",{name:"Show unchanged lines"}).click();
  assert.equal(await edit.locator("pre").count(),4);
  const snapshots = page.locator(".verification-snapshot");
  await snapshots.first().locator("> summary").click();
  await snapshots.first().getByText("Compare with current criteria").click();
  assert.equal(await snapshots.first().locator("pre.md-added").textContent(),"+ 2. new");
  assert.equal(await snapshots.last().locator(".md-compare").count(),1);
  assert.match(await page.locator("#same").textContent(),/unchanged/);
  assert.equal(await page.locator("#large pre").count(),2);
  assert(await page.evaluate(()=>document.documentElement.scrollWidth <= innerWidth));
  console.log("Markdown table ordering, filtering, draft isolation and source comparisons passed.");
}).catch(error=>{console.error(error);process.exitCode=1;});
