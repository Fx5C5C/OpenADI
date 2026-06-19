#!/usr/bin/env node
/**
 * tauri build für Windows (NSIS-Installer, optional MSI).
 *
 * Voraussetzungen (einmalig):
 * - Visual Studio Build Tools mit „Desktop development with C++“
 * - WebView2 Runtime (meist schon auf Windows 11)
 * - Node.js 20+, Rust stable
 *
 * NSIS wird von Tauri mitgeliefert. Für MSI zusätzlich WiX Toolset v3 installieren
 * und z. B. `node scripts/tauri-build-win.cjs -- --target msi` ausführen.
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

if (os.platform() !== "win32") {
  console.error("tauri-build-win.cjs: nur unter Windows ausführen.");
  process.exit(1);
}

rmLlamaCppSysBuildDirs();

const extraArgs = process.argv.slice(2);
const tauriArgs =
  extraArgs.length > 0 ? extraArgs : ["--target", "nsis"];

const result = spawnSync("npx", ["tauri", "build", ...tauriArgs], {
  cwd: desktopRoot,
  env: { ...process.env },
  stdio: "inherit",
  shell: true,
});

process.exit(result.status ?? 1);
