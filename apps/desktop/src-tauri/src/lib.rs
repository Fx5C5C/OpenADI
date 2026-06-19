use std::sync::atomic::{AtomicBool, Ordering};

use adi_core::models::{
    download_model_with_progress, list_repo_gguf_files, search_gguf_models, search_gguf_models_page,
    GgufFileEntry, HuggingFaceModelsPage,
};
use adi_core::app_config::{AppConfig, DefaultModelEntry};
use adi_core::config::EndpointConfig;
use adi_core::onboarding::{
    MacOsProxyConfig, configure_system_proxy_macos, disable_system_proxy_macos,
    adi_ca_trusted_in_login_keychain_sync, ensure_adi_ca_trusted_login_keychain,
    ensure_adi_ca_trusted_login_keychain_sync, get_macos_proxy_status, list_macos_network_services,
    macos_proxies_target, restore_adi_system_proxies_macos_sync,
};
use adi_core::intercept_decision::{
    InterceptDecision, InterceptDecisionBroker, InterceptDetectionEvent,
};
use adi_core::intercept_policy::InterceptTargetFlags;
use adi_core::proxy::{MitmTlsState, ProxyConfig, ProxyServer};
use rustls::crypto::aws_lc_rs;
use adi_core::decision_store::{
    DecisionRecord, append_encrypted_record, decision_pattern_hash, load_or_create_salt,
    parse_key_from_env, generate_random_key_hex,
};
use adi_core::keychain::{read_secret_macos, store_secret_macos};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{TrayIconBuilder, TrayIconEvent};
use tauri::{App, AppHandle, Emitter, Manager, RunEvent, Runtime, State, WindowEvent};
use tokio::sync::{mpsc, watch, RwLock};

use tracing_subscriber::EnvFilter;

mod runtime_paths;

use runtime_paths::{
    ca_key_pem_path, ca_pem_path, certs_dir, decision_salt_path, decisions_log_path,
    init_runtime_root, models_dir, onboarding_state_path, runtime_root, settings_path,
};

const APP_LOG_CAP: usize = 2500;

fn ensure_rustls_crypto_provider() {
    let _ = aws_lc_rs::default_provider().install_default();
}

/// Schreibt `tracing`-Ausgaben nach **stderr** (sichtbar in `cargo tauri dev` / Konsole).
/// Ohne Subscriber erscheinen `info!`-Zeilen aus `adi-core` (Proxy) im Terminal nicht.
fn init_desktop_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new("info,hyper=warn,h2=warn,wry=warn,tauri=warn")
    });
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init();
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DecisionPayload {
    action: String,
    #[serde(default)]
    remember: bool,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    pattern_source: Option<String>,
    #[serde(default)]
    decision_id: Option<String>,
}

/// Geteilter Broker für MITM-Entscheidungen (State für `submit_decision`).
#[derive(Clone)]
struct InterceptBrokerState(Arc<InterceptDecisionBroker>);

fn default_network_service() -> String {
    "Wi-Fi".to_owned()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SettingsPayload {
    categories: Vec<String>,
    endpoints: Vec<String>,
    #[serde(default)]
    selected_model_id: Option<String>,
    #[serde(default)]
    https_mitm_enabled: bool,
    #[serde(default = "default_network_service")]
    macos_network_service: String,
    /// Welche Provider/Ziele der Proxy für Prompt-Klassifikation abfängt (Hot-Reload).
    #[serde(default)]
    intercept_targets: InterceptTargetFlags,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DefaultModelPayload {
    id: String,
    file: String,
    url: String,
    label: String,
    /// GGUF-Datei liegt unter `runtime/models/`.
    installed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DownloadProgressPayload {
    download_id: String,
    status: String,
    done: u64,
    total: Option<u64>,
    target: Option<String>,
    error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AppLogEntry {
    ts_unix_ms: u64,
    level: String,
    message: String,
}

#[derive(Clone, Default)]
struct AppLogState {
    lines: Arc<Mutex<VecDeque<AppLogEntry>>>,
}

/// Queue for detection events that the frontend polls via `poll_detections`.
#[derive(Clone, Default)]
struct DetectionQueue {
    items: Arc<Mutex<Vec<InterceptDetectionEvent>>>,
}

/// Signal for the embedded `adi-core` proxy task to shut down when the app exits.
struct ProxyShutdown(watch::Sender<bool>);

#[derive(Clone)]
struct HttpsMitmRuntime {
    flag: Arc<AtomicBool>,
}

/// Shared endpoint list for the embedded proxy (hot-reloaded when settings are saved).
#[derive(Clone)]
struct ProxyEndpointState(pub Arc<RwLock<EndpointConfig>>);

/// Intercept-Schalter (ChatGPT/Claude/APIs) — gleicher Arc wie im eingebetteten Proxy.
#[derive(Clone)]
struct ProxyInterceptState(pub Arc<RwLock<InterceptTargetFlags>>);

#[derive(Default)]
struct DownloadState {
    downloads: Arc<Mutex<HashMap<String, DownloadProgressPayload>>>,
}

const HF_KEYCHAIN_SERVICE: &str = "com.adi.huggingface";
const HF_KEYCHAIN_ACCOUNT: &str = "token";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OnboardingState {
    #[serde(default)]
    completed: bool,
    #[serde(default = "onboarding_version")]
    version: u32,
}

fn onboarding_version() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct OnboardingStatusPayload {
    needed: bool,
    model_ready: bool,
    ca_ready: bool,
    proxy_ready: bool,
    network_service: String,
    bundled_model_installed: bool,
}

fn read_onboarding_state() -> OnboardingState {
    let path = onboarding_state_path();
    if !path.exists() {
        return OnboardingState {
            completed: false,
            version: onboarding_version(),
        };
    }
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return OnboardingState {
            completed: false,
            version: onboarding_version(),
        };
    };
    serde_json::from_str(&raw).unwrap_or(OnboardingState {
        completed: false,
        version: onboarding_version(),
    })
}

fn write_onboarding_completed() -> Result<(), String> {
    let path = onboarding_state_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let state = OnboardingState {
        completed: true,
        version: onboarding_version(),
    };
    let raw = serde_json::to_string_pretty(&state).map_err(|e| e.to_string())?;
    std::fs::write(path, raw).map_err(|e| e.to_string())
}

fn ensure_bundled_default_model<R: Runtime>(app: &AppHandle<R>) -> Result<Option<String>, String> {
    let app_config = load_app_config()?;
    let file_name = app_config.default_model_file.clone();
    let target = models_dir().join(&file_name);
    if target.exists() {
        return Ok(None);
    }
    if let Ok(resource_dir) = app.path().resource_dir() {
        let bundled = resource_dir.join("bundled-models").join(&file_name);
        if bundled.exists() {
            std::fs::create_dir_all(models_dir()).map_err(|e| e.to_string())?;
            std::fs::copy(&bundled, &target).map_err(|e| e.to_string())?;
            let _ = ensure_default_model_selected(&app_config);
            return Ok(Some(target.display().to_string()));
        }
    }
    Ok(None)
}

/// Eingebettete Standard-App-Konfiguration (Repo `config/app.json`), falls weder
/// `ADI_CONFIG_DIR` noch CWD-Pfade greifen — z. B. bei Start aus der `.app`.
fn embedded_default_app_config() -> Result<AppConfig, String> {
    const JSON: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../config/app.json"
    ));
    serde_json::from_str(JSON).map_err(|e| format!("embedded app.json parse failed: {e}"))
}

fn resolve_config_path(file_name: &str) -> Result<PathBuf, String> {
    if let Ok(config_dir) = std::env::var("ADI_CONFIG_DIR") {
        let candidate = PathBuf::from(config_dir).join(file_name);
        if candidate.exists() {
            return Ok(candidate);
        }
    }

    let candidates = [
        PathBuf::from("config").join(file_name),
        PathBuf::from("../config").join(file_name),
        PathBuf::from("../../config").join(file_name),
        PathBuf::from("../../../config").join(file_name),
    ];

    for candidate in candidates {
        if candidate.exists() {
            return Ok(candidate);
        }
    }

    let cwd = std::env::current_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "<unknown cwd>".to_owned());
    Err(format!("failed to resolve config file {file_name} from cwd {cwd}"))
}

