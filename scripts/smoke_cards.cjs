// Run through the shared frontend test entry with Chrome and the packaged MCP binary.
// The browser host is simulated. Tool calls use the real MCP binary and a temporary board.
const { launchChrome } = require("./browser.cjs");
const { spawn, execFileSync } = require("node:child_process");
const { createInterface } = require("node:readline");
const { mkdtempSync, readFileSync, rmSync, writeFileSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { join } = require("node:path");
const assert = require("node:assert/strict");
const { createHmac, randomUUID } = require("node:crypto");

async function smoke() {
  const dir = mkdtempSync(join(tmpdir(), "signoff-cards-"));
  const database = join(dir, "scratch.db");
  const calls = new Map();
  let seq = 0;
  let browser, server, appMeta;
  async function disconnect() {
    if (!server) return;
    server.stdin.end();
    if (server.exitCode === null && !server.signalCode) await new Promise(resolve => server.once("exit", resolve));
  }
  async function connect(db, uiSource = process.argv[3]) {
    await disconnect();
    server = spawn(process.argv[2] || "target/debug/signoff-mcp", [], {
      env: {...process.env, SIGNOFF_BOARD_DB: db, SIGNOFF_BOARD_UI_SOURCE: uiSource},
      stdio: ["pipe", "pipe", "inherit"],
    });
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
      calls.clear();
    });
    await request("initialize", {protocolVersion: "2025-11-25", capabilities: {extensions: {"io.modelcontextprotocol/ui": {}}}, clientInfo: {name: "inline-smoke", version: "1"}});
    server.stdin.write('{"jsonrpc": "2.0", "method": "notifications/initialized"}\n');
    appMeta = (await request("tools/call", {name: "ui_board_source", arguments: {}}))._meta;
  }
  function request(method, params) {
    const id = ++seq;
    return new Promise((resolve, reject) => {
      calls.set(id, {resolve, reject});
      server.stdin.write(JSON.stringify({jsonrpc:"2.0", id, method, params})+"\n");
    });
  }
  async function call(name, args) {
    const params = {name, arguments: args};
    if (name.startsWith("ui_") && name !== "ui_board_source") {
      const payload = JSON.stringify(args ?? {});
      const issued_at = Math.floor(Date.now() / 1000);
      const nonce = randomUUID();
      const signature = createHmac("sha256", appMeta["signoff-board/ui-session"])
        .update([name, issued_at, nonce, payload].join("\n")).digest("base64");
      params.arguments = {payload, issued_at, nonce, signature};
    }
    const reply = await request("tools/call", params);
    assert(!reply.isError, JSON.stringify(reply.content));
    return reply.structuredContent;
  }
  try {
    await connect(database);
    const {tools} = await request("tools/list", {});
    async function readShell(name) {
      const uri = tools.find(tool => tool.name === name)._meta.ui.resourceUri;
      return (await request("resources/read", {uri})).contents[0].text;
    }
    const cardShell = await readShell("show_card");
    const boardShell = await readShell("open_board");
    const repo = join(dir, "test repo");
    const git = (...args) => execFileSync("git", ["-c", "user.name=Smoke", "-c", "user.email=test@example.invalid",
      "-c", "commit.gpgsign=false", "-c", "core.hooksPath=" + join(dir, "empty-hooks"), ...args], {encoding:"utf8"}).trim();
    git("init", "-q", "-b", "release", repo);
    git("-C", repo, "commit", "-qm", "baseline", "--allow-empty");
    const base = git("-C", repo, "rev-parse", "HEAD");
    git("-C", repo, "worktree", "add", "-q", "-b", "feature/demo", join(dir, "branch checkout"), "release");
    // This simulated board host has no elicitation support.
    const project = await call("ui_create_project", {name: "Example", repository: repo, default_branch: "release",
      // Live checks use project defaults. Only the review snapshot reads the saved delivery target.
      target_environments: ["dev", "beta", "release"], environment_branches: {dev: "refs/heads/dev", beta: "origin/integration"}});
    const date = "2028-03-05";
    const review = "https://codeup.aliyun.com/example/repo/merge_requests/7";
    const create = (title, status, context, criteria = ["Pass the test"]) => call("create_task", {title, context, description: "**Bold** description", project_id: project.id,
      request_id: randomUUID(), criteria, placement: {status, priority: "high", planned_date: date}});
    const task = await create("My first task", "planned", {pr_url: review});
    const ready = await create("Review demo", "ready", undefined, ["Pass the test", "Check the output"]);
    const defect = await call("report_defect", {
      request_id: randomUUID(), agent: "Smoke",
      draft: { title: "Broken navigation", description: "Steps to reproduce", project_id: project.id },
    });
    const errors = [], invoked = [];
    browser = await launchChrome();
    const page = await browser.newPage({viewport: {width: 360, height: 750}, locale: "en-US"});
    page.setDefaultTimeout(10000);
    page.on("pageerror", err => errors.push(String(err)));
    page.on("console", msg => {if (msg.type() === "error")errors.push(msg.text())});
    const revisionSources = [];
    await page.exposeFunction("invokeTool", (params, kind) => {
      if (params.name === "ui_board_revision") {
        assert.deepEqual(JSON.parse(params.arguments.payload), kind ? {read_only: true} : {});
        revisionSources.push(kind);
      }
      invoked.push(params.name);
      assert(!JSON.stringify(params).includes(appMeta["signoff-board/ui-session"]));
      return request("tools/call", params);
    });
    const host = `<!doctype html><style>body{margin: 0}iframe{width: 100%;border: none;}</style>
      <script>
      window.addEventListener("message", async ({data, source}) => {
        const send = obj => source.postMessage({jsonrpc:"2.0", ...obj}, "*");
        if (data.method === "ui/initialize") send({id: data.id, result: {hostContext: {theme: "light"}}});
        const frame = source.frameElement;
        if (!frame) return;
        if (data.method === "ui/notifications/initialized") send({method: "ui/notifications/tool-result", params: frame.output ?? window.output});
        if (data.method === "ui/notifications/size-changed") frame.height = Math.min(800, data.params.height);
        if (data.method === "ui/open-link") {
          window.openedLink = data.params.url;
          send({id: data.id, result: {}});
        }
        if (data.method === "tools/call") {
          try {
            // Reproduce a host that forwards results but strips custom request metadata.
            const {name, arguments: args} = data.params;
            const result = await window.invokeTool({name, arguments: args},
              (frame.output ?? window.output)?.structuredContent?.card?.kind);
            if (window.dropMetadata) delete result._meta;
            send({id: data.id, result});
          } catch (error) {
            send({id: data.id, error: {code: -32600, message: error.message}});
          }
        }
      });
      </script>`;
    await page.route("**/*", route => {
      const url = new URL(route.request().url());
      if (url.origin !== "http://localhost") { errors.push("Unexpected network request: " + url.origin); return route.abort(); }
      if (url.pathname === "/desktop") {
        const policy = require("../tauri.conf.json").app.security.csp
          .replace(/(script|style)-src 'self'/g, "$& 'nonce-dGVzdA=='");
        const shell = readFileSync(join(__dirname, "../assets/board-shell.html"), "utf8")
          .replace("__TAURI_SCRIPT_NONCE__", "dGVzdA==").replace('<style id="shell-style"', '<style nonce="dGVzdA==" id="shell-style"');
        return route.fulfill({contentType: "text/html", body: shell, headers: {"Content-Security-Policy": policy}});
      }
      const body = url.pathname === "/widget" ? cardShell : url.pathname === "/board" ? boardShell : host;
      return route.fulfill({contentType: "text/html", body});
    });
    await page.goto("http://localhost/");
    const frame = page.frameLocator("iframe");
    const button = name => frame.getByRole("button", {name, exact: true});
    const wait = text => frame.getByText(text, {exact: false}).first().waitFor();
    const openWidget = (output, src = "/widget") => page.evaluate(({output, src}) => {
      window.output = output;
      document.body.replaceChildren(Object.assign(document.createElement("iframe"), {src}));
    }, {output, src});
    const show = async card => {
      const output = await request("tools/call", {name: "show_card", arguments: {card}});
      assert(!output.isError);
      await openWidget(output);
      await frame.locator(".conversation-card").waitFor().catch(async e => {
        console.error(errors, await frame.locator("body").innerText());
        throw e;
      });
      assert(await frame.locator("body").evaluate(el => el.scrollWidth<=el.clientWidth+1), card.kind+" overflow");
      return output;
    };
    await show({kind: "new_task", sentence: "@Example Review menu #navigation"});
    await button("Preview").click();
    const draftTitle = frame.getByLabel("Title", {exact: true});
    assert.equal(await draftTitle.inputValue(), "Review menu");
    await draftTitle.fill("Corrected draft");
    assert(!invoked.includes("ui_create_task"));
    await button("Create task").click();
    await wait("Corrected draft");
    await button("Refresh").click();
    await button("View details").click();
    await button("Back to card").click();
    await wait("Corrected draft");
    assert.equal(invoked.filter(name => name === "ui_create_task").length, 1);
    await show({ kind: "task", id: task.id });
    const refreshTask = async () => {
      const offset = invoked.length;
      await button("Refresh").click();
      await page.waitForFunction(() => !document.querySelector("iframe").contentDocument
        .querySelector(".conversation-card header button").disabled);
      return invoked.slice(offset);
    };
    const previousMeta = appMeta;
    await connect(database);
    assert.notDeepEqual(appMeta, previousMeta);
    assert.deepEqual(await refreshTask(), ["ui_board_source", "ui_get_task"]);
    assert.equal(await frame.getByRole("alert").count(), 0);
    await page.evaluate(() => { window.dropMetadata = true; });
    assert.deepEqual(await refreshTask(), ["ui_board_source"]);
    await wait("does not forward app metadata");
    await page.evaluate(() => { window.dropMetadata = false; });
    await connect(join(dir, "other.db"));
    assert.deepEqual(await refreshTask(), ["ui_board_source"]);
    await wait("different board");
    await connect(database);
    assert.deepEqual(await refreshTask(), ["ui_board_source", "ui_get_task"]);
    assert.equal(await frame.getByRole("alert").count(), 0);
    console.log("Card reconnection, missing metadata and board isolation passed.");
    await button("View details").click();
    await button("Link branch").click();
    await frame.getByRole("radio", {name:/feature\/demo/}).check();
    await button("Confirm link").click();
    await frame.locator(".git-link").getByText(base, {exact:true}).waitFor();
    assert.equal((await call("get_task", {task_id: task.id})).git_links[0].branch, "feature/demo");
    await frame.getByRole("link", {name:"Open MR / PR", exact:true}).click();
    await page.waitForFunction(url => window.openedLink === url, review);
    assert(!invoked.includes("ui_git_summary"));
    assert(!invoked.includes("ui_check_git_delivery"));
    await button("Check environment branches").click();
    await frame.locator(".git-check").getByRole("alert").filter({hasText:"There are no commits after the linked baseline."}).waitFor();
    if (process.platform === "darwin") {
      for (const label of ["OpenIDEA", "VS Code", "Cursor", "Finder"]) await button(label).waitFor();
    }
    await button("View changes").click();
    const summary = frame.locator(".git-summary");
    await summary.getByText("Worktree clean").waitFor();
    assert.deepEqual(await summary.locator("dd").allTextContents(), ["0", "0", "+0", "−0"]);
    const command = "git diff --no-ext-diff --no-textconv --find-renames "+base+" "+base+" --";
    await summary.evaluate(el => {
      Object.defineProperty(navigator, "clipboard", {configurable: true, value: {
        writeText: async text => { el.dataset.copied = text; },
      }});
    });
    await button("Copy git diff").click();
    await summary.getByText("Command copied").waitFor();
    assert.equal(await summary.getAttribute("data-copied"), command);
    await summary.evaluate(() => { Object.defineProperty(navigator, "clipboard", {value: undefined}); });
    await button("Copy git diff").click();
    assert.equal(await summary.locator(".git-command").innerText(), command);
    await summary.evaluate(() => { delete navigator.clipboard; });
    assert(await summary.evaluate(el => el.scrollWidth <= el.clientWidth+1));
    git("-C", join(dir, "branch checkout"), "switch", "-q", "--detach");
    await button("Refresh summary").click();
    await summary.getByRole("alert").filter({hasText: "Check the task link"}).waitFor();
    assert.equal(await summary.locator("dd").count(), 0);
    git("-C", join(dir, "branch checkout"), "switch", "-q", "feature/demo");
    await button("Unlink").click();
    await button("Confirm unlink").click();
    await frame.locator(".git-link").waitFor({state:"detached"});
    assert.equal(git("-C", repo, "rev-parse", "feature/demo"), base);
    const composer = frame.locator(".comment-form");
    await frame.locator(".timeline-event .quote-button").first().click();
    await composer.locator(".comment-quote").waitFor();
    await composer.locator("textarea[name=body]").fill("**Sample comment**");
    await composer.locator("input[type=file]").setInputFiles({name:"trace.log", mimeType:"text/plain", buffer:Buffer.from("trace")});
    await button("Post comment").click();
    await frame.locator(".task-comment .markdown strong").filter({hasText:"Sample comment"}).waitFor();
    const [posted] = (await call("list_task_comments", {task_id:task.id})).items;
    assert.equal(posted.attachments[0].name, "trace.log");
    assert(posted.reference.target.event);
    await call("add_task_comment", {task_id:task.id, agent:"Smoke", body:"Agent reply",
      request_id:randomUUID(), reference:{comment:posted.id}});
    await button("Back to card").click();
    await button("View details").click();
    await wait("Agent reply");
    const timeline = frame.locator(".activity-timeline");
    const kinds = () => timeline.locator(".timeline-event").evaluateAll(rows => rows.map(row => row.dataset.kind));
    assert.deepEqual(await kinds(), ["comment", "comment", "created"]);
    await timeline.getByText("Agent · Smoke", {exact:true}).waitFor();
    await button("Comments").click();
    assert.deepEqual(await kinds(), ["comment", "comment"]);
    await button("Activity").click();
    assert.deepEqual(await kinds(), ["created"]);
    await button("All activity").click();
    await frame.locator(".task-comment .quote-button").first().click();
    await button("Remove quote").click();
    assert(await frame.locator("body").evaluate(el => el.scrollWidth <= el.clientWidth + 1), "Comment overflow");
    await button("Back to card").click();
    await button("Start myself").click();
    await button("Mark complete").waitFor();
    await button("Edit task").click();
    await frame.getByLabel("Title", { exact: true }).fill("My edited task");
    await frame.locator('form button[type=submit]').last().click();
    await wait("My edited task");
    await button("Edit history").click();
    await timeline.locator('[data-kind="edit"] summary').first().click();
    await timeline.locator("ins").filter({hasText:"My edited task"}).waitFor();
    await button("Back to card").click();
    await button("Mark complete").click();
    await wait("Done");
    assert.equal((await call("get_task", {task_id: task.id})).task.status, "done");

    await button("View details").click();
    await button("Reopen task").click();
    await timeline.locator('[data-kind="reopened"]').waitFor();
    await wait("Agent reply");
    await button("Cancel task").click();
    const reason = frame.locator("#cancel-task-panel textarea[name=reason]");
    await reason.fill("  ");
    await button("Confirm cancellation").click();
    await wait("Cancellation reason is required.");
    await reason.fill("Superseded by **new design**");
    await button("Confirm cancellation").click();
    await frame.locator(".conversation-card .task-status").filter({hasText:"Canceled"}).waitFor();
    await button("View details").click();
    await timeline.locator('[data-kind="canceled"] strong').filter({hasText:"new design"}).waitFor();
    await wait("Agent reply");
    assert.equal(await button("Unarchive task").count(), 0);
    assert.equal(await button("Reopen task").count(), 0);
    assert.equal(await button("Edit task").count(), 0);

    const savedProject = await show({kind: "project", id: project.id});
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

    const duplicate = await call("report_defect", {
      request_id: randomUUID(), agent: "Smoke",
      draft: { title: "Menu fails", description: "Steps to reproduce", project_id: project.id },
    });
    await show({kind: "defect", id: duplicate.id});
    await button("View details").click();
    await frame.getByRole("button", {name: /Broken navigation.*Similar description/}).click();
    await frame.locator(".duplicate-pair").getByText("Broken navigation", {exact: false}).waitFor();
    assert.equal(await frame.locator(".duplicate-pair article").count(), 2);
    const mergeLabel = `Merge #${duplicate.id} into #${defect.id}`;
    await button(mergeLabel).click();
    await button(`Original defect #${defect.id}`).click();
    await wait("Merged reports");
    await frame.getByRole("button", {name: /Menu fails/}).click();
    await button("Undo merge").click();
    await button("Ignore").click();
    await button("Restore to Needs review").waitFor();
    assert.equal((await call("get_defect", {defect_id: defect.id})).merged_count, 0);

    const readyKey = {task_id: ready.id};
    const featurePath = join(dir, "branch checkout");
    writeFileSync(join(featurePath, "feature.txt"), "delivered");
    git("-C", featurePath, "add", "feature.txt");
    git("-C", featurePath, "commit", "-qm", "feature");
    git("-C", repo, "branch", "dev", "feature/demo");
    const checkout = (await call("ui_git_worktrees", readyKey)).items.find(item => item.branch === "feature/demo");
    const revision = (await call("get_task", readyKey)).task.edit_revision;
    await call("ui_plan", {action: {kind: "link_git", ...readyKey, expected_revision: revision,
      repository: repo, worktree: checkout, base_sha: base}});
    const deliveryLink = (await call("get_task", readyKey)).git_links[0];
    const verify = async (includeReport = false) => {
      const claim = {task_id: ready.id, claim_id: randomUUID()};
      await call("claim_task", {...claim, agent: "Smoke"});
      const sent = await call("record_verification", {...claim, request_id: randomUUID(), verification: {
        deliveries: [{link_id: deliveryLink.id, source_branch: checkout.branch, base_sha: base, result_sha: checkout.head,
          suggested_target: "release", feature_commits: [], push_status: "not_pushed", dependencies: [],
          outstanding_issues: ["**Manual smoke pending**"], review_url: review,
          ci: [{name: "CI test", status: "passed", commit: checkout.head, url: "https://ci.example.test/7"}]}],
        summary: "**Verification report**", tests: ["| Suite | Result |\n| --- | --- |\n| UI | Passed |\n| API | **Passed** |"], checks: [{criteria: [1, 2], outcome: "passed", evidence: "All checks green"}], references: []}});
      await call("set_delivery_environment", {claim_id: claim.claim_id, update: {
        ...readyKey, verification_id: sent.latest_verification_id, link_id: deliveryLink.id,
        environment: "dev", expected_revision: 0, state: {
          source_branch: "adapt/dev", target_branch: "dev", target_base_sha: base, push_status: "pushed",
          merge_status: "not_merged", deployment_status: "deployed"
        }
      }});
      if (!includeReport) {
        const batch = await call("patch_delivery_environments", {
          ...claim, verification_id: sent.latest_verification_id, link_id: deliveryLink.id, request_id: randomUUID(),
          updates: [{environment: "dev", expected_revision: 1, changes: {target_base_sha: null},
            evidence: "**Deployment confirmed** · baseline not recorded"}]
        });
        assert.equal(batch.results[0].status, "applied");
      }
      if (includeReport) await call("record_delivery_report", {
        ...claim, verification_id: sent.latest_verification_id, report: {
          kind: "rollback", link_id: deliveryLink.id, request_id: randomUUID(),
          environment: "dev", expected_revision: 1, markdown: "**Rolled back locally** · deployment unknown",
        }
      });
    };
    await verify(true);
    await show({kind: "review", id: ready.id});
    await wait("All checks green");
    assert.equal(await frame.locator(".review-comments").count(), 0);
    await frame.locator(".review-form textarea").fill("Pending draft");
    await call("ui_add_task_comment", {...readyKey, request_id: randomUUID(), body: "**After submission**"});
    await frame.locator(".review-comments summary").filter({hasText: "New comments since submission · 1"}).click();
    await frame.locator(".review-comments strong").filter({hasText: "After submission"}).waitFor();
    assert.equal(await frame.locator(".review-comments .task-comment").count(), 1);
    assert.equal(await frame.locator(".review-form textarea").inputValue(), "Pending draft");
    await frame.locator(".review-form textarea").fill("");
    await button("Show all evidence").click();
    assert(await frame.locator(".review-evidence").evaluate(el => el.scrollHeight <= el.clientHeight + 1));
    await button("Collapse evidence").click();
    assert.equal(await frame.locator('.verification-check[data-outcome="passed"] .check-title-row').count(), 2);
    assert.equal(await frame.locator(".check-evidence").count(), 1);
    await wait("CI reported by the agent · remote status not verified");
    await button("Check commits and CI").click();
    await wait("HEAD matches this round");
    const delivery = frame.locator(".delivery-record");
    await delivery.getByText("feature/demo", {exact:true}).waitFor();
    await delivery.getByText("Not pushed", {exact:true}).waitFor();
    const note = delivery.locator(".delivery-report");
    await note.getByText("Rollback report · dev", {exact:true}).waitFor();
    assert.equal(await note.locator(".markdown").count(), 0);
    await note.locator("summary").click();
    await note.locator(".markdown strong").filter({hasText: "Rolled back locally"}).waitFor();
    assert.equal(await note.getByRole("button").count(), 0);
    assert.equal(await note.locator("code").last().textContent(), base);
    await delivery.getByText("Manual smoke pending", {exact:true}).waitFor();
    await delivery.locator(".markdown strong").filter({hasText:"Manual smoke pending"}).waitFor();
    const tests = frame.locator(".change-summary .markdown table");
    await tests.locator("td strong").filter({hasText:"Passed"}).waitFor();
    await tests.getByRole("button", {name:"Sort by Suite"}).click();
    assert.equal(await tests.locator("td").first().textContent(), "API");
    const toolbar = frame.locator(".change-summary .md-table-tools");
    await toolbar.getByRole("searchbox").fill("ui");
    assert.equal(await tests.locator("tbody tr:visible").count(), 1);
    await toolbar.getByRole("button", {name:"Reset table"}).click();
    assert.equal(await tests.locator("td").first().textContent(), "UI");
    assert(await tests.evaluate(el => el.parentElement.scrollWidth <= el.parentElement.clientWidth+1));
    assert.equal(await delivery.getByRole("link", {name: "Open MR / PR"}).getAttribute("href"), review);
    const environments = delivery.locator(".environment-list > summary");
    const target = delivery.locator(".environment-row");
    assert.equal(await target.count(), 0);
    await environments.click();
    assert.equal(await target.locator("strong").textContent(), "dev");
    for (const label of ["Pushed", "Not merged", "Deployed"]) await target.getByText(label, {exact:true}).waitFor();
    assert.equal(await target.getByRole("button").count(), 0);
    assert(await delivery.evaluate(el => el.scrollWidth <= el.clientWidth+1));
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
    const savedReview = await show({kind: "review", id: ready.id});
    await wait("Recheck commits, dependencies and target");
    await environments.click();
    await target.getByText("Baseline unknown", {exact: true}).first().waitFor();
    await target.locator(".environment-history summary").click();
    await target.locator(".environment-history .markdown strong").filter({hasText:"Deployment confirmed"}).waitFor();
    await target.locator(".environment-history").getByText("Pushed · Not merged · Deployed", {exact:true}).waitFor();
    assert(await target.evaluate(el => el.scrollWidth <= el.clientWidth+1));
    assert.equal(await frame.locator(".delivery-report").count(), 0);
    await button("Approve").click();
    await wait("Done");
    assert.equal((await call("get_task", {task_id: ready.id})).task.status, "done");

    await show({kind: "task", id: ready.id});
    await button("View details").click();
    writeFileSync(join(featurePath, "feature.txt"), "after review");
    git("-C", featurePath, "commit", "-qam", "later change");
    const latestHead = git("-C", featurePath, "rev-parse", "HEAD");
    await button("Check commits and CI").click();
    await wait("New commits since submission");
    await frame.locator(".latest-verification .environment-list > summary").click();
    await button("Check this delivery").click();
    const snapshot = frame.locator(".latest-verification .git-check");
    await snapshot.getByText("Result commit in history").waitFor();
    assert.equal(await snapshot.locator(".git-check-row").count(), 3);
    assert.equal(await snapshot.locator(".actions code").last().getAttribute("title"), checkout.head);
    assert(await snapshot.evaluate(el => el.scrollWidth <= el.clientWidth+1));
    await button("Check environment branches").click();
    const live = frame.locator(".git-link .git-check");
    await live.getByTitle(latestHead, {exact:true}).waitFor();
    await live.getByText("1 of 1 paths differ").waitFor();
    const beta = frame.locator(".latest-verification .environment-row").filter({hasText:"beta"});
    await beta.getByRole("button", {name:"Record delivery"}).click();
    assert.equal(await beta.getByLabel("Target branch (optional)").inputValue(), "origin/integration");
    await beta.getByLabel("Target base SHA").fill(base);
    await beta.getByLabel("Feature or adaptation branch").fill("adapt/beta");
    assert(await beta.evaluate(el => el.scrollWidth <= el.clientWidth+1));
    await beta.getByRole("button", {name:"Save delivery"}).click();
    await beta.getByText("adapt/beta", {exact:true}).waitFor();
    const records = (await call("get_task", readyKey)).latest_verification.delivery_environments;
    assert.equal(records[1].state.target_branch, "origin/integration");
    assert.deepEqual(records.map(r => [r.environment,r.state.deployment_status]), [["dev","deployed"],["beta","unknown"]]);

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
    assert(revisionSources.length > 0 && revisionSources.every(kind => kind === "review"));
    assert(!invoked.some(name => ["ui_dashboard_snapshot", "ui_board_snapshot"].includes(name)));
    await page.evaluate(() => document.querySelector("iframe").contentWindow.postMessage({
      jsonrpc:"2.0", method: "ui/notifications/tool-result", params: {structuredContent: {card: {kind: "task", id: 1}}}
    }, "*"));
    await wait("No tasks");
    await openWidget({structuredContent: {card: {kind: "review", id: 1}}});
    await wait("No card data received");
    assert.equal(await frame.locator(".conversation-card").count(), 0);
    assert.deepEqual(errors, []);
    console.log("Inline card smoke passed");

    // Keep the original dashboards mounted while a separate review card submits.
    const pending = await create("Review across messages", "ready");
    const reviewClaim = {task_id: pending.id, claim_id: randomUUID()};
    await call("claim_task", {...reviewClaim, agent: "Smoke"});
    await call("record_verification", {...reviewClaim, request_id: randomUUID(), verification: {
      summary: "Ready for review", checks: [{criterion: 1, passed: true, evidence: "Checked"}]}});
    await page.setViewportSize({width: 1200, height: 900});
    const messages = await Promise.all([{kind: "queue"}, {kind: "agent_status"}, {kind: "review", id: pending.id}]
      .map(card => request("tools/call", {name: "show_card", arguments: {card}})));
    await page.evaluate(([queue, status, review]) => {
      document.body.replaceChildren(...[queue, status, review, queue].map((output, index) => {
        const el = Object.assign(document.createElement("iframe"), {src: "/widget", output, id: "message-" + index});
        el.style.cssText = "position:absolute;width:390px;left:" + (index % 3) * 400 + "px;top:" + (index === 3 ? 1500 : 0) + "px";
        return el;
      }));
    }, messages);
    const queued = page.frameLocator("#message-0").locator("#queue-review-" + pending.id);
    const reviewing = page.frameLocator("#message-1").locator('[data-section="review"] [data-task-id="' + pending.id + '"]');
    const offscreen = page.frameLocator("#message-3").locator("#queue-review-" + pending.id);
    await Promise.all([queued, reviewing, offscreen].map(item => item.waitFor()));
    await page.frameLocator("#message-2").getByRole("button", {name: "Approve", exact: true}).click();
    // Both changes must arrive before the four-second polling interval.
    await Promise.all([queued, reviewing].map(item => item.waitFor({state: "detached", timeout: 2000})));
    await page.frameLocator("#message-1").getByText("No tasks awaiting review.").waitFor();
    assert.equal(await offscreen.count(), 1);
    await page.locator("#message-3").scrollIntoViewIfNeeded();
    await offscreen.waitFor({state: "detached", timeout: 2000});
    assert.equal((await call("get_task", {task_id: pending.id})).task.status, "done");
    await page.setViewportSize({width: 360, height: 750});
    console.log("Cross-card review refresh passed");

    const transferTask = await create("Transfer in chat", "ready", {session_url: "https://example.com/original"});
    const original = {task_id: transferTask.id, claim_id: randomUUID()};
    await call("claim_task", {...original, agent: "Original"});
    await call("update_progress", {...original, request_id: randomUUID(), note: "Waiting for a second look"});
    await show({kind: "task", id: transferTask.id});
    await button("View details").click();
    await button("Copy resume instructions").waitFor();
    assert((await frame.getByLabel("Retry prompt").inputValue()).includes("active_claim_event_id"));
    await button("Transfer to another agent").click();
    await frame.getByRole("combobox", {name: "Receiving agent"}).click();
    await frame.getByRole("option", {name: "Cursor", exact: true}).press("Enter");
    await frame.locator("#transfer-agent-panel textarea[name=reason]").fill("Review **staging**");
    await button("Confirm transfer").click();
    await frame.locator('[data-agent-state="waiting_start"]').waitFor();
    await frame.locator(".task-comment .markdown strong").filter({hasText:"staging"}).waitFor();
    assert.equal(await frame.getByRole("link", {name: "Open previous session"}).getAttribute("href"), "https://example.com/original");
    assert((await frame.locator(".handoff-notice textarea").inputValue()).includes("launch_id"));
    assert.equal(await button("Release claim").count(), 0);
    assert.equal(await button("Copy resume instructions").count(), 0);
    assert(await frame.locator("body").evaluate(el => el.scrollWidth <= el.clientWidth + 1));
    console.log("Agent transfer smoke passed");

    // Switch the same host to the full board and use only the temporary database.
    const report = (title, project_id) => call("report_defect", {
      request_id: randomUUID(), agent: "Smoke", draft: { title, description: "Steps", project_id },
    });
    await report("Other project", null);
    const triage = await report("Triage this", project.id);
    const repair = await report("Verify this", project.id);
    const completeFix = async task => {
      for (const action of ["start", "complete"]) {
        task = await call("ui_advance_task", {task_id: task.id, expected_revision: task.edit_revision, action});
      }
    };
    const convert = issue => call("ui_convert_defect", {defect_id: issue.id, expected_revision: issue.edit_revision});
    const fix = await convert(repair);
    await completeFix(fix);
    const both = await create("Two decisions", "ready");
    await call("propose_subtasks", {task_id: both.id, request_id: randomUUID(), agent: "Smoke",
      children: [{draft: {title: "New child", description: "", criteria: []}}]});
    const claim = {task_id: both.id, claim_id: randomUUID()};
    await call("claim_task", {...claim, agent: "Smoke"});
    await call("update_progress", {...claim, request_id: randomUUID(), state: "waiting_input", note: "**Approve staging?**"});
    await show({kind: "agent_status"});
    await frame.locator('[data-agent-state="waiting_input"]').waitFor();
    await page.locator("iframe").evaluate(el => { el.style.marginTop = "1500px"; });
    const polls = () => invoked.filter(name => name === "ui_board_revision").length;
    const beforeHiding = polls();
    await page.waitForTimeout(4300);
    assert.equal(polls(), beforeHiding, "Offscreen status cards should stop polling");
    await call("update_progress", {...claim, request_id: randomUUID(), state: "blocked", note: "**Need staging access**"});
    await page.locator("iframe").evaluate(el => { el.style.marginTop = ""; });
    await frame.locator('[data-agent-state="blocked"]').waitFor({timeout: 2000});
    await show({kind: "queue"});
    await frame.locator("#queue-blocked-" + both.id).click();
    await frame.locator(".agent-progress strong").filter({hasText: "Need staging access"}).waitFor();
    await button("Back to review queue").click();
    await call("update_progress", {...claim, request_id: randomUUID(), state: "failed", note: "Access denied"});
    await frame.locator("#queue-failed-" + both.id).waitFor();
    assert.equal(await frame.locator("#queue-blocked-" + both.id).count(), 0);
    await show({kind: "task", id: both.id});
    await frame.locator('[data-agent-state="failed"]').waitFor();
    await wait("Access denied");
    await call("record_verification", {...claim, request_id: randomUUID(), verification: {
      summary: "Waiting", checks: [{criteria: [1], outcome: "blocked", evidence: "Need a fixture"}]}});
    await show({kind: "queue"});
    await frame.locator("#queue-blocked-" + both.id).getByText("Need a fixture").waitFor();
    await show({kind: "agent_status"});
    await wait("Need a fixture");
    await call("record_verification", {...claim, request_id: randomUUID(), verification: {
      summary: "Review", checks: [{criterion: 1, passed: true, evidence: "All green"}], references: []}});
    await show({kind: "agent_status"});
    await wait("Two decisions");
    await frame.locator('[data-section="review"] .card').first().click();
    await button("Back to card").click();
    await wait("Agent status");
    await show({kind: "queue"});
    await frame.locator("#queue-review-" + both.id).click();
    await button("Back to review queue").click();
    await frame.locator("#queue-proposal-" + both.id).waitFor();
    await show({kind: "verify_defect", id: repair.id});
    await button("Verify and close").waitFor();
    await frame.getByText("Verification failed", {exact: true}).click();
    await frame.locator(".defect-return textarea").fill("Still broken");
    await button("Return for repair").click();
    await wait("The task was returned for repair.");
    assert.equal(await button("Verify and close").count(), 0);
    await completeFix((await call("get_task", {task_id: fix.id})).task);
    await button("Refresh").click();
    await wait("This verification is out of date");
    assert.equal(await button("Verify and close").count(), 0);
    await show({kind: "verify_defect", id: repair.id});
    await button("Verify and close").waitFor();
    const secondRepair = await report("Confirm fix from chat", project.id);
    const secondKey = {defect_id: secondRepair.id};
    await completeFix(await convert(secondRepair));
    await show({kind: "verify_defect", id: secondRepair.id});
    await button("Verify and close").click();
    await wait("Fix verified. The defect is closed.");
    assert.equal((await call("get_defect", secondKey)).status, "closed");
    assert.equal(await button("Verify and close").count(), 0);
    assert.deepEqual(errors, []);
    console.log("Decision cards smoke passed");
    const watched = await call("sync_watch_items", {agent: "Scout", items: [{
      url: "https://github.com/example/repo/issues/81", checked_at: "2025-02-01T10:00:00Z",
      title: "Upstream response", summary: "**Maintainer** requested a sample.", decision: "Share a reproduction?",
    }]});
    const watchId = watched.results[0].watch_id;
    const savedQueue = await show({kind: "queue"});
    await frame.locator("#queue-watch-" + watchId).click();
    await frame.locator(".watch-summary .markdown strong").filter({hasText: "Maintainer"}).waitFor();
    await show({kind: "watch", id: watchId});
    await wait("Share a reproduction?");
    await button("Mark as handled").click();
    await frame.locator(".watch-decision .muted").filter({hasText: "Handled"}).waitFor();
    assert.equal((await call("ui_watch_summary", {watch_id: watchId})).decision_key, null);
    const inboxText = "@Example Verify imports #mobile tomorrow";
    await show({kind: "new_task", sentence: inboxText});
    await button("Save to inbox").click();
    await wait(inboxText);
    await button("Refresh").click();
    await wait(inboxText);
    const [idea] = (await call("list_inbox", {})).items;
    assert(idea.in_inbox && !idea.project && !idea.planned_date && !idea.tags.length);
    assert.equal(idea.title, inboxText);
    const diagram = source => "```mermaid\n" + source + "\n```";
    const description = [
      "# Steps", "Read [linked task](signoff://task/" + task.id + ") and [missing](signoff://attachment/99999).",
      "Evidence[^proof] and more[^proof].", "## Steps", "Folded body", "# Notes", "[^proof]: Local evidence.",
      diagram("flowchart TD\n  A[Check] --> B{Review}"),
      diagram("sequenceDiagram\n Agent->>Reviewer: Ready"),
      diagram("stateDiagram-v2\n [*] --> Ready"),
      diagram("flowchart TD\n A["),
      diagram("flowchart TD\n A-->B\n click B \"https://example.invalid\""),
      diagram("flowchart TD\n" + "A".repeat(5001)),
    ].join("\n\n");
    const reading = await call("ui_create_task", {title: "Reader", description, criteria: ["Check"]});
    const claimReader = {task_id: reading.id, claim_id: randomUUID()};
    const writer = await call("claim_task", {...claimReader, agent: "Writer"});
    await call("add_task_comment", {task_id: reading.id, agent: "Writer", request_id: randomUUID(),
      handoff: {claim_id: claimReader.claim_id, expected_revision: writer.edit_revision}, body: "Summary **proof**."});
    await show({kind: "task", id: reading.id});
    await wait("Agent handoff");
    await wait("Summary proof.");
    assert.equal(invoked.filter(name => name === "ui_record_label").length, 0);
    await button("linked task").click();
    await wait("My edited task");
    await button("missing").click();
    await wait("Record unavailable");
    await button("Toggle section Steps").first().click();
    assert.equal(await frame.getByText("Folded body").isVisible(), false);
    await frame.locator(".md-outline summary").click();
    await frame.locator(".md-outline button").nth(1).click();
    await wait("Folded body");
    await button("Footnote 1").last().click();
    await button("Back to citation").click();
    assert(await button("Footnote 1").last().evaluate(el => el.matches(":focus")));
    const figures = frame.locator(".md-diagram");
    for (let index = 0; index < 4; index++) {
      const figure = figures.nth(index);
      await figure.scrollIntoViewIfNeeded();
      await (index === 3 ? figure.getByText(/Diagram rendering failed/) : figure.locator("svg")).waitFor()
        .catch(async error => { console.error(await figure.innerText(), errors.slice(0, 3)); throw error; });
    }
    const rendererLoads = invoked.filter(name => name === "ui_diagram_source").length;
    assert(rendererLoads > 0);
    await button("Copy diagram source").first().click();
    await figures.first().getByText(/Diagram source copied|Select the diagram source/).waitFor();
    if (await figures.first().locator("pre").isVisible()) await button("View diagram").first().click();
    await button("View source").first().click();
    await figures.first().locator("pre").waitFor();
    assert.equal(await figures.first().locator("code").textContent(), "flowchart TD\n  A[Check] --> B{Review}\n");
    await button("View diagram").first().click();
    await wait("unsupported links");
    assert.equal(invoked.filter(name => name === "ui_diagram_source").length, rendererLoads);
    assert(await figures.first().evaluate(el => el.scrollWidth <= el.clientWidth + 1));
    await wait("exceeds the rendering limit");
    assert.equal((await call("get_task", {task_id: reading.id})).task.description, description);
    assert.deepEqual(errors, []);
    // Reopen saved results with the same cached V1 shells across two UI updates.
    const output = await request("tools/call", {name: "open_board", arguments: {}});
    const originalUi = (await call("ui_board_source", {})).html;
    const updatedUi = join(dir, "updated.html");
    const waitForRevision = revision => page.waitForFunction(value => {
      const body = document.querySelector("iframe").contentDocument.body;
      return getComputedStyle(body).getPropertyValue("--test-revision") === value;
    }, revision);
    await openWidget(savedProject);
    await button("Project details").waitFor();
    for (const revision of ["first", "second"]) {
      writeFileSync(updatedUi, originalUi.replace("<style>", "<style>:root{--test-revision:" + revision + "}"));
      await connect(database, updatedUi);
      await button("Refresh").click();
      await waitForRevision(revision);
      await openWidget(savedReview);
      await wait("Done");
      await waitForRevision(revision);
      await openWidget(savedQueue);
      await frame.locator(".review-queue").waitFor();
      assert.equal(await frame.locator("#queue-watch-" + watchId).count(), 0);
      await waitForRevision(revision);
      await openWidget(output, "/board");
      await wait("Reader");
      await waitForRevision(revision);
      await openWidget(savedProject);
      await button("Project details").click();
      await wait("Review across messages");
      await button("Back to card").click();
      await button("Project details").waitFor();
      await waitForRevision(revision);
    }
    await connect(database);
    console.log("Cached V1 shells and saved cards passed two UI updates.");
    await openWidget(output, "/board");
    const checkBoardDiagrams = async surface => {
      const entry = surface.locator('[data-task-id="' + reading.id + '"]').first();
      await entry.getByText("Reader", {exact: true}).click();
      await surface.getByText("Agent handoff", {exact: false}).first().waitFor();
      for (let i = 0; i < 3; i++) {
        const diagram = surface.locator(".md-diagram").nth(i);
        await diagram.scrollIntoViewIfNeeded();
        await diagram.locator("svg").waitFor().catch(async error => {
          console.error(await diagram.innerText(), errors.slice(0, 2)); throw error;
        });
      }
    };
    await checkBoardDiagrams(frame);
    await button("Back to dashboard").click();
    await button("Quick task").click();
    const quick = frame.locator("#quick-task-page");
    const sentence = quick.locator("#quick-sentence");
    await sentence.fill("@Example Check login #mobile #Mobile high priority 2028-04-02 due 2028-04-06");
    const creates = () => invoked.filter(name => name === "ui_create_task").length;
    const beforeCapture = creates();
    await sentence.press("Enter");
    const quickTitle = quick.locator('[name="title"]');
    await quickTitle.waitFor();
    assert.equal(await quickTitle.inputValue(), "Check login");
    assert.equal(creates(), beforeCapture);
    await quickTitle.fill("Check login on mobile");
    await quick.locator('[name="due_date"]').fill("2028-04-07");
    await quick.getByText("Draft saved locally").waitFor();
    await page.keyboard.press("Escape");
    await button("Quick task").click();
    await quickTitle.waitFor();
    assert.equal(await quickTitle.inputValue(), "Check login on mobile");
    await button("Create task").click();
    await quick.waitFor({state: "detached"});
    assert.equal(creates(), beforeCapture + 1);
    const captures = await call("list_tasks", {status:"planned", filters:{tag:"mobile", project_id:project.id}});
    assert.equal(captures.items.length, 1);
    const captured = (await call("get_task", {task_id: captures.items[0].id})).task;
    assert.equal(captured.title, "Check login on mobile");
    assert.equal(captured.priority, "high");
    assert.equal(captured.planned_date, "2028-04-02");
    assert.equal(captured.due_date, "2028-04-07");
    assert.deepEqual(captured.tags, ["mobile"]);
    await frame.locator("#toggle-navigation").click();
    const inbox = frame.locator("#toggle-inbox");
    await inbox.locator(".pending-count").waitFor();
    assert.equal(await inbox.locator(".pending-count").textContent(), "1");
    await inbox.click();
    await frame.locator("#global-search").click();
    await frame.locator("#global-query").fill("Verify imports");
    await frame.locator(".search-hit").getByText("Inbox", {exact:true}).waitFor();
    await button("Back").click();
    const inboxQuery = frame.locator('#filters input[type="search"]');
    await inboxQuery.fill("missing phrase");
    await frame.locator("#lanes .lane-empty").waitFor();
    await frame.locator("#toggle-navigation").click();
    await frame.locator("#toggle-board").click();
    assert.equal(await inboxQuery.inputValue(), "");
    await frame.locator("#toggle-navigation").click();
    await inbox.click();
    assert.equal(await inboxQuery.inputValue(), "missing phrase");
    await button("Clear filters").click();
    await frame.locator("#task-card-" + idea.id).click();
    await button("Move to planning").click();
    await button("Move to planning").waitFor({state: "detached"});
    await button("Back to inbox").click();
    await frame.locator("#lanes .lane-empty").waitFor();
    await button("Add to inbox").click();
    const longIdea = "Look into " + "验证🔍".repeat(70);
    await sentence.fill(longIdea);
    await sentence.press("Enter");
    await quick.waitFor({state: "detached"});
    const next = (await call("list_inbox", {})).items[0];
    assert.equal((await call("get_task", {task_id: next.id})).task.description, longIdea);
    await frame.locator("#task-card-" + next.id).click();
    await button("Edit task").click();
    await frame.locator('#task-editor-page [name="planned_date"]').fill("2028-03-10");
    await button("Save changes").click();
    await button("Back to inbox").click();
    await frame.locator("#lanes .lane-empty").waitFor();
    assert.equal((await call("list_inbox", {})).items.length, 0);
    assert.equal((await call("get_task", {task_id: next.id})).task.planned_date, "2028-03-10");
    await frame.locator("#toggle-navigation").click();
    await frame.locator("#toggle-dashboard").click();
    console.log("Task inbox smoke passed");
    await frame.locator("#toggle-navigation").click();
    await frame.locator("#toggle-queue").click();
    const filter = async (name, value) => {
      await frame.getByRole("combobox", {name, exact: true}).click();
      await frame.getByRole("option", {name: value, exact: true}).press("Enter");
    };
    const item = (kind, id) => frame.locator("#queue-" + kind + "-" + id);
    await item("proposal", both.id).waitFor();
    await button("Compact list").click();
    assert(await frame.locator("body").evaluate(el => el.scrollWidth <= el.clientWidth + 1), "List overflow");
    await filter("Project", "Example");
    await frame.getByText("Other project").waitFor({state: "hidden"});
    await filter("Item type", "Defect triage");
    await item("proposal", both.id).waitFor({state: "hidden"});
    await item("needs_review", triage.id).click();
    await button("Back to review queue").click();
    await item("needs_review", triage.id).click();
    await button("Convert to task").waitFor();
    await page.keyboard.press("Escape");
    await item("needs_review", triage.id).click();
    await button("Convert to task").click();
    await wait("No items match these filters.");
    await filter("Item type", "All types");
    await item("awaiting_verification", repair.id).click();
    await filter("Severity", "Major");
    await frame.getByRole("combobox", {name: "Severity"}).getByText("Major").waitFor();
    await button("Verify and close").click();
    await frame.locator(".detail-status").getByText("Subtask proposal").waitFor();
    await button("Reject proposal").click();
    await frame.locator(".detail-status").getByText("Task review").waitFor();
    await button("Return").click();
    await wait("Enter a return reason");
    await frame.locator(".review-form textarea").fill("More tests");
    await button("Return").click();
    await button("Start myself").click();
    await wait("No items match these filters.");
    assert.equal((await call("get_task", {task_id: both.id})).task.status, "in_progress");
    await button("Card view").click();
    await button("Clear filters").click();
    await wait("Other project");
    assert(await frame.locator("body").evaluate(el => el.scrollWidth <= el.clientWidth + 1), "Queue overflow");
    assert.deepEqual(errors, []);
    console.log("Review queue smoke passed");

    await frame.locator("#toggle-navigation").click();
    await frame.locator("#projects").click();
    const projectItem = frame.locator(".project-item").filter({hasText: "Example"});
    await projectItem.getByRole("button", {name: "Edit", exact: true}).click();
    const standards = "## Acceptance\n- Include the test result.";
    await frame.locator('textarea[name="notes"]').fill(standards);
    await button("Add environment").click();
    const addedTarget = frame.locator(".project-environment").last();
    await addedTarget.getByLabel("Environment name").fill("staging");
    await addedTarget.getByLabel("Target branch (optional)").fill("origin/staging");
    await button("Save project").click();
    await projectItem.getByText("staging → origin/staging", {exact:true}).waitFor();
    const updated = (await call("get_project", {project_id: project.id})).project;
    assert.equal(updated.notes, standards);
    assert.deepEqual(updated.environment_branches, {dev:"refs/heads/dev", beta:"origin/integration", staging:"origin/staging"});
    assert.deepEqual(errors, []);
    // Exercise the desktop boot path with the production CSP and a simulated IPC bridge.
    await page.exposeFunction("desktopInvoke", call);
    await page.addInitScript(() => {
      if (location.pathname !== "/desktop") return;
      window.policyViolations = [];
      document.addEventListener("securitypolicyviolation", event => {
        window.policyViolations.push({directive: event.effectiveDirective, blocked: event.blockedURI,
          line: event.lineNumber});
      });
      window.__TAURI__ = {core: {Channel: class {}, async invoke(name, args) {
        if (["ui_register_quick_task", "ui_notifications", "ui_set_window_theme"].includes(name)) return null;
        return window.desktopInvoke(name, args);
      }}};
    });
    await page.setViewportSize({width: 1200, height: 840});
    await page.goto("http://localhost/desktop");
    await checkBoardDiagrams(page).catch(async e => { console.error(errors.slice(0, 3), (await page.locator("body").innerText()).slice(0, 160)); throw e; });
    const violations = await page.evaluate(() => window.policyViolations);
    // Strict desktop CSP rejects Mermaid's temporary layout styles. Verify the
    // policy stayed active and that every denial was confined to the renderer.
    const renderer = readFileSync(join(__dirname, "../frontend/dist/mermaid.min.js"), "utf8").split("\n");
    console.log("Desktop CSP blocked inline measurement styles:", violations.length);
    for (const {directive, blocked, line} of violations) {
      assert.match(directive, /^style-src-(attr|elem)$/);
      assert.equal(blocked, "inline");
      assert.match(renderer[line - 1], /style/i);
    }
    assert.equal(errors.length, violations.length);
    for (const error of errors) assert.match(error, /Applying inline style violates/);
    for (const svg of await page.locator(".md-diagram svg").all()) {
      assert(await svg.evaluate(node => node.querySelector("style")?.sheet?.cssRules.length > 0 &&
        !node.querySelector("[style], a, image, script, foreignObject") && node.getBBox().width > 10));
    }
    console.log("Markdown navigation, offline cards, full board and desktop bridge passed.");
  } finally {
    await browser?.close();
    await disconnect();
    rmSync(dir, {recursive: true});
  }
}
smoke().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
