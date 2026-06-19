#!/usr/bin/env node
/** Wie tauri-build.cjs, aber ohne llama-Cache zu löschen (schneller für dev). */
const { spawnSync } = require("child_process");
const path = require("path");
const os = require("os");

const desktopRoot = path.resolve(__dirname, "..");
const env = {
  ...process.env,
  MACOSX_DEPLOYMENT_TARGET: "11.0",
  CMAKE_OSX_DEPLOYMENT_TARGET: "11.0",
};

const result = spawnSync(
  "npx",
  ["tauri", "dev", ...process.argv.slice(2)],
  {
    cwd: desktopRoot,
    env,
    stdio: "inherit",
    shell: os.platform() === "win32",
  },
);

process.exit(result.status ?? 1);
