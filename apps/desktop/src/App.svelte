<script>
  import { onMount } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { listen } from "@tauri-apps/api/event";
  import AppShell from "./lib/AppShell.svelte";
  import DecisionWindow from "./lib/DecisionWindow.svelte";
  import DetectionOverlay from "./lib/DetectionOverlay.svelte";
  import Dashboard from "./lib/pages/Dashboard.svelte";
  import ModelsPage from "./lib/pages/ModelsPage.svelte";
  import SettingsPage from "./lib/pages/SettingsPage.svelte";
  import LogsPage from "./lib/pages/LogsPage.svelte";
  import OnboardingWizard from "./lib/components/OnboardingWizard.svelte";
  import { loadCatalog, t } from "./lib/i18n.js";
  import { setLogs, pushLog } from "./lib/stores/logs.js";
  import {
    addInterception,
    resolveInterception,
    interceptions,
  } from "./lib/stores/interceptions.js";
  import { invokeSafe, isTauri } from "./lib/tauri.js";
  import { openNotificationSettingsOs } from "./lib/notificationPrefs.js";

  let windowLabel = "main";
  let catalog = loadCatalog();

  /** @type {'dashboard' | 'models' | 'settings' | 'logs'} */
  let page = "dashboard";

  let navOpen = true;
  let status = "";

  const NOTIFICATION_BANNER_DISMISS_KEY = "adi-notification-banner-dismissed-session";

  /** Web-Notification-Berechtigung: true = blockiert — Banner-Hinweis (ohne erneutes Einblenden nach Dismiss in dieser Session) */
  let notificationPermissionBlocked = false;

  /** Internal id of the interception shown in the overlay. */
  let overlayItemId = /** @type {string | null} */ (null);

  let showOnboarding = false;

  /** @type {'ok' | 'warn' | 'bad' | 'unknown'} */
  let systemTone = "unknown";

  /** @type {(() => void)[]} */
  let unlisteners = [];

  /** @param {any} p */
  function normalizeLog(p) {
    return {
      tsUnixMs: p.tsUnixMs ?? p.ts_unix_ms ?? 0,
      level: p.level ?? "info",
      message: p.message ?? "",
    };
  }

  function readNotificationPermissionBlocked() {
    if (typeof Notification === "undefined") return false;
    if (Notification.permission !== "denied") return false;
    try {
      if (typeof sessionStorage !== "undefined" && sessionStorage.getItem(NOTIFICATION_BANNER_DISMISS_KEY)) {
        return false;
      }
    } catch {
      /* private mode */
    }
    return true;
  }

  /** @returns {Promise<boolean>} true wenn blockiert */
  async function syncNotificationPermissionFromBrowser() {
    if (typeof Notification === "undefined") return false;
    if (Notification.permission === "default") {
      try {
        await Notification.requestPermission();
      } catch {
        /* ältere WebViews */
      }
    }
    if (Notification.permission === "granted") {
      try {
        sessionStorage?.removeItem(NOTIFICATION_BANNER_DISMISS_KEY);
      } catch {
        /* ignore */
      }
    }
    notificationPermissionBlocked = readNotificationPermissionBlocked();
    return notificationPermissionBlocked;
  }

  function dismissNotificationBanner() {
    try {
      sessionStorage?.setItem(NOTIFICATION_BANNER_DISMISS_KEY, "1");
    } catch {
      /* ignore */
    }
    notificationPermissionBlocked = false;
  }

  async function openOsNotificationSettings() {
    try {
      await openNotificationSettingsOs();
    } catch (e) {
      status = String(e);
    }
  }

  $: overlayPayload = (() => {
    if (!overlayItemId) return null;
    const found = $interceptions.find((e) => e.id === overlayItemId);
    return found && found.status === "pending" ? found : null;
  })();

  onMount(async () => {
    try {
      const w = getCurrentWindow();
      windowLabel = w.label;
    } catch {
      windowLabel = "main";
    }

    if (windowLabel === "decision") return;

    if (!isTauri()) {
      status = t(catalog, "noTauri", "");
      return;
    }

    await syncNotificationPermissionFromBrowser();
    const onVis = () => {
      if (document.visibilityState === "visible") {
        if (typeof Notification !== "undefined" && Notification.permission === "granted") {
          try {
            sessionStorage?.removeItem(NOTIFICATION_BANNER_DISMISS_KEY);
          } catch {
            /* ignore */
          }
        }
        notificationPermissionBlocked = readNotificationPermissionBlocked();
      }
    };
    document.addEventListener("visibilitychange", onVis);
    unlisteners.push(() => document.removeEventListener("visibilitychange", onVis));

    try {
      const ob = await invokeSafe("get_onboarding_status");
      showOnboarding = Boolean(ob?.needed);
    } catch {
      showOnboarding = false;
    }

    try {
      const initial = await invokeSafe("get_app_logs");
      setLogs((initial ?? []).map(normalizeLog));
    } catch {
      setLogs([]);
    }

    try {
      const u1 = await listen("adi://app-log", (e) => {
        pushLog(normalizeLog(e.payload));
      });
      unlisteners.push(u1);
    } catch (err) {
      console.error("[ADI] listen adi://app-log failed:", err);
    }

    try {
      const uIntercept = await listen("intercept-detection", async (e) => {
        try {
          const items = await invokeSafe("poll_detections");
          if (items && items.length > 0) {
            for (const det of items) {
              const entry = addInterception(det);
              if (!overlayItemId) {
                overlayItemId = entry.id;
              }
            }
          }
        } catch (err) {
          console.error("[ADI] poll after intercept-detection:", err);
        }

        const p = /** @type {{ reason?: string; host?: string; method?: string; path?: string }} */ (
          e.payload
        );
        if (typeof Notification === "undefined" || Notification.permission !== "granted") {
          return;
        }
        const reason = (p.reason || "").trim();
        const snippet = reason.length > 160 ? `${reason.slice(0, 160)}…` : reason;
        const hostLine = `${p.method || ""} ${p.host || ""}`.trim();
        const body = [
          snippet,
          hostLine,
          t(catalog, "interceptNotificationDashboardHint", "Screening im Dashboard."),
        ]
          .filter((x) => x.length > 0)
          .join("\n\n");
        try {
          new Notification(t(catalog, "detectedTitle", "Sensible Daten erkannt"), {
            body,
            tag: "adi-intercept",
          });
        } catch (err) {
          console.warn("[ADI] Web Notification:", err);
        }
      });
      unlisteners.push(uIntercept);
    } catch (err) {
      console.error("[ADI] listen intercept-detection failed:", err);
    }

    let lastLogCount = 0;
    const logPollTimer = setInterval(async () => {
      try {
        const all = await invokeSafe("get_app_logs");
        if (all && all.length !== lastLogCount) {
          lastLogCount = all.length;
          setLogs(all.map(normalizeLog));
        }
      } catch {}
    }, 1200);
    unlisteners.push(() => clearInterval(logPollTimer));

    let pollCount = 0;
    const pollTimer = setInterval(async () => {
      try {
        const items = await invokeSafe("poll_detections");
        pollCount++;
        if (pollCount <= 3 || (items && items.length > 0)) {
          console.log("[ADI] poll #" + pollCount, "items:", items);
        }
        if (items && items.length > 0) {
          for (const det of items) {
            console.log("[ADI] poll: adding interception", det);
            const entry = addInterception(det);
            if (!overlayItemId) {
              overlayItemId = entry.id;
            }
          }
        }
      } catch (err) {
        if (pollCount <= 3) {
          console.error("[ADI] poll error:", err);
        }
      }
    }, 800);
    unlisteners.push(() => clearInterval(pollTimer));
  });

  /** Opens the overlay for a specific interception (called from Dashboard list). */
  function openOverlay(itemId) {
    overlayItemId = itemId;
  }

  /** @param {CustomEvent<{ action: "forward" | "abort" | "allow_forward"; remember?: boolean; categories: string[]; patternSource?: string; decisionId?: string }>} e */
  async function onDecide(e) {
    const d = e.detail;
    const did = d.decisionId;
    try {
      if (did) {
        await invokeSafe("submit_decision", {
          payload: {
            action: d.action,
            remember: d.remember ?? false,
            categories: d.categories ?? [],
            patternSource: d.patternSource,
            decisionId: did,
          },
        });
      }
      const resolvedStatus =
        d.action === "abort"
          ? "aborted"
          : d.action === "allow_forward"
            ? "allowed"
            : "forwarded";
      if (did) {
        resolveInterception(did, resolvedStatus);
      } else if (overlayPayload) {
        resolveInterception(overlayPayload.decisionId || overlayPayload.id, resolvedStatus);
      }
      overlayItemId = null;
      status = "";
    } catch (err) {
      status = String(err);
    }
  }

  async function onInterceptClose() {
    if (overlayPayload && overlayPayload.decisionId) {
      try {
        await invokeSafe("submit_decision", {
          payload: {
            action: "abort",
            remember: false,
            categories: overlayPayload.categories ?? [],
            patternSource: `${overlayPayload.reason}::${(overlayPayload.categories ?? []).join(",")}`,
            decisionId: overlayPayload.decisionId,
          },
        });
        resolveInterception(overlayPayload.decisionId, "aborted");
      } catch {
        /* UI trotzdem schliessen */
      }
    }
    overlayItemId = null;
  }
