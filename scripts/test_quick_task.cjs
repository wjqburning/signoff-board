// Source-only tests. Run with Node 22.18+.
const assert = require("node:assert/strict");
const { parseQuickTask } = require("../frontend/src/quick-parse.ts");
const projects = ["Signoff", "Signoff Board", "小程序", "Old", "signoff-board"].map((name, index) =>
  ({ name, id: index + 1, archived: name === "Old" }));
function parse(input, date = "2026-12-13") {
  return parseQuickTask(input, projects, date);
}

assert.deepEqual(parse("明天在 signoff-board 项目中修复登录 #缺陷 #UI 高优先级 周五截止"), {
  title: "修复登录", planned: "2026-12-14", due: "2026-12-18", project: 5, tags: ["缺陷", "UI"], priority: "high",
});
assert.deepEqual(parse("Review #123 @SIGNOFF BOARD tomorrow due next Friday low priority #help-wanted"), {
  title: "Review #123", planned: "2026-12-14", due: "2026-12-18", project: 2, tags: ["help-wanted"], priority: "low",
});
assert.deepEqual(parse("在小程序项目里 调整样式 标签：移动端，UI P1 计划今天 截止到1月2日"), {
  title: "调整样式", planned: "2026-12-13", due: "2027-01-02", project: 3, tags: ["移动端", "UI"], priority: "high",
});
assert.equal(parse("项目：小程序 重构").project, 3);
assert.equal(parse("Fix in Signoff Board").project, 2);
assert.equal(parse("检查后天前端测试").planned, "2026-12-15");
assert.equal(parse("周一前修复").due, "2026-12-14");
assert.equal(parse("周五前完成修复", "2026-12-18").due, "2026-12-18");
assert.equal(parse("本周五回顾").planned, "2026-12-11");
assert.equal(parse("下周一整理", "2026-12-14").planned, "2026-12-21");
assert.equal(parse("Fix tomorrow", "2026-12-31").planned, "2027-01-01");
assert.equal(parse("发布 2天后", "2028-02-27").planned, "2028-02-29");
assert.equal(parse("发布 2028/2/29截止").due, "2028-02-29");
assert.equal(parse("due 2027-03-10 Release").due, "2027-03-10");
assert.equal(parse("修复 2027-02-29 失败").title, "修复 2027-02-29 失败");
assert.equal(parse("修复 2027-02-29 失败").planned, "");
assert.equal(parse("修复 P3").priority, "low");
assert.equal(parse("修复 紧急").priority, "high");
assert.equal(parse("明天 后天 修复 P1 P3").title, "后天 修复 P3");
for (const title of ["@Unknown Fix", "@Signoff-Web Fix", "@Old Fix", "email a@signoff.com",
  "Fix #123 in v1.2.0", "https://example.com/2026-12-15#frag", "Check `tomorrow #tag @signoff`"]) {
  assert.deepEqual(parse(title), { title, project: null, tags: [], priority: "normal", planned: "", due: "" });
}
console.log("Quick task parsing passed");
