<script>
  import { onMount } from "svelte";
  import { invokeSafe, isTauri } from "../tauri.js";
  import { t } from "../i18n.js";
  import {
    getNotificationPermission,
    requestNotificationPermission,
    openNotificationSettingsOs,
  } from "../notificationPrefs.js";
  import HelpTooltip from "./HelpTooltip.svelte";
  import SettingsSectionCard from "./ui/SettingsSectionCard.svelte";
  import ToggleRow from "./ui/ToggleRow.svelte";
  import StatusDot from "./ui/StatusDot.svelte";

  /** @type {Record<string, string>} */
  export let catalog;

  /** @type {(msg: string) => void} */
  export let onStatus = () => {};

  const categoryIds = [
    "pii",
    "financial",
    "health",
    "credentials",
    "sexual",
    "emotional",
  ];

  /** @type {Record<string, boolean>} */
  let cat = {};

  /** @type {string[]} */
  let endpoints = [""];

  let hfToken = "";
  let hfStatus = "";
  /** @type {{ id: string; file: string; url: string; label: string }[]} */
  let defaultModels = [];
  let selectedModelId = "";

  let httpsMitmEnabled = false;
  /** @type {{ chatgptWeb: boolean; claudeWeb: boolean; openaiApi: boolean; anthropicApi: boolean; otherTracked: boolean }} */
  let interceptTargets = {
    chatgptWeb: true,
    claudeWeb: true,
    openaiApi: true,
    anthropicApi: true,
    otherTracked: true,
  };
  let macosNetworkService = "Wi-Fi";
  /** @type {string[]} */
  let networkServices = [];
  let listenDisplay = "";
  let caPemPath = "";
  /** @type {{ status: { http: { enabled: boolean; server: string; port: number }; https: { enabled: boolean; server: string; port: number } }; pointsAtAdi: boolean; expectedHost: string; expectedPort: number } | null} */
  let proxyCheck = null;
  let servicesLoadError = "";
  let proxyCheckError = "";

  /** @type {'unsupported' | 'default' | 'granted' | 'denied'} */
  let notifPerm = "unsupported";

  function refreshNotifPermission() {
    notifPerm = getNotificationPermission();
  }

  async function requestNotifPermission() {
    await requestNotificationPermission();
    refreshNotifPermission();
    onStatus(t(catalog, "notificationRequestDone", ""));
  }

  async function openNotifSystemSettings() {
    try {
      await openNotificationSettingsOs();
      onStatus(t(catalog, "notificationOpenSettingsHint", ""));
    } catch (err) {
      onStatus(String(err));
    }
  }

  /** @param {'unsupported' | 'default' | 'granted' | 'denied'} perm */
  function notifStatusLabel(perm) {
    switch (perm) {
      case "granted":
        return t(catalog, "notificationStatusGranted", "");
      case "denied":
        return t(catalog, "notificationStatusDenied", "");
      case "default":
        return t(catalog, "notificationStatusDefault", "");
      default:
        return t(catalog, "notificationStatusUnsupported", "");
    }
  }

  function syncEndpointsFromSaved(/** @type {string[] | undefined} */ list) {
    if (list && list.length > 0) {
      endpoints = list.map((h) => String(h));
    } else {
      endpoints = [""];
    }
  }

  function addEndpoint() {
    endpoints = [...endpoints, ""];
  }

  /** @param {number} index */
  function removeEndpoint(index) {
    if (endpoints.length <= 1) {
      endpoints = [""];
      endpoints = endpoints;
      return;
    }
    endpoints = endpoints.filter((_, j) => j !== index);
  }

  async function refreshProxyCheck() {
    if (!isTauri()) return;
    proxyCheckError = "";
    try {
      proxyCheck = await invokeSafe("get_macos_proxy_for_service", {
        service: macosNetworkService.trim() || "Wi-Fi",
      });
    } catch (err) {
      proxyCheck = null;
      proxyCheckError = String(err);
    }
  }

  async function applySystemProxy() {
    try {
      await invokeSafe("apply_macos_system_proxy", {
        service: macosNetworkService.trim() || "Wi-Fi",
      });
      onStatus(t(catalog, "proxySetOk", ""));
      await refreshProxyCheck();
    } catch (err) {
      onStatus(String(err));
    }
  }

  async function clearSystemProxy() {
    try {
      await invokeSafe("clear_macos_system_proxy", {
        service: macosNetworkService.trim() || "Wi-Fi",
      });
      onStatus(t(catalog, "proxyClearedOk", ""));
      await refreshProxyCheck();
    } catch (err) {
      onStatus(String(err));
    }
  }

  async function runConnectSmokeTest() {
    if (!isTauri()) return;
    try {
      const msg = await invokeSafe("proxy_https_connect_smoke_test");
      onStatus(String(msg ?? t(catalog, "proxyConnectSmokeDone", "")));
    } catch (err) {
      onStatus(String(err));
    }
  }

  onMount(async () => {
    refreshNotifPermission();
    if (!isTauri()) {
      onStatus(t(catalog, "noTauri", ""));
      return;
    }
    try {
      const settings = await invokeSafe("load_settings");
      categoryIds.forEach((id) => {
        cat[id] = settings.categories?.includes(id) ?? true;
      });
      cat = { ...cat };
      syncEndpointsFromSaved(settings.endpoints);
      selectedModelId = settings.selected_model_id ?? "";
      httpsMitmEnabled = settings.https_mitm_enabled ?? false;
      if (settings.intercept_targets && typeof settings.intercept_targets === "object") {
        const it = settings.intercept_targets;
        interceptTargets = {
          chatgptWeb: it.chatgptWeb !== false,
          claudeWeb: it.claudeWeb !== false,
          openaiApi: it.openaiApi !== false,
          anthropicApi: it.anthropicApi !== false,
          otherTracked: it.otherTracked !== false,
        };
      }
      macosNetworkService =
        (settings.macos_network_service && String(settings.macos_network_service).trim()) ||
        "Wi-Fi";

      const hasToken = await invokeSafe("is_hf_token_configured");
      hfStatus = hasToken
        ? t(catalog, "tokenConfigured", "")
        : t(catalog, "tokenNotConfigured", "");
      defaultModels = await invokeSafe("list_default_models");
      if (
        selectedModelId &&
        !defaultModels.some((m) => m.id === selectedModelId) &&
        defaultModels[0]
      ) {
        selectedModelId = defaultModels[0].id;
      } else if (!selectedModelId && defaultModels[0]) {
        selectedModelId = defaultModels[0].id;
      }

      try {
        const pl = await invokeSafe("get_proxy_listen_payload");
        listenDisplay = pl.display ?? "";
      } catch {
        listenDisplay = "";
      }
      try {
        const p = await invokeSafe("get_adi_ca_paths");
        caPemPath = p.caPem ?? "";
      } catch {
        caPemPath = "";
      }
      try {
        networkServices = await invokeSafe("list_macos_network_services_cmd");
        servicesLoadError = "";
      } catch (err) {
        networkServices = [];
        servicesLoadError = String(err);
      }
      await refreshProxyCheck();
    } catch (err) {
      onStatus(String(err));
    }
  });

  async function saveToken() {
    const token = hfToken.trim();
    if (!token) {
      hfStatus = t(catalog, "tokenEmpty", "");
      return;
    }
    try {
      await invokeSafe("set_hf_token", { token });
      hfToken = "";
      hfStatus = t(catalog, "tokenSavedKeychain", "");
    } catch (err) {
      hfStatus = String(err);
    }
  }

  async function save() {
    try {
      const categories = categoryIds.filter((id) => cat[id]);
      const endpointsClean = endpoints.map((line) => line.trim()).filter(Boolean);
      if (endpointsClean.length === 0) {
        onStatus(t(catalog, "endpointsNeedOne", ""));
        return;
      }
      const saved = await invokeSafe("save_settings", {
        payload: {
          categories,
          endpoints: endpointsClean,
          selected_model_id: selectedModelId || null,
          https_mitm_enabled: httpsMitmEnabled,
          macos_network_service: macosNetworkService.trim() || "Wi-Fi",
          intercept_targets: interceptTargets,
        },
      });
      if (saved?.endpoints) {
        syncEndpointsFromSaved(saved.endpoints);
      }
      if (typeof saved?.https_mitm_enabled === "boolean") {
        httpsMitmEnabled = saved.https_mitm_enabled;
      }
      if (saved?.macos_network_service) {
        macosNetworkService = String(saved.macos_network_service).trim() || "Wi-Fi";
      }
      if (saved?.selected_model_id !== undefined) {
        selectedModelId = saved.selected_model_id || "";
      }
      if (saved?.intercept_targets && typeof saved.intercept_targets === "object") {
        const it = saved.intercept_targets;
        interceptTargets = {
          chatgptWeb: it.chatgptWeb !== false,
          claudeWeb: it.claudeWeb !== false,
          openaiApi: it.openaiApi !== false,
          anthropicApi: it.anthropicApi !== false,
          otherTracked: it.otherTracked !== false,
        };
      }
      if (Array.isArray(saved?.categories)) {
        categoryIds.forEach((id) => {
          cat[id] = saved.categories.includes(id);
        });
        cat = { ...cat };
      }
      onStatus(t(catalog, "settingsSaved", ""));
    } catch (err) {
      onStatus(String(err));
    }
  }

  $: endpointsTooltip = t(catalog, "endpointsTooltip", "");
