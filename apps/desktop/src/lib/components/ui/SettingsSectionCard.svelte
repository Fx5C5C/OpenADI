<script>
  export let title = "";
  export let subtitle = "";
  /** @type {'blue' | 'purple' | 'green' | 'orange' | 'slate'} */
  export let decor = "blue";
  export let wide = false;
</script>

<article class="settings-section settings-section--{decor}" class:settings-section--wide={wide}>
  <div class="settings-section__decor" aria-hidden="true"></div>
  <header class="settings-section__head">
    <h2 class="settings-section__title">{title}</h2>
    {#if subtitle}
      <p class="settings-section__sub">{subtitle}</p>
    {/if}
  </header>
  <div class="settings-section__body">
    <slot />
  </div>
</article>

<style>
  .settings-section {
    position: relative;
    overflow: hidden;
    padding: var(--space-3);
    border-radius: var(--radius-lg);
    background: var(--surface-glass);
    border: 1px solid var(--border);
    backdrop-filter: blur(12px);
  }

  .settings-section__decor {
    position: absolute;
    right: -10px;
    top: -10px;
    width: 80px;
    height: 80px;
    opacity: 0.25;
    pointer-events: none;
    background: var(
      --section-decor,
      linear-gradient(135deg, rgba(96, 165, 250, 0.5), transparent 60%)
    );
    clip-path: polygon(50% 0%, 100% 38%, 82% 100%, 18% 100%, 0% 38%);
  }

  .settings-section--purple {
    --section-decor: linear-gradient(135deg, rgba(167, 139, 250, 0.5), transparent 60%);
  }

  .settings-section--green {
    --section-decor: linear-gradient(135deg, rgba(52, 211, 153, 0.45), transparent 60%);
  }

  .settings-section--orange {
    --section-decor: linear-gradient(135deg, rgba(251, 191, 36, 0.4), transparent 60%);
  }

  .settings-section--slate {
    --section-decor: linear-gradient(135deg, rgba(148, 163, 184, 0.35), transparent 60%);
  }

  .settings-section__head {
    position: relative;
    z-index: 1;
    margin-bottom: var(--space-2);
  }

  .settings-section__title {
    margin: 0;
    font-size: var(--text-base);
    font-weight: 700;
    letter-spacing: -0.02em;
    color: var(--text);
  }

  .settings-section__sub {
    margin: 6px 0 0;
    font-size: var(--text-xs);
    color: var(--muted);
    line-height: 1.45;
    max-width: 48ch;
  }

  .settings-section__body {
    position: relative;
    z-index: 1;
  }
  .settings-section--wide {
    grid-column: span 2;
  }

  @media (max-width: 900px) {
    .settings-section--wide {
      grid-column: span 1;
    }
  }
</style>
