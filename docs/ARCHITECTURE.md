# ADI Architecture (Phase 1)

## Components

- `crates/adi-core`
  - `proxy`: listener, HTTP forwarder, CONNECT tunnel, endpoint filtering
  - `classifier`: stub classifier API returning `sensitive=false`
  - `app_config`: centralized model/category defaults
  - `config`: endpoint list loader/matcher
  - `decision_store`: encrypted decision metadata + salted pattern hashing
  - `keychain`: macOS secret storage fallback
  - `payload`: JSON/text extraction for AI request prompts/messages
  - `onboarding`: macOS CA/proxy setup wrappers
  - `models`: HuggingFace GGUF search and download
- `apps/desktop`
  - `src-tauri`: tray orchestration + commands
  - `web`: settings, decision popup, model search/download UI
- `config/endpoints.json`
  - Seeded AI host list for selective inspection

## Request flow (current)

1. Proxy accepts inbound connection on `127.0.0.1:18443`.
2. `CONNECT` requests are tunneled to upstream target.
3. Non-`CONNECT` requests:
   - Resolve host from URI/Host header.
   - If host is in configured AI list and method is `POST`/`PUT`, inspect with stub classifier.
   - Forward upstream via HTTP client.
4. Response is streamed back to the caller.
5. If classifier exceeds timeout (2s), request is auto-forwarded fail-open.
6. `GET /__adi/health` returns readiness status for local supervision.

## Desktop flow

1. Tray icon keeps app available in background.
2. Detection events are emitted via Tauri event bus.
3. Decision popup displays reason, categories, actions, and remember checkbox.
4. Settings are stored in `runtime/settings.json`.
5. Model search and downloads are initiated from UI and executed by backend commands.

## Privacy posture (current)

- No telemetry.
- Intercepted payload content is handled in-memory in request lifecycle.
- Decision persistence stores encrypted metadata only and a truncated salted hash prefix.
- Decision logs are rotated at size limit with bounded retained history.
- Local CA material is generated and stored in runtime directory for setup operations.

## Hardening notes

- Endpoint settings are validated and deduplicated before write.
- Download operations are constrained to HuggingFace HTTPS URLs and `.gguf` targets.
- Shutdown path supports signal-triggered stop and optional proxy restoration.
- Decision-log encryption key resolves from env or macOS Keychain fallback.
