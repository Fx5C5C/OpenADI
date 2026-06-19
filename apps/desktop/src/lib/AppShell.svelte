<script>
  import { t } from "./i18n.js";
  import StatusDot from "./components/ui/StatusDot.svelte";

  /** @type {Record<string, string>} */
  export let catalog;

  /** @type {'dashboard' | 'models' | 'settings' | 'logs'} */
  export let page = "dashboard";

  export let navOpen = true;

  /** @type {'ok' | 'warn' | 'bad' | 'unknown'} */
  export let systemTone = "unknown";

  const sections = [
    {
      labelKey: "navSectionMain",
      items: [{ id: "dashboard", key: "navDashboard", icon: "home" }],
    },
    {
      labelKey: "navSectionConfig",
      items: [
        { id: "models", key: "navModels", icon: "models" },
        { id: "settings", key: "navSettings", icon: "settings" },
      ],
    },
    {
      labelKey: "navSectionSystem",
      items: [{ id: "logs", key: "navLogs", icon: "logs" }],
    },
  ];

  /** @type {typeof sections[0]["items"]} */
  const itemsFlat = sections.flatMap((s) => s.items);

  $: pageTitle = t(
    catalog,
    itemsFlat.find((i) => i.id === page)?.key ?? "navDashboard",
    page,
  );

  $: pageSubtitle = t(catalog, `pageSub_${page}`, "");

  function selectNav(/** @type {typeof page} */ id) {
    page = id;
    if (typeof window !== "undefined" && window.matchMedia("(max-width: 900px)").matches) {
      navOpen = false;
    }
  }

  function closeDrawer() {
    navOpen = false;
  }
</script>

<div class="app-root">
  <div class="shell-layout">
    <aside class="shell-sidebar" class:shell-sidebar--open={navOpen}>
      <div class="shell-brand">
        <span class="shell-brand-icon" aria-hidden="true">
          <svg viewBox="0 0 32 32" fill="none">
            <path
              d="M16 3L27 9v10c0 6.6-4.7 12.8-11 14-6.3-1.2-11-7.4-11-14V9l11-6z"
              stroke="currentColor"
              stroke-width="1.5"
            />
            <path d="M12 16l3 3 6-7" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
          </svg>
        </span>
        <div class="shell-brand-text">
          <span class="shell-brand-mark">{t(catalog, "appTitleShort", "OpenADI")}</span>
          <span class="shell-brand-sub">{t(catalog, "appTagline", "Datenschutz")}</span>
        </div>
      </div>

      <nav class="shell-nav" aria-label="Hauptnavigation">
        {#each sections as section}
          <p class="shell-nav-section">{t(catalog, section.labelKey, section.labelKey)}</p>
          {#each section.items as item}
            <button
              type="button"
              class="shell-nav-item"
              class:active={page === item.id}
              on:click={() => selectNav(/** @type {typeof page} */ (item.id))}
            >
              <span class="shell-nav-ico" aria-hidden="true">
                {#if item.icon === "home"}
                  <svg viewBox="0 0 20 20" fill="none"><path d="M3 8.5L10 2l7 6.5V17a1 1 0 01-1 1h-4v-5H8v5H4a1 1 0 01-1-1V8.5z" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/></svg>
                {:else if item.icon === "models"}
                  <svg viewBox="0 0 20 20" fill="none"><rect x="3" y="4" width="14" height="12" rx="2" stroke="currentColor" stroke-width="1.4"/><path d="M7 8h6M7 11h4" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>
                {:else if item.icon === "settings"}
                  <svg viewBox="0 0 20 20" fill="none"><circle cx="10" cy="10" r="2.5" stroke="currentColor" stroke-width="1.4"/><path d="M10 2v2M10 16v2M4.2 4.2l1.4 1.4M14.4 14.4l1.4 1.4M2 10h2M16 10h2M4.2 15.8l1.4-1.4M14.4 5.6l1.4-1.4" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>
                {:else}
                  <svg viewBox="0 0 20 20" fill="none"><path d="M4 5h12M4 10h12M4 15h8" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>
                {/if}
              </span>
              {t(catalog, item.key, item.id)}
            </button>
          {/each}
        {/each}
      </nav>

      <div class="shell-sidebar-foot">
        <div class="shell-status-pill">
          <StatusDot tone={systemTone} pulse={systemTone === "bad"} />
          <span>{t(catalog, "shellStatusLabel", "System")}</span>
        </div>
        <p class="shell-foot-hint">{t(catalog, "runningSilently", "")}</p>
      </div>
    </aside>

    <!-- svelte-ignore a11y-click-events-have-key-events -->
    <div
      class="shell-backdrop"
      class:shell-backdrop--visible={navOpen}
      on:click={closeDrawer}
      role="presentation"
    ></div>

    <div class="shell-column">
      <header class="shell-header">
        <div class="shell-header-titles">
          <h1 class="shell-page-heading">{pageTitle}</h1>
          {#if pageSubtitle}
            <p class="shell-page-sub">{pageSubtitle}</p>
          {/if}
        </div>
        <button
          type="button"
          class="ghost drawer-toggle"
          on:click={() => (navOpen = !navOpen)}
          aria-expanded={navOpen}
          aria-label={t(catalog, "navMenu", "Menu")}
        >
          {t(catalog, "navMenu", "Menu")}
        </button>
      </header>
      <main class="shell-main">
        <slot />
      </main>
    </div>
  </div>
</div>
