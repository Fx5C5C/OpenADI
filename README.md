<p align="center">
  <img src="docs/screenshots/dashboard.png" alt="OpenADI Dashboard" width="720" />
</p>

<h1 align="center">OpenADI</h1>

<p align="center">
  <strong>Local-first privacy guardian for AI traffic.</strong><br/>
  Intercept, classify, and decide — before sensitive data leaves your machine.
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License MIT" /></a>
  <a href="#"><img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows-lightgrey" alt="Platform" /></a>
  <a href="#"><img src="https://img.shields.io/badge/stack-Rust%20%2B%20Tauri%20%2B%20Svelte-orange" alt="Stack" /></a>
  <a href="#"><img src="https://img.shields.io/badge/telemetry-none-success" alt="No telemetry" /></a>
</p>

<p align="center">
  <a href="#features">Features</a> •
  <a href="#how-it-works">How it works</a> •
  <a href="#screenshots">Screenshots</a> •
  <a href="#quick-start">Quick start</a> •
  <a href="#build">Build</a> •
  <a href="#privacy--security">Privacy</a> •
  <a href="#contributing">Contributing</a>
</p>

---

## Why OpenADI?

When you use ChatGPT, Claude, or other AI APIs, prompts can contain **PII, credentials, health data, or financial details**. OpenADI sits between your apps and the internet as a **local HTTP(S) proxy**:

- Watches configured AI hosts only (not your whole traffic)
- Runs a **local GGUF classifier** (Qwen 2.5 1.5B via llama.cpp) — no cloud classification
- Lets **you** decide: block, anonymise, or forward
- Stores **no telemetry**; decision metadata is encrypted locally

UI available in **English** and **German**.

---

## Features

| | |
|---|---|
| **Local proxy** | Embedded listener on `127.0.0.1:18443` with hot-reloadable host list |
| **HTTPS MITM** | Optional TLS termination for tracked hosts (macOS Keychain CA trust) |
| **LLM classifier** | Bundled Qwen 2.5 1.5B GGUF — runs fully offline after install |
| **Decision UI** | Tray app, interception overlay, floating decision window |
| **Structured logs** | Filter by `intercept`, `decision`, `model`, errors |
| **Model manager** | HuggingFace GGUF search & download (token in Keychain) |
| **macOS onboarding** | CA install, system proxy, one-time setup wizard |

---

## How it works

```mermaid
flowchart LR
  subgraph apps [Your apps]
    Browser[Browser / IDE]
  end
  subgraph openadi [OpenADI on localhost]
    Proxy[ADI Proxy :18443]
    Classifier[Local GGUF classifier]
    UI[Desktop UI + Tray]
  end
  subgraph upstream [Internet]
    AI[chatgpt.com · claude.ai · APIs …]
  end
  Browser -->|HTTP/S via system proxy| Proxy
  Proxy --> Classifier
  Classifier -->|sensitive?| UI
  UI -->|your choice| Proxy
  Proxy --> AI
```

1. Browser/system proxy points to OpenADI.
2. For tracked hosts, POST/PUT bodies are extracted and classified locally.
3. If sensitive → UI prompts you; proxy waits for your decision.
4. Otherwise → request is forwarded (fail-open on classifier timeout).

Details: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md)

---

## Demo
<!-- https://github.com/Fx5C5C/OpenADI/assets/main/docs/demo/openadi-demo.mp4 -->

> **Demo video:** Record a 30–60s walkthrough and add `docs/demo/openadi-demo.mp4`, or link a YouTube URL here.  
> Instructions: [`docs/demo/RECORDING.md`](docs/demo/RECORDING.md)

---

## Screenshots

Real captures from the production UI (regenerate anytime with `npm run screenshots:capture` in `apps/desktop/`).

