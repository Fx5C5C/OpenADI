<script>
  export let label = "";
  export let meta = "";
  export let checked = false;
</script>

<div class="toggle-row">
  <label class="toggle-row__label">
    <input type="checkbox" bind:checked />
    <span class="toggle-row__text">{label}</span>
  </label>
  {#if meta}
    <span class="toggle-row__meta">{meta}</span>
  {/if}
</div>

<style>
  .toggle-row {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 10px 12px;
    border-radius: var(--radius-md);
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--border);
  }

  .toggle-row__label {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    cursor: pointer;
    width: 100%;
  }

  .toggle-row__label input {
    margin-top: 2px;
  }

  .toggle-row__text {
    font-weight: 600;
    font-size: var(--text-sm);
    color: var(--text);
  }

  .toggle-row__meta {
    font-size: 0.72rem;
    color: var(--muted);
    font-family: ui-monospace, monospace;
    padding-left: 1.65rem;
  }
</style>
