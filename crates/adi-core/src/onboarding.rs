use std::path::Path;
use std::process::Stdio;

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use tokio::process::Command;

/// Parsed `networksetup -getwebproxy` / `-getsecurewebproxy` output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MacosProxyEndpoint {
    pub enabled: bool,
    pub server: String,
    pub port: u16,
}

/// Current HTTP and HTTPS (secure web) proxy as reported by macOS `networksetup`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MacosProxyStatus {
    pub http: MacosProxyEndpoint,
    pub https: MacosProxyEndpoint,
}

#[derive(Debug, Clone)]
pub struct MacOsProxyConfig {
    pub host: String,
    pub port: u16,
}

async fn add_trusted_cert_to_keychain(
    ca_cert_path: &Path,
    keychain: &str,
    admin_domain: bool,
) -> anyhow::Result<()> {
    add_trusted_cert_to_keychain_sync(ca_cert_path, keychain, admin_domain)
}

fn add_trusted_cert_to_keychain_sync(
    ca_cert_path: &Path,
    keychain: &str,
    admin_domain: bool,
) -> anyhow::Result<()> {
    let mut cmd = std::process::Command::new("security");
    cmd.args([
        "add-trusted-cert",
        "-r",
        "trustRoot",
        "-p",
        "ssl",
        "-p",
        "basic",
        "-k",
        keychain,
    ]);
    // `-d` = Admin-Trust-Domain: nur für System.keychain; beim Anmelde-Schlüsselbund weglassen.
    if admin_domain {
        cmd.arg("-d");
    }
    cmd.arg(ca_cert_path);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let output = cmd
        .output()
        .context("failed to launch security add-trusted-cert")?;
    if !output.status.success() {
        bail!(
            "security add-trusted-cert failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

/// Prüft, ob macOS der PEM-Datei als vertrauenswürdige SSL-Stamm-CA vertraut.
pub fn ca_trusted_for_ssl_sync(ca_cert_path: &Path) -> anyhow::Result<bool> {
    if !ca_cert_path.exists() {
        return Ok(false);
    }
    let keychain = login_keychain_path()?;
    let output = std::process::Command::new("security")
        .args(["verify-cert", "-c"])
        .arg(ca_cert_path)
        .args(["-p", "ssl", "-l", "-k"])
        .arg(&keychain)
        .output()
        .context("security verify-cert")?;
    Ok(output.status.success())
}

/// Installiert die ADI-CA in den **System**-Schlüsselbund (Admin-Rechte können nötig sein).
pub async fn install_ca_macos(ca_cert_path: &Path) -> anyhow::Result<()> {
    add_trusted_cert_to_keychain(
        ca_cert_path,
        "/Library/Keychains/System.keychain",
        true,
    )
    .await
}

fn login_keychain_path() -> anyhow::Result<String> {
    let home = std::env::var("HOME").context("HOME not set")?;
    Ok(format!("{home}/Library/Keychains/login.keychain-db"))
}

/// Entfernt ältere „ADI Local CA“-Einträge (z. B. nach Wechsel Dev → DMG / neues Laufzeitverzeichnis).
fn remove_adi_ca_from_login_keychain_sync() -> anyhow::Result<()> {
    let keychain = login_keychain_path()?;
    for _ in 0..8 {
        let status = std::process::Command::new("security")
            .args(["delete-certificate", "-c", "ADI Local CA"])
            .arg("-k")
            .arg(&keychain)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .context("failed to launch security delete-certificate")?;
        if !status.success() {
            break;
        }
    }
    Ok(())
}

/// `true`, wenn die aktuelle `adi-ca.pem` im Anmelde-Schlüsselbund als vertrauenswürdig liegt.
pub fn adi_ca_trusted_in_login_keychain_sync(ca_cert_path: &Path) -> anyhow::Result<bool> {
    ca_trusted_for_ssl_sync(ca_cert_path)
}

/// Entfernt veraltete ADI-CA-Einträge und vertraut der aktuellen PEM-Datei (Idempotent).
pub fn ensure_adi_ca_trusted_login_keychain_sync(ca_cert_path: &Path) -> anyhow::Result<()> {
    if !ca_cert_path.exists() {
        bail!("CA certificate not found at {}", ca_cert_path.display());
    }
    if ca_trusted_for_ssl_sync(ca_cert_path)? {
        return Ok(());
    }
    remove_adi_ca_from_login_keychain_sync()?;
    let keychain = login_keychain_path()?;
    add_trusted_cert_to_keychain_sync(ca_cert_path, &keychain, false)?;
    if !ca_trusted_for_ssl_sync(ca_cert_path)? {
        bail!(
            "CA wurde importiert, aber macOS SSL-Vertrauen fehlt noch — bitte Schlüsselbund → „ADI Local CA“ → Vertrauen → SSL → „Immer vertrauen“ (Datei: {})",
            ca_cert_path.display()
        );
    }
    Ok(())
}

/// Entfernt veraltete ADI-CA-Einträge und vertraut der aktuellen PEM-Datei (Idempotent).
pub async fn ensure_adi_ca_trusted_login_keychain(ca_cert_path: &Path) -> anyhow::Result<()> {
    ensure_adi_ca_trusted_login_keychain_sync(ca_cert_path)
}

/// Installiert die ADI-CA in den **Anmelde**-Schlüsselbund (empfohlen für Onboarding).
pub async fn install_ca_login_keychain(ca_cert_path: &Path) -> anyhow::Result<()> {
    ensure_adi_ca_trusted_login_keychain_sync(ca_cert_path)
}

pub async fn configure_system_proxy_macos(
    service_name: &str,
    config: &MacOsProxyConfig,
) -> anyhow::Result<()> {
    run_networksetup(&[
        "-setwebproxy",
        service_name,
        &config.host,
        &config.port.to_string(),
    ])
    .await?;
    run_networksetup(&[
        "-setsecurewebproxy",
        service_name,
        &config.host,
        &config.port.to_string(),
    ])
    .await?;
    run_networksetup(&["-setwebproxystate", service_name, "on"]).await?;
    run_networksetup(&["-setsecurewebproxystate", service_name, "on"]).await?;
    Ok(())
}

pub async fn disable_system_proxy_macos(service_name: &str) -> anyhow::Result<()> {
    disable_system_proxy_macos_sync(service_name)
}

/// Synchron für App-Exit (Tokio-Runtime kann beim Beenden schon herunterfahren).
pub fn disable_system_proxy_macos_sync(service_name: &str) -> anyhow::Result<()> {
    run_networksetup_sync(&["-setwebproxystate", service_name, "off"])?;
    run_networksetup_sync(&["-setsecurewebproxystate", service_name, "off"])?;
    Ok(())
}

async fn run_networksetup(args: &[&str]) -> anyhow::Result<()> {
    let output = Command::new("networksetup")
        .args(args)
        .output()
        .await
        .with_context(|| format!("failed to execute networksetup {}", args.join(" ")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("networksetup failed: {}", stderr.trim());
    }
    Ok(())
}

async fn run_networksetup_output(args: &[&str]) -> anyhow::Result<String> {
    run_networksetup_output_sync(args)
}

fn run_networksetup_sync(args: &[&str]) -> anyhow::Result<()> {
    let output = std::process::Command::new("networksetup")
        .args(args)
        .output()
        .with_context(|| format!("failed to execute networksetup {}", args.join(" ")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("networksetup failed: {}", stderr.trim());
    }
    Ok(())
}

fn run_networksetup_output_sync(args: &[&str]) -> anyhow::Result<String> {
    let output = std::process::Command::new("networksetup")
        .args(args)
        .output()
        .with_context(|| format!("failed to execute networksetup {}", args.join(" ")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("networksetup failed: {}", stderr.trim());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn parse_proxy_block(text: &str) -> MacosProxyEndpoint {
    let mut enabled = false;
    let mut server = String::new();
    let mut port = 0u16;
    for line in text.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("Enabled:") {
            enabled = v.trim().eq_ignore_ascii_case("Yes");
        } else if let Some(v) = line.strip_prefix("Server:") {
            server = v.trim().to_owned();
        } else if let Some(v) = line.strip_prefix("Port:") {
            if let Ok(p) = v.trim().parse::<u16>() {
                port = p;
            }
        }
    }
    MacosProxyEndpoint {
        enabled,
        server,
        port,
    }
}

/// Lists network service names suitable for `networksetup -setwebproxy <service> …`.
pub async fn list_macos_network_services() -> anyhow::Result<Vec<String>> {
    let out = run_networksetup_output(&["-listallnetworkservices"]).await?;
    let mut names = Vec::new();
    for line in out.lines() {
        let line = line.trim();
        if line.is_empty()
            || line.starts_with('*')
            || line.starts_with("An asterisk")
        {
            continue;
        }
        names.push(line.to_owned());
    }
    Ok(names)
}

pub async fn get_macos_proxy_status(service: &str) -> anyhow::Result<MacosProxyStatus> {
    get_macos_proxy_status_sync(service)
}

pub fn get_macos_proxy_status_sync(service: &str) -> anyhow::Result<MacosProxyStatus> {
    let http_raw = run_networksetup_output_sync(&["-getwebproxy", service])?;
    let https_raw = run_networksetup_output_sync(&["-getsecurewebproxy", service])?;
    Ok(MacosProxyStatus {
        http: parse_proxy_block(&http_raw),
        https: parse_proxy_block(&https_raw),
    })
}

pub fn list_macos_network_services_sync() -> anyhow::Result<Vec<String>> {
    let out = run_networksetup_output_sync(&["-listallnetworkservices"])?;
    let mut names = Vec::new();
    for line in out.lines() {
        let line = line.trim();
        if line.is_empty()
            || line.starts_with('*')
            || line.starts_with("An asterisk")
        {
            continue;
        }
        names.push(line.to_owned());
    }
    Ok(names)
}

/// Schaltet den Systemproxy auf allen (bekannten) Netzwerkservices aus, die auf OpenADI zeigen.
pub fn restore_adi_system_proxies_macos_sync(
    host: &str,
    port: u16,
    preferred_services: &[String],
) -> anyhow::Result<u32> {
    let mut services = preferred_services.to_vec();
    if let Ok(all) = list_macos_network_services_sync() {
        for name in all {
            if !services.iter().any(|s| s == &name) {
                services.push(name);
            }
        }
    }
    let mut disabled = 0u32;
    for service in services {
        let Ok(status) = get_macos_proxy_status_sync(&service) else {
            continue;
        };
        if macos_proxies_target(&status, host, port) {
            disable_system_proxy_macos_sync(&service)?;
            disabled += 1;
        }
    }
    Ok(disabled)
}

/// Returns true when both HTTP and HTTPS system proxies point at `host:port` and are enabled.
pub fn macos_proxies_target(status: &MacosProxyStatus, host: &str, port: u16) -> bool {
    let h = host.trim();
    status.http.enabled
        && status.https.enabled
        && status.http.server == h
        && status.https.server == h
        && status.http.port == port
        && status.https.port == port
}
