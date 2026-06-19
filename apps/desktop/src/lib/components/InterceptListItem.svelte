<script>
  import { t } from "../i18n.js";

  /** @type {Record<string, string>} */
  export let catalog;

  /** @type {{ id: string; status: string; method: string; host: string; path: string; reason: string; categories: string[]; tsMs: number }} */
  export let item;

  /** @type {(id: string) => void} */
  export let openOverlay;

  $: statusLabelKey = `interceptionsStatus${item.status.charAt(0).toUpperCase()}${item.status.slice(1)}`;
  $: reasonShort =
    item.reason.length > 100 ? item.reason.slice(0, 100) + "…" : item.reason;
</script>

<li class="intercept-list-item">
  {#if item.status === "pending"}
    <button
      type="button"
      class="intercept-row intercept-row--{item.status} intercept-row--clickable"
      on:click={() => openOverlay(item.id)}
    >
      <div class="intercept-main">
        <span class="intercept-badge intercept-badge--{item.status}">
          {t(catalog, statusLabelKey, item.status)}
        </span>
        <div class="intercept-route">
          <span class="intercept-host">{item.method} {item.host}</span>
          <span class="intercept-path">{item.path}</span>
        </div>
        <p class="intercept-reason">{reasonShort}</p>
        <div class="intercept-footer">
          <div class="intercept-cats">
            {#each item.categories as cat}
              <span class="intercept-cat-pill">{cat}</span>
            {/each}
          </div>
          <span class="intercept-time">{new Date(item.tsMs).toLocaleTimeString()}</span>
        </div>
      </div>
      <span class="intercept-cta">{t(catalog, "interceptionsOpen", "Review")} →</span>
    </button>
  {:else}
    <div class="intercept-row intercept-row--{item.status}">
      <div class="intercept-main">
        <span class="intercept-badge intercept-badge--{item.status}">
          {t(catalog, statusLabelKey, item.status)}
        </span>
        <div class="intercept-route">
          <span class="intercept-host">{item.method} {item.host}</span>
          <span class="intercept-path">{item.path}</span>
        </div>
        <p class="intercept-reason">{reasonShort}</p>
        <div class="intercept-footer">
          <div class="intercept-cats">
            {#each item.categories as cat}
              <span class="intercept-cat-pill">{cat}</span>
            {/each}
          </div>
          <span class="intercept-time">{new Date(item.tsMs).toLocaleTimeString()}</span>
        </div>
      </div>
    </div>
  {/if}
</li>

<style>
  .intercept-list-item {
    list-style: none;
  }

  button.intercept-row {
    width: 100%;
    border: none;
    background: transparent;
    font: inherit;
    color: inherit;
    text-align: left;
    margin: 0;
    cursor: pointer;
    appearance: none;
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .intercept-row {
    padding: var(--space-2);
    border-radius: var(--radius-md);
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--border);
    border-left: 3px solid var(--status-color, var(--border));
  }

  .intercept-row--pending {
    --status-color: var(--warn);
  }

  .intercept-row--forwarded {
    --status-color: var(--ok);
  }

  .intercept-row--aborted {
    --status-color: var(--danger);
  }

  .intercept-row--allowed {
    --status-color: var(--accent-secondary);
  }

  .intercept-row--clickable {
    transition: border-color 0.15s ease, background 0.15s ease;
  }

  .intercept-row--clickable:hover,
  .intercept-row--clickable:focus-visible {
    background: rgba(52, 211, 153, 0.06);
    border-color: var(--border-glow);
  }

  .intercept-main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .intercept-badge {
    align-self: flex-start;
    font-size: 0.68rem;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    padding: 3px 8px;
    border-radius: var(--radius-pill);
  }

  .intercept-badge--pending {
    background: rgba(251, 191, 36, 0.15);
    color: var(--warn);
    border: 1px solid rgba(251, 191, 36, 0.35);
  }

  .intercept-badge--forwarded {
    background: rgba(74, 222, 128, 0.12);
    color: var(--ok);
    border: 1px solid rgba(74, 222, 128, 0.3);
  }

  .intercept-badge--aborted {
    background: rgba(248, 113, 113, 0.12);
    color: var(--danger);
    border: 1px solid rgba(248, 113, 113, 0.3);
  }

  .intercept-badge--allowed {
    background: rgba(96, 165, 250, 0.12);
    color: var(--accent-secondary);
    border: 1px solid rgba(96, 165, 250, 0.3);
  }

  .intercept-route {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem 0.75rem;
    align-items: baseline;
  }

  .intercept-host {
    font-weight: 700;
    font-size: var(--text-sm);
    color: var(--text);
  }

  .intercept-path {
    font-family: ui-monospace, monospace;
    font-size: var(--text-xs);
    color: var(--muted);
    word-break: break-all;
  }

  .intercept-reason {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .intercept-footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-1);
  }

  .intercept-cats {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .intercept-cat-pill {
    padding: 2px 8px;
    border-radius: var(--radius-pill);
    background: rgba(167, 139, 250, 0.12);
    border: 1px solid rgba(167, 139, 250, 0.28);
    font-family: ui-monospace, monospace;
    font-size: 0.68rem;
    color: #ddd6fe;
  }

  .intercept-time {
    margin-left: auto;
    font-size: var(--text-xs);
    color: var(--muted);
  }

  .intercept-cta {
    flex-shrink: 0;
    font-size: var(--text-sm);
    font-weight: 700;
    color: var(--accent-bright);
  }
</style>
