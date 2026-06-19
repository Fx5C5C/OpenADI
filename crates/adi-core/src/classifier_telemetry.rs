//! Laufzeit-Status des GGUF-Klassifikators — unabhängig vom App-Log (Datei + Diagnose-API).
//!
//! Die Append-Datei liegt absichtlich **nicht** unter `src-tauri/runtime/`: Tauri `dev` überwacht
//! dieses Verzeichnis und würde bei jeder Log-Zeile neu bauen.
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

/// Append-Log für Telemetrie (System-Temp, außerhalb des Tauri-Quellbaums).
pub fn classifier_telemetry_log_path() -> PathBuf {
    std::env::temp_dir().join("openadi").join("adi-classifier.log")
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassifierTelemetrySnapshot {
    /// `true`, solange `classify_blocking` / `run_completion` läuft (infer_lock gehalten).
    pub infer_active: bool,
    pub phase: String,
    pub detail: String,
    pub step: u32,
    pub updated_unix_ms: u64,
    /// Absoluter Pfad der Append-Datei (`tail -f`).
    pub log_file_path: String,
}

struct Inner {
    infer_active: bool,
    phase: String,
    detail: String,
    step: u32,
    updated_unix_ms: u64,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            infer_active: false,
            phase: "bereit".to_owned(),
            detail: String::new(),
            step: 0,
            updated_unix_ms: 0,
        }
    }
}

fn cell() -> &'static Mutex<Inner> {
    static CELL: OnceLock<Mutex<Inner>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(Inner::default()))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Setzt den sichtbaren Status (und schreibt eine Zeile in [`classifier_telemetry_log_path`]).
pub fn classifier_telemetry_set(infer_active: bool, phase: &str, detail: &str, step: u32) {
    let ts = now_ms();
    if let Ok(mut g) = cell().lock() {
        g.infer_active = infer_active;
        g.phase = phase.chars().take(120).collect();
        g.detail = detail.chars().take(400).collect();
        g.step = step;
        g.updated_unix_ms = ts;
    }
    let line = format!(
        "{}ms [{}] step={} active={} {}",
        ts,
        phase,
        step,
        infer_active,
        detail.chars().take(500).collect::<String>()
    );
    classifier_file_log_line(&line);
}

/// Ende einer `classify_blocking`-Session (infer_lock frei).
pub fn classifier_telemetry_idle() {
    let ts = now_ms();
    if let Ok(mut g) = cell().lock() {
        g.infer_active = false;
        g.phase = "bereit".into();
        g.detail.clear();
        g.step = 0;
        g.updated_unix_ms = ts;
    }
    classifier_file_log_line(&format!(
        "{ts}ms --- classify_blocking beendet (infer_lock frei) ---"
    ));
}

pub fn classifier_telemetry_snapshot() -> ClassifierTelemetrySnapshot {
    cell()
        .lock()
        .map(|g| ClassifierTelemetrySnapshot {
            infer_active: g.infer_active,
            phase: g.phase.clone(),
            detail: g.detail.clone(),
            step: g.step,
            updated_unix_ms: g.updated_unix_ms,
            log_file_path: classifier_telemetry_log_path().display().to_string(),
        })
        .unwrap_or_else(|_| ClassifierTelemetrySnapshot {
            log_file_path: classifier_telemetry_log_path().display().to_string(),
            ..Default::default()
        })
}

fn classifier_file_log_line(line: &str) {
    let path = classifier_telemetry_log_path();
    let path_disp = path.display().to_string();
    let write_res = (|| -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        f.write_all(line.as_bytes())?;
        f.write_all(b"\n")?;
        Ok(())
    })();
    if write_res.is_err() {
        eprintln!("adi-classifier.log: konnte nicht schreiben ({path_disp})");
    }
}

/// Beim Start einmaliger Hinweis (idempotent genug, wenn mehrfach aufgerufen).
/// Nur Datei (z. B. Hinweis bei `infer_lock` besetzt), ohne Telemetrie-Mutex.
pub fn classifier_log_external(line: &str) {
    classifier_file_log_line(line);
}

pub fn classifier_log_file_hint_once() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        let p = classifier_telemetry_log_path();
        classifier_file_log_line(&format!(
            "--- ADI GGUF-Telemetrie: detaillierte Schritte erscheinen hier und unter Diagnose »classifierTelemetry«. Pfad: {} ---",
            p.display()
        ));
    });
}
