#!/usr/bin/env node
/**
 * Erzeugt echte UI-Screenshots aus dem gebauten Svelte-Frontend (Vite preview + Tauri-Mocks).
 * Ausgabe: docs/screenshots/{dashboard,interception,protocol,settings}.png
 */
import { spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

import { buildTauriMockInitScript } from "./screenshot-mocks.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const desktopRoot = path.resolve(__dirname, "..");
const repoRoot = path.resolve(desktopRoot, "../..");
const outDir = path.join(repoRoot, "docs/screenshots");
const distDir = path.join(desktopRoot, "dist");
const PREVIEW_PORT = 4173;
const VIEWPORT = { width: 1280, height: 800 };

function run(cmd, args, opts = {}) {
  return new Promise((resolve, reject) => {
    const child = spawn(cmd, args, { stdio: "inherit", shell: false, ...opts });
    child.on("error", reject);
    child.on("close", (code) =>
      code === 0 ? resolve() : reject(new Error(`${cmd} exited ${code}`)),
    );
  });
}

function waitForServer(port, timeoutMs = 60_000) {
  const start = Date.now();
  return new Promise((resolve, reject) => {
    const tick = () => {
      const req = http.get(`http://127.0.0.1:${port}/`, (res) => {
        res.resume();
        resolve();
      });
      req.on("error", () => {
        if (Date.now() - start > timeoutMs) {
          reject(new Error(`Preview server not ready on :${port}`));
        } else {
          setTimeout(tick, 400);
        }
      });
    };
    tick();
  });
}

async function main() {
  fs.mkdirSync(outDir, { recursive: true });

  console.log("→ vite build …");
  await run("npm", ["run", "build"], { cwd: desktopRoot });

  if (!fs.existsSync(distDir)) {
    throw new Error(`Missing build output: ${distDir}`);
  }

  console.log("→ vite preview …");
  const preview = spawn(
    "npx",
    ["vite", "preview", "--port", String(PREVIEW_PORT), "--strictPort"],
    { cwd: desktopRoot, stdio: "pipe", shell: false },
  );

  let previewLog = "";
  preview.stderr?.on("data", (d) => {
    previewLog += d.toString();
  });

  try {
    await waitForServer(PREVIEW_PORT);
    console.log("→ Playwright capture …");

    const browser = await chromium.launch({ channel: "chrome" });
    const context = await browser.newContext({
      viewport: VIEWPORT,
      deviceScaleFactor: 2,
      colorScheme: "dark",
      locale: "en-US",
    });
    await context.addInitScript(buildTauriMockInitScript());
    const page = await context.newPage();

    await page.goto(`http://127.0.0.1:${PREVIEW_PORT}/`, { waitUntil: "networkidle" });
    await page.waitForSelector(".shell-brand-mark", { timeout: 15_000 });
    await page.waitForTimeout(800);

    const nav = (label) =>
      page.locator("button.shell-nav-item").filter({ hasText: label });

    // Dashboard
    await page.screenshot({
      path: path.join(outDir, "dashboard.png"),
      fullPage: false,
    });
    console.log("  ✓ dashboard.png");

    // Protocol / logs
    await nav("Logs").click();
    await page.waitForSelector(".log-view", { timeout: 10_000 });
    await page.waitForTimeout(500);
    await page.screenshot({
      path: path.join(outDir, "protocol.png"),
      fullPage: false,
    });
    console.log("  ✓ protocol.png");

    // Settings
    await nav("Settings").click();
    await page.waitForSelector(".settings-save-bar", { timeout: 10_000 });
    await page.waitForTimeout(500);
    await page.screenshot({
      path: path.join(outDir, "settings.png"),
      fullPage: false,
    });
    console.log("  ✓ settings.png");

    // Interception overlay
    await nav("Dashboard").click();
    await page.locator("button.action-card-wrap").filter({ hasText: "Simulate sensitive detection" }).click();
    await page.waitForSelector(".intercept-panel", { timeout: 15_000 });
    await page.waitForTimeout(400);
    await page.screenshot({
      path: path.join(outDir, "interception.png"),
      fullPage: false,
    });
    console.log("  ✓ interception.png");

    await browser.close();
    console.log(`\nFertig → ${outDir}`);
  } finally {
    preview.kill("SIGTERM");
    if (previewLog) {
      console.error(previewLog);
    }
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
