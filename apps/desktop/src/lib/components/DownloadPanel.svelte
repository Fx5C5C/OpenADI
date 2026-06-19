<script>
  import { onDestroy, onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { invokeSafe, isTauri } from "../tauri.js";
  import { t } from "../i18n.js";
  import SettingsSectionCard from "./ui/SettingsSectionCard.svelte";
  import ProgressBar from "./ui/ProgressBar.svelte";

  /** @type {Record<string, string>} */
  export let catalog;

  /** @type {(msg: string) => void} */
  export let onStatus = () => {};

  /** @type {{ id: string; file: string; url: string; label: string }[]} */
  let defaultModels = [];

  /** @type {string} */
  export let modelUrl = "";

  /** @type {string} */
  export let modelFileName = "";

  /** @type {string} */
  export let selectedModelId = "";

  let downloadProgress = "";
  let downloadPct = 0;
  let downloading = false;
  /** @type {string | null} */
  let activeDownloadId = null;
  /** @type {ReturnType<typeof setInterval> | null} */
  let pollTimer = null;

  onMount(async () => {
    if (!isTauri()) return;
    const un = await listen("adi://model-download-progress", (e) => {
      const p = e.payload;
      const id = p.downloadId ?? p.download_id;
      if (activeDownloadId && id && id !== activeDownloadId) return;
      applyProgressPayload(p);
    });
    return () => un();
  });

  onDestroy(() => stopPolling());

  /** @param {any} p */
  function applyProgressPayload(p) {
    const done = p.done ?? 0;
    const total = p.total ?? 0;
    downloading = p.status === "running" || p.status === "started" || (total > 0 && done < total);
    if (total > 0) {
      downloadPct = (done / total) * 100;
      downloadProgress = `${downloadPct.toFixed(1)}% · ${formatBytes(done)} / ${formatBytes(total)}`;
    } else {
      downloadPct = 0;
      downloadProgress = `${formatBytes(done)}`;
    }
    if (p.status === "completed") {
      stopPolling();
      downloadProgress = "";
      downloadPct = 100;
      downloading = false;
      activeDownloadId = null;
      onStatus(`Model downloaded to ${p.target ?? "runtime/models"}`);
    } else if (p.status === "failed") {
      stopPolling();
      downloadProgress = "";
      downloadPct = 0;
      downloading = false;
      activeDownloadId = null;
      onStatus(`Download failed: ${p.error ?? "unknown"}`);
    }
  }

  /** @param {number} n */
  function formatBytes(n) {
    if (!n) return "0 B";
    if (n < 1024) return `${n} B`;
    if (n < 1048576) return `${(n / 1024).toFixed(1)} KB`;
    if (n < 1073741824) return `${(n / 1048576).toFixed(1)} MB`;
    return `${(n / 1073741824).toFixed(2)} GB`;
  }

  function stopPolling() {
    if (pollTimer) {
      clearInterval(pollTimer);
      pollTimer = null;
    }
  }

  function startPolling() {
    stopPolling();
    pollTimer = setInterval(async () => {
      if (!activeDownloadId) {
        stopPolling();
        return;
      }
      try {
        const p = await invokeSafe("get_model_download_progress", {
          downloadId: activeDownloadId,
        });
        applyProgressPayload(p);
      } catch (err) {
        stopPolling();
        activeDownloadId = null;
        downloading = false;
        onStatus(`Download tracking failed: ${err}`);
      }
    }, 500);
  }

  /** @param {string} url @param {string} name */
  export async function startDownload(url, name) {
    if (!isTauri()) {
      onStatus(t(catalog, "noTauri", ""));
      return;
    }
    if (activeDownloadId) {
      onStatus(t(catalog, "downloadRunning", ""));
      return;
    }
    if (!url?.trim() || !name?.trim()) {
      onStatus(t(catalog, "provideUrlName", ""));
      return;
    }
    downloading = true;
    downloadProgress = t(catalog, "downloadStarted", "Download gestartet…");
    try {
      activeDownloadId = await invokeSafe("start_model_download", {
        fileUrl: url.trim(),
        fileName: name.trim(),
      });
      onStatus(`Download started (${activeDownloadId})`);
      startPolling();
    } catch (err) {
      downloadProgress = "";
      downloading = false;
      activeDownloadId = null;
      onStatus(String(err));
    }
  }

  /** @param {{ id: string; file: string; url: string; label: string }[]} models @param {string | null | undefined} selected */
  export function setDefaults(models, selected) {
    defaultModels = models;
    if (selected && models.some((m) => m.id === selected)) {
      selectedModelId = selected;
    } else if (models[0]) {
      selectedModelId = models[0].id;
    }
  }

  async function downloadDefault() {
    const sel = defaultModels.find((m) => m.id === selectedModelId);
    if (!sel) {
      onStatus(t(catalog, "noDefaultSelected", ""));
      return;
    }
    modelUrl = sel.url;
    modelFileName = sel.file;
    await startDownload(sel.url, sel.file);
  }
</script>

<SettingsSectionCard
  title={t(catalog, "downloadTitle", "")}
  subtitle={t(catalog, "modelsDownloadSub", "")}
  decor="green"
  wide
>
  <p class="inner-section-title">{t(catalog, "defaultModelsTitle", "")}</p>
  <div class="default-row">
    <select bind:value={selectedModelId}>
      {#each defaultModels as m}
        <option value={m.id}>{m.label} ({m.file}){m.installed ? " ✓" : ""}</option>
      {/each}
    </select>
    <button type="button" on:click={downloadDefault} disabled={!defaultModels.length || downloading}>
      {t(catalog, "downloadDefault", "")}
    </button>
  </div>

  <p class="inner-section-title">{t(catalog, "modelsManualTitle", "Manueller Download")}</p>
  <div class="field-stack">
    <input
      placeholder="https://huggingface.co/.../resolve/main/model.gguf"
      bind:value={modelUrl}
    />
    <input placeholder="model.gguf" bind:value={modelFileName} />
  </div>

  <div class="actions">
    <button
      type="button"
      on:click={() => startDownload(modelUrl, modelFileName)}
      disabled={Boolean(activeDownloadId)}
    >
      {t(catalog, "download", "Download")}
    </button>
  </div>

  {#if downloading || downloadProgress}
    <div class="download-progress">
      <ProgressBar
        value={downloadPct}
        label={downloadProgress}
        indeterminate={downloading && downloadPct === 0}
      />
    </div>
  {/if}
</SettingsSectionCard>

<style>
  .inner-section-title {
    margin: var(--space-2) 0 var(--space-1);
    font-size: var(--text-xs);
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--muted);
  }

  .inner-section-title:first-child {
    margin-top: 0;
  }

  .default-row {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
    align-items: stretch;
  }

  .default-row select {
    flex: 1 1 240px;
    min-width: 0;
  }

  .field-stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .download-progress {
    margin-top: var(--space-2);
    padding: var(--space-2);
    border-radius: var(--radius-md);
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--border);
  }
</style>
