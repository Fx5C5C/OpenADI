<script>
  import LogConsole from "../components/LogConsole.svelte";

  /** @type {Record<string, string>} */
  export let catalog;
</script>

<div class="page-wrap">
  <LogConsole {catalog} />
</div>
