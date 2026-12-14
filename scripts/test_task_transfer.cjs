// Settings exercises real file selection and the shared app-only transport contract.
const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  import { createRoot } from "react-dom/client";
  import { LocaleProvider } from "/src/i18n.tsx";
  import { TaskTransfer } from "/src/task-transfer.tsx";
  import "/src/styles.css";
  const root = createRoot(document.getElementById("root"));
  window.calls = [];
  const tool = async (name, { action }) => {
    if (name !== "ui_task_transfer") throw Error(name);
    window.calls.push(action);
    if (action.kind === "export") return { kind: "exported", count: 11, name: "signoff-tasks.csv", next_after_id: action.after_id ? null : 11 };
    if (action.kind === "preview") return { kind: "preview", token: "preview-1",
      rows: Array.from({length:11}, (_,i) => ({
        title:"Task " + (i+1), priority:"high", planned_date:"2026-12-14", project:"Demo", duplicate:i===0
      })) };
    if (window.stale) throw Error("The import preview changed. Preview the file again.");
    return { kind: "imported", count: 10, skipped: 1 };
  };
  root.render(<LocaleProvider previous="zh-CN">
    <TaskTransfer projects={[{ id: 4, name:"Demo", archived:false }]} tool={tool}
      onPendingChange={busy => window.busy = busy} onImported={async () => { window.updated = true; }} />
  </LocaleProvider>);
`, async page => {
  const click = name => page.getByRole("button", { name, exact: true }).click();
  const calls = () => page.evaluate(() => window.calls);
  await page.getByRole("combobox", {name:"导出格式"}).click();
  await page.getByRole("option", {name:"CSV"}).click();
  await page.getByLabel("包含已归档任务").check();
  await click("导出任务");
  await page.getByText(/signoff-tasks.csv/).waitFor();
  assert.deepEqual((await calls())[0], {kind:"export", format:"csv", project_id:null, include_archived:true});
  await click("导出下一批");
  await page.getByRole("button", {name:"导出任务", exact:true}).waitFor();
  assert.equal((await calls())[1].after_id, 11);
  await click("导入");
  const input = page.locator("input[type=file]");
  await input.setInputFiles({ name:"invalid.md", mimeType:"text/markdown", buffer:Buffer.from([0xff]) });
  await click("预览导入");
  await page.getByRole("alert").filter({hasText:"UTF-8"}).waitFor();
  assert.equal((await calls()).length,2);
  const text = "- [ ] 中文";
  await input.setInputFiles({ name:"tasks.md", mimeType:"text/markdown", buffer:Buffer.from(text) });
  await click("预览导入");
  await page.getByText("重复，跳过").waitFor();
  await click("下一页");
  await page.getByText("Task 11",{exact:true}).waitFor();
  await click("取消");
  assert.deepEqual((await calls()).map(call => call.kind),["export","export","preview"]);
  await page.getByRole("combobox", {name:"导入到"}).click();
  await page.getByRole("option", {name:"Demo"}).click();
  await click("预览导入");
  await page.getByText("重复，跳过").waitFor();
  for (const width of [1440, 880, 390]) {
    await page.setViewportSize({width,height:840});
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  }
  await page.evaluate(() => window.stale = true);
  await click("确认导入");
  await page.getByText("导入预览已变化，请重新预览文件。").waitFor();
  assert.equal(await page.getByText("确认导入").count(),0);
  await page.evaluate(() => window.stale = false);
  await click("预览导入");
  await click("确认导入");
  await page.getByText(/已新建 10 个待规划任务/).waitFor();
  assert.deepEqual((await calls()).at(-1),{kind:"import",token:"preview-1",file:{text,format:"markdown",destination:{project:4}}});
  assert(await page.evaluate(() => window.updated && !window.busy));
  console.log("Task export, import file validation, preview, paging, cancel, stale preview and confirm passed.");
}).catch(error => { console.error(error); process.exitCode = 1; });
