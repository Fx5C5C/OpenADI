<script>
  import { onMount } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { listen } from "@tauri-apps/api/event";
  import { invokeSafe, isTauri } from "./tauri.js";
  import { t } from "./i18n.js";

  /** @type {Record<string, string>} */
  export let catalog;

  /** @type {any} */
  let latest = null;
  let remember = false;
  let status = "";

  $: liveIntercept =
    !!latest &&
    typeof latest.decisionId === "string" &&
    latest.decisionId.trim().length > 0;

  onMount(async () => {
    if (!isTauri()) {
      status = t(catalog, "noTauri", "");
      return;
    }
    const un = await listen("adi://detection", (e) => {
      latest = e.payload;
    });
    return () => {
      un();
    };
  });

  async function submitIntercept(action) {
    if (!latest) return;
    if (action === "forward" && !window.confirm(t(catalog, "confirmRouteSensitive", ""))) return;
    try {
      await invokeSafe("submit_decision", {
        payload: {
          action,
          remember: false,
          categories: latest.categories || [],
          patternSource: `${latest.reason}::${(latest.categories || []).join(",")}`,
          decisionId: latest.decisionId,
        },
      });
      status = `Decision: ${action}`;
      latest = null;
      try {
        await getCurrentWindow().hide();
      } catch {
        /* ignore */
      }
    } catch (err) {
      status = String(err);
    }
  }

  async function actLegacy(action) {
    if (!latest) return;
    if (action === "send" && !window.confirm(t(catalog, "confirmSendAnyway", ""))) return;
    if (action === "block" && !window.confirm(t(catalog, "confirmBlock", ""))) return;
    try {
      await invokeSafe("submit_decision", {
        payload: {
          action,
          remember,
          categories: latest.categories,
          patternSource: `${latest.reason}::${latest.categories.join(",")}`,
        },
      });
      status = `Decision: ${action}`;
      latest = null;
      try {
        await getCurrentWindow().hide();
      } catch {
        /* ignore */
      }
    } catch (err) {
      status = String(err);
    }
  }

  async function closeWindow() {
    if (liveIntercept) {
      try {
        await invokeSafe("submit_decision", {
          payload: {
            action: "abort",
            remember: false,
            categories: latest.categories || [],
            patternSource: `${latest.reason}::${(latest.categories || []).join(",")}`,
            decisionId: latest.decisionId,
          },
        });
      } catch {
        /* ignore */
      }
    }
    latest = null;
    status = "";
    try {
      await getCurrentWindow().hide();
    } catch {
      /* ignore */
    }
  }

  /** @param {KeyboardEvent} e */
  function onKey(e) {
    if (e.key === "Escape") {
      closeWindow();
    }
  }
</script>

<svelte:window on:keydown={onKey} />

<div class="decision-full">
  {#if latest}
    <article class="intercept-panel decision-panel">
      <button type="button" class="ghost small intercept-panel__close" on:click={closeWindow}>
        {t(catalog, "closeOverlay", "Close")}
      </button>

      <div class="intercept-panel__badge">
        <span aria-hidden="true">⚠</span>
        {liveIntercept
          ? t(catalog, "interceptLiveBadge", "Live-Anfrage angehalten")
          : t(catalog, "interceptDemoBadge", "Simulation")}
      </div>

      <h2 class="intercept-panel__title">{t(catalog, "detectedTitle", "")}</h2>

      <p class="intercept-panel__explain">
        {liveIntercept
          ? t(catalog, "interceptExplainLive", "")
          : t(catalog, "interceptExplainDemo", "")}
      </p>

      {#if latest.host}
        <p class="intercept-panel__req">
          {latest.method || "—"} {latest.host}{latest.path || ""}
        </p>
      {/if}

      <p class="intercept-panel__reason">{latest.reason}</p>

      {#if (latest.categories || []).length}
        <div class="intercept-panel__cats">
          {#each latest.categories as cat}
            <span class="intercept-cat-pill">{cat}</span>
          {/each}
        </div>
      {/if}

      {#if liveIntercept}
        <div class="intercept-panel__actions">
          <div class="intercept-panel__actions-row">
            <button type="button" on:click={() => submitIntercept("forward")}>
              {t(catalog, "interceptRoute", "")}
            </button>
          </div>
          <button type="button" class="intercept-btn-danger" on:click={() => submitIntercept("abort")}>
            {t(catalog, "interceptAbort", "")}
          </button>
        </div>
      {:else}
        <div class="intercept-panel__actions">
          <div class="intercept-panel__actions-row">
            <button type="button" on:click={() => actLegacy("anonymise")}>
              {t(catalog, "anonymiseSend", "")}
            </button>
            <button type="button" class="intercept-btn-allow" on:click={() => actLegacy("send")}>
              {t(catalog, "sendAnyway", "")}
            </button>
          </div>
          <button type="button" class="intercept-btn-danger" on:click={() => actLegacy("block")}>
            {t(catalog, "block", "")}
          </button>
        </div>
        <label class="remember">
          <input type="checkbox" bind:checked={remember} />
          <span>{t(catalog, "rememberDecision", "")}</span>
        </label>
      {/if}
    </article>
  {:else}
    <div class="decision-idle card">
      <p class="hint">{t(catalog, "runningSilently", "")}</p>
    </div>
  {/if}

  {#if status}
    <p class="status-line">{status}</p>
  {/if}
</div>

<style>
  .decision-full {
    min-height: 100vh;
    padding: var(--space-3);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    background: var(--bg);
    background-image:
      radial-gradient(ellipse 80% 60% at 50% 0%, rgba(248, 113, 113, 0.08), transparent 55%);
  }

  .decision-panel {
    width: min(100%, 420px);
    margin: 0 auto;
  }

  .decision-idle {
    width: min(100%, 420px);
    text-align: center;
  }

  .remember {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: var(--space-2);
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
</style>
