const requireFrontend = require("node:module").createRequire(require.resolve("../frontend/package.json"));
const { chromium } = requireFrontend("playwright");

exports.launchChrome = () => chromium.launch({ channel: "chrome", headless: true });
