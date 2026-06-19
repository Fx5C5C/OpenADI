<script>
  import { onMount, tick } from "svelte";
  import { invokeSafe, isTauri } from "../tauri.js";
  import { t } from "../i18n.js";
  import ModelSearchPanel from "../components/ModelSearchPanel.svelte";
  import DownloadPanel from "../components/DownloadPanel.svelte";

  /** @type {Record<string, string>} */
  export let catalog;

  /** @type {(msg: string) => void} */
  export let onStatus = () => {};

  let modelUrl = "";
  let modelFileName = "";
  let searchStatus = "";

  /** @type {any} */
  let downloadPanel;

  onMount(async () => {
    await tick();
    if (!isTauri() || !downloadPanel) return;
    try {
      const settings = await invokeSafe("load_settings");
      const models = await invokeSafe("list_default_models");
      downloadPanel.setDefaults(models, settings.selected_model_id);
    } catch (err) {
      onStatus(String(err));
    }
  });

  function mergeStatus(msg) {
    searchStatus = msg;
    if (msg) {
      onStatus(msg);
    }
  }

  function applyDownload(url, file) {
    modelUrl = url;
    modelFileName = file;
  }
</script>

<div class="models-page">
  <DownloadPanel
    bind:this={downloadPanel}
    {catalog}
    bind:modelUrl
    bind:modelFileName
    onStatus={(m) => {
      onStatus(m);
      searchStatus = "";
    }}
  />

  <ModelSearchPanel
    {catalog}
    onStatus={mergeStatus}
    onApplyDownload={applyDownload}
  />

  {#if searchStatus}
    <p class="page-status-toast" role="status">{searchStatus}</p>
  {/if}
</div>

<style>
  .models-page {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .page-status-toast {
    margin: 0;
    padding: var(--space-2);
    border-radius: var(--radius-md);
    background: rgba(248, 113, 113, 0.08);
    border: 1px solid rgba(248, 113, 113, 0.25);
    font-size: var(--text-sm);
    color: #fecaca;
  }
</style>