</script>

{#if windowLabel === "decision"}
  <DecisionWindow {catalog} />
{:else}
  {#if notificationPermissionBlocked}
    <div class="notification-permission-banner" role="status">
      <p class="notification-permission-text">
        {t(
          catalog,
          "notificationPermissionBody",
          "Benachrichtigungen sind in den Systemeinstellungen deaktiviert. Du kannst sie dort für OpenADI erlauben — sonst siehst du keine Banner bei Interceptions."
        )}
      </p>
      <div class="notification-permission-actions">
        <button type="button" class="btn-banner" on:click={openOsNotificationSettings}>
          {t(catalog, "notificationOpenSettings", "Benachrichtigungen öffnen…")}
        </button>
        <button type="button" class="btn-banner btn-banner-ghost" on:click={dismissNotificationBanner}>
          {t(catalog, "notificationDismissHint", "Ausblenden")}
        </button>
      </div>
    </div>
  {/if}
  <AppShell bind:page bind:navOpen {catalog} {systemTone}>
    {#if page === "dashboard"}
      <Dashboard
        {catalog}
        onStatus={(m) => (status = m)}
        {openOverlay}
        navigateTo={(p) => (page = p)}
        onSystemTone={(tone) => (systemTone = tone)}
      />
    {:else if page === "models"}
      <ModelsPage {catalog} onStatus={(m) => (status = m)} />
    {:else if page === "settings"}
      <SettingsPage {catalog} onStatus={(m) => (status = m)} />
    {:else if page === "logs"}
      <LogsPage {catalog} />
    {/if}
    {#if status}
      <p class="inline-toast" role="status">{status}</p>
    {/if}
  </AppShell>

  <DetectionOverlay
    {catalog}
    payload={overlayPayload}
    on:close={onInterceptClose}
    on:decide={onDecide}
  />

  {#if showOnboarding}
    <OnboardingWizard
      {catalog}
      on:done={() => {
        showOnboarding = false;
      }}
    />
  {/if}
{/if}
