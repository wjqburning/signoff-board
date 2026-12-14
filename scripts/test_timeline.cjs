// Run directly with Node 22.18+ (native TypeScript stripping).
const assert = require("node:assert/strict");
const { appendPage, refreshPage, timeline } = require("../frontend/src/task-timeline.ts");

function records(count, interval) {
  return Array.from({ length: count }, (_, i) => ({
    id: count - i,
    created_at: new Date(Math.floor((count - i) / 2) * interval).toISOString(),
  }));
}

function page(rows, start, size) {
  const items = rows.slice(start, start + size);
  return { items, next_before_id: start + size < rows.length ? items.at(-1).id : null };
}

const rows = { comments: records(111, 2), edits: records(33, 4), events: records(128, 1) };
const sizes = { comments: 10, edits: 10, events: 50 };
const sources = Object.keys(rows);
const expected = sources.flatMap(source => rows[source].map(item => ({ source, item })))
  .sort((a, b) => Date.parse(b.item.created_at) - Date.parse(a.item.created_at));

for (const filter of ["all", ...sources]) {
  const streams = Object.fromEntries(sources.map(s => [s, page(rows[s], 0, sizes[s])]));
  const wanted = filter === "all" ? expected : expected.filter(e => e.source === filter);
  let shown = 0;
  for (;;) {
    const { items, more } = timeline(streams, filter);
    assert(items.length > shown, "pagination must advance");
    assert.deepEqual(items, wanted.slice(0, items.length), "every page must be a contiguous prefix");
    shown = items.length;
    if (!more) break;
    const current = streams[more];
    streams[more] = appendPage(current, page(rows[more], current.items.length, sizes[more]));
  }
  assert.equal(shown, wanted.length);
}

const loaded = page(rows.comments, 2, 30);
const fresh = page(rows.comments, 0, 10);
assert.deepEqual(refreshPage(loaded, fresh), page(rows.comments, 0, 32));
assert.deepEqual(refreshPage(page(rows.comments, 15, 20), fresh), fresh, "do not skip over unseen rows");
assert.deepEqual(refreshPage(undefined, fresh), fresh);
const empty = page([], 0, 10);
assert.deepEqual(refreshPage(loaded, empty), empty);
assert.deepEqual(timeline({ events: empty, comments: empty, edits: empty }, "all"), { items: [], more: null });
console.log("Task timeline ordering, pagination, filters and refresh passed");