fn load_app_config() -> Result<AppConfig, String> {
    if let Ok(app_config_path) = resolve_config_path("app.json") {
        if let Ok(cfg) = AppConfig::load_from_path(&app_config_path) {
            return Ok(cfg);
        }
    }
    embedded_default_app_config()
}

fn default_settings_from_app_config() -> Result<SettingsPayload, String> {
    let app_config = load_app_config()?;
    let endpoints = load_proxy_endpoints()?;
    Ok(SettingsPayload {
        categories: app_config.enabled_categories.clone(),
        endpoints: endpoints.hosts,
        selected_model_id: Some(app_config.default_model_id.clone()),
        https_mitm_enabled: false,
        macos_network_service: default_network_service(),
        intercept_targets: InterceptTargetFlags::default(),
    })
}

/// Setzt `selected_model_id` in den Einstellungen, sobald das Basismodell auf der Platte liegt.
fn ensure_default_model_selected(app_config: &AppConfig) -> Result<(), String> {
    let model_path = models_dir().join(&app_config.default_model_file);
    if !model_path.exists() {
        return Ok(());
    }
    let mut settings = read_settings_payload_disk().unwrap_or_else(|| {
        default_settings_from_app_config().unwrap_or_else(|_| SettingsPayload {
            categories: app_config.enabled_categories.clone(),
            endpoints: Vec::new(),
            selected_model_id: None,
            https_mitm_enabled: false,
            macos_network_service: default_network_service(),
            intercept_targets: InterceptTargetFlags::default(),
        })
    });
    let needs_id = settings
        .selected_model_id
        .as_ref()
        .map(|s| s.trim().is_empty())
        .unwrap_or(true);
    if needs_id {
        settings.selected_model_id = Some(app_config.default_model_id.clone());
        write_settings_file(&settings)?;
    }
    Ok(())
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct InterceptNotifyPayload {
    reason: String,
    host: String,
    method: String,
    path: String,
}

/// Frontend zeigt OS-Banner per Web-Notification (erscheint unter „OpenADI“ in den Systemeinstellungen).
fn emit_intercept_for_ui<R: Runtime>(app: &AppHandle<R>, ev: &InterceptDetectionEvent) {
    let payload = InterceptNotifyPayload {
        reason: ev.reason.chars().take(200).collect(),
        host: ev.host.clone(),
        method: ev.method.clone(),
        path: ev.path.clone(),
    };
    let _ = app.emit("intercept-detection", payload);
}

/// Hauptfenster in den Vordergrund — **muss** auf dem macOS-Hauptthread laufen (Intercept-Pump läuft auf Tokio).
///
/// Unter macOS reicht `set_focus` oft nicht, wenn die App im Hintergrund ist — zusätzlich
/// `NSApplication::activate()` (vgl. Tauri-Issues zu set_focus auf macOS).
fn focus_main_window_for_intercept<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    let app_for_window = app.clone();
    if let Err(e) = app.run_on_main_thread(move || {
        #[cfg(target_os = "macos")]
        {
            use objc2::MainThreadMarker;
            use objc2_app_kit::NSApplication;
            if let Some(mtm) = MainThreadMarker::new() {
                let ns_app = NSApplication::sharedApplication(mtm);
                ns_app.activate();
            }
        }
        if let Some(w) = app_for_window.get_webview_window("main") {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
        }
    }) {
        tracing::warn!("Hauptfenster-Fokus (main thread): {e}");
    }
}

fn proxy_listen_addr() -> Result<SocketAddr, String> {
    std::env::var("ADI_BIND_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:18443".to_owned())
        .parse()
        .map_err(|e| format!("invalid ADI_BIND_ADDR: {e}"))
}

/// Eingebettete Standard-Endpunkte (Repo `config/endpoints.json`), falls weder Settings noch
/// CWD-basierte Pfade greifen — sonst schlägt `setup` fehl, wenn die App z. B. von `~/Desktop`
/// oder der `.app` aus gestartet wird (falsches Arbeitsverzeichnis).
fn embedded_default_endpoints() -> Result<EndpointConfig, String> {
    const JSON: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../config/endpoints.json"
    ));
    let v: serde_json::Value = serde_json::from_str(JSON).map_err(|e| e.to_string())?;
    let hosts_val = v
        .get("hosts")
        .cloned()
        .ok_or_else(|| "embedded endpoints.json: missing hosts array".to_owned())?;
    let hosts: Vec<String> = serde_json::from_value(hosts_val).map_err(|e| e.to_string())?;
    EndpointConfig::from_hosts(hosts).map_err(|e| e.to_string())
}

/// Same host list as the standalone `adi-core` binary: prefer `runtime/settings.json`, else `config/endpoints.json`.
fn load_proxy_endpoints() -> Result<EndpointConfig, String> {
    let path = settings_path();
    if path.exists() {
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(parsed) = serde_json::from_str::<SettingsPayload>(&raw) {
                if let Ok(ec) = EndpointConfig::from_hosts(parsed.endpoints) {
                    return Ok(ec);
                }
            }
        }
    }
    if let Ok(ep_path) = resolve_config_path("endpoints.json") {
        if let Ok(ec) = EndpointConfig::load_from_path(&ep_path).map_err(|e| e.to_string()) {
            return Ok(ec);
        }
    }
    embedded_default_endpoints()
}

fn https_mitm_flag_from_settings_disk() -> bool {
    let path = settings_path();
    if !path.exists() {
        return false;
    }
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return false;
    };
    let Ok(parsed) = serde_json::from_str::<SettingsPayload>(&raw) else {
        return false;
    };
    parsed.https_mitm_enabled
}

/// Legacy: CWD-relative marker (dev / ältere Builds).
fn managed_proxy_marker_path_legacy() -> PathBuf {
    PathBuf::from("runtime/system_proxy_managed.json")
}

/// Bevorzugt: stabil unter dem OpenADI-Laufzeitverzeichnis (nicht abhängig vom Arbeitsverzeichnis).
fn managed_proxy_marker_path_primary<R: Runtime>(_app: &AppHandle<R>) -> Option<PathBuf> {
    Some(runtime_root().join("system_proxy_managed.json"))
}

fn managed_proxy_marker_paths<R: Runtime>(app: &AppHandle<R>) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(p) = managed_proxy_marker_path_primary(app) {
        v.push(p);
    }
    if let Ok(d) = app.path().app_data_dir() {
        let legacy_app_data = d.join("system_proxy_managed.json");
        if !v.contains(&legacy_app_data) {
            v.push(legacy_app_data);
        }
    }
    v.push(managed_proxy_marker_path_legacy());
    v
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ManagedProxyMarker {
    service: String,
}

fn write_managed_proxy_marker<R: Runtime>(app: &AppHandle<R>, service: &str) -> Result<(), String> {
    let path = managed_proxy_marker_path_primary(app).ok_or_else(|| {
        "Laufzeitverzeichnis für Systemproxy-Marker nicht verfügbar.".to_owned()
    })?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let marker = ManagedProxyMarker {
        service: service.trim().to_owned(),
    };
    let raw = serde_json::to_string_pretty(&marker).map_err(|e| e.to_string())?;
    std::fs::write(&path, raw).map_err(|e| e.to_string())?;
    // Alte Datei unter runtime/ entfernen, damit keine doppelten Quellen entstehen.
    let _ = std::fs::remove_file(managed_proxy_marker_path_legacy());
    Ok(())
}

fn clear_managed_proxy_marker<R: Runtime>(app: &AppHandle<R>) {
    for path in managed_proxy_marker_paths(app) {
        let _ = std::fs::remove_file(&path);
    }
}

fn managed_proxy_marker_exists<R: Runtime>(app: &AppHandle<R>) -> bool {
    managed_proxy_marker_paths(app)
        .iter()
        .any(|p| p.exists())
}

