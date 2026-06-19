<script>
  import { createEventDispatcher, onMount } from "svelte";
  import { invokeSafe } from "../tauri.js";
  import { t } from "../i18n.js";
  import HelpTooltip from "./HelpTooltip.svelte";
  import StatusDot from "./ui/StatusDot.svelte";

  /** @type {Record<string, string>} */
  export let catalog;

  const dispatch = createEventDispatcher();

  /** @type {number} */
  let step = 0;
  const totalSteps = 5;

  let networkService = "Wi-Fi";
  /** @type {string[]} */
  let networkServices = [];
  let httpsMitm = true;
  let hfToken = "";
  let status = "";
  let busy = false;

  /** @type {{ needed: boolean; modelReady: boolean; caReady: boolean; proxyReady: boolean; networkService: string; bundledModelInstalled: boolean } | null} */
  let ob = null;

  const stepTitles = [
    "onboardingStepWelcome",
    "onboardingStepNetwork",
    "onboardingStepCa",
    "onboardingStepProxy",
    "onboardingStepFinish",
  ];

  async function refreshStatus() {
    ob = await invokeSafe("get_onboarding_status");
    if (ob?.networkService) {
      networkService = ob.networkService;
    }
  }

  onMount(async () => {
    try {
      networkServices = (await invokeSafe("list_macos_network_services_cmd")) ?? [];
    } catch {
      networkServices = [];
    }
    await refreshStatus();
    await invokeSafe("ensure_default_model");
    await refreshStatus();
  });

  async function runStepAction() {
    status = "";
    busy = true;
    try {
      if (step === 1) {
        await invokeSafe("save_settings", {
          payload: {
            categories: ["pii", "financial", "health", "credentials", "sexual", "emotional"],
            endpoints: [
              "chatgpt.com",
              "claude.ai",
              "api.openai.com",
              "api.anthropic.com",
            ],
            selected_model_id: null,
            https_mitm_enabled: false,
            macos_network_service: networkService.trim() || "Wi-Fi",
            intercept_targets: {
              chatgptWeb: true,
              claudeWeb: true,
              openaiApi: true,
              anthropicApi: true,
              otherTracked: true,
            },
          },
        });
      } else if (step === 2) {
        await invokeSafe("install_adi_ca_login");
      } else if (step === 3) {
        await invokeSafe("apply_macos_system_proxy", {
          service: networkService.trim() || "Wi-Fi",
        });
      } else if (step === 4) {
        const settings = await invokeSafe("load_settings");
        await invokeSafe("save_settings", {
          payload: {
            ...settings,
            https_mitm_enabled: httpsMitm,
            macos_network_service: networkService.trim() || "Wi-Fi",
          },
        });
        if (hfToken.trim()) {
          await invokeSafe("set_hf_token", { token: hfToken.trim() });
        }
        await invokeSafe("complete_onboarding");
        dispatch("done");
        return;
      }
      await refreshStatus();
      step = Math.min(step + 1, totalSteps - 1);
    } catch (err) {
      status = String(err);
    } finally {
      busy = false;
    }
  }

  function skip() {
    invokeSafe("complete_onboarding").finally(() => dispatch("done"));
  }

  $: progressPct = ((step + 1) / totalSteps) * 100;
</script>

