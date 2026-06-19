<script>
  /** @type {'ok' | 'warn' | 'bad' | 'unknown'} */
  export let tone = "unknown";
  export let pulse = false;
</script>

<span
  class="status-dot status-dot--{tone}"
  class:status-dot--pulse={pulse}
  aria-hidden="true"
></span>

<style>
  .status-dot {
    display: inline-block;
    width: 0.55rem;
    height: 0.55rem;
    border-radius: 50%;
    flex-shrink: 0;
    box-shadow: 0 0 0 2px rgba(0, 0, 0, 0.35);
  }

  .status-dot--ok {
    background: var(--ok);
    box-shadow: 0 0 10px rgba(74, 222, 128, 0.45);
  }

  .status-dot--warn {
    background: var(--warn);
  }

  .status-dot--bad {
    background: var(--danger);
    box-shadow: 0 0 10px rgba(248, 113, 113, 0.35);
  }

  .status-dot--unknown {
    background: var(--muted);
    opacity: 0.65;
  }

  .status-dot--pulse.status-dot--ok,
  .status-dot--pulse.status-dot--bad {
    animation: dot-pulse 1.2s ease-in-out infinite;
  }

  @keyframes dot-pulse {
    0%,
    100% {
      opacity: 1;
    }
    50% {
      opacity: 0.45;
    }
  }
</style>