</script>

<div class="settings-page">
  <div class="settings-grid">
    <SettingsSectionCard
      title={t(catalog, "settingsGroupClassification", "Klassifikation")}
      subtitle={t(catalog, "categoriesHelpSummary", "")}
      decor="purple"
    >
      <details class="settings-details">
        <summary>{t(catalog, "categoriesHelpSummary", "")}</summary>
        <p class="hint">{t(catalog, "categoriesHelpBody", "")}</p>
      </details>
      <div class="category-grid">
        {#each categoryIds as id}
          <label class="category-label">
            <input type="checkbox" bind:checked={cat[id]} />
            <span class="category-id">{id}</span>
          </label>
        {/each}
      </div>
    </SettingsSectionCard>

    <SettingsSectionCard
      title={t(catalog, "notificationSettingsTitle", "")}
      subtitle={t(catalog, "notificationSettingsIntro", "")}
      decor="slate"
    >
      <p class="status-line">
        {t(catalog, "notificationStatusLabel", "")}:
        <strong class="notif-perm notif-perm-{notifPerm}">{notifStatusLabel(notifPerm)}</strong>
      </p>
      <details class="settings-details">
        <summary>{t(catalog, "notificationBehaviorSummary", "")}</summary>
        <p class="hint">{t(catalog, "notificationBehaviorHint", "")}</p>
      </details>
      <div class="actions notification-actions">
        {#if notifPerm === "default"}
          <button type="button" on:click={requestNotifPermission}>
            {t(catalog, "notificationRequestButton", "")}
          </button>
        {/if}
        <button type="button" class="secondary" on:click={openNotifSystemSettings}>
          {t(catalog, "notificationOpenSettings", "")}
        </button>
        <button type="button" class="secondary" on:click={refreshNotifPermission}>
          {t(catalog, "notificationRefreshButton", "")}
        </button>
      </div>
    </SettingsSectionCard>

    <SettingsSectionCard
      title={t(catalog, "endpointsTitle", "")}
      subtitle={t(catalog, "endpointsTooltip", "")}
      decor="blue"
      wide
    >
      <div class="field-label-row">
        <HelpTooltip text={endpointsTooltip} />
      </div>
      <details class="settings-details">
        <summary>{t(catalog, "endpointsHelpSummary", "")}</summary>
        <p class="hint">{t(catalog, "endpointsHelpBody", "")}</p>
      </details>
      <ul class="endpoint-list">
        {#each endpoints as _, i}
          <li class="endpoint-row">
            <input
              type="text"
              bind:value={endpoints[i]}
              placeholder={t(catalog, "endpointsPlaceholder", "")}
              autocomplete="off"
              spellcheck="false"
              aria-label={t(catalog, "endpointsPlaceholder", "")}
            />
            <button
              type="button"
              class="secondary btn-icon"
              on:click={() => removeEndpoint(i)}
              title={t(catalog, "endpointsRemoveHost", "")}
              aria-label={t(catalog, "endpointsRemoveHost", "")}
            >−</button>
          </li>
        {/each}
      </ul>
      <button type="button" class="secondary" on:click={addEndpoint}>
        + {t(catalog, "endpointsAddHost", "")}
      </button>
    </SettingsSectionCard>

    <SettingsSectionCard
      title={t(catalog, "interceptSectionTitle", "")}
      subtitle={t(catalog, "interceptSectionHint", "")}
      decor="green"
      wide
    >
      <div class="toggle-list">
        <ToggleRow
          label={t(catalog, "interceptChatgptWeb", "")}
          meta="chatgpt.com, chat.openai.com …"
          bind:checked={interceptTargets.chatgptWeb}
        />
        <ToggleRow
          label={t(catalog, "interceptClaudeWeb", "")}
          meta="claude.ai …"
          bind:checked={interceptTargets.claudeWeb}
        />
        <ToggleRow
          label={t(catalog, "interceptOpenaiApi", "")}
          meta="api.openai.com …"
          bind:checked={interceptTargets.openaiApi}
        />
        <ToggleRow
          label={t(catalog, "interceptAnthropicApi", "")}
          meta="api.anthropic.com"
          bind:checked={interceptTargets.anthropicApi}
        />
        <ToggleRow
          label={t(catalog, "interceptOtherTracked", "")}
          meta="localhost, eigene Hosts …"
          bind:checked={interceptTargets.otherTracked}
        />
      </div>
    </SettingsSectionCard>

    <SettingsSectionCard
      title={t(catalog, "proxySectionTitle", "")}
      subtitle={t(catalog, "proxyAutoRestoreHint", "")}
      decor="orange"
      wide
    >
      <div class="proxy-stats">
        <div class="proxy-stat">
          <span class="proxy-stat-label">{t(catalog, "proxyListenLabel", "")}</span>
          <strong class="mono">{listenDisplay || "—"}</strong>
        </div>
        {#if proxyCheck}
          <div class="proxy-stat">
            <StatusDot tone={proxyCheck.pointsAtAdi ? "ok" : "warn"} />
            <span>{proxyCheck.pointsAtAdi ? t(catalog, "proxyPointsAtAdi", "") : t(catalog, "proxyNotPointing", "")}</span>
          </div>
        {/if}
      </div>

      <label class="block-label">
        <input type="checkbox" bind:checked={httpsMitmEnabled} />
        {t(catalog, "httpsMitmLabel", "")}
        <HelpTooltip text={t(catalog, "mitmWarning", "")} />
      </label>
      <details class="settings-details">
        <summary>{t(catalog, "mitmHelpSummary", "")}</summary>
        <p class="hint hint-pre">{t(catalog, "mitmWarning", "")}</p>
      </details>

      <label class="block-label field-top" for="adi-net-svc">{t(catalog, "networkServiceLabel", "")}</label>
      <input
        id="adi-net-svc"
        class="text-input"
        list="adi-network-services"
        bind:value={macosNetworkService}
        autocomplete="off"
      />
      <datalist id="adi-network-services">
        {#each networkServices as s}
          <option value={s}></option>
        {/each}
      </datalist>
      {#if servicesLoadError}
        <p class="hint warn">{t(catalog, "servicesLoadError", "")}: {servicesLoadError}</p>
      {/if}

      <div class="actions proxy-actions">
        <button type="button" class="secondary" on:click={refreshProxyCheck}>
          {t(catalog, "refreshProxyStatus", "")}
        </button>
        <button type="button" on:click={applySystemProxy}>
          {t(catalog, "applySystemProxy", "")}
        </button>
        <button type="button" class="secondary" on:click={clearSystemProxy}>
          {t(catalog, "clearSystemProxy", "")}
        </button>
        <button type="button" class="secondary" on:click={runConnectSmokeTest}>
          {t(catalog, "proxyConnectSmokeTest", "")}
        </button>
      </div>
      <details class="settings-details">
        <summary>{t(catalog, "proxySmokeHelpSummary", "")}</summary>
        <p class="hint">{t(catalog, "proxyConnectSmokeHint", "")}</p>
      </details>

      {#if proxyCheck}
        <div class="proxy-detail-grid">
          <div class="proxy-detail">
            <span class="subsection-heading">{t(catalog, "proxyHttpLine", "")}</span>
            <p class="status-line">
              {proxyCheck.status.http.enabled ? t(catalog, "proxyOn", "") : t(catalog, "proxyOff", "")}
              — {proxyCheck.status.http.server}:{proxyCheck.status.http.port}
            </p>
          </div>
          <div class="proxy-detail">
            <span class="subsection-heading">{t(catalog, "proxyHttpsLine", "")}</span>
            <p class="status-line">
              {proxyCheck.status.https.enabled ? t(catalog, "proxyOn", "") : t(catalog, "proxyOff", "")}
              — {proxyCheck.status.https.server}:{proxyCheck.status.https.port}
            </p>
          </div>
        </div>
      {:else if proxyCheckError}
        <p class="hint warn">{t(catalog, "proxyStatusLoadError", "")}: {proxyCheckError}</p>
      {:else}
        <p class="hint">{t(catalog, "macosOnlyHint", "")}</p>
      {/if}

      <h4 class="subsection-heading">{t(catalog, "caPathTitle", "")}</h4>
      <p class="mono-path">{caPemPath || "—"}</p>
      <details class="settings-details">
        <summary>{t(catalog, "caHelpSummary", "")}</summary>
        <p class="hint hint-pre">{t(catalog, "caTrustHint", "")}</p>
      </details>
    </SettingsSectionCard>

    <SettingsSectionCard
      title={t(catalog, "settingsGroupAdvanced", "Erweitert")}
      subtitle={t(catalog, "onboardingHfTokenTip", "")}
      decor="slate"
      wide
    >
      <p class="section-title inner">{t(catalog, "hfTokenTitle", "")}</p>
      <p class="status-line">{hfStatus}</p>
      <input type="password" placeholder="hf_xxx…" bind:value={hfToken} />
      <div class="actions">
        <button type="button" class="secondary" on:click={saveToken}>
          {t(catalog, "saveHfToken", "")}
        </button>
      </div>

      <p class="section-title inner">{t(catalog, "defaultModelsTitle", "")}</p>
      <select bind:value={selectedModelId}>
        {#each defaultModels as m}
          <option value={m.id}>
            {m.label} ({m.file}){m.installed ? " ✓ installiert" : " — fehlt"}
          </option>
        {/each}
      </select>
    </SettingsSectionCard>
  </div>

  <footer class="settings-save-bar">
    <button type="button" class="settings-save-btn" on:click={save}>
      {t(catalog, "saveSettings", "")}
    </button>
  </footer>
</div>

<style>
  .settings-page {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    min-height: 0;
  }

  .settings-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-2);
  }

  .settings-save-bar {
    position: sticky;
    bottom: 0;
    z-index: 5;
    display: flex;
    justify-content: flex-end;
    padding: var(--space-2) 0 0;
    margin-top: var(--space-1);
    background: linear-gradient(180deg, transparent, var(--bg) 35%);
  }

  .settings-save-btn {
    min-width: 10rem;
    padding: 12px 20px;
    font-size: var(--text-base);
  }

  .toggle-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .proxy-stats {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin-bottom: var(--space-2);
    padding: var(--space-2);
    border-radius: var(--radius-md);
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--border);
  }

  .proxy-stat {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }

  .proxy-stat-label {
    color: var(--muted);
    font-size: var(--text-xs);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  .proxy-detail-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
    gap: var(--space-2);
    margin-top: var(--space-2);
  }

  .proxy-detail {
    padding: var(--space-2);
    border-radius: var(--radius-md);
    background: rgba(255, 255, 255, 0.02);
    border: 1px solid var(--border);
  }

  .section-title.inner {
    margin-top: var(--space-2);
  }

  .section-title.inner:first-child {
    margin-top: 0;
  }

  .field-top {
    margin-top: var(--space-2);
  }

  @media (max-width: 900px) {
    .settings-grid {
      grid-template-columns: 1fr;
    }
  }

  .block-label {
    display: flex;
    flex-direction: row;
    align-items: flex-start;
    gap: 10px;
    margin-top: 0.75rem;
    cursor: pointer;
  }

  .block-label input[type="checkbox"] {
    margin-top: 0.2rem;
  }
  .hint-pre {
    white-space: pre-wrap;
  }
  .hint.warn {
    color: #f0a04d;
  }
  .status-line.ok {
    color: var(--ok, #4ade80);
  }
  .status-line.warn {
    color: var(--warn, #fbbf24);
  }
  .text-input {
    width: min(100%, 28rem);
    display: block;
    margin-bottom: 0.35rem;
  }
  .mono-path {
    font-family: ui-monospace, monospace;
    font-size: 0.8rem;
    word-break: break-all;
    margin: 0.25rem 0;
  }
  .proxy-actions {
    flex-wrap: wrap;
    gap: 0.5rem;
  }
  .category-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(140px, 1fr));
    gap: 8px;
    margin-top: 10px;
  }
  .category-label {
    display: flex;
    flex-direction: row;
    align-items: center;
    justify-content: flex-start;
    gap: 10px;
    font-size: var(--text-sm, 0.8125rem);
    color: var(--text-secondary, #cbd5e1);
    cursor: pointer;
    min-height: 1.5rem;
    padding: 8px 10px;
    border-radius: var(--radius-md);
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--border);
  }
  .category-label input[type="checkbox"] {
    order: 0;
    margin: 0;
  }
  .category-id {
    order: 1;
    flex: 1;
    min-width: 0;
    font-family: ui-monospace, monospace;
    font-size: 0.8rem;
    line-height: 1.4;
  }
  .notification-actions {
    flex-wrap: wrap;
    gap: 0.5rem;
  }
  .notif-perm-granted {
    color: var(--ok, #4ade80);
  }
  .notif-perm-denied {
    color: var(--warn, #fbbf24);
  }
  .notif-perm-default {
    color: var(--muted, #94a3b8);
  }
  .notif-perm-unsupported {
    color: var(--muted, #94a3b8);
  }
  .subsection-heading {
    margin: 1rem 0 0.5rem;
    font-size: var(--text-sm, 0.8125rem);
    font-weight: 600;
    color: var(--muted, #94a3b8);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }
</style>