static PROXY_RESTORE_DONE: AtomicBool = AtomicBool::new(false);

fn restore_system_proxy_on_exit_once<R: Runtime>(app: &AppHandle<R>) {
    if PROXY_RESTORE_DONE.swap(true, Ordering::SeqCst) {
        return;
    }
    restore_system_proxy_on_exit(app);
}

fn restore_system_proxy_on_exit<R: Runtime>(app: &AppHandle<R>) {
    let listen = match proxy_listen_addr() {
        Ok(addr) => addr,
        Err(e) => {
            tracing::warn!("Proxy-Adresse beim Beenden nicht lesbar: {e}");
            clear_managed_proxy_marker(app);
            return;
        }
    };
    let host = listen.ip().to_string();
    let port = listen.port();

    let mut services: Vec<String> = Vec::new();
    if let Some(st) = read_settings_payload_disk() {
        let svc = st.macos_network_service.trim();
        if !svc.is_empty() {
            services.push(svc.to_owned());
        }
    }
    for path in managed_proxy_marker_paths(app) {
        if !path.exists() {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(path) else {
            continue;
        };
        if let Ok(marker) = serde_json::from_str::<ManagedProxyMarker>(&raw) {
            let svc = marker.service.trim();
            if !svc.is_empty() && !services.iter().any(|s| s == svc) {
                services.push(svc.to_owned());
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        match restore_adi_system_proxies_macos_sync(&host, port, &services) {
            Ok(n) if n > 0 => tracing::info!(
                count = n,
                host = %host,
                port,
                "macOS-Systemproxy beim Beenden deaktiviert (zeigte auf OpenADI)"
            ),
            Ok(_) => tracing::debug!("Kein macOS-Systemproxy zeigte beim Beenden auf OpenADI"),
            Err(e) => tracing::warn!(
                error = %e,
                "macOS-Systemproxy konnte beim Beenden nicht deaktiviert werden"
            ),
        }
    }

    clear_managed_proxy_marker(app);
}

fn sanitize_settings_payload(payload: &SettingsPayload) -> Result<SettingsPayload, String> {
    let categories = sanitize_categories(&payload.categories)?;
    let endpoints = EndpointConfig::from_hosts(payload.endpoints.clone())
        .map_err(|err| err.to_string())?
        .hosts;
    let service = payload.macos_network_service.trim();
    let macos_network_service = if service.is_empty() {
        default_network_service()
    } else {
        service.to_owned()
    };
    Ok(SettingsPayload {
        categories,
        endpoints,
        selected_model_id: payload.selected_model_id.clone(),
        https_mitm_enabled: payload.https_mitm_enabled,
        macos_network_service,
        intercept_targets: payload.intercept_targets,
    })
}

fn write_settings_file(payload: &SettingsPayload) -> Result<SettingsPayload, String> {
    let sanitized = sanitize_settings_payload(payload)?;
    let path = settings_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let raw = serde_json::to_string_pretty(&sanitized).map_err(|err| err.to_string())?;
    std::fs::write(path, raw).map_err(|err| err.to_string())?;
    Ok(sanitized)
}

fn read_settings_payload_disk() -> Option<SettingsPayload> {
    let path = settings_path();
    if !path.exists() {
        return None;
    }
    let raw = std::fs::read_to_string(&path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn ca_pem_exists() -> bool {
    ca_pem_path().exists()
}

fn ca_trusted_in_keychain() -> bool {
    adi_ca_trusted_in_login_keychain_sync(&ca_pem_path()).unwrap_or(false)
}

#[cfg(target_os = "macos")]
fn ensure_ca_trusted_if_mitm_blocking<R: Runtime>(
    app: &AppHandle<R>,
    logs: &AppLogState,
    mitm_enabled: bool,
    reason: &str,
) {
    if !mitm_enabled {
        return;
    }
    let path = ca_pem_path();
    if !path.exists() {
        return;
    }
    match ensure_adi_ca_trusted_login_keychain_sync(&path) {
        Ok(()) => push_app_log(
            app,
            logs,
            "info",
            format!(
                "ADI-CA im Anmelde-Schlüsselbund für SSL vertraut ({reason}): {}",
                path.display()
            ),
        ),
        Err(e) => push_app_log(
            app,
            logs,
            "error",
            format!(
                "ADI-CA konnte nicht für SSL vertraut werden ({reason}): {e}"
            ),
        ),
    }
}

#[cfg(not(target_os = "macos"))]
fn ensure_ca_trusted_if_mitm_blocking<R: Runtime>(
    _app: &AppHandle<R>,
    _logs: &AppLogState,
    _mitm_enabled: bool,
    _reason: &str,
) {
}

/// Returns `(relative_path_under_runtime_models, exists_on_disk)`.
fn selected_gguf_model_file_status() -> (String, bool) {
    let rel = match load_app_config() {
        Ok(app) => {
            let mut entries = app.default_models.clone();
            if entries.is_empty() {
                entries.push(DefaultModelEntry {
                    id: app.default_model_id.clone(),
                    file: app.default_model_file.clone(),
                    url: app.default_model_url.clone(),
                    label: "default".to_owned(),
                });
            }
            let sel = read_settings_payload_disk()
                .and_then(|st| st.selected_model_id)
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| app.default_model_id.clone());
            let file = entries
                .iter()
                .find(|e| e.id == sel)
                .map(|e| e.file.as_str())
                .unwrap_or(&app.default_model_file);
            format!("models/{file}")
        }
        Err(_) => "models/<kein app.json>".to_owned(),
    };
    let exists = models_dir().join(
        rel.strip_prefix("models/").unwrap_or(&rel),
    ).exists();
    (rel, exists)
}

/// Pfad für den eingebetteten Proxy: zuerst `ADI_GGUF_PATH`, sonst gewähltes Modell unter `runtime/models/` (CWD).
fn resolve_gguf_classifier_path_for_proxy() -> Option<PathBuf> {
    if let Ok(raw) = std::env::var("ADI_GGUF_PATH") {
        let p = PathBuf::from(raw.trim());
        if p.is_absolute() && p.exists() {
            return Some(p);
        }
        if let Ok(cwd) = std::env::current_dir() {
            let joined = cwd.join(&p);
            if joined.exists() {
                return Some(joined);
            }
        }
        if p.exists() {
            return Some(p);
        }
    }
    let (rel, ok) = selected_gguf_model_file_status();
    if !ok {
        return None;
    }
    let file_name = rel.strip_prefix("models/").unwrap_or(&rel);
    let path = models_dir().join(file_name);
    if path.exists() {
        return Some(path);
    }
    None
}

fn start_embedded_proxy<R: tauri::Runtime>(
    app: &mut App<R>,
    https_mitm_flag: Arc<AtomicBool>,
    endpoints: Arc<RwLock<EndpointConfig>>,
    intercept_targets: Arc<RwLock<InterceptTargetFlags>>,
    tracked_host_count: usize,
    tracked_hosts_preview: String,
) -> Result<(), String> {
    let listen = proxy_listen_addr()?;
    let mitm_initial = https_mitm_flag.load(Ordering::Relaxed);
    let (gguf_rel, gguf_ok) = selected_gguf_model_file_status();
    let gguf_resolved = resolve_gguf_classifier_path_for_proxy();
    let ca_ok = ca_pem_exists();

    let handle = app.handle().clone();
    let logs_state = app.state::<AppLogState>().inner().clone();

    let intercept_broker = InterceptDecisionBroker::new();
    let (intercept_tx, mut intercept_rx) = mpsc::unbounded_channel::<InterceptDetectionEvent>();
    app.manage(InterceptBrokerState(intercept_broker.clone()));
    let emit_app = handle.clone();
    let detection_queue = DetectionQueue::default();
    let log_app = handle.clone();
    let log_state = logs_state.clone();
    app.manage(detection_queue.clone());
    let dq = detection_queue.clone();
    tauri::async_runtime::spawn(async move {
        tracing::info!("intercept event pump gestartet (polling-basiert)");
        while let Some(ev) = intercept_rx.recv().await {
            tracing::info!(
                "intercept event pump: decisionId={} host={} path={}",
                ev.decision_id,
                ev.host,
                ev.path
            );
            let cats = if ev.categories.is_empty() {
                "—".to_owned()
            } else {
                ev.categories.join(", ")
            };
            let reason_preview: String = ev.reason.chars().take(240).collect();
            push_app_log(
                &log_app,
                &log_state,
                "intercept",
                format!(
                    "Abgefangen [{method} {host}{path}] Kategorien: {cats} — {reason_preview}",
                    method = ev.method,
                    host = ev.host,
                    path = ev.path,
                ),
            );
            // Zuerst Queue: sonst kann `poll_detections` zwischen emit und push leer sein (bis zu 800 ms).
            if let Ok(mut q) = dq.items.lock() {
                q.push(ev.clone());
                tracing::info!("intercept event pump: detection in Queue gelegt (len={})", q.len());
            }
            emit_intercept_for_ui(&emit_app, &ev);
            focus_main_window_for_intercept(&emit_app);
        }
    });

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    app.manage(ProxyShutdown(shutdown_tx));
    let (trace_tx, mut trace_rx) = mpsc::unbounded_channel::<String>();
    let trace_app = handle.clone();
    let trace_logs = logs_state.clone();
    tauri::async_runtime::spawn(async move {
        while let Some(msg) = trace_rx.recv().await {
            tracing::info!("[proxy-trace] {msg}");
            let level = classify_trace_log_level(&msg);
            push_app_log(&trace_app, &trace_logs, level, msg);
        }
    });
    let cert_path = ca_pem_path();
    let key_path = ca_key_pem_path();
    let _ = std::fs::create_dir_all(certs_dir());
    let mitm_tls = MitmTlsState::load_or_create(&cert_path, &key_path)
        .map_err(|e| format!("ADI CA / MITM TLS: {e}"))?;
    let ca_abs_display = std::fs::canonicalize(&cert_path)
        .unwrap_or_else(|_| cert_path.clone())
        .display()
        .to_string();
    push_app_log(
        &handle,
        &logs_state,
        "info",
        format!(
            "ADI-CA-PEM (genau diese Datei im Schlüsselbund als Stamm vertrauen): {ca_abs_display}"
        ),
    );
    push_app_log(
        &handle,
        &logs_state,
        "info",
        format!(
            "Laufzeitverzeichnis: {} — MITM, Modelle und Einstellungen liegen dort.",
            runtime_root().display()
        ),
    );
    ensure_ca_trusted_if_mitm_blocking(&handle, &logs_state, mitm_initial, "App-Start / HTTPS-MITM aktiv");
    let cfg = ProxyConfig {
        listen_addr: listen,
        endpoints,
        trace_tx: Some(trace_tx),
        mitm_tls: Some(Arc::new(mitm_tls)),
        https_mitm_enabled: https_mitm_flag,
        gguf_classifier_path: gguf_resolved.clone(),
        intercept_broker: Some(intercept_broker),
        intercept_event_tx: Some(intercept_tx),
        intercept_targets,
        ca_pem_path_hint: Some(ca_abs_display.clone()),
    };
    let server = ProxyServer::new(cfg);
    let done_app = handle.clone();
    let done_logs = logs_state.clone();
    tauri::async_runtime::spawn(async move {
        match server.run_with_shutdown(shutdown_rx).await {
            Ok(()) => push_app_log(
                &done_app,
                &done_logs,
                "info",
                "ADI proxy stopped".to_owned(),
            ),
            Err(err) => push_app_log(
                &done_app,
                &done_logs,
                "error",
                format!("ADI proxy exited with error: {err:#}"),
            ),
        }
    });
    push_app_log(
        &handle,
        &logs_state,
        "info",
        format!(
            "ADI-Proxy startet auf {listen}; überwachte Hosts ({tracked_host_count}): {tracked_hosts_preview}"
        ),
    );
    push_app_log(
        &handle,
        &logs_state,
        "info",
        format!(
            "HTTPS-MITM ist {} (Schalter in Einstellungen). CA-PEM vorhanden: {ca_ok}",
            if mitm_initial { "an" } else { "aus" }
        ),
    );
    push_app_log(
        &handle,
        &logs_state,
        "info",
        "Protokoll-Tipp: Level-Filter „alle“. CONNECT-Zeilen stammen von echtem HTTPS über den Proxy (Browser/Systemproxy). Die Übersicht fragt die Proxy-Erreichbarkeit nur etwa alle 20 s ab (kurzes GET /__adi/health, kein CONNECT).".to_owned(),
    );
    push_app_log(
        &handle,
        &logs_state,
        "info",
        match &gguf_resolved {
            Some(p) => format!(
                "Klassifikation: llama.cpp (lokales GGUF). Pfad: {} | Katalogeintrag: {gguf_rel} (Datei laut relativen Pfad: {gguf_ok})",
                p.display()
            ),
            None => format!(
                "Klassifikation: Stub — kein gültiges GGUF für den Proxy (Katalog: {gguf_rel}, vorhanden: {gguf_ok}). Optional ADI_GGUF_PATH setzen."
            ),
        },
    );
    if managed_proxy_marker_exists(&handle) {
        push_app_log(
            &handle,
            &logs_state,
            "info",
            "Hinweis: ADI hat den macOS-Systemproxy zuletzt gesetzt — beim vollständigen Beenden der App (Menü „Quit“ / Tray) wird er automatisch wieder ausgeschaltet.".to_owned(),
        );
    }
    Ok(())
}

fn proxy_health_url() -> String {
    let addr = std::env::var("ADI_BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:18443".to_owned());
    format!("http://{addr}/__adi/health")
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AdiCaPaths {
    ca_pem: String,
    ca_key_pem: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProxyListenPayload {
    host: String,
    port: u16,
    display: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct MacosProxyCheckPayload {
    status: adi_core::onboarding::MacosProxyStatus,
    points_at_adi: bool,
    expected_host: String,
    expected_port: u16,
}

#[tauri::command]
fn get_adi_ca_paths() -> Result<AdiCaPaths, String> {
    Ok(AdiCaPaths {
        ca_pem: ca_pem_path().to_string_lossy().into_owned(),
        ca_key_pem: ca_key_pem_path().to_string_lossy().into_owned(),
    })
}

#[tauri::command]
fn get_proxy_listen_payload() -> Result<ProxyListenPayload, String> {
    let a = proxy_listen_addr()?;
    Ok(ProxyListenPayload {
        host: a.ip().to_string(),
        port: a.port(),
        display: a.to_string(),
    })
}

#[tauri::command]
async fn list_macos_network_services_cmd() -> Result<Vec<String>, String> {
    #[cfg(target_os = "macos")]
    {
        return list_macos_network_services()
            .await
            .map_err(|e| e.to_string());
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("Netzwerkdienste: nur unter macOS verfügbar.".into())
    }
}

#[tauri::command]
async fn get_macos_proxy_for_service(service: String) -> Result<MacosProxyCheckPayload, String> {
    #[cfg(target_os = "macos")]
    {
        let listen = proxy_listen_addr()?;
        let host = listen.ip().to_string();
        let port = listen.port();
        let status = get_macos_proxy_status(service.trim())
            .await
            .map_err(|e| e.to_string())?;
        let points_at_adi = macos_proxies_target(&status, &host, port);
        return Ok(MacosProxyCheckPayload {
            status,
            points_at_adi,
            expected_host: host,
            expected_port: port,
        });
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = service;
        Err("macOS-Proxystatus: nur unter macOS verfügbar.".into())
    }
}

#[tauri::command]
async fn apply_macos_system_proxy(
    app: AppHandle,
    logs: State<'_, AppLogState>,
    service: String,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let listen = proxy_listen_addr()?;
        let host = listen.ip().to_string();
        let port = listen.port();
        configure_system_proxy_macos(
            service.trim(),
            &MacOsProxyConfig {
                host: host.clone(),
                port,
            },
        )
        .await
        .map_err(|e| e.to_string())?;
        write_managed_proxy_marker(&app, service.trim()).map_err(|e| e.to_string())?;
        let mitm_on = app.state::<HttpsMitmRuntime>().flag.load(Ordering::Relaxed);
        ensure_ca_trusted_if_mitm_blocking(&app, &logs, mitm_on, "Systemproxy gesetzt");
        push_app_log(
            &app,
            &logs,
            "info",
            format!(
                "macOS-Webproxy für „{}“ gesetzt (HTTP + HTTPS → {host}:{port}). Firefox: Einstellungen → Allgemein → ganz unten „Netzwerk-Einstellungen“ → „Einstellungen…“ → „Proxy-Einstellungen des Systems verwenden“ **oder** manuell HTTP-Proxy {host} Port {port}. Nur SOCKS reicht nicht für diesen ADI-HTTP(S)-Proxy.",
                service.trim()
            ),
        );
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, logs, service);
        Err("Systemproxy: nur unter macOS verfügbar.".into())
    }
}

#[tauri::command]
async fn clear_macos_system_proxy(app: AppHandle, service: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        disable_system_proxy_macos(service.trim())
            .await
            .map_err(|e| e.to_string())?;
        clear_managed_proxy_marker(&app);
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, service);
        Err("Systemproxy: nur unter macOS verfügbar.".into())
    }
}

#[tauri::command]
async fn get_proxy_health() -> Result<bool, String> {
    let url = proxy_health_url();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(2))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client.get(url).send().await.map_err(|e| e.to_string())?;
    Ok(resp.status().is_success())
}

/// Erzwingt **HTTPS über den eingebetteten HTTP-Proxy** → im Proxy erscheint ein **CONNECT** (und ggf. MITM-Zeilen).
/// Unabhängig von macOS-Systemproxy oder Firefox — zum Abgleich, ob CONNECT im Protokoll/Terminal überhaupt vorkommt.
#[tauri::command]
async fn proxy_https_connect_smoke_test(
    app: AppHandle,
    logs: State<'_, AppLogState>,
) -> Result<String, String> {
    let listen = proxy_listen_addr()?;
    let host = listen.ip().to_string();
    let port = listen.port();
    let proxy_url = format!("http://{host}:{port}");
    push_app_log(
        &app,
        &logs,
        "info",
        format!(
            "HTTPS-CONNECT-Selbsttest: GET https://example.com/ über expliziten Proxy {proxy_url} (ohne Systemproxy). Im Protokoll sollte „CONNECT example.com:443 …“ erscheinen."
        ),
    );
    let proxy_cfg = reqwest::Proxy::all(&proxy_url).map_err(|e| e.to_string())?;
    let client = reqwest::Client::builder()
        .proxy(proxy_cfg)
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .map_err(|e| e.to_string())?;
    let url = "https://example.com/";
    match client.get(url).send().await {
        Ok(resp) => {
            let status = resp.status();
            let msg = format!("HTTPS-CONNECT-Selbsttest OK: {url} → HTTP {status}");
            push_app_log(&app, &logs, "info", msg.clone());
            Ok(msg)
        }
        Err(e) => {
            let msg = format!("HTTPS-CONNECT-Selbsttest fehlgeschlagen: {e:#}");
            push_app_log(&app, &logs, "error", msg.clone());
            Err(msg)
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProxyDiagnostics {
    embedded_proxy_ok: bool,
    tracked_host_count: usize,
    tracked_hosts_sample: Vec<String>,
    https_mitm_enabled: bool,
    macos_proxy_points_at_adi: bool,
    macos_proxy_read_ok: bool,
    ca_pem_exists: bool,
    system_proxy_managed_by_adi: bool,
    selected_gguf_relative_path: String,
    selected_gguf_exists: bool,
    classifier_note: String,
    classifier_telemetry: adi_core::classifier_telemetry::ClassifierTelemetrySnapshot,
}

#[tauri::command]
async fn get_proxy_diagnostics(
    app: AppHandle,
    mitm: State<'_, HttpsMitmRuntime>,
    eps: State<'_, ProxyEndpointState>,
) -> Result<ProxyDiagnostics, String> {
    let embedded_proxy_ok = get_proxy_health().await?;
    let hosts = {
        let g = eps.0.read().await;
        g.hosts.clone()
    };
    let tracked_host_count = hosts.len();
    let tracked_hosts_sample: Vec<String> = hosts.into_iter().take(8).collect();
    let https_mitm_enabled = mitm.flag.load(Ordering::Relaxed);
    let ca_pem_exists_flag = ca_pem_exists();
    let system_proxy_managed_by_adi = managed_proxy_marker_exists(&app);
    let (selected_gguf_relative_path, selected_gguf_exists) = selected_gguf_model_file_status();
    let gguf_resolved = resolve_gguf_classifier_path_for_proxy();

    let (macos_proxy_read_ok, macos_proxy_points_at_adi) = match read_settings_payload_disk() {
        Some(st) => {
            #[cfg(target_os = "macos")]
            {
                match get_macos_proxy_status(st.macos_network_service.trim()).await {
                    Ok(status) => {
                        let listen = proxy_listen_addr()?;
                        let ok = macos_proxies_target(
                            &status,
                            &listen.ip().to_string(),
                            listen.port(),
                        );
                        (true, ok)
                    }
                    Err(_) => (false, false),
                }
            }
            #[cfg(not(target_os = "macos"))]
            {
                let _ = st;
                (false, false)
            }
        }
        None => (false, false),
    };

    Ok(ProxyDiagnostics {
        embedded_proxy_ok,
        tracked_host_count,
        tracked_hosts_sample,
        https_mitm_enabled,
        macos_proxy_points_at_adi,
        macos_proxy_read_ok,
        ca_pem_exists: ca_pem_exists_flag,
        system_proxy_managed_by_adi,
        selected_gguf_relative_path,
        selected_gguf_exists,
        classifier_note: match &gguf_resolved {
            Some(p) => format!("Llama.cpp / GGUF-Klassifikator aktiv: {}", p.display()),
            None => "Stub — kein verwendbares GGUF (siehe ADI_GGUF_PATH oder Modell unter runtime/models/)."
                .to_owned(),
        },
        classifier_telemetry: adi_core::classifier_telemetry::classifier_telemetry_snapshot(),
    })
}

fn classify_trace_log_level(msg: &str) -> &'static str {
    let lower = msg.to_ascii_lowercase();
    if lower.contains("fehlgeschlagen") || lower.contains("fehler") || lower.contains("error") {
        return "error";
    }
    if msg.contains("[Modell IN]") || msg.contains("[Modell OUT]") {
        return "model";
    }
    "info"
}

fn push_app_log<R: Runtime>(app: &AppHandle<R>, logs: &AppLogState, level: &str, message: impl Into<String>) {
    let message = message.into();
    let ts_unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let entry = AppLogEntry {
        ts_unix_ms,
        level: level.to_string(),
        message,
    };
    if let Ok(mut q) = logs.lines.lock() {
        q.push_back(entry.clone());
        while q.len() > APP_LOG_CAP {
            q.pop_front();
        }
    }
    // Proxy/Trace läuft auf Tokio-Workern: `emit`/`webview_windows` von dort aus liefert unter
    // macOS/WebKit oft keine Live-Events in der Webview — auf den Hauptthread legen.
    let app_sched = app.clone();
    let app_emit = app.clone();
    let entry_emit = entry.clone();
    let schedule = app_sched.run_on_main_thread(move || {
        let mut any_ok = false;
        for (label, win) in app_emit.webview_windows() {
            if label == "decision" {
                continue;
            }
            if win.emit("adi://app-log", entry_emit.clone()).is_ok() {
                any_ok = true;
            }
        }
        if !any_ok {
            if let Err(e) = app_emit.emit("adi://app-log", entry_emit) {
                eprintln!("push_app_log: emit adi://app-log failed: {e}");
            }
        }
    });
    if let Err(e) = schedule {
        eprintln!("push_app_log: run_on_main_thread failed ({e}), trying emit from current thread");
        let mut any_ok = false;
        for (label, win) in app.webview_windows() {
            if label == "decision" {
                continue;
            }
            if win.emit("adi://app-log", entry.clone()).is_ok() {
                any_ok = true;
            }
        }
        if !any_ok {
            if let Err(e2) = app.emit("adi://app-log", entry) {
                eprintln!("push_app_log: fallback emit failed: {e2}");
            }
        }
    }
}

#[tauri::command]
async fn search_models(
    app: AppHandle,
    logs: State<'_, AppLogState>,
    query: Option<String>,
) -> Result<Vec<String>, String> {
    let token = resolve_hf_token().await;
    push_app_log(
        &app,
        &logs,
        "info",
        format!(
            "HF search (legacy, first 20): query={:?}",
            query.as_deref()
        ),
    );
    let models = search_gguf_models(query.as_deref(), token.as_deref())
        .await
        .map_err(|err| {
            push_app_log(&app, &logs, "error", format!("HF search failed: {err}"));
            err.to_string()
        })?;
    Ok(models.into_iter().take(20).map(|m| m.id).collect())
}

#[tauri::command]
async fn search_models_page(
    app: AppHandle,
    logs: State<'_, AppLogState>,
    query: Option<String>,
    limit: Option<u32>,
    cursor: Option<String>,
) -> Result<HuggingFaceModelsPage, String> {
    let token = resolve_hf_token().await;
    let lim = limit.unwrap_or(25).clamp(5, 100);
    push_app_log(
        &app,
        &logs,
        "info",
        format!(
            "HF search page: limit={lim} query={:?} cursor_set={}",
            query.as_deref(),
            cursor.as_ref().map(|c| !c.is_empty()).unwrap_or(false)
        ),
    );
    search_gguf_models_page(query.as_deref(), lim, cursor.as_deref(), token.as_deref())
        .await
        .map_err(|err| {
            push_app_log(&app, &logs, "error", format!("HF search page failed: {err}"));
            err.to_string()
        })
}

#[tauri::command]
async fn list_hf_gguf_files(
    app: AppHandle,
    logs: State<'_, AppLogState>,
    repo_id: String,
) -> Result<Vec<GgufFileEntry>, String> {
    let token = resolve_hf_token().await;
    push_app_log(
        &app,
        &logs,
        "info",
        format!("Listing GGUF files for repo {}", repo_id.trim()),
    );
    list_repo_gguf_files(repo_id.trim(), token.as_deref())
        .await
        .map_err(|err| {
            push_app_log(
                &app,
                &logs,
                "error",
                format!("list_hf_gguf_files failed: {err}"),
            );
            err.to_string()
        })
}

#[tauri::command]
fn get_app_logs(state: State<'_, AppLogState>) -> Result<Vec<AppLogEntry>, String> {
    let q = state
        .lines
        .lock()
        .map_err(|_| "app log state lock poisoned".to_owned())?;
    Ok(q.iter().cloned().collect())
}

#[tauri::command]
fn append_app_log(
    app: AppHandle,
    state: State<'_, AppLogState>,
    level: String,
    message: String,
) -> Result<(), String> {
    let level_trim = level.trim();
    let lvl = if level_trim.is_empty() {
        "info"
    } else {
        level_trim
    };
    push_app_log(&app, &state, lvl, message);
    Ok(())
}

#[tauri::command]
fn clear_app_logs(state: State<'_, AppLogState>) -> Result<(), String> {
    let mut q = state
        .lines
        .lock()
        .map_err(|_| "app log state lock poisoned".to_owned())?;
    q.clear();
    Ok(())
}

#[tauri::command]
fn list_default_models() -> Result<Vec<DefaultModelPayload>, String> {
    let app_config = load_app_config()?;
    let mut entries: Vec<DefaultModelEntry> = app_config.default_models.clone();
    if entries.is_empty() {
        entries.push(DefaultModelEntry {
            id: app_config.default_model_id,
            file: app_config.default_model_file,
            url: app_config.default_model_url,
            label: "Configured default model".to_owned(),
        });
    }
    Ok(entries
        .into_iter()
        .map(|entry| {
            let installed = models_dir().join(&entry.file).exists();
            DefaultModelPayload {
                id: entry.id,
                file: entry.file,
                url: entry.url,
                label: entry.label,
                installed,
            }
        })
        .collect())
}

#[tauri::command]
async fn start_model_download(
    app: AppHandle,
    state: State<'_, DownloadState>,
    logs: State<'_, AppLogState>,
    file_url: String,
    file_name: String,
) -> Result<String, String> {
    validate_model_download_request(&file_url, &file_name)?;
    let target = models_dir().join(&file_name);
    let target_display = target.display().to_string();
    let download_id = format!(
        "dl-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|err| err.to_string())?
            .as_millis()
    );

    {
        let mut map = state
            .downloads
            .lock()
            .map_err(|_| "download state lock poisoned".to_owned())?;
        map.insert(
            download_id.clone(),
            DownloadProgressPayload {
                download_id: download_id.clone(),
                status: "running".to_owned(),
                done: 0,
                total: None,
                target: Some(target_display.clone()),
                error: None,
            },
        );
    }

    push_app_log(
        &app,
        &logs,
        "info",
        format!("Download started id={download_id} file={file_name}"),
    );

    let downloads = Arc::clone(&state.downloads);
    let download_id_for_task = download_id.clone();
    let logs_clone = logs.inner().clone();
    let app_clone = app.clone();
    let token = resolve_hf_token().await;
    let file_url_clone = file_url.clone();
    tauri::async_runtime::spawn(async move {
        let result = download_model_with_progress(
            &file_url_clone,
            &target,
            token.as_deref(),
            |done, total| {
                if let Ok(mut map) = downloads.lock() {
                    if let Some(entry) = map.get_mut(&download_id_for_task) {
                        entry.done = done;
                        entry.total = total;
                        let _ = app_clone.emit("adi://model-download-progress", entry.clone());
                    }
                }
            },
        )
        .await;

        if let Ok(mut map) = downloads.lock() {
            if let Some(entry) = map.get_mut(&download_id_for_task) {
                match &result {
                    Ok(()) => {
                        entry.status = "completed".to_owned();
                        push_app_log(
                            &app_clone,
                            &logs_clone,
                            "info",
                            format!("Download completed id={download_id_for_task}"),
                        );
                    }
                    Err(err) => {
                        entry.status = "failed".to_owned();
                        entry.error = Some(err.to_string());
                        push_app_log(
                            &app_clone,
                            &logs_clone,
                            "error",
                            format!("Download failed id={download_id_for_task}: {err}"),
                        );
                    }
                }
                let _ = app_clone.emit("adi://model-download-progress", entry.clone());
            }
        }
    });

    Ok(download_id)
}

#[tauri::command]
fn get_model_download_progress(
    state: State<'_, DownloadState>,
    download_id: String,
) -> Result<DownloadProgressPayload, String> {
    let map = state
        .downloads
        .lock()
        .map_err(|_| "download state lock poisoned".to_owned())?;
    map.get(&download_id)
        .cloned()
        .ok_or_else(|| "unknown download id".to_owned())
}

#[tauri::command]
async fn set_hf_token(
    app: AppHandle,
    logs: State<'_, AppLogState>,
    token: String,
) -> Result<(), String> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err("token must not be empty".to_owned());
    }
    store_secret_macos(HF_KEYCHAIN_SERVICE, HF_KEYCHAIN_ACCOUNT, trimmed)
        .await
        .map_err(|err| format!("failed storing token in keychain: {err}"))?;
    push_app_log(&app, &logs, "info", "HuggingFace token saved to Keychain");
    Ok(())
}

#[tauri::command]
async fn is_hf_token_configured() -> Result<bool, String> {
    if std::env::var("ADI_HF_TOKEN")
        .ok()
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false)
    {
        return Ok(true);
    }
    match read_secret_macos(HF_KEYCHAIN_SERVICE, HF_KEYCHAIN_ACCOUNT).await {
        Ok(Some(value)) => Ok(!value.trim().is_empty()),
        Ok(None) => Ok(false),
        Err(err) => Err(format!("failed reading token state from keychain: {err}")),
    }
}

fn log_decision_to_app<R: Runtime>(
    app: &AppHandle<R>,
    logs: &AppLogState,
    payload: &DecisionPayload,
) {
    let cats = if payload.categories.is_empty() {
        "—".to_owned()
    } else {
        payload.categories.join(", ")
    };
    let remember = if payload.remember { " ja" } else { "" };
    let id_hint = payload
        .decision_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|id| format!(" id={id}"))
        .unwrap_or_default();
    push_app_log(
        app,
        logs,
        "decision",
        format!(
            "Entscheidung: {} ({}{id_hint}){remember}",
            payload.action, cats
        ),
    );
}

