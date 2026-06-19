#!/usr/bin/env node
/** Plattform-Wrapper: delegiert an tauri-build-macos.cjs oder tauri-build-win.cjs. */
const { spawnSync } = require("child_process");
const path = require("path");
const os = require("os");

const script =
  os.platform() === "win32"
    ? "tauri-build-win.cjs"
    : os.platform() === "darwin"
      ? "tauri-build-macos.cjs"
      : null;

if (!script) {
  console.error(
    `tauri-build: unsupported platform "${os.platform()}". ` +
      "Use tauri-build-macos.cjs or tauri-build-win.cjs explicitly.",
  );
  process.exit(1);
}

const result = spawnSync(
  process.execPath,
  [path.join(__dirname, script), ...process.argv.slice(2)],
  { stdio: "inherit" },
);

process.exit(result.status ?? 1);
