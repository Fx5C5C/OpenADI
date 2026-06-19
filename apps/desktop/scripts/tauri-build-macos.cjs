#!/usr/bin/env node
/**
 * tauri build für macOS (DMG / .app).
 *
 * Conda u. a. setzt oft MACOSX_DEPLOYMENT_TARGET=10.13 — Cargo/.cargo [env] überschreibt
 * gesetzte Variablen nicht. Dieses Skript erzwingt 11.0 im Kindprozess und löscht den
 * CMake-Cache von llama-cpp-sys, sonst bleibt "already configured" mit alten Flags.
 */
const { spawnSync } = require("child_process");
const fs = require("fs");
const path = require("path");
const os = require("os");

const desktopRoot = path.resolve(__dirname, "..");
const workspaceRoot = path.resolve(desktopRoot, "../..");
const targetRoot = process.env.CARGO_TARGET_DIR
  ? path.resolve(process.env.CARGO_TARGET_DIR)
  : path.join(workspaceRoot, "target");

function rmLlamaCppSysBuildDirs() {
  for (const profile of ["release", "debug"]) {
    const buildRoot = path.join(targetRoot, profile, "build");
    if (!fs.existsSync(buildRoot)) continue;
    for (const name of fs.readdirSync(buildRoot)) {
      if (name.startsWith("llama-cpp-sys-2-")) {
        fs.rmSync(path.join(buildRoot, name), { recursive: true, force: true });
      }
    }
  }
}

if (os.platform() !== "darwin") {
  console.error("tauri-build-macos.cjs: nur unter macOS ausführen.");
  process.exit(1);
}

rmLlamaCppSysBuildDirs();

const env = {
  ...process.env,
  MACOSX_DEPLOYMENT_TARGET: "11.0",
  CMAKE_OSX_DEPLOYMENT_TARGET: "11.0",
};

const extraArgs = process.argv.slice(2);
const tauriArgs =
  extraArgs.length > 0 ? extraArgs : ["--target", "dmg", "--target", "app"];

const result = spawnSync("npx", ["tauri", "build", ...tauriArgs], {
  cwd: desktopRoot,
  env,
  stdio: "inherit",
  shell: false,
});

process.exit(result.status ?? 1);
