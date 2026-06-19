<script>
  import { t } from "../i18n.js";

  /** @type {Record<string, string>} */
  export let catalog;

  export let loading = false;

  /** @type {{ rfilename: string, size?: number, url: string }[]} */
  export let files = [];

  /** @type {(entry: { rfilename: string; url: string }) => void} */
  export let onApply = () => {};

  /** @param {number | undefined} size */
  function fmtSize(size) {
    if (!size) return "—";
    if (size < 1048576) return `${(size / 1024).toFixed(1)} KB`;
    if (size < 1073741824) return `${(size / 1048576).toFixed(1)} MB`;
    return `${(size / 1073741824).toFixed(2)} GB`;
  }
</script>

<div class="gguf-picker">
  <p class="gguf-picker__title">{t(catalog, "ggufFilesTitle", "")}</p>
  {#if loading}
    <p class="hint">…</p>
  {:else if files.length === 0}
    <p class="hint">—</p>
  {:else}
    <div class="data-table-wrap">
      <table class="data-table data-table--compact">
        <thead>
          <tr>
            <th>File</th>
            <th>Size</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
          {#each files as f}
            <tr>
              <td class="mono">{f.rfilename}</td>
              <td class="cell-muted">{fmtSize(f.size)}</td>
              <td class="cell-action">
                <button type="button" class="secondary small" on:click={() => onApply(f)}>
                  {t(catalog, "applyToDownload", "Apply")}
                </button>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</div>

<style>
  .gguf-picker {
    padding: var(--space-2);
    border-radius: var(--radius-md);
    background: rgba(0, 0, 0, 0.25);
    border: 1px solid var(--border);
  }

  .gguf-picker__title {
    margin: 0 0 var(--space-1);
    font-size: var(--text-xs);
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--muted);
  }

  .cell-muted {
    color: var(--muted);
    white-space: nowrap;
  }

  .cell-action {
    text-align: right;
    width: 6rem;
  }
</style>
