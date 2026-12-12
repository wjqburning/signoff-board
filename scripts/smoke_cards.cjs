// Optional local regression test. Requires Chrome and a resolvable Playwright installation.
// The browser host is simulated. Tool calls use the real MCP binary and a temporary board.
const { chromium } = require("playwright");
const { spawn } = require("node:child_process");
const { createInterface } = require("node:readline");
const { mkdtempSync, rmSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { join } = require("node:path");
const assert = require("node:assert/strict");
const { randomUUID } = require("node:crypto");

async function smoke() {
  const dir = mkdtempSync(join(tmpdir(), "signoff-cards-"));
  const env = { ...process.env, SIGNOFF_BOARD_DB: join(dir, "scratch.db") };
  delete env.SIGNOFF_BOARD_UI_SOURCE;
  const server = spawn(process.argv[2] || "target/debug/signoff-mcp", [], {env, stdio: ["pipe", "pipe", "inherit"]});
  const calls = new Map();
  let seq = 0;
  let browser;
  createInterface({ input: server.stdout }).on("line", line => {
    const response = JSON.parse(line);
    if (!calls.has(response.id)) throw new Error("Unexpected MCP response: " + line);
    const { resolve, reject } = calls.get(response.id);
    calls.delete(response.id);
    if (response.error) reject(new Error(response.error.message));
    else resolve(response.result);
  });
  server.on("exit", code => {
    for (const { reject } of calls.values()) reject(new Error("MCP exited with code " + code));
  });
  function request(method, params) {
    const id = ++seq;
    return new Promise((resolve, reject) => {
      calls.set(id, {resolve, reject});
      server.stdin.write(JSON.stringify({jsonrpc:"2.0", id, method, params})+"\n");
    });
  }
  async function call(name, args) {
    const reply = await request("tools/call", {name, arguments: args});
    assert(!reply.isError, JSON.stringify(reply.content));
    return reply.structuredContent;
  }
  try {
    await request("initialize", {protocolVersion: "2025-11-25", capabilities: {}, clientInfo: {name: "inline-smoke", version: "1"}});
    server.stdin.write('{"jsonrpc": "2.0", "method": "notifications/initialized"}\n');
    const html = (await request("resources/read", {uri: "ui://signoff-board/card.html"})).contents[0].text;
    const project = await call("create_project", {name: "Example"});
    const date = "2028-03-05";
    const create = (title, status) => call("create_task", {title, description: "**Bold** description", project_id: project.id,
      request_id: randomUUID(), criteria: ["Pass the test"], placement: {status, priority: "high", planned_date: date}});
    const task = await create("My first task", "planned");
    const ready = await create("Review demo", "ready");
    const defect = await call("report_defect", {
      request_id: randomUUID(), agent: "Smoke",
      draft: { title: "Broken navigation", description: "Steps to reproduce", project_id: project.id },
    });
    const errors = [], invoked = [];
    browser = await chromium.launch({channel: "chrome", headless: true});
    const page = await browser.newPage({viewport: {width: 360, height: 750}, locale: "en-US"});
    page.setDefaultTimeout(10000);
    page.on("pageerror", err => errors.push(String(err)));
    page.on("console", msg => {if (msg.type() === "error")errors.push(msg.text())});
    await page.exposeFunction("invokeTool", params => { invoked.push(params.name); return request("tools/call", params); });
    const host = `<!doctype html><style>body{margin: 0}iframe{width: 100%;border: none;}</style>
      <script>
      window.addEventListener("message", async ({data, source}) => {
        const send = obj => source.postMessage({jsonrpc:"2.0", ...obj}, "*");
        if (data.method === "ui/initialize") send({id: data.id, result: {hostContext: {theme: "light"}}});
        if (data.method === "ui/notifications/initialized") send({method: "ui/notifications/tool-result", params: window.output});
        if (data.method === "ui/notifications/size-changed") document.querySelector("iframe").height = Math.min(800, data.params.height);
        if (data.method === "tools/call") send({id: data.id, result: await window.invokeTool(data.params)});
      });
      </script>`;
    await page.route("**/*", route => {
      const url = new URL(route.request().url());
      if (url.origin !== "http://localhost") return route.abort();
      return route.fulfill({ contentType: "text/html", body: url.pathname === "/widget" ? html : host });
    });
    await page.goto("http://localhost/");
    const frame = page.frameLocator("iframe");
    const button = name => frame.getByRole("button", {name, exact: true});
    const wait = text => frame.getByText(text, {exact: false}).first().waitFor();
    const show = async card => {
      const output = await request("tools/call", {name: "show_card", arguments: {card}});
      assert(!output.isError);
      await page.evaluate(result => {
        window.output = result;
        document.body.replaceChildren(Object.assign(document.createElement("iframe"), {src: "/widget"}));
      }, output);
      await frame.locator(".conversation-card").waitFor().catch(async e => {
        console.error(errors, await frame.locator("body").innerText());
        throw e;
      });
      assert(await frame.locator("body").evaluate(el => el.scrollWidth<=el.clientWidth+1), card.kind+" overflow");
    };
    await show({ kind: "task", id: task.id });
    await button("Start myself").click();
    await button("Mark complete").waitFor();
    await button("Edit task").click();
    await frame.getByLabel("Title", { exact: true }).fill("My edited task");
    await frame.locator('form button[type=submit]').last().click();
    await wait("My edited task");
    await button("Back to card").click();
    await button("Mark complete").click();
    await wait("Done");
    assert.equal((await call("get_task", {task_id: task.id})).task.status, "done");

    await show({kind: "project", id: project.id});
    await button("Project details").click();
    await wait("Review demo");
    await button("Back to card").click();
    await button("Project details").waitFor();
    await show({kind: "plan", date});
    await wait("Review demo");
    await show({kind: "ready"});
    await wait("Review demo");
    await show({kind: "defect", id: defect.id});
    await button("Convert to task").click();
    await frame.getByRole("button", { name: /Open task/ }).click();
    await frame.getByRole("button", { name: /Open defect/ }).click();
    await button("Back to card").click();
    await frame.getByRole("button", { name: /Open task/ }).waitFor();
    assert((await call("get_defect", {defect_id: defect.id})).task_id);

    const verify = async () => {
      const claim = {task_id: ready.id, claim_id: randomUUID()};
      await call("claim_task", {...claim, agent: "Smoke"});
      await call("record_verification", {...claim, request_id: randomUUID(), verification: {
        summary: "**Verification report**", checks: [{criterion: 1, passed: true, evidence: "All checks green"}], references: []}});
    };
    await verify();
    await show({kind: "review", id: ready.id});
    await wait("All checks green");
    await button("Return").click();
    await wait("Enter a return reason");
    assert.equal((await call("get_task", { task_id: ready.id })).task.status, "in_review");
    await frame.locator("textarea").fill("Please cover the edge case");
    await button("Return").click();
    await wait("Ready");
    await verify();
    await button("Refresh").click();
    await wait("A newer verification exists");
    assert.equal(await button("Approve").count(), 0);
    await show({kind: "review", id: ready.id});
    await button("Approve").click();
    await wait("Done");
    assert.equal((await call("get_task", {task_id: ready.id})).task.status, "done");

    for (let n = 0; n < 51; n++) await create("Page task "+n, "ready");
    await show({kind: "ready"});
    await button("Older tasks").click();
    await wait("Page task 0");
    assert.equal(await frame.locator("[data-task-id]").count(), 51);
    const planQuery = {date, period: "planned_today"};
    const first = await call("list_due_tasks", planQuery);
    const second = await call("list_due_tasks", {...planQuery, before_id: first.next_before_id});
    const expected = [...first.items, ...second.items].map(task => task.id);
    assert.equal(expected.length, 51);
    await show({kind: "plan", date});
    await button("More tasks").click();
    await wait("Page task 0");
    assert.deepEqual(await frame.locator("[data-task-id]").evaluateAll(rows => rows.map(row => Number(row.dataset.taskId))), expected);
    await show({kind: "plan", date: "2028-03-06"});
    await wait("No tasks");
    assert.equal(await frame.getByText("Today's plan").count(), 0);
    assert(!invoked.some(name => ["ui_board_revision", "ui_dashboard_snapshot", "ui_board_snapshot"].includes(name)));
    await page.evaluate(() => document.querySelector("iframe").contentWindow.postMessage({
      jsonrpc:"2.0", method: "ui/notifications/tool-result", params: {structuredContent: {card: {kind: "task", id: 1}}}
    }, "*"));
    await wait("No tasks");
    await page.evaluate(() => {window.output = {structuredContent: {card: {kind: "review", id: 1}}};
      document.body.replaceChildren(Object.assign(document.createElement("iframe"), {src: "/widget"}));});
    await wait("No card data received");
    assert.equal(await frame.locator(".conversation-card").count(), 0);
    assert.deepEqual(errors, []);
    console.log("Inline card smoke passed");
  } finally {
    await browser?.close();
    server.stdin.end();
    if (server.exitCode === null && !server.signalCode) await new Promise(resolve => server.once("exit", resolve));
    rmSync(dir, {recursive: true});
  }
}
smoke().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
