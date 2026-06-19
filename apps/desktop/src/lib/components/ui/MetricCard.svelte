<script>
  import StatusDot from "./StatusDot.svelte";

  export let title = "";
  export let value = "";
  export let detail = "";
  /** @type {'ok' | 'warn' | 'bad' | 'unknown'} */
  export let tone = "unknown";
  /** @type {'blue' | 'purple' | 'green' | 'orange'} */
  export let decor = "blue";
  /** 0–100 */
  export let progress = null;
</script>

<article class="metric-card metric-card--{decor}">
  <div class="metric-card__decor" aria-hidden="true"></div>
  <header class="metric-card__head">
    <StatusDot {tone} pulse={tone === "bad"} />
    <span class="metric-card__title">{title}</span>
  </header>
  <p class="metric-card__value">{value}</p>
  {#if progress !== null && progress !== undefined}
    <div class="metric-card__bar" role="presentation">
      <span class="metric-card__bar-fill" style="width: {Math.min(100, Math.max(0, progress))}%"></span>
    </div>
  {/if}
  {#if detail}
    <p class="metric-card__detail">{detail}</p>
  {/if}
</article>

<style>
  .metric-card {
    position: relative;
    overflow: hidden;
    padding: var(--space-2) var(--space-2) var(--space-2) calc(var(--space-2) + 2px);
    border-radius: var(--radius-lg);
    background: var(--surface-glass);
    border: 1px solid var(--border);
    backdrop-filter: blur(12px);
    min-height: 7.5rem;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .metric-card__decor {
    position: absolute;
    right: -12px;
    bottom: -18px;
    width: 88px;
    height: 88px;
    opacity: 0.35;
    pointer-events: none;
    background: var(--metric-decor, radial-gradient(circle at 30% 30%, rgba(96, 165, 250, 0.5), transparent 68%));
    clip-path: polygon(50% 0%, 100% 38%, 82% 100%, 18% 100%, 0% 38%);
  }

  .metric-card--purple {
    --metric-decor: radial-gradient(circle at 30% 30%, rgba(167, 139, 250, 0.55), transparent 68%);
  }

  .metric-card--green {
    --metric-decor: radial-gradient(circle at 30% 30%, rgba(52, 211, 153, 0.55), transparent 68%);
  }

  .metric-card--orange {
    --metric-decor: radial-gradient(circle at 30% 30%, rgba(251, 191, 36, 0.45), transparent 68%);
  }

  .metric-card__head {
    display: flex;
    align-items: center;
    gap: 8px;
    position: relative;
    z-index: 1;
  }

  .metric-card__title {
    font-size: var(--text-xs);
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--muted);
  }

  .metric-card__value {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 700;
    letter-spacing: -0.02em;
    color: var(--text);
    position: relative;
    z-index: 1;
    line-height: 1.25;
  }

  .metric-card__detail {
    margin: 0;
    font-size: var(--text-xs);
    color: var(--text-secondary);
    line-height: 1.45;
    position: relative;
    z-index: 1;
    word-break: break-word;
  }

  .metric-card__bar {
    height: 4px;
    border-radius: var(--radius-pill);
    background: rgba(255, 255, 255, 0.06);
    overflow: hidden;
    position: relative;
    z-index: 1;
  }

  .metric-card__bar-fill {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: linear-gradient(90deg, var(--accent), var(--accent-bright));
    transition: width 0.35s ease;
  }
</style>
