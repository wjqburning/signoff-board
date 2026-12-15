// Exercise the desktop-only diagnostics through the real Agent settings component.
const assert = require("node:assert/strict");
const testBoard = require("./source_board.cjs");

testBoard(`
  import { createRoot } from "react-dom/client";
  import { LocaleProvider } from "/src/i18n.tsx";
  import { AgentProvider, AgentSettings } from "/src/agents.tsx";
  import "/src/styles.css";
  const root = createRoot(document.getElementById("root"));
  window.requests = 0;
  window.connections = [];
  const tool = async name => {
    if (name !== "ui_mcp_diagnostics") throw Error(name);
    window.requests++;
    if (window.failure) throw Error("Cannot read connections");
    return { desktop_version: "1.1", connections: window.connections };
  };
  window.render = (host, language) => {
    document.documentElement.dataset.host = host;
    root.render(<LocaleProvider key={host + language} previous={language}>
      <AgentProvider><AgentSettings tool={tool} /></AgentProvider>
    </LocaleProvider>);
  };
  window.render("mcp", "en");
`, async page => {
  await page.getByText("Use the desktop app to configure MCP clients.").waitFor();
  assert.equal(await page.evaluate(() => window.requests), 0);
  await page.evaluate(() => window.render("desktop", "zh-CN"));
  await page.getByText(/当前看板未检测到连接/).waitFor();
  await page.setViewportSize({ width: 360, height: 800 });
  await page.evaluate(() => {
    window.connections = [1, 2].map(pid => ({
      client: { name: "Agent".repeat(20), version: "2", server_version: pid === 1 ? "1.1" : "1.0",
        pid, connected_ms: 1700000000000 }, active_ms: 1700003600000,
    }));
  });
  await page.getByText(/已连接 2 个服务进程/).waitFor({ timeout: 8000 });
  const panel = page.locator(".mcp-connections");
  assert.equal(await panel.getByText(/最近活动/).count(), 2);
  assert.equal(await panel.getByText(/版本不一致/).count(), 1);
  assert.ok(await panel.evaluate(el => el.scrollWidth <= el.clientWidth && el.getBoundingClientRect().right <= innerWidth));
  await page.evaluate(() => {
    window.failure = true;
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await panel.getByRole("alert").waitFor();
  assert.equal(await panel.getByText(/PID/).count(), 0);
  await page.evaluate(() => {
    window.failure = false;
    window.connections.pop();
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await page.getByText(/已连接 1 个服务进程/).waitFor();
  await page.evaluate(() => window.render("desktop", "en"));
  await page.getByText(/Desktop 1.1 · 1 connected/).waitFor();
  assert.equal(await panel.getByText(/versions differ/).count(), 0);
  console.log("MCP connection settings passed");
}).catch(error => { console.error(error); process.exitCode = 1; });
