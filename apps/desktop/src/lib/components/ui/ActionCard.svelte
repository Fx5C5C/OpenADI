<script>
  export let title = "";
  export let subtitle = "";
  export let status = "";
  export let actionLabel = "";
  /** @type {'purple' | 'blue' | 'green' | 'slate'} */
  export let decor = "blue";
</script>

<article class="action-card action-card--{decor}">
  <div class="action-card__decor" aria-hidden="true"></div>
  <div class="action-card__body">
    <h3 class="action-card__title">{title}</h3>
    {#if subtitle}
      <p class="action-card__sub">{subtitle}</p>
    {/if}
    {#if status}
      <p class="action-card__status">{status}</p>
    {/if}
  </div>
  <div class="action-card__foot">
    <slot name="action">
      {#if actionLabel}
        <span class="action-card__cta">{actionLabel}</span>
      {/if}
    </slot>
  </div>
</article>

<style>
  .action-card {
    position: relative;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    min-height: 9.5rem;
    padding: var(--space-2);
    border-radius: var(--radius-lg);
    background: var(--surface-glass);
    border: 1px solid var(--border);
    backdrop-filter: blur(10px);
    transition: border-color 0.18s ease, transform 0.15s ease;
  }

  :global(button.action-card-wrap),
  :global(a.action-card-wrap) {
    all: unset;
    cursor: pointer;
    display: block;
  }

  :global(button.action-card-wrap:hover) .action-card,
  :global(a.action-card-wrap:hover) .action-card {
    border-color: var(--border-glow);
    transform: translateY(-1px);
  }

  .action-card__decor {
    position: absolute;
    right: -8px;
    top: -8px;
    width: 72px;
    height: 72px;
    opacity: 0.28;
    pointer-events: none;
    background: var(
      --action-decor,
      linear-gradient(135deg, rgba(96, 165, 250, 0.6), transparent 55%)
    );
    clip-path: polygon(30% 0%, 70% 0%, 100% 30%, 100% 70%, 70% 100%, 30% 100%, 0% 70%, 0% 30%);
  }

  .action-card--purple {
    --action-decor: linear-gradient(135deg, rgba(167, 139, 250, 0.55), transparent 55%);
  }

  .action-card--green {
    --action-decor: linear-gradient(135deg, rgba(52, 211, 153, 0.5), transparent 55%);
  }

  .action-card--slate {
    --action-decor: linear-gradient(135deg, rgba(148, 163, 184, 0.35), transparent 55%);
  }

  .action-card__body {
    flex: 1;
    position: relative;
    z-index: 1;
  }

  .action-card__title {
    margin: 0 0 6px;
    font-size: var(--text-base);
    font-weight: 700;
    letter-spacing: -0.02em;
    color: var(--text);
  }

  .action-card__sub {
    margin: 0;
    font-size: var(--text-xs);
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .action-card__status {
    margin: 8px 0 0;
    font-size: var(--text-xs);
    font-weight: 600;
    color: var(--accent-bright);
  }

  .action-card__foot {
    margin-top: var(--space-2);
    padding-top: var(--space-2);
    border-top: 1px solid var(--border);
    position: relative;
    z-index: 1;
  }

  .action-card__cta {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--accent-bright);
  }
</style>