#[tauri::command]
async fn submit_decision(
    app: AppHandle,
    logs: State<'_, AppLogState>,
    broker: State<'_, InterceptBrokerState>,
    payload: DecisionPayload,
) -> Result<(), String> {
    if payload.action == "forward"
        || payload.action == "abort"
        || payload.action == "allow_forward"
    {
        if let Some(raw) = payload
            .decision_id
            .as_ref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            let id = Uuid::parse_str(raw).map_err(|e| format!("Ungültige decisionId: {e}"))?;
            let decision = if payload.action == "abort" {
                InterceptDecision::Abort
            } else {
                InterceptDecision::Forward
            };
            if !broker.0.resolve(id, decision).await {
                return Err("Entscheidung unbekannt oder bereits beantwortet.".into());
            }
            log_decision_to_app(&app, &logs, &payload);
            if payload.action == "allow_forward" || payload.remember {
                persist_decision_record(&payload).await?;
            }
            return Ok(());
        }
        return Ok(());
    }

    if payload.action != "anonymise" && payload.action != "block" && payload.action != "send" {
        return Err("invalid action".to_owned());
    }
    if payload.categories.is_empty() {
        return Err("at least one category must be provided".to_owned());
    }
    log_decision_to_app(&app, &logs, &payload);
    if payload.remember {
        persist_decision_record(&payload).await?;
    }
    Ok(())
}

