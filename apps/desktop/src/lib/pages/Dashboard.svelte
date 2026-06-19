<script>
  import { onDestroy, onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { invokeSafe, isTauri } from "../tauri.js";
  import InterceptListItem from "../components/InterceptListItem.svelte";
  import MetricCard from "../components/ui/MetricCard.svelte";
  import ActionCard from "../components/ui/ActionCard.svelte";
  import StatusDot from "../components/ui/StatusDot.svelte";
  import { t } from "../i18n.js";
  import {
    interceptions,
    addInterception,
    pendingCount,
    clearResolved,
  } from "../stores/interceptions.js";

  /** @type {Record<string, string>} */
  export let catalog;

  /** @type {(msg: string) => void} */
  export let onStatus = () => {};

  /** @type {(decisionId: string) => void} */
  export let openOverlay = () => {};

  /** @type {(page: 'dashboard' | 'models' | 'settings' | 'logs') => void} */
  export let navigateTo = () => {};

  /** @type {(tone: 'ok' | 'warn' | 'bad' | 'unknown') => void} */
  export let onSystemTone = () => {};

  /** @type {Record<string, any> | null} */
  let diag = null;

  let diagFetchFailed = false;
  let nowMs = Date.now();
  let errorUntilMs = 0;

  /** @type {(() => void) | undefined} */
  let unlistenLog;

  function buildStatusRows(d, cat) {
    const tt = (key, def) => t(cat, key, def);
    const hostsParts = [`${d.trackedHostCount ?? 0}`];
    if (d.trackedHostsSample?.length) {
      const more = (d.trackedHostCount ?? 0) > d.trackedHostsSample.length;
      hostsParts.push(
        `(${d.trackedHostsSample.join(", ")}${more ? ", …" : ""})`,
      );
    }
    const hostsDetail = hostsParts.join(" ");
    const mitmDetail = `${d.httpsMitmEnabled ? tt("proxyOn", "on") : tt("proxyOff", "off")} · CA: ${
      d.caPemExists ? tt("diagStatusOkShort", "OK") : tt("diagGgufMissing", "missing")
    }`;
    let macDetail = tt("diagMacNotManaged", "");
    if (d.systemProxyManagedByAdi) {
      macDetail = d.macosProxyReadOk
        ? d.macosProxyPointsAtAdi
          ? tt("proxyPointsAtAdi", "")
          : tt("proxyNotPointing", "")
        : tt("diagMacReadFail", "");
    }
    const note = String(d.classifierNote ?? "");
    const classifierOk = note.toLowerCase().includes("llama");
    return [
      {
        key: "proxy",
        ok: !!d.embeddedProxyOk,
        label: tt("diagEmbedded", ""),
        detail: d.embeddedProxyOk ? tt("diagStatusOkShort", "OK") : tt("diagStatusFailShort", ""),
      },
      {
        key: "hosts",
        ok: (d.trackedHostCount ?? 0) > 0,
        label: tt("diagEndpoints", ""),
        detail: hostsDetail,
      },
      {
        key: "mitm",
        ok: !d.httpsMitmEnabled || !!d.caPemExists,
        label: tt("diagMitm", ""),
        detail: mitmDetail,
      },
      {
        key: "mac",
        ok:
          !d.systemProxyManagedByAdi ||
          (!!d.macosProxyReadOk && !!d.macosProxyPointsAtAdi),
        label: tt("diagMacProxy", ""),
        detail: macDetail,
      },
      {
        key: "gguf",
        ok: !!d.selectedGgufExists,
        label: tt("diagGguf", ""),
        detail: `${d.selectedGgufRelativePath ?? ""} (${d.selectedGgufExists ? tt("diagGgufOk", "") : tt("diagGgufMissing", "")})`,
      },
      {
        key: "classifier",
        ok: classifierOk,
        label: tt("diagClassifier", ""),
        detail: note,
      },
    ];
  }

  async function pollDiagnostics() {
    if (!isTauri()) {
      diagFetchFailed = false;
      diag = null;
      return;
    }
    try {
      diag = await invokeSafe("get_proxy_diagnostics");
      diagFetchFailed = false;
    } catch {
      diag = null;
      diagFetchFailed = true;
    }
  }

  onMount(async () => {
    await pollDiagnostics();
    const healthTimer = setInterval(pollDiagnostics, 20000);
    const blinkTimer = setInterval(() => {
      nowMs = Date.now();
    }, 400);
    if (isTauri()) {
      unlistenLog = await listen("adi://app-log", (e) => {
        const level = (e.payload?.level ?? "").toLowerCase();
        if (level === "error") {
          errorUntilMs = Date.now() + 15000;
        }
      });
    }
    return () => {
      clearInterval(healthTimer);
      clearInterval(blinkTimer);
      if (typeof unlistenLog === "function") {
        unlistenLog();
      }
    };
  });

  onDestroy(() => {
    if (typeof unlistenLog === "function") {
      unlistenLog();
    }
  });

  $: errorActive = nowMs < errorUntilMs;
  $: statusRows = diag ? buildStatusRows(diag, catalog) : [];
  $: checksOk = diag ? statusRows.every((r) => r.ok) : null;
  $: ledRed = errorActive || diagFetchFailed || checksOk === false;
  $: ledUnknown = !diagFetchFailed && checksOk === null && !errorActive;
  $: systemTone = ledUnknown ? "unknown" : ledRed ? "bad" : "ok";
  $: onSystemTone(systemTone);

  $: proxyRow = statusRows.find((r) => r.key === "proxy");
  $: classifierRow = statusRows.find((r) => r.key === "classifier");
  $: hostsRow = statusRows.find((r) => r.key === "hosts");
  $: macRow = statusRows.find((r) => r.key === "mac");

  async function simulate() {
    if (!isTauri()) {
      addInterception({
        decisionId: "",
        reason: "Lokaler Test: Store-Eintrag direkt (ohne Tauri-Event).",
        categories: ["test"],
        host: "local-test",
        method: "POST",
        path: "/direct-store-test",
      });
      onStatus(t(catalog, "noTauri", ""));
      return;
    }
    try {
      await invokeSafe("simulate_detection");
      onStatus("");
    } catch (err) {
      onStatus(String(err));
    }
  }
</script>

<div class="page-wrap">
<section class="dash-grid">
  <article class="welcome-card">
    <div class="welcome-card__content">
      <p class="welcome-card__eyebrow">{t(catalog, "dashWelcomeEyebrow", "Übersicht")}</p>
      <h2 class="welcome-card__title">{t(catalog, "dashWelcomeTitle", "Willkommen bei OpenADI")}</h2>
      <p class="welcome-card__lead">{t(catalog, "dashWelcomeLead", "")}</p>
      {#if statusRows.length}
        <ul class="welcome-status-list">
          {#each statusRows.slice(0, 4) as row}
            <li>
              <StatusDot tone={row.ok ? "ok" : "bad"} />
              <span class="welcome-status-label">{row.label}</span>
              <span class="welcome-status-value">{row.ok ? t(catalog, "statusOptimal", "Optimal") : t(catalog, "statusAttention", "Prüfen")}</span>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
    <div class="welcome-card__visual" aria-hidden="true"></div>
  </article>

  <MetricCard
    title={t(catalog, "diagEmbedded", "Proxy")}
    value={proxyRow?.ok ? t(catalog, "diagStatusOkShort", "OK") : t(catalog, "diagStatusFailShort", "Fehler")}
    detail={proxyRow?.detail ?? t(catalog, "statusLedChecking", "…")}
    tone={proxyRow ? (proxyRow.ok ? "ok" : "bad") : "unknown"}
    decor="green"
    progress={proxyRow?.ok ? 100 : proxyRow ? 24 : null}
  />

  <MetricCard
    title={t(catalog, "diagClassifier", "Klassifikator")}
    value={classifierRow?.ok ? t(catalog, "statusOptimal", "Optimal") : t(catalog, "statusAttention", "Prüfen")}
    detail={classifierRow?.detail ?? "—"}
    tone={classifierRow ? (classifierRow.ok ? "ok" : "bad") : "unknown"}
    decor="purple"
    progress={classifierRow?.ok ? 92 : classifierRow ? 40 : null}
  />

  <MetricCard
    title={t(catalog, "diagEndpoints", "Hosts")}
    value={`${diag?.trackedHostCount ?? 0}`}
    detail={hostsRow?.detail ?? "—"}
    tone={hostsRow ? (hostsRow.ok ? "ok" : "warn") : "unknown"}
    decor="blue"
    progress={hostsRow?.ok ? Math.min(100, (diag?.trackedHostCount ?? 0) * 12) : 15}
  />

  <MetricCard
    title={t(catalog, "diagMacProxy", "Systemproxy")}
    value={macRow?.ok ? t(catalog, "proxyOn", "Aktiv") : t(catalog, "proxyOff", "Inaktiv")}
    detail={macRow?.detail ?? t(catalog, "diagMacNotManaged", "")}
    tone={macRow ? (macRow.ok ? "ok" : "warn") : "unknown"}
    decor="orange"
    progress={macRow?.ok ? 100 : 0}
  />

  <button type="button" class="action-card-wrap" on:click={() => navigateTo("settings")}>
    <ActionCard
      title={t(catalog, "navSettings", "Einstellungen")}
      subtitle={t(catalog, "dashActionSettingsSub", "")}
      status={diag?.httpsMitmEnabled ? t(catalog, "proxyOn", "on") : t(catalog, "proxyOff", "off")}
      actionLabel={t(catalog, "dashOpen", "Öffnen") + " →"}
      decor="slate"
    />
  </button>

  <button type="button" class="action-card-wrap" on:click={() => navigateTo("models")}>
    <ActionCard
      title={t(catalog, "navModels", "Modelle")}
      subtitle={t(catalog, "dashActionModelsSub", "")}
      status={diag?.selectedGgufExists ? t(catalog, "diagGgufOk", "") : t(catalog, "diagGgufMissing", "")}
      actionLabel={t(catalog, "dashOpen", "Öffnen") + " →"}
      decor="purple"
    />
  </button>

  <button type="button" class="action-card-wrap" on:click={() => navigateTo("logs")}>
    <ActionCard
      title={t(catalog, "navLogs", "Protokoll")}
      subtitle={t(catalog, "dashActionLogsSub", "")}
      actionLabel={t(catalog, "dashOpen", "Öffnen") + " →"}
      decor="blue"
    />
  </button>

  <button type="button" class="action-card-wrap" on:click={simulate}>
    <ActionCard
      title={t(catalog, "simulateDetection", "Simulation")}
      subtitle={t(catalog, "dashActionSimSub", "")}
      actionLabel={t(catalog, "dashRun", "Starten") + " →"}
      decor="green"
    />
  </button>
</section>

<section class="card intercept-card">
  <div class="intercept-header">
    <h2 class="section-heading">
      {t(catalog, "interceptionsTitle", "Interceptions")}
      {#if $pendingCount > 0}
        <span class="badge badge-pending">{$pendingCount}</span>
      {/if}
    </h2>
    {#if $interceptions.length > $pendingCount}
      <button type="button" class="ghost small" on:click={clearResolved}>
        {t(catalog, "interceptionsClearResolved", "Clear resolved")}
      </button>
    {/if}
  </div>

  {#if $interceptions.length === 0}
    <div class="empty-state">
      <p>{t(catalog, "interceptionsEmpty", "No interceptions yet.")}</p>
    </div>
  {:else}
    <ul class="intercept-list">
      {#each $interceptions as item (item.id)}
        <InterceptListItem {catalog} {item} {openOverlay} />
      {/each}
    </ul>
  {/if}
</section>

{#if diag?.classifierTelemetry}
  <details class="card card--muted dash-details">
    <summary>{t(catalog, "classifierRuntimeTitle", "GGUF-Laufzeit (Live)")}</summary>
    <div class="classifier-tel">
      <p class="classifier-tel-line">
        <span class="classifier-tel-k">{t(catalog, "classifierRuntimePhaseLabel", "Phase")}</span>
        <strong>{diag.classifierTelemetry.phase}</strong>
      </p>
      <p class="classifier-tel-line classifier-tel-detail">
        {diag.classifierTelemetry.detail || "—"}
      </p>
      <p class="classifier-tel-meta">
        {t(catalog, "classifierRuntimeStep", "Schritt")}
        {diag.classifierTelemetry.step ?? 0}
      </p>
    </div>
  </details>
{/if}
</div>

<style>
  .dash-grid {
    display: grid;
    gap: var(--space-2);
    grid-template-columns: repeat(4, minmax(0, 1fr));
    margin-bottom: var(--space-2);
  }

  .welcome-card {
    grid-column: span 2;
    grid-row: span 2;
    position: relative;
    overflow: hidden;
    display: flex;
    min-height: 15rem;
    padding: var(--space-3);
    border-radius: var(--radius-xl);
    background: linear-gradient(135deg, rgba(52, 211, 153, 0.08), rgba(96, 165, 250, 0.04) 45%, var(--surface-glass));
    border: 1px solid var(--border);
    backdrop-filter: blur(14px);
  }

  .welcome-card__content {
    position: relative;
    z-index: 1;
    max-width: 28rem;
  }

  .welcome-card__eyebrow {
    margin: 0 0 6px;
    font-size: var(--text-xs);
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--accent-bright);
  }

  .welcome-card__title {
    margin: 0 0 8px;
    font-size: clamp(1.35rem, 2.5vw, 1.75rem);
    font-weight: 800;
    letter-spacing: -0.03em;
    line-height: 1.15;
  }

  .welcome-card__lead {
    margin: 0 0 var(--space-2);
    font-size: var(--text-sm);
    color: var(--text-secondary);
    line-height: 1.55;
    max-width: 34ch;
  }

  .welcome-status-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .welcome-status-list li {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: var(--text-sm);
  }

  .welcome-status-label {
    color: var(--text-secondary);
    min-width: 7rem;
  }

  .welcome-status-value {
    margin-left: auto;
    font-weight: 600;
    color: var(--text);
  }

  .welcome-card__visual {
    position: absolute;
    right: -5%;
    bottom: -10%;
    width: min(45%, 220px);
    aspect-ratio: 1;
    background:
      radial-gradient(circle at 35% 35%, rgba(167, 139, 250, 0.35), transparent 62%),
      linear-gradient(135deg, rgba(52, 211, 153, 0.2), transparent 55%);
    clip-path: polygon(50% 0%, 100% 25%, 100% 75%, 50% 100%, 0% 75%, 0% 25%);
    opacity: 0.8;
  }

  .intercept-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    flex-wrap: wrap;
  }

  .badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 1.5rem;
    padding: 0 0.4rem;
    margin-left: 0.4rem;
    font-size: 0.75rem;
    font-weight: 700;
    line-height: 1.6;
    border-radius: 999px;
    vertical-align: middle;
  }

  .badge-pending {
    background: var(--warn);
    color: #1e293b;
  }

  .intercept-list {
    margin: 0.5rem 0 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 0.55rem;
  }

  .dash-details summary {
    cursor: pointer;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .classifier-tel {
    margin-top: var(--space-2);
    font-size: var(--text-xs);
    color: var(--muted);
  }

  .classifier-tel-line {
    margin: 0.2rem 0;
    word-break: break-word;
  }

  .classifier-tel-k {
    opacity: 0.75;
    margin-right: 0.35rem;
  }

  .classifier-tel-detail {
    font-family: ui-monospace, monospace;
  }

  .classifier-tel-meta {
    margin: 0.35rem 0 0;
  }

  @media (max-width: 1100px) {
    .dash-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }

    .welcome-card {
      grid-column: span 2;
      grid-row: span 1;
    }
  }

  @media (max-width: 640px) {
    .dash-grid {
      grid-template-columns: 1fr;
    }

    .welcome-card {
      grid-column: span 1;
    }
  }
</style>
