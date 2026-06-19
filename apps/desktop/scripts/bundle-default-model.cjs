#!/usr/bin/env node
/**
 * Lädt das Standard-GGUF für den Installer-Build herunter (einmalig, gecacht).
 * Quelle: config/app.json → default_model_file / default_model_url
 */
const fs = require("fs");
const path = require("path");
const https = require("https");
const http = require("http");

const workspaceRoot = path.resolve(__dirname, "../../..");
const appJsonPath = path.join(workspaceRoot, "config/app.json");
const outDir = path.resolve(__dirname, "../src-tauri/bundled-models");

function readConfig() {
  const raw = fs.readFileSync(appJsonPath, "utf8");
  return JSON.parse(raw);
}

function download(url, dest) {
  return new Promise((resolve, reject) => {
    const file = fs.createWriteStream(dest);
    const get = url.startsWith("https") ? https.get : http.get;
    get(url, (res) => {
      if (res.statusCode && res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
        file.close();
        fs.unlinkSync(dest);
        return download(res.headers.location, dest).then(resolve, reject);
      }
      if (res.statusCode !== 200) {
        file.close();
        fs.unlinkSync(dest);
        return reject(new Error(`HTTP ${res.statusCode} for ${url}`));
      }
      res.pipe(file);
      file.on("finish", () => file.close(resolve));
    }).on("error", (err) => {
      file.close();
      fs.unlink(dest, () => reject(err));
    });
  });
}

async function main() {
  const cfg = readConfig();
  const fileName = cfg.default_model_file;
  const url = cfg.default_model_url;
  if (!fileName || !url) {
    console.error("config/app.json: default_model_file und default_model_url erforderlich");
    process.exit(1);
  }
  fs.mkdirSync(outDir, { recursive: true });
  const dest = path.join(outDir, fileName);
  if (fs.existsSync(dest) && fs.statSync(dest).size > 1_000_000) {
    console.log(`Basismodell bereits vorhanden: ${dest}`);
    return;
  }
  console.log(`Lade Basismodell von ${url} …`);
  await download(url, dest);
  const mb = (fs.statSync(dest).size / (1024 * 1024)).toFixed(1);
  console.log(`Fertig: ${dest} (${mb} MB)`);
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
