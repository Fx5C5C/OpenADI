# Demo-Video für die README

Lege eine kurze Screen-Aufnahme (30–90 Sek.) hier ab:

```
docs/demo/openadi-demo.mp4
```

Empfohlener Ablauf in der Aufnahme:

1. App starten → Dashboard (Proxy + Klassifikator grün)
2. Tray-Icon → „Simulate detection“ oder echte Interception
3. Entscheidungs-Overlay (Block / Anonymise / Forward)
4. Protokoll-Tab mit `intercept` / `decision` / `model` Filtern

## macOS aufnehmen

```bash
# QuickTime: Ablage → Neue Bildschirmaufnahme
# Oder mit ffmpeg (Bildschirm freigeben in Systemeinstellungen):
ffmpeg -f avfoundation -i "1" -t 60 -c:v libx264 -crf 23 docs/demo/openadi-demo.mp4
```

## In der README einbinden

Sobald die Datei existiert, in `README.md` den Kommentar bei „Demo“ entfernen bzw. Link aktivieren:

```markdown
https://github.com/DEIN-USER/OpenADI/assets/main/docs/demo/openadi-demo.mp4
```

Alternativ: Video auf YouTube hochladen und in der README verlinken (spart Repo-Größe).
