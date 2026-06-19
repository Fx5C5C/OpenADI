<script>
  import { createEventDispatcher } from "svelte";
  import { t } from "./i18n.js";

  /** @type {Record<string, string>} */
  export let catalog;

  /** @type {{
    reason: string;
    categories: string[];
    decisionId?: string | null;
    host?: string;
    method?: string;
    path?: string;
  } | null} */
  export let payload = null;

  const dispatch = createEventDispatcher();

  $: latest = payload;

  $: liveIntercept =
    !!latest &&
    typeof latest.decisionId === "string" &&
    latest.decisionId.trim().length > 0;

  function patternSourceFrom(l) {
    if (!l) return "";
    return `${l.reason}::${(l.categories || []).join(",")}`;
  }

  /** @param {"forward" | "abort" | "allow_forward"} action */
  function act(action) {
    if (!latest) return;
    dispatch("decide", {
      action,
      remember: false,
      categories: latest.categories || [],
      patternSource: patternSourceFrom(latest),
      decisionId: liveIntercept ? latest.decisionId : undefined,
    });
  }

  /** @param {KeyboardEvent} e */
  function onGlobalKey(e) {
    if (e.key === "Escape" && payload) {
      dispatch("close");
    }
  }
</script>

<svelte:window on:keydown={onGlobalKey} />

{#if latest}
  <!-- svelte-ignore a11y-click-events-have-key-events -->
  <div
    class="intercept-backdrop intercept-backdrop--corner"
    role="presentation"
    on:click|self={() => dispatch("close")}
  >
    <aside class="intercept-panel" role="dialog" aria-modal="true" aria-labelledby="intercept-title">
      <button
        type="button"
        class="ghost small intercept-panel__close"
        on:click={() => dispatch("close")}
      >
        {t(catalog, "closeOverlay", "Close")}
      </button>

      <div class="intercept-panel__badge">
        <span aria-hidden="true">⚠</span>
        {liveIntercept
          ? t(catalog, "interceptLiveBadge", "Live-Anfrage angehalten")
          : t(catalog, "interceptDemoBadge", "Simulation")}
      </div>

      <h3 id="intercept-title" class="intercept-panel__title">
        {t(catalog, "detectedTitle", "Sensitive data detected")}
      </h3>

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

      <div class="intercept-panel__actions">
        <div class="intercept-panel__actions-row">
          <button type="button" on:click={() => act("forward")}>
            {t(catalog, "interceptRoute", "Weiter")}
          </button>
          <button type="button" class="intercept-btn-allow" on:click={() => act("allow_forward")}>
            {t(catalog, "interceptAllowForward", "Kein Risiko — weiter")}
          </button>
        </div>
        <button type="button" class="intercept-btn-danger" on:click={() => act("abort")}>
          {t(catalog, "interceptAbort", "Abbrechen")}
        </button>
      </div>

      <p class="intercept-panel__hint">
        {t(catalog, "interceptAllowHint", "")}
      </p>
    </aside>
  </div>
{/if}
