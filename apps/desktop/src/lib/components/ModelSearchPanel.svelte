<script>
  import { invokeSafe } from "../tauri.js";
  import { t } from "../i18n.js";
  import GgufFilePicker from "./GgufFilePicker.svelte";
  import SettingsSectionCard from "./ui/SettingsSectionCard.svelte";

  /** @type {Record<string, string>} */
  export let catalog;

  /** @type {(msg: string) => void} */
  export let onStatus = () => {};

  /** @type {{ id: string, downloads?: number }[]} */
  let results = [];

  let query = "";
  /** @type {string | null} */
  let nextCursor = null;
  let hasMore = false;
  let loading = false;
  /** @type {string | null} */
  let expandedRepo = null;
  /** @type {{ rfilename: string, size?: number, url: string }[]} */
  let ggufFiles = [];
  let ggufLoading = false;

  /** @type {(url: string, file: string) => void} */
  export let onApplyDownload = (/** @type {string} */ _u, /** @type {string} */ _f) => {};

  async function runSearch(reset) {
    loading = true;
    try {
      const cursor = reset ? null : nextCursor;
      const page = await invokeSafe("search_models_page", {
        query: query.trim() || null,
        limit: 25,
        cursor,
      });
      const items = page.items ?? [];
      if (reset) {
        results = items;
      } else {
        results = [...results, ...items];
      }
      nextCursor = page.nextCursor ?? null;
      hasMore = Boolean(page.hasMore);
      if (reset) {
        expandedRepo = null;
        ggufFiles = [];
      }
      onStatus("");
    } catch (err) {
      onStatus(String(err));
    } finally {
      loading = false;
    }
  }

  function clearResults() {
    results = [];
    nextCursor = null;
    hasMore = false;
    expandedRepo = null;
    ggufFiles = [];
    onStatus("");
  }

  async function toggleGguf(repoId) {
    if (expandedRepo === repoId) {
      expandedRepo = null;
      ggufFiles = [];
      return;
    }
    expandedRepo = repoId;
    ggufLoading = true;
    ggufFiles = [];
    try {
      ggufFiles = await invokeSafe("list_hf_gguf_files", { repoId });
      onStatus("");
    } catch (err) {
      onStatus(String(err));
      expandedRepo = null;
    } finally {
      ggufLoading = false;
    }
  }

  function applyFile(entry) {
    onApplyDownload(entry.url, entry.rfilename);
  }
</script>

<SettingsSectionCard
  title={t(catalog, "modelSearchTitle", "")}
  subtitle={t(catalog, "modelsSearchSub", "")}
  decor="purple"
  wide
>
  <div class="search-toolbar">
    <input
      type="search"
      class="search-input"
      placeholder={t(catalog, "modelQueryPlaceholder", "")}
      bind:value={query}
      on:keydown={(e) => e.key === "Enter" && runSearch(true)}
    />
    <button type="button" disabled={loading} on:click={() => runSearch(true)}>
      {loading ? "…" : t(catalog, "search", "Search")}
    </button>
    <button type="button" class="secondary" disabled={!results.length} on:click={clearResults}>
      {t(catalog, "clearResults", "Clear")}
    </button>
  </div>

  {#if results.length}
    <div class="data-table-wrap">
      <table class="data-table">
        <thead>
          <tr>
            <th>ID</th>
            <th>{t(catalog, "downloadsShort", "dl")}</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
          {#each results as m}
            <tr class:row-expanded={expandedRepo === m.id}>
              <td class="mono cell-id">{m.id}</td>
              <td class="cell-num">{m.downloads ?? "—"}</td>
              <td class="cell-action">
                <button type="button" class="ghost small" on:click={() => toggleGguf(m.id)}>
                  {expandedRepo === m.id ? "▾" : "▸"}
                  {t(catalog, "showGgufFiles", "GGUF")}
                </button>
              </td>
            </tr>
            {#if expandedRepo === m.id}
              <tr class="row-nested">
                <td colspan="3">
                  <GgufFilePicker
                    {catalog}
                    loading={ggufLoading}
                    files={ggufFiles}
                    onApply={(f) => applyFile(f)}
                  />
                </td>
              </tr>
            {/if}
          {/each}
        </tbody>
      </table>
    </div>
    <div class="table-footer">
      <button
        type="button"
        class="secondary"
        disabled={loading || !hasMore}
        on:click={() => runSearch(false)}
      >
        {t(catalog, "loadMore", "Load more")}
      </button>
      {#if !hasMore && results.length > 0}
        <span class="hint">{t(catalog, "pagingEndHint", "")}</span>
      {/if}
    </div>
  {:else if !loading}
    <div class="empty-state">
      <p>{t(catalog, "modelsSearchEmpty", "")}</p>
    </div>
  {/if}
</SettingsSectionCard>

<style>
  .search-toolbar {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
    margin-bottom: var(--space-2);
  }

  .search-input {
    flex: 1 1 220px;
    min-width: 0;
  }

  .cell-id {
    max-width: 28rem;
    word-break: break-all;
  }

  .cell-num {
    width: 5rem;
    color: var(--muted);
  }

  .cell-action {
    width: 8rem;
    text-align: right;
  }

  .row-expanded {
    background: rgba(52, 211, 153, 0.04);
  }

  .row-nested td {
    padding: 0 var(--space-2) var(--space-2);
    border-bottom: none;
  }

  .table-footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    margin-top: var(--space-2);
  }
</style>
