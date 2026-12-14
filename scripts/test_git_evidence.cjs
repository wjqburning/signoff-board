// Run directly with Node 22.18+ (native TypeScript stripping).
const assert = require("node:assert/strict");
const { gitEvidenceLabel } = require("../frontend/src/contract.ts");

function label(included, equivalent, differing_files, contains_head = false, commits = 2, files = 2) {
  return gitEvidenceLabel({ commits, files }, { included, equivalent, differing_files, contains_head });
}

assert.equal(label(2, 0, 2, true), "Result commit in history"); // e.g. reverted
assert.equal(label(2, 0, 1), "All original commits in history");
assert.equal(label(1, 1, 0), "Equivalent patches found");
assert.equal(label(0, 1, 1), "Partial commit match");
assert.equal(label(0, 0, 0), "Paths match · verify manually"); // possible squash
assert.equal(label(0, 0, 1), "No matching commits found");
assert.equal(label(0, 0, 0, false, 0, 0), "No matching commits found");
