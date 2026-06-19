<script>
  import { get } from "svelte/store";
  import { onDestroy, onMount } from "svelte";
  import { invokeSafe, isTauri } from "../tauri.js";
  import { t } from "../i18n.js";
  import {
    filteredLogs,
    logLevelFilter,
    clearLogsLocal,
  } from "../stores/logs.js";
  import SettingsSectionCard from "./ui/SettingsSectionCard.svelte";

  const DISPLAY_CAP = 1200;
  const levels = ["all", "intercept", "decision", "model", "error", "warn", "info", "debug"];

  /** @type {Record<string, string>} */
  export let catalog;

  export let compact = false;

  /** @type {HTMLPreElement | null} */
  let preEl = null;

  let scrollPending = false;

  /** @param {number} ts */
  function fmtTime(ts) {
    try {
      return new Date(ts).toLocaleTimeString();
    } catch {
      return "";
    }
  }

  /** @param {string} level */
  function levelClass(level) {
    const l = (level || "info").toLowerCase();
    if (l === "error") return "log-level-error";
    if (l === "warn" || l === "intercept") return "log-level-warn";
    if (l === "decision") return "log-level-decision";
    if (l === "model" || l === "debug") return "log-level-debug";
    return "log-level-info";
  }

  function scheduleScrollToBottom() {
    if (scrollPending) return;
    scrollPending = true;
    requestAnimationFrame(() => {
      scrollPending = false;
      if (preEl) {
        preEl.scrollTop = preEl.scrollHeight;
      }
    });
  }

  onMount(() => {
    const unsub = filteredLogs.subscribe(() => {
      scheduleScrollToBottom();
    });
    scheduleScrollToBottom();
    return () => unsub();
  });

  onDestroy(() => {
    scrollPending = false;
  });

  $: rows = $filteredLogs.slice(-DISPLAY_CAP);
  $: interceptCount = $filteredLogs.filter((r) => r.level === "intercept").length;
  $: decisionCount = $filteredLogs.filter((r) => r.level === "decision").length;
  $: modelCount = $filteredLogs.filter((r) => r.level === "model").length;
  $: errorCount = $filteredLogs.filter((r) => r.level === "error").length;
  $: warnCount = $filteredLogs.filter((r) => r.level === "warn").length;

  async function clearBuffer() {
    if (!isTauri()) {
      clearLogsLocal();
      return;
    }
    try {
      await invokeSafe("clear_app_logs");
      clearLogsLocal();
    } catch {
      clearLogsLocal();
    }
  }

  async function copyAll() {
    const allRows = get(filteredLogs);
    const text = allRows
      .map((r) => `[${fmtTime(r.tsUnixMs)}] ${r.level}: ${r.message}`)
      .join("\n");
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      /* ignore */
    }
  }
</script>

<SettingsSectionCard
  title={t(catalog, "navLogs", "Protokoll")}
  subtitle={t(catalog, "logFilterHint", "")}
  decor="slate"
  wide
>
  <div class="log-toolbar">
    <div class="log-stats">
      <span class="log-stat log-stat--intercept">{interceptCount} intercept</span>
      <span class="log-stat log-stat--decision">{decisionCount} decision</span>
      <span class="log-stat log-stat--model">{modelCount} model</span>
      <span class="log-stat log-stat--error">{errorCount} error</span>
      <span class="log-stat log-stat--warn">{warnCount} warn</span>
      <span class="log-stat">{rows.length} / {$filteredLogs.length}</span>
    </div>
    <div class="log-controls">
      <label class="log-filter">
        <span>{t(catalog, "logFilter", "")}</span>
        <select bind:value={$logLevelFilter}>
          {#each levels as lv}
            <option value={lv}>{lv === "all" ? t(catalog, "logAll", "all") : lv}</option>
          {/each}
        </select>
      </label>
      <button type="button" class="secondary small" on:click={copyAll}>
        {t(catalog, "logCopy", "Copy")}
      </button>
      <button type="button" class="secondary small" on:click={clearBuffer}>
        {t(catalog, "logClear", "Clear")}
      </button>
    </div>
  </div>

  {#if $filteredLogs.length > DISPLAY_CAP}
    <p class="hint log-truncated">{t(catalog, "logTruncated", "")}</p>
  {/if}

  <pre class="log-view" class:log-view--compact={compact} bind:this={preEl} aria-live="polite">
{#each rows as row, i (`${row.tsUnixMs}-${i}-${row.message.slice(0, 48)}`)}
      <div class="log-line {levelClass(row.level)}">
        <span class="log-ts">[{fmtTime(row.tsUnixMs)}]</span>
        <span class="log-lv">{row.level}</span>
        <span class="log-msg">{row.message}</span>
      </div>
    {/each}
  </pre>
</SettingsSectionCard>

<style>
  .log-toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    margin-bottom: var(--space-2);
    padding-bottom: var(--space-2);
    border-bottom: 1px solid var(--border);
  }

  .log-stats {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .log-stat {
    padding: 4px 10px;
    border-radius: var(--radius-pill);
    font-size: var(--text-xs);
    font-weight: 600;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--border);
    color: var(--muted);
  }

  .log-stat--error {
    color: #fecaca;
    border-color: rgba(248, 113, 113, 0.3);
    background: rgba(248, 113, 113, 0.08);
  }

  .log-stat--warn {
    color: #fde68a;
    border-color: rgba(251, 191, 36, 0.3);
    background: rgba(251, 191, 36, 0.08);
  }

  .log-stat--intercept {
    color: #fdba74;
    border-color: rgba(251, 146, 60, 0.35);
    background: rgba(251, 146, 60, 0.1);
  }

  .log-stat--decision {
    color: #a5f3fc;
    border-color: rgba(34, 211, 238, 0.35);
    background: rgba(34, 211, 238, 0.08);
  }

  .log-stat--model {
    color: #c4b5fd;
    border-color: rgba(167, 139, 250, 0.35);
    background: rgba(167, 139, 250, 0.08);
  }

  .log-controls {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-1);
  }

  .log-filter {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: var(--text-xs);
    color: var(--muted);
  }

  .log-filter select {
    width: auto;
    min-width: 6rem;
  }

  .log-truncated {
    margin: 0 0 var(--space-1);
  }

  .log-view {
    margin: 0;
    padding: var(--space-2);
    min-height: 360px;
    max-height: min(60vh, 520px);
    overflow: auto;
    border-radius: var(--radius-md);
    background: rgba(0, 0, 0, 0.45);
    border: 1px solid var(--border);
    font-family: ui-monospace, "SF Mono", monospace;
    font-size: 0.78rem;
    line-height: 1.5;
  }

  .log-view--compact {
    min-height: 220px;
    max-height: 220px;
  }

  .log-line {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem 0.5rem;
    margin: 0 0 4px;
    padding: 2px 0;
    border-bottom: 1px solid rgba(255, 255, 255, 0.03);
  }

  .log-ts {
    opacity: 0.55;
    flex-shrink: 0;
  }

  .log-lv {
    font-weight: 700;
    text-transform: uppercase;
    font-size: 0.68rem;
    min-width: 3.5rem;
    flex-shrink: 0;
  }

  .log-line.log-level-decision .log-lv {
    color: #67e8f9;
  }

  .log-msg {
    flex: 1 1 12rem;
    min-width: 0;
    word-break: break-word;
  }
</style>
