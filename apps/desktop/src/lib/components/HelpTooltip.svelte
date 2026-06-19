<script>
  export let text = "";
</script>

{#if text}
  <span class="help-tip" title={text} aria-label={text}>?</span>
{/if}

<style>
  .help-tip {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 1.15rem;
    height: 1.15rem;
    border-radius: 50%;
    font-size: 0.65rem;
    font-weight: 800;
    line-height: 1;
    color: var(--accent-bright);
    background: var(--accent-dim);
    border: 1px solid var(--border-glow);
    cursor: help;
    flex-shrink: 0;
    user-select: none;
  }

  .help-tip:focus-visible {
    outline: 2px solid var(--accent-bright);
    outline-offset: 2px;
  }
</style>
