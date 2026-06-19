<script>
  export let value = 0;
  export let label = "";
  export let indeterminate = false;
</script>

<div class="progress-wrap">
  {#if label}
    <div class="progress-label">{label}</div>
  {/if}
  <div class="progress-track" role="progressbar" aria-valuenow={indeterminate ? undefined : value} aria-valuemin="0" aria-valuemax="100">
    <span
      class="progress-fill"
      class:progress-fill--indeterminate={indeterminate}
      style={indeterminate ? undefined : `width: ${Math.min(100, Math.max(0, value))}%`}
    ></span>
  </div>
</div>

<style>
  .progress-wrap {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .progress-label {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .progress-track {
    height: 6px;
    border-radius: var(--radius-pill);
    background: rgba(255, 255, 255, 0.06);
    overflow: hidden;
  }

  .progress-fill {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: linear-gradient(90deg, var(--accent), var(--accent-bright));
    transition: width 0.3s ease;
  }

  .progress-fill--indeterminate {
    width: 35% !important;
    animation: progress-slide 1.2s ease-in-out infinite;
  }

  @keyframes progress-slide {
    0% {
      transform: translateX(-120%);
    }
    100% {
      transform: translateX(320%);
    }
  }
</style>