#[tauri::command]
fn load_settings(app: AppHandle, logs: State<'_, AppLogState>) -> Result<SettingsPayload, String> {
    let path = settings_path();
    let out = if path.exists() {
        let raw = std::fs::read_to_string(&path).map_err(|err| err.to_string())?;
        let parsed: SettingsPayload = serde_json::from_str(&raw).map_err(|err| err.to_string())?;
        let categories = sanitize_categories(&parsed.categories)?;
        let endpoints = EndpointConfig::from_hosts(parsed.endpoints)
            .map_err(|err| err.to_string())?
            .hosts;
        SettingsPayload {
            categories,
            endpoints,
            selected_model_id: parsed.selected_model_id,
            https_mitm_enabled: parsed.https_mitm_enabled,
            macos_network_service: if parsed.macos_network_service.trim().is_empty() {
                default_network_service()
            } else {
                parsed.macos_network_service
            },
            intercept_targets: parsed.intercept_targets,
        }
    } else {
        let defaults = default_settings_from_app_config()?;
        let _ = write_settings_file(&defaults)?;
        defaults
    };
    push_app_log(&app, &logs, "info", "Settings loaded");
    Ok(out)
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    logs: State<'_, AppLogState>,
    mitm: State<'_, HttpsMitmRuntime>,
    eps: State<'_, ProxyEndpointState>,
    intercept: State<'_, ProxyInterceptState>,
    payload: SettingsPayload,
) -> Result<SettingsPayload, String> {
    let sanitized = write_settings_file(&payload)?;
    let ec = EndpointConfig::from_hosts(sanitized.endpoints.clone()).map_err(|e| e.to_string())?;
    tauri::async_runtime::block_on(async {
        *eps.0.write().await = ec;
        *intercept.0.write().await = sanitized.intercept_targets;
    });
    mitm
        .flag
        .store(sanitized.https_mitm_enabled, Ordering::Relaxed);
    ensure_ca_trusted_if_mitm_blocking(
        &app,
        &logs,
        sanitized.https_mitm_enabled,
        "Einstellungen gespeichert",
    );
    push_app_log(
        &app,
        &logs,
        "info",
        "Einstellungen gespeichert; Proxy-Endpunktliste ist sofort aktiv (kein Neustart nötig).",
    );
    Ok(sanitized)
}

