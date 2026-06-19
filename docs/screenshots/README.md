# Screenshots

Diese PNGs werden automatisch aus dem gebauten Svelte-Frontend erzeugt (keine KI-Mockups).

## Neu generieren

```bash
cd apps/desktop
npm run screenshots:capture
```

Voraussetzungen:

- **Google Chrome** (installiert unter macOS/Windows)
- **Playwright** (`npm i -D playwright` oder global via `npx playwright`)
- Node.js 20+

Ausgabe:

| Datei | Inhalt |
|-------|--------|
| `dashboard.png` | Übersicht mit Status-Karten |
| `protocol.png` | Protokoll mit Log-Filtern |
| `settings.png` | Einstellungen |
| `interception.png` | Interception-Overlay nach Simulation |

Die Aufnahme nutzt Tauri-Mocks (`scripts/screenshot-mocks.mjs`) und rendert die echte App-CSS/Komponenten über `vite preview`.