<div class="onboarding-backdrop" role="dialog" aria-modal="true" aria-labelledby="ob-title">
  <div class="onboarding-shell">
    <div class="onboarding-card">
      <header class="onboarding-header">
        <div>
          <p class="onboarding-step-label">
            {t(catalog, "onboardingStep", "Schritt")} {step + 1} / {totalSteps}
          </p>
          <h2 id="ob-title">{t(catalog, "onboardingTitle", "Ersteinrichtung")}</h2>
          <p class="hint" style="margin: 6px 0 0">
            {t(catalog, stepTitles[step] ?? "onboardingStepWelcome", "")}
          </p>
        </div>
      </header>

      <div class="onboarding-progress-track" aria-hidden="true">
        <span class="onboarding-progress-fill" style="width: {progressPct}%"></span>
      </div>

      <div class="onboarding-steps" aria-hidden="true">
        {#each Array(totalSteps) as _, i}
          <span
            class="onboarding-step-dot"
            class:onboarding-step-dot--done={i < step}
            class:onboarding-step-dot--active={i === step}
          ></span>
        {/each}
      </div>

      {#if step === 0}
        <section class="onboarding-body">
          <p>{t(catalog, "onboardingWelcome", "")}</p>
          <ul class="onboarding-checklist">
            <li class:ok={ob?.modelReady}>
              <StatusDot tone={ob?.modelReady ? "ok" : "unknown"} />
              {t(catalog, "onboardingCheckModel", "")}
            </li>
            <li class:ok={ob?.caReady}>
              <StatusDot tone={ob?.caReady ? "ok" : "unknown"} />
              {t(catalog, "onboardingCheckCa", "")}
            </li>
            <li class:ok={ob?.proxyReady}>
              <StatusDot tone={ob?.proxyReady ? "ok" : "unknown"} />
              {t(catalog, "onboardingCheckProxy", "")}
            </li>
          </ul>
        </section>
      {:else if step === 1}
        <section class="onboarding-body">
          <div class="field-label-row">
            <label for="ob-net">{t(catalog, "networkServiceLabel", "")}</label>
            <HelpTooltip text={t(catalog, "onboardingNetworkTip", "")} />
          </div>
          <input
            id="ob-net"
            class="text-input"
            list="ob-net-list"
            bind:value={networkService}
            autocomplete="off"
          />
          <datalist id="ob-net-list">
            {#each networkServices as s}
              <option value={s}></option>
            {/each}
          </datalist>
        </section>
      {:else if step === 2}
        <section class="onboarding-body">
          <p>{t(catalog, "onboardingCaBody", "")}</p>
          <details class="settings-details">
            <summary>{t(catalog, "caHelpSummary", "")}</summary>
            <p class="hint hint-pre">{t(catalog, "caTrustHint", "")}</p>
          </details>
        </section>
      {:else if step === 3}
        <section class="onboarding-body">
          <p>{t(catalog, "onboardingProxyBody", "")}</p>
          <div class="proxy-status-pill">
            <StatusDot tone={ob?.proxyReady ? "ok" : "warn"} />
            <span>
              {ob?.proxyReady
                ? t(catalog, "proxyPointsAtAdi", "")
                : t(catalog, "proxyNotPointing", "")}
            </span>
          </div>
        </section>
      {:else}
        <section class="onboarding-body">
          <label class="block-label">
            <input type="checkbox" bind:checked={httpsMitm} />
            {t(catalog, "httpsMitmLabel", "")}
            <HelpTooltip text={t(catalog, "mitmWarning", "")} />
          </label>
          <details class="settings-details">
            <summary>{t(catalog, "hfTokenTitle", "")} ({t(catalog, "onboardingOptional", "optional")})</summary>
            <input type="password" placeholder="hf_xxx…" bind:value={hfToken} class="text-input" />
          </details>
          <p class="hint">{t(catalog, "onboardingFinishHint", "")}</p>
        </section>
      {/if}

      {#if status}
        <p class="onboarding-error" role="alert">{status}</p>
      {/if}

      <footer class="onboarding-actions">
        <button type="button" class="secondary" on:click={skip} disabled={busy}>
          {t(catalog, "onboardingSkip", "Überspringen")}
        </button>
        <button type="button" on:click={runStepAction} disabled={busy}>
          {#if step === totalSteps - 1}
            {t(catalog, "onboardingFinish", "Fertig — OpenADI starten")}
          {:else if step === 0}
            {t(catalog, "onboardingStart", "Einrichtung starten")}
          {:else}
            {t(catalog, "onboardingNext", "Weiter")}
          {/if}
        </button>
      </footer>
    </div>
  </div>
</div>

<style>
  .text-input {
    width: 100%;
    max-width: 28rem;
  }

  .field-label-row {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    margin-bottom: 0.5rem;
  }

  .block-label {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    margin-bottom: 0.75rem;
    cursor: pointer;
  }

  .hint-pre {
    white-space: pre-wrap;
  }

  .proxy-status-pill {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: var(--space-2);
    padding: 12px 14px;
    border-radius: var(--radius-md);
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--border);
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }

  .onboarding-checklist li::before {
    display: none;
  }
</style>