#[tauri::command]
fn poll_detections(queue: State<'_, DetectionQueue>) -> Vec<InterceptDetectionEvent> {
    let mut items = queue.items.lock().unwrap_or_else(|e| e.into_inner());
    let drained: Vec<_> = items.drain(..).collect();
    if !drained.is_empty() {
        tracing::info!("poll_detections: {} items abgeholt", drained.len());
    }
    drained
}

/// Öffnet die Systemeinstellungen für Benachrichtigungen (macOS/Windows).
#[tauri::command]
fn open_notification_settings() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.Notifications")
            .status()
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "ms-settings:notifications"])
            .status()
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Err("Benachrichtigungseinstellungen: bitte im System-Dialog der Desktop-Umgebung prüfen.".to_owned())
    }
}

#[tauri::command]
fn simulate_detection(app: AppHandle, queue: State<'_, DetectionQueue>) -> Result<(), String> {
    tracing::info!("simulate_detection aufgerufen");
    let event = InterceptDetectionEvent {
        decision_id: String::new(),
        reason: "This message appears to include financial account details.".to_owned(),
        categories: vec!["financial".to_owned(), "pii".to_owned()],
        host: "demo.example".to_owned(),
        method: "POST".to_owned(),
        path: "/v1/chat/completions".to_owned(),
    };
    if let Ok(mut q) = queue.items.lock() {
        q.push(event.clone());
        tracing::info!("simulate_detection: in Queue gelegt (len={})", q.len());
    }
    emit_intercept_for_ui(&app, &event);
    focus_main_window_for_intercept(&app);
    Ok(())
}

