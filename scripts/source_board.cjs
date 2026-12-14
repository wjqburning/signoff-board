const { chromium } = require("playwright");
const assert = require("node:assert/strict");
const { createRequire } = require("node:module");
const { join } = require("node:path");

module.exports = async function testBoard(fixture, check) {
  const root = join(__dirname, "../frontend");
  const { createServer } = await import(createRequire(join(root, "package.json")).resolve("vite"));
  const server = await createServer({ root, configFile: false,
    // The virtual fixture can import the board dynamically after dependency discovery.
    optimizeDeps: { entries: ["src/main.tsx"] },
    server: { host: "127.0.0.1", port: 0, hmr: false },
    plugins: [{
      name: "board-fixture",
      resolveId(id) { if (id === "/fixture.tsx") return id; },
      load(id) { if (id === "/fixture.tsx") return fixture; },
    }],
  });
  let browser;
  try {
    await server.listen();
    browser = await chromium.launch({ channel: "chrome", headless: true });
    const page = await browser.newPage({ viewport: { width: 880, height: 840 } });
    page.setDefaultTimeout(5000);
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.route("**/board-test", route => route.fulfill({ contentType: "text/html", body:
      '<div class="app detail-main" id="root"></div><script type="module" src="/fixture.tsx"></script>' }));
    await page.goto(server.resolvedUrls.local[0] + "board-test");
    await check(page);
    assert.deepEqual(errors, []);
  } finally {
    await browser?.close();
    await server.close();
  }
};
