<script>
  import SettingsPanel from "../components/SettingsPanel.svelte";

  /** @type {Record<string, string>} */
  export let catalog;

  /** @type {(msg: string) => void} */
  export let onStatus = () => {};
</script>

<div class="page-wrap">
  <SettingsPanel {catalog} {onStatus} />
</div>
