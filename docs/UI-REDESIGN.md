# UI-Überarbeitung OpenADI Desktop — Plan

Ziel: **modern, ruhig, klar gruppiert** — weniger „Utility-Panel“, mehr **produktähnliche Oberfläche** mit konsistenten Abständen, Typografie und Fokus auf die wichtigsten Aktionen.

## 1. Informationsarchitektur (Cluster)

| Bereich | Inhalt | Priorität |
|--------|--------|-----------|
| **Status / Übersicht** | Proxy erreichbar, MITM, Klassifikator, Systemproxy → **eine** kompakte Statuszeile oder Kartenreihe oben | Hoch |
| **Aktionen** | Interceptionen, Entscheidungen, ggf. Schnelltests — **gruppiert**, nicht verstreut | Hoch |
| **Konfiguration** | Endpunkte, Kategorien, Modell — **Einstellungen**-Cluster mit klaren Unterüberschriften | Mittel |
| **Diagnose** | Logs, Proxy-Smoke-Test, technische Details — **unten** oder eigener Tab „Protokoll“, monospace nur dort | Mittel |

**Navigation:** Seitenleiste bleibt (Dashboard · Modelle · Einstellungen · Protokoll), aber visuell als **eine** Fläche mit Icon + Label (optional), aktiver Zustand deutlicher.

## 2. Visuelles System

- **Farben:** Dunkles Theme beibehalten; 1 Primärfarbe (Akzent), neutrale Flächen (`surface`), dezente Trennlinien. Vermeiden: zu viele Randfarben nebeneinander.
- **Typografie:** Eine klare Hierarchie: App-Titel → Seitentitel → Abschnitt → Fließtext. Größenstufen festlegen (z. B. 1.25rem / 1rem / 0.875rem).
- **Spacing:** 8px-Raster (8, 16, 24, 32) für Padding/Margins; Karten einheitlich `border-radius` + `padding`.
- **Komponenten:** Wiederverwendbare Bausteine: `Card`, `SectionTitle`, `StatusPill` (OK/Warn/Fehler), `PrimaryButton` / `SecondaryButton`, optional `EmptyState`.

## 3. Konkrete Seiten

- **Dashboard:** Oben Status-Karten (3–4 Spalten auf Desktop, Stack auf schmal); darunter Liste der letzten Interceptionen mit klarem CTA „Öffnen“.
- **Modelle:** Download-Fortschritt und Modellauswahl in **einer** Karte; Hilfetexte einklappbar (`<details>` oder Accordion).
- **Einstellungen:** Gruppen „Proxy & Netzwerk“, „Klassifikation“, „Sicherheit (MITM)“ — jeweils Überschrift + kurzer Erklärtext + Controls.
- **Protokoll:** Feste Höhe oder Vollblick; Filter nach Level; monospace nur für Log-Zeilen.

## 4. Technische Umsetzung (Svelte)

- Globale Tokens in `app.css` (`:root`) erweitern; Komponenten nutzen nur Variablen, keine Hardcodes pro Seite.
- `AppShell.svelte`: Layout mit CSS Grid/Flex — Header schlank, Sidebar mit klarer aktiver Markierung.
- Schrittweise Migration: zuerst Shell + Dashboard, dann Settings, dann Logs.

## 5. Nicht-Ziele (vorerst)

- Kein kompletter Rebrand ohne Abstimmung.
- Keine Animationen, die A11y oder Performance beeinträchtigen (optional später `prefers-reduced-motion`).

---

## Umsetzungsstand

- **Phase 1 (erledigt):** Globale Design-Tokens und Typo in `app.css`; neues **AppShell** mit linker Sidebar (Desktop), **Topbar** mit Seitentitel, **Mobile-Drawer** inkl. Backdrop; **Dashboard** mit Status-„Hero“, **Raster** für Diagnose-Kacheln, vereinheitlichte Abschnittsüberschriften und dezente Kartenvariante (`card--muted`).
- **Phase 2 (gestartet — IQON-inspiriert):**
  - Design-System „Neo Noir“: dunklere Flächen, grüner Akzent, größere Radii, Glassmorphism
  - **AppShell:** gruppierte Navigation (Haupt / Konfig / System), SVG-Icons, Status-Pill in der Sidebar
  - **Dashboard:** Welcome-Hero mit Status-Dots, Metric-Karten (Proxy, Klassifikator, Hosts, Systemproxy), Action-Karten als Schnellnavigation
  - Wiederverwendbare UI-Bausteine: `StatusDot`, `MetricCard`, `ActionCard`
  - Verbose Proxy-Hinweise vom Dashboard entfernt (bleiben in Einstellungen)
- **Phase 3 (erledigt):**
  - **Einstellungen:** Kartenraster mit `SettingsSectionCard` (Klassifikation, Benachrichtigungen, Hosts, Abfangen, Proxy & Netzwerk, Erweitert), sticky Speichern-Leiste
  - **Interception-Overlay + Decision-Window:** gemeinsames `intercept-panel`-Design (Badge, Kategorie-Pills, klare Aktionshierarchie)
  - **Onboarding:** Fortschrittsbalken, Schritt-Dots, Checkliste mit Status-Dots, einheitliches Modal-Layout
- **Phase 4 (erledigt — vollständig):**
  - **Modelle:** `DownloadPanel` + `ModelSearchPanel` als breite Sektionskarten, Fortschrittsbalken, verschachtelte GGUF-Tabelle
  - **Protokoll:** Toolbar mit Level-Filter, Stat-Pills, monospace Log-View mit Zeilen-Layout
  - **Intercept-Liste:** Kartenzeilen mit Badges, Kategorie-Pills, grünem Hover
  - **Globale Polish:** `data-table`, `empty-state`, Notification-Banner, Inline-Toast, `HelpTooltip`, `ProgressBar`

## Referenz

Visuelle Richtung orientiert sich an produktähnlichen Dashboards (kompakte Sidebar, große Seitentitel, Kartenraster mit Status-Dots und dekorativen Akzenten) — angepasst auf OpenADI-Funktionen (Proxy, Klassifikator, Interceptions).

---

*Dieses Dokument ist die Grundlage für eine iterative UI-Überarbeitung; Umsetzung erfolgt in kleinen PRs pro Bereich.*