#[tauri::command]
async fn get_onboarding_status() -> Result<OnboardingStatusPayload, String> {
    let state = read_onboarding_state();
    let network_service = read_settings_payload_disk()
        .map(|s| s.macos_network_service)
        .unwrap_or_else(default_network_service);
    let (_, model_ready) = selected_gguf_model_file_status();
    let ca_ready = ca_pem_exists() && ca_trusted_in_keychain();
    let mut proxy_ready = false;
    #[cfg(target_os = "macos")]
    {
        if let Ok(listen) = proxy_listen_addr() {
            if let Ok(status) = get_macos_proxy_status(network_service.trim()).await {
                proxy_ready = macos_proxies_target(
                    &status,
                    &listen.ip().to_string(),
                    listen.port(),
                );
            }
        }
    }
    Ok(OnboardingStatusPayload {
        needed: !state.completed,
        model_ready,
        ca_ready,
        proxy_ready,
        network_service,
        bundled_model_installed: model_ready,
    })
}

#[tauri::command]
async fn install_adi_ca_login(
    app: AppHandle,
    logs: State<'_, AppLogState>,
) -> Result<(), String> {
    let path = ca_pem_path();
    if !path.exists() {
        return Err(
            "CA-Zertifikat noch nicht erzeugt — App muss einmal gestartet sein.".to_owned(),
        );
    }
    ensure_adi_ca_trusted_login_keychain(&path)
        .await
        .map_err(|e| e.to_string())?;
    push_app_log(
        &app,
        &logs,
        "info",
        "ADI-CA im Anmelde-Schlüsselbund installiert".to_owned(),
    );
    Ok(())
}

#[tauri::command]
fn complete_onboarding() -> Result<(), String> {
    write_onboarding_completed()
}

