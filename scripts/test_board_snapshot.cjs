const assert = require("node:assert/strict");
const { readBoardSnapshot, appendColumnPage } = require("../frontend/src/board-snapshot.ts");

async function test() {
  const date = "2028-02-14";
  const filters = { query: "fix", project_id: 1, agent: null, tag: "ui" };
  const page = { items: [{ id: 3 }, { id: 2 }], next_before_id: 2 };
  const query = {
    date, filters, status: null, dashboard: {}, calendar: { date: "2028-02-17", pages: 4 },
    today: { planned_today: 2 }, week: { [date]: 3 },
    lanes: { board: { ready: 2 }, archive: { done: 3 }, inbox: { planned: 4 } },
  };
  for (const [scope, status] of [["board", "ready"], ["archive", "done"], ["inbox", "planned"]]) {
    const snapshot = await readBoardSnapshot(async (name, args) => {
      assert.equal(name, "ui_board_snapshot");
      assert.deepEqual(args, { filters, status: null, scope, lane_pages: query.lanes[scope] });
      return { lanes: [{ status, page }] };
    }, { ...query, scope });
    const column = snapshot.columns[0];
    assert.deepEqual(column, { kind: "lane", key: status, page });
    const next = { items: [{ id: 3 }, { id: 1 }], next_before_id: null };
    const appended = appendColumnPage(snapshot, column, 2, next);
    assert.deepEqual(appended.columns[0].page.items.map(task => task.id), [3, 2, 1]);
    assert.deepEqual(appendColumnPage(appended, column, 2, next), appended);
    const card = { kind: "list", column };
    assert.deepEqual(appendColumnPage({ card }, column, 2, next).card.column, appended.columns[0]);
  }
  for (const scope of ["today", "week", "calendar"]) {
    const snapshot = await readBoardSnapshot(async (name, args) => {
      assert.equal(name, "ui_" + scope + "_snapshot");
      assert.deepEqual(args, scope === "calendar" ? { ...query.calendar, filters } :
        { date, filters, pages: query[scope] });
      if (scope === "calendar") return { days: [], page };
      return { lanes: [scope === "week" ? { date, page } : { period: "planned_today", page }] };
    }, { ...query, scope });
    assert.deepEqual(snapshot.columns, [scope === "today" ? { kind: "lane", key: "planned_today", page } :
      { kind: "date", key: scope === "week" ? date : query.calendar.date, page }]);
  }
  const dashboard = { queue: { kind: "review", project_id: null, page: 2 } };
  const after = { attention: false, kind: "review", id: 7 };
  const snapshot = await readBoardSnapshot(async (name, args) => {
    assert.equal(name, "ui_dashboard_snapshot");
    assert.deepEqual(args, { date, pages: { queue: { ...dashboard.queue, after } } });
    return { inbox_count: 4, review: { total: 5 }, defects: { total: 6 } };
  }, { ...query, scope: "dashboard", dashboard, after });
  assert.deepEqual(snapshot.pending, { inbox: 4, review: 5, defects: 6 });
  console.log("Board snapshots, paging, stale cursors and card deduplication passed.");
}
test().catch(error => { console.error(error); process.exitCode = 1; });