<table>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/dashboard.png" alt="Dashboard with proxy and classifier status" />
      <br/><sub><b>Dashboard</b> — proxy health, classifier, tracked hosts, quick actions</sub>
    </td>
    <td width="50%">
      <img src="docs/screenshots/interception.png" alt="Interception decision overlay" />
      <br/><sub><b>Interception</b> — categories, block / anonymise / forward</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/protocol.png" alt="Log console with intercept decision model filters" />
      <br/><sub><b>Protocol</b> — live trace: interceptions, decisions, model I/O</sub>
    </td>
    <td width="50%">
      <img src="docs/screenshots/settings.png" alt="Settings panel with proxy and MITM options" />
      <br/><sub><b>Settings</b> — categories, endpoints, MITM, system proxy</sub>
    </td>
  </tr>
</table>

```bash
cd apps/desktop && npm run screenshots:capture
# Requires: Google Chrome (Playwright uses channel: chrome)
# Output: docs/screenshots/{dashboard,protocol,settings,interception}.png
```

---

## Quick start

### Prerequisites

- **Rust** stable ([rustup.rs](https://rustup.rs))
- **Node.js** 20+
- **macOS 11+** (full onboarding: CA, system proxy, Keychain)
- **Windows** (desktop build; MITM/onboarding partially macOS-focused today)

### Development

```bash
git clone https://github.com/Fx5C5C/OpenADI.git
cd OpenADI/apps/desktop
npm install
npm run tauri:dev
```

### macOS release build (DMG)

```bash
cd apps/desktop
npm run tauri:build:macos
# Output: ../../target/release/bundle/dmg/*.dmg
```

Downloads the default GGUF (~1.1 GB) on first build if missing — see [`models/MODELS.md`](models/MODELS.md).

### Windows release build (NSIS)

On a Windows machine with **Visual Studio Build Tools** (C++ workload):

```powershell
cd apps\desktop
npm install
npm run tauri:build:windows
# Output: ..\..\target\release\bundle\nsis\*.exe
```

Optional MSI (requires WiX Toolset v3):

```powershell
node scripts/tauri-build-win.cjs -- --target msi
```

### Standalone proxy (no UI)

```bash
cargo run -p adi-core
```

Useful env vars — see [`.env.example`](.env.example).

---

## Project layout

```
OpenADI/
├── apps/desktop/          # Tauri v2 + Svelte UI
├── crates/adi-core/       # Proxy, classifier, onboarding, models
├── config/                # Default endpoints & model catalog
├── docs/                  # Architecture, UI notes, screenshots
└── models/MODELS.md       # Why Qwen 2.5 1.5B
```

---

## Configuration

| File | Purpose |
|------|---------|
| `config/endpoints.json` | AI hostnames to watch |
| `config/app.json` | Default GGUF model & sensitivity categories |
| `~/Library/Application Support/.../OpenADI/` | Runtime settings, certs, models (production) |

**Secrets never belong in git.** HuggingFace tokens and encryption keys use the **macOS Keychain** (or env vars for dev).

---

## Privacy & security

- **No telemetry**, no external analytics
- Payloads processed **in memory** for the active request
- Decision log: **encrypted** metadata only (`decisions.log.enc`)
- Local **ADI CA** for HTTPS MITM — you must explicitly trust it
- **Fail-open** on classifier timeout (request continues if model is slow)

Read the MITM warnings in the app settings before enabling HTTPS interception.

---

## Roadmap

- [ ] Windows CA trust & system proxy onboarding
- [ ] CI builds for macOS + Windows releases
- [ ] Firefox certificate import helper

---

## Contributing

Issues and PRs welcome. Please do **not** commit:

- `runtime/`, `local/`, `.env`, `*.gguf`, or Keychain exports

---

## License

[MIT](LICENSE) — Copyright (c) 2026 OpenADI Contributors

---

<p align="center">
  <sub>Built with Rust, Tauri 2, Svelte, and llama.cpp · Made for people who read the prompt before it leaves the machine.</sub>
</p>
