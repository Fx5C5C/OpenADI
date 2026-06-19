use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use tauri::{AppHandle, Manager};

static RUNTIME_ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Initialisiert das Laufzeitverzeichnis unter dem App-Datenordner (produktiv) oder `runtime/` (Dev-Fallback).
pub fn init_runtime_root(app: &AppHandle) {
    let root = app
        .path()
        .app_data_dir()
        .map(|d| d.join("OpenADI"))
        .unwrap_or_else(|_| PathBuf::from("runtime"));

    let _ = fs::create_dir_all(&root);
    let _ = fs::create_dir_all(root.join("certs"));
    let _ = fs::create_dir_all(root.join("models"));

    if RUNTIME_ROOT.get().is_none() {
        migrate_legacy_runtime_if_needed(&root);
        let _ = RUNTIME_ROOT.set(root);
    }
}

pub fn runtime_root() -> PathBuf {
    RUNTIME_ROOT
        .get()
        .cloned()
        .unwrap_or_else(|| PathBuf::from("runtime"))
}

pub fn settings_path() -> PathBuf {
    runtime_root().join("settings.json")
}

pub fn certs_dir() -> PathBuf {
    runtime_root().join("certs")
}

pub fn ca_pem_path() -> PathBuf {
    certs_dir().join("adi-ca.pem")
}

pub fn ca_key_pem_path() -> PathBuf {
    certs_dir().join("adi-ca.key.pem")
}

pub fn models_dir() -> PathBuf {
    runtime_root().join("models")
}

pub fn decision_salt_path() -> PathBuf {
    runtime_root().join("decision_salt.bin")
}

pub fn decisions_log_path() -> PathBuf {
    runtime_root().join("decisions.log.enc")
}

pub fn onboarding_state_path() -> PathBuf {
    runtime_root().join("onboarding.json")
}

fn migrate_legacy_runtime_if_needed(target_root: &Path) {
    let legacy = PathBuf::from("runtime");
    if !legacy.exists() {
        return;
    }
    if fs::canonicalize(&legacy).ok() == fs::canonicalize(target_root).ok() {
        return;
    }

    let copies = [
        ("settings.json", target_root.join("settings.json")),
        ("onboarding.json", target_root.join("onboarding.json")),
        (
            "system_proxy_managed.json",
            target_root.join("system_proxy_managed.json"),
        ),
        (
            "decision_salt.bin",
            target_root.join("decision_salt.bin"),
        ),
        (
            "decisions.log.enc",
            target_root.join("decisions.log.enc"),
        ),
    ];
    for (name, dest) in copies {
        let src = legacy.join(name);
        if src.exists() && !dest.exists() {
            let _ = fs::copy(&src, &dest);
        }
    }

    for sub in ["certs", "models"] {
        let src_dir = legacy.join(sub);
        let dest_dir = target_root.join(sub);
        if src_dir.is_dir() {
            let _ = fs::create_dir_all(&dest_dir);
            if let Ok(entries) = fs::read_dir(&src_dir) {
                for entry in entries.flatten() {
                    let dest_file = dest_dir.join(entry.file_name());
                    if !dest_file.exists() {
                        let _ = fs::copy(entry.path(), dest_file);
                    }
                }
            }
        }
    }
}
