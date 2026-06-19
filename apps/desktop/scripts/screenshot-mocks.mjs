/** Mock responses for Tauri `invoke` during Playwright screenshot capture. */

export const MOCK_DIAGNOSTICS = {
  embeddedProxyOk: true,
  trackedHostCount: 8,
  trackedHostsSample: ["chatgpt.com", "claude.ai", "api.openai.com", "api.anthropic.com"],
  httpsMitmEnabled: true,
  macosProxyPointsAtAdi: true,
  macosProxyReadOk: true,
  caPemExists: true,
  systemProxyManagedByAdi: true,
  selectedGgufRelativePath: "models/qwen2.5-1.5b-instruct-q4_k_m.gguf",
  selectedGgufExists: true,
  classifierNote:
    "Klassifikation: llama.cpp (lokales GGUF). Pfad: ~/Library/Application Support/com.adi.desktop/OpenADI/models/qwen2.5-1.5b-instruct-q4_k_m.gguf",
  classifierTelemetry: { enabled: true, phase: "idle", detail: "", lastRunMs: 0 },
};

export const MOCK_LOGS = [
  {
    tsUnixMs: Date.now() - 120_000,
    level: "info",
    message: "ADI-Proxy startet auf 127.0.0.1:18443; überwachte Hosts (8): chatgpt.com, claude.ai, …",
  },
  {
    tsUnixMs: Date.now() - 90_000,
    level: "info",
    message:
      "ADI-CA im Anmelde-Schlüsselbund für SSL vertraut (App-Start / HTTPS-MITM aktiv): …/OpenADI/certs/adi-ca.pem",
  },
  {
    tsUnixMs: Date.now() - 60_000,
    level: "intercept",
    message:
      "Abgefangen [POST chatgpt.com/backend-api/conversation] Kategorien: financial, pii — Credit card number detected in user message",
  },
  {
    tsUnixMs: Date.now() - 45_000,
    level: "model",
    message: "[Modell IN] Klassifikator-Eingabetext [1/1]: Please review my invoice and card ending 4242 …",
  },
  {
    tsUnixMs: Date.now() - 44_000,
    level: "model",
    message:
      '[Modell OUT] Geparstes JSON [1/1]: {"sensitive":true,"categories":["financial","pii"],"reason":"Payment data in prompt"}',
  },
  {
    tsUnixMs: Date.now() - 30_000,
    level: "decision",
    message: "Entscheidung: abort (financial, pii)",
  },
  {
    tsUnixMs: Date.now() - 15_000,
    level: "info",
    message: "MITM: Client-TLS zu chatgpt.com OK — Browser hat das ADI-Zertifikat akzeptiert",
  },
];

export const MOCK_DETECTION = {
  decisionId: "11111111-2222-3333-4444-555555555555",
  reason:
    "This message appears to include financial account details and personally identifiable information.",
  categories: ["financial", "pii"],
  host: "chatgpt.com",
  method: "POST",
  path: "/backend-api/conversation",
};

export const MOCK_SETTINGS = {
  categories: ["pii", "financial", "health", "credentials", "sexual", "emotional"],
  endpoints: [
    "chatgpt.com",
    "claude.ai",
    "api.openai.com",
    "api.anthropic.com",
    "openai.com",
  ],
  selectedModelId: "Qwen/Qwen2.5-1.5B-Instruct-GGUF",
  httpsMitmEnabled: true,
  macosNetworkService: "Wi-Fi",
  interceptTargets: {
    chatgptWeb: true,
    claudeWeb: true,
    openaiApi: true,
    anthropicApi: true,
    otherTracked: true,
  },
};

export const MOCK_MODELS = [
  {
    id: "Qwen/Qwen2.5-1.5B-Instruct-GGUF",
    file: "qwen2.5-1.5b-instruct-q4_k_m.gguf",
    url: "https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/qwen2.5-1.5b-instruct-q4_k_m.gguf",
    label: "Qwen 2.5 1.5B Instruct (Q4_K_M)",
    installed: true,
  },
];

/** @returns {string} Playwright addInitScript source */
export function buildTauriMockInitScript() {
  return `
    (function () {
      const callbacks = {};
      let callbackId = 1;
      let pendingDetection = null;

      const MOCK_DIAGNOSTICS = ${JSON.stringify(MOCK_DIAGNOSTICS)};
      const MOCK_LOGS = ${JSON.stringify(MOCK_LOGS)};
      const MOCK_DETECTION = ${JSON.stringify(MOCK_DETECTION)};
      const MOCK_SETTINGS = ${JSON.stringify(MOCK_SETTINGS)};
      const MOCK_MODELS = ${JSON.stringify(MOCK_MODELS)};

      const eventListeners = {};

      function runEvent(event, payload) {
        const ids = eventListeners[event] || [];
        for (const id of ids) {
          const cb = callbacks[id];
          if (typeof cb === "function") {
            cb({ event, payload, id: 0 });
          }
        }
      }

      window.__TAURI_INTERNALS__ = {
        transformCallback(cb) {
          const id = callbackId++;
          callbacks[id] = cb;
          return id;
        },
        unregisterCallback(id) {
          delete callbacks[id];
        },
        convertFileSrc(path) {
          return path;
        },
        async invoke(cmd, args = {}) {
          switch (cmd) {
            case "plugin:event|listen": {
              const id = Math.floor(Math.random() * 1e9);
              const list = eventListeners[args.event] || (eventListeners[args.event] = []);
              list.push(args.handler);
              return id;
            }
            case "plugin:event|unlisten":
              return null;
            case "get_onboarding_status":
              return {
                needed: false,
                modelReady: true,
                caReady: true,
                proxyReady: true,
                networkService: "Wi-Fi",
                bundledModelInstalled: true,
              };
            case "get_app_logs":
              return MOCK_LOGS;
            case "get_proxy_diagnostics":
              return MOCK_DIAGNOSTICS;
            case "get_proxy_health":
              return true;
            case "poll_detections":
              if (pendingDetection) {
                const item = pendingDetection;
                pendingDetection = null;
                return [item];
              }
              return [];
            case "simulate_detection":
              pendingDetection = { ...MOCK_DETECTION };
              setTimeout(() => runEvent("intercept-detection", {
                reason: MOCK_DETECTION.reason,
                host: MOCK_DETECTION.host,
                method: MOCK_DETECTION.method,
                path: MOCK_DETECTION.path,
              }), 50);
              return null;
            case "load_settings":
              return MOCK_SETTINGS;
            case "list_default_models":
              return MOCK_MODELS;
            case "is_hf_token_configured":
              return false;
            case "list_macos_network_services_cmd":
              return ["Wi-Fi", "Ethernet", "Thunderbolt Bridge"];
            case "get_proxy_listen_payload":
              return { display: "127.0.0.1:18443", host: "127.0.0.1", port: 18443 };
            case "get_adi_ca_paths":
              return {
                caPem: "/Users/demo/Library/Application Support/com.adi.desktop/OpenADI/certs/adi-ca.pem",
                caKeyPem: "/Users/demo/Library/Application Support/com.adi.desktop/OpenADI/certs/adi-ca.key.pem",
              };
            case "get_macos_proxy_for_service":
              return {
                status: {
                  http: { enabled: true, server: "127.0.0.1", port: 18443 },
                  https: { enabled: true, server: "127.0.0.1", port: 18443 },
                },
                pointsAtAdi: true,
                expectedHost: "127.0.0.1",
                expectedPort: 18443,
              };
            default:
              return null;
          }
        },
      };
      window.__TAURI__ = {};
    })();
  `;
}