#[tauri::command]
async fn ensure_default_model(
    app: AppHandle,
    logs: State<'_, AppLogState>,
) -> Result<Option<String>, String> {
    let installed = ensure_bundled_default_model(&app)?;
    if let Ok(app_config) = load_app_config() {
        let _ = ensure_default_model_selected(&app_config);
    }
    if let Some(ref path) = installed {
        push_app_log(
            &app,
            &logs,
            "info",
            format!("Basismodell installiert: {path}"),
        );
    }
    Ok(installed)
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let open_settings = MenuItem::with_id(app, "open_settings", "Open settings", true, None::<&str>)?;
    let simulate = MenuItem::with_id(app, "simulate_detection", "Simulate detection", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open_settings, &simulate, &quit])?;

    let mut tray = TrayIconBuilder::new();
    #[cfg(target_os = "macos")]
    {
        const TRAY_W: u32 = 88;
        const TRAY_H: u32 = 88;
        const TRAY_RGBA: &[u8] = include_bytes!("../icons/tray-icon.rgba");
        let icon = tauri::image::Image::new(TRAY_RGBA, TRAY_W, TRAY_H);
        tray = tray.icon(icon).icon_as_template(true);
    }
    #[cfg(not(target_os = "macos"))]
    {
        if let Some(icon) = app.default_window_icon() {
            tray = tray.icon(icon.clone());
        }
    }
    tray
        .menu(&menu)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open_settings" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
            "simulate_detection" => {
                let event = InterceptDetectionEvent {
                    decision_id: String::new(),
                    reason: "This message appears to include financial account details.".to_owned(),
                    categories: vec!["financial".to_owned(), "pii".to_owned()],
                    host: "demo.example".to_owned(),
                    method: "POST".to_owned(),
                    path: "/v1/chat/completions".to_owned(),
                };
                {
                    let dq = app.state::<DetectionQueue>();
                    let mut q = dq.items.lock().unwrap_or_else(|e| e.into_inner());
                    q.push(event.clone());
                }
                emit_intercept_for_ui(app, &event);
                focus_main_window_for_intercept(app);
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { .. } = event {
                let app = tray.app_handle();
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
        })
        .build(app)?;
    Ok(())
}

pub fn run() {
    ensure_rustls_crypto_provider();
    init_desktop_tracing();
    tauri::Builder::default()
        .manage(DownloadState::default())
        .manage(AppLogState::default())
        .invoke_handler(tauri::generate_handler![
            search_models,
            search_models_page,
            list_hf_gguf_files,
            get_app_logs,
            append_app_log,
            clear_app_logs,
            get_proxy_health,
            proxy_https_connect_smoke_test,
            get_proxy_diagnostics,
            get_proxy_listen_payload,
            get_adi_ca_paths,
            list_macos_network_services_cmd,
            get_macos_proxy_for_service,
            apply_macos_system_proxy,
            clear_macos_system_proxy,
            list_default_models,
            start_model_download,
            get_model_download_progress,
            set_hf_token,
            is_hf_token_configured,
            submit_decision,
            simulate_detection,
            open_notification_settings,
            poll_detections,
            load_settings,
            save_settings,
            get_onboarding_status,
            install_adi_ca_login,
            complete_onboarding,
            ensure_default_model
        ])
        .setup(|app| {
            init_runtime_root(&app.handle());
            if let Ok(app_config) = load_app_config() {
                if let Ok(Some(path)) = ensure_bundled_default_model(&app.handle()) {
                    let logs = app.state::<AppLogState>().inner().clone();
                    push_app_log(
                        &app.handle(),
                        &logs,
                        "info",
                        format!("Mitgeliefertes Basismodell installiert: {path}"),
                    );
                }
                let _ = ensure_default_model_selected(&app_config);
            }
            build_tray(&app.handle())?;
            let mitm_flag = Arc::new(AtomicBool::new(https_mitm_flag_from_settings_disk()));
            app.manage(HttpsMitmRuntime {
                flag: mitm_flag.clone(),
            });
            let initial_endpoints = load_proxy_endpoints().map_err(|e| e.to_string())?;
            let tracked_host_count = initial_endpoints.hosts.len();
            let tracked_hosts_preview = initial_endpoints.hosts.join(", ");
            let ep_shared = Arc::new(RwLock::new(initial_endpoints));
            app.manage(ProxyEndpointState(ep_shared.clone()));
            let intercept_initial = read_settings_payload_disk()
                .map(|s| s.intercept_targets)
                .unwrap_or_default();
            let intercept_shared = Arc::new(RwLock::new(intercept_initial));
            app.manage(ProxyInterceptState(intercept_shared.clone()));
            if let Err(err) = start_embedded_proxy(
                app,
                mitm_flag,
                ep_shared,
                intercept_shared,
                tracked_host_count,
                tracked_hosts_preview,
            ) {
                let handle = app.handle().clone();
                let logs = app.state::<AppLogState>().inner().clone();
                push_app_log(
                    &handle,
                    &logs,
                    "error",
                    format!("ADI proxy not started: {err}"),
                );
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to build ADI desktop app")
        .run(|app_handle, event| {
            match event {
                RunEvent::ExitRequested { .. } => {
                    restore_system_proxy_on_exit_once(app_handle);
                }
                RunEvent::Exit => {
                    restore_system_proxy_on_exit_once(app_handle);
                    if let Some(shutdown) = app_handle.try_state::<ProxyShutdown>() {
                        let _ = shutdown.0.send(true);
                    }
                }
                _ => {}
            }
        });
}

fn validate_model_download_request(file_url: &str, file_name: &str) -> Result<(), String> {
    if !file_url.starts_with("https://huggingface.co/") {
        return Err("model download URL must use https://huggingface.co/".to_owned());
    }
    if !file_name.ends_with(".gguf") {
        return Err("model filename must end with .gguf".to_owned());
    }
    if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
        return Err("model filename contains invalid path characters".to_owned());
    }
    Ok(())
}

fn sanitize_categories(input: &[String]) -> Result<Vec<String>, String> {
    let allowed = ["pii", "financial", "health", "credentials", "sexual", "emotional"];
    let mut out = input
        .iter()
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>();
    out.sort();
    out.dedup();
    if out.is_empty() {
        return Err("at least one category must remain enabled".to_owned());
    }
    if out.iter().any(|value| !allowed.contains(&value.as_str())) {
        return Err("unknown category provided".to_owned());
    }
    Ok(out)
}

async fn persist_decision_record(payload: &DecisionPayload) -> Result<(), String> {
    let key = resolve_decision_log_key().await?;
    let salt = load_or_create_salt(&decision_salt_path())
        .map_err(|err| err.to_string())?;
    let source = payload
        .pattern_source
        .as_deref()
        .unwrap_or("unknown-pattern");
    let category = payload
        .categories
        .first()
        .map(String::as_str)
        .unwrap_or("unknown");
    let hash = decision_pattern_hash(source, category, &salt);
    let timestamp_unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|err| err.to_string())?
        .as_millis() as u64;
    let record = DecisionRecord {
        timestamp_unix_ms,
        action: payload.action.clone(),
        categories: payload.categories.clone(),
        remembered: payload.remember,
        payload_hash_prefix: hash.chars().take(16).collect(),
    };
    append_encrypted_record(
        &decisions_log_path(),
        &key,
        &record,
    )
    .map_err(|err| err.to_string())
}

async fn resolve_decision_log_key() -> Result<String, String> {
    if let Ok(from_env) = parse_key_from_env("ADI_LOG_KEY_HEX") {
        return Ok(from_env);
    }

    let service = "com.adi.decision-log";
    let account = "default";
    match read_secret_macos(service, account).await {
        Ok(Some(existing)) => return Ok(existing),
        Ok(None) => {}
        Err(err) => return Err(format!("keychain read failed: {err}")),
    }

    let generated = generate_random_key_hex();
    store_secret_macos(service, account, &generated)
        .await
        .map_err(|err| format!("keychain write failed: {err}"))?;
    Ok(generated)
}

async fn resolve_hf_token() -> Option<String> {
    if let Ok(from_env) = std::env::var("ADI_HF_TOKEN") {
        let trimmed = from_env.trim().to_owned();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    match read_secret_macos(HF_KEYCHAIN_SERVICE, HF_KEYCHAIN_ACCOUNT).await {
        Ok(Some(value)) => {
            let trimmed = value.trim().to_owned();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        }
        Ok(None) | Err(_) => None,
    }
}
