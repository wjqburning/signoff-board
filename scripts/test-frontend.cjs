// Run each suite in a fresh process so browser, fixtures and module state cannot leak.
const { readdirSync } = require("node:fs");
const { spawnSync } = require("node:child_process");
const { join, resolve } = require("node:path");

function run(file, ...args) {
  console.log(file);
  const result = spawnSync(process.execPath, [join(__dirname, file), ...args], { stdio: "inherit" });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}

for (const file of readdirSync(__dirname).filter(name => /^test_.*\.cjs$/.test(name)).sort()) run(file);
if (process.argv[2]) run("smoke_cards.cjs", resolve(process.argv[2]));
