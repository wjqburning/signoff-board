// Source-only browser regression. Chrome runs the real board with an isolated tool fixture.
const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  document.getElementById("root").className = "";
  const task = { id: 7, title: "Fix calendar layout", status: "planned", priority: "normal",
    agent: null, tags: [], edit_revision: 3, planned_date: "2028-02-13", due_date: "2028-02-17" };
  window.writes = [];
  window.registerSignoffBoard = mount => {
    window.board = mount({
      root: document.querySelector("#root"), draftScope: "test-calendar",
      previousView: { scope: "calendar", language: "zh-CN", calendar: { date: task.planned_date, pages: 1 } },
      async tool(name, args) {
        if (name === "ui_board_snapshot") {
          const lanes = ["planned", "ready"].map(status => ({
            status, page: { items: task.status === status ? [{ ...task }] : [], next_before_id: null },
          }));
          return { lanes, projects: [], tags: [], agents: [], pending: { inbox: 0, review: 0, defects: 0 } };
        }
        if (name === "ui_calendar_snapshot") {
          const dates = [...new Set([task.planned_date, task.due_date])];
          const marker = { id: task.id, edit_revision: task.edit_revision, title: task.title, count: 1 };
          const days = dates.filter(date => date.slice(0, 7) === args.date.slice(0, 7)).map(date => ({
            date, planned: date === task.planned_date ? marker : null, due: date === task.due_date ? marker : null,
          }));
          return { days, projects: [], tags: [], agents: [], pending: { inbox: 0, review: 0, defects: 0 },
            page: { items: dates.includes(args.date) ? [{ ...task }] : [], next_before_id: null } };
        }
        window.writes.push({ name, args });
        if (name === "ui_set_today_plan") task.planned_date = args.date;
        else if (name === "ui_edit_task_card") task.due_date = args.changes.due_date;
        else if (name === "ui_plan") task.status = args.action.target;
        else throw Error("Unexpected write " + name);
        task.edit_revision++;
        return { ...task };
      },
    });
  };
  await import("/src/main.tsx");
  await window.board.refresh();
`, async page => {
  const checkLegend = async () => {
    const labels = page.locator(".month-legend [data-field]");
    await labels.first().waitFor();
    assert.deepEqual(await labels.allTextContents(), ["计划执行日期", "截止日期"]);
    for (const label of await labels.all()) {
      assert(await label.evaluate(el => {
        const style = getComputedStyle(el);
        return style.whiteSpace === "nowrap" && el.clientHeight <= Math.ceil(parseFloat(style.lineHeight))
          && el.scrollWidth <= el.clientWidth;
      }), "Calendar legend labels must fit on a single line");
    }
  };
  await page.setViewportSize({ width: 1250, height: 950 });
  await checkLegend();
  const writes = () => page.evaluate(() => window.writes);
  const planned = page.locator('.month-grid [data-field="planned_date"]');
  const due = page.locator('.calendar-dates [data-field="due_date"]');
  const cell = date => page.locator('.month-cell[data-date="' + date + '"]');
  await planned.dragTo(cell("2028-02-17"));
  await cell("2028-02-17").locator('[data-field="planned_date"]').waitFor();
  assert.equal(await page.locator(".lane .card").count(), 1);
  assert.deepEqual(await writes(), [{ name: "ui_set_today_plan",
    args: { task_id: 7, expected_revision: 3, date: "2028-02-17", planned: true } }]);
  await due.dragTo(cell("2028-02-29"));
  await cell("2028-02-29").locator('[data-field="due_date"]').waitFor();
  assert.deepEqual((await writes())[1], { name: "ui_edit_task_card",
    args: { task_id: 7, expected_revision: 4, changes: { due_date: "2028-02-29" } } });
  await planned.dragTo(cell("2028-02-17"));
  await planned.dragTo(page.locator(".month-header"));
  await planned.hover();
  await page.mouse.down();
  await cell("2028-02-09").hover();
  await page.keyboard.press("Escape");
  await page.mouse.up();
  assert.equal((await writes()).length, 2);
  await planned.click();
  await page.locator('.calendar-dates [data-field="planned_date"]').click();
  await page.locator('.calendar-edit input').fill("2028-03-02");
  await page.locator('.calendar-edit [type="submit"]').click();
  await cell("2028-03-02").locator('[data-field="planned_date"]').waitFor();
  assert.equal((await writes())[2].args.expected_revision, 5);
  assert.equal(await due.getAttribute("data-from"), "2028-02-29");
  await page.setViewportSize({ width: 390, height: 850 });
  await checkLegend();
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await page.setViewportSize({ width: 1250, height: 950 });
  await page.locator("#toggle-board").click();
  const ready = page.locator('.lane[data-status="ready"]');
  await page.locator('.lane[data-status="planned"] .card').dragTo(ready);
  await ready.locator(".card").waitFor();
  assert.deepEqual((await writes())[3], { name: "ui_plan", args: { action: {
    kind: "move", task_id: 7, expected_revision: 6, target: "ready", before_id: null,
  } } });
  console.log("Calendar drag, cancellation, date editor, narrow layout and board drag passed.");
}).catch(error => { console.error(error); process.exitCode = 1; });
