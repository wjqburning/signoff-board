import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, renameSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const windows = process.platform === "win32";
const mac = process.platform === "darwin";
const suffix = windows ? ".exe" : "";
const bundles = { darwin: "app", win32: "nsis", linux: "deb,rpm,appimage" }[process.platform];
if (!bundles) throw new Error("Build desktop packages on macOS, Windows, or Linux.");
const args = process.argv.slice(2);
const debug = args.length === 1 && args[0] === "--debug";
if (!debug && args.length) throw new Error("Usage: npm --prefix frontend run bundle -- [--debug]");
const profile = debug ? "debug" : "release";

function run(command, args, capture = false) {
  const result = spawnSync(command, args, {
    cwd: root,
    encoding: "utf8",
    stdio: capture ? ["ignore", "pipe", "inherit"] : "inherit",
  });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`${command} exited with ${result.status ?? result.signal}`);
  return result.stdout;
}

// npm's path is JavaScript even on Windows, where npm.cmd requires a shell.
run(process.execPath, [process.env.npm_execpath, "--prefix", "frontend", "run", "build"]);

const target = run("rustc", ["-vV"], true).match(/^host: (.+)$/m)?.[1]?.trim();
if (!target) throw new Error("Could not determine the Rust host target.");
const { target_directory: cargoTarget } = JSON.parse(run("cargo", ["metadata", "--locked", "--no-deps", "--format-version", "1"], true));
run("cargo", ["build", "--locked", ...(debug ? [] : ["--release"]), "--target", target,
  "--no-default-features", "--features", "mcp", "--bin", "signoff-mcp"]);
const dist = path.join(root, "dist");
mkdirSync(dist, { recursive: true });
const staging = mkdtempSync(path.join(dist, "package-"));
try {
  const externalBin = `dist/${path.basename(staging)}/signoff-mcp`;
  copyFileSync(path.join(cargoTarget, target, profile, `signoff-mcp${suffix}`),
    path.join(root, `${externalBin}-${target}${suffix}`));
  const require = createRequire(new URL("../frontend/package.json", import.meta.url));
  const tauri = require.resolve("@tauri-apps/cli/tauri.js");
  run(process.execPath, [tauri, "build", "--target", target, "--bundles", bundles,
    "--config", JSON.stringify({ bundle: { active: true, externalBin: [externalBin] } }),
    ...(debug ? ["--debug"] : []), "--", "--locked"]);
  if (mac) {
    const app = path.join(cargoTarget, target, profile, "bundle", "macos", "Signoff Board.app");
    if (!process.env.APPLE_SIGNING_IDENTITY) {
      run("codesign", ["--force", "--sign", "-", path.join(app, "Contents", "MacOS", "signoff-mcp")]);
      run("codesign", ["--force", "--sign", "-", app]);
    }
    run("codesign", ["--verify", "--deep", "--strict", app]);
    const stagedApp = path.join(staging, "Signoff Board.app");
    const localApp = path.join(dist, "Signoff Board.app");
    run("ditto", [app, stagedApp]);
    // Replace only the generated bundle, after the replacement has been signed and verified.
    rmSync(localApp, { recursive: true, force: true });
    renameSync(stagedApp, localApp);
    console.log(localApp);
  }
} finally {
  rmSync(staging, { recursive: true, force: true });
}
