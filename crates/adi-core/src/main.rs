use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use adi_core::app_config::AppConfig;
use adi_core::config::EndpointConfig;
use adi_core::onboarding::{MacOsProxyConfig, configure_system_proxy_macos, disable_system_proxy_macos, install_ca_macos};
use adi_core::intercept_policy::InterceptTargetFlags;
use adi_core::proxy::{MitmTlsState, ProxyConfig, ProxyServer};
use anyhow::Context;
use rustls::crypto::aws_lc_rs;
use tokio::sync::watch;
use tokio::sync::RwLock;
use tracing::info;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = aws_lc_rs::default_provider().install_default();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let endpoint_path = std::env::var("ADI_ENDPOINT_CONFIG")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("config/endpoints.json"));
    let endpoints = EndpointConfig::load_from_path(&endpoint_path)
        .with_context(|| format!("failed loading {}", endpoint_path.display()))?;
    let app_config_path = std::env::var("ADI_APP_CONFIG")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("config/app.json"));
    let app_config = AppConfig::load_from_path(&app_config_path)
        .with_context(|| format!("failed loading {}", app_config_path.display()))?;
    info!(
        model = %app_config.default_model_id,
        categories = ?app_config.enabled_categories,
        "app config loaded"
    );

    let cert_dir = PathBuf::from("runtime/certs");
    let cert_path = cert_dir.join("adi-ca.pem");
    let key_path = cert_dir.join("adi-ca.key.pem");
    let tls = MitmTlsState::load_or_create(&cert_path, &key_path)
        .context("failed to load or create local CA under runtime/certs")?;
    info!(
        cert_len = tls.ca_cert_pem.len(),
        key_len = tls.ca_key_pem.len(),
        "mitm tls state ready (CA PEM on disk for trust / MITM)",
    );

    let listen_addr: SocketAddr = std::env::var("ADI_BIND_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:18443".to_owned())
        .parse()
        .context("invalid ADI_BIND_ADDR")?;

    let https_mitm = Arc::new(AtomicBool::new(
        std::env::var("ADI_HTTPS_MITM").as_deref() == Ok("1"),
    ));
    let gguf_classifier_path = std::env::var("ADI_GGUF_PATH")
        .ok()
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .or_else(|| {
            let rel = PathBuf::from("runtime/models").join(&app_config.default_model_file);
            rel.exists().then_some(rel)
        });
    let server = ProxyServer::new(ProxyConfig {
        listen_addr,
        endpoints: Arc::new(RwLock::new(endpoints)),
        trace_tx: None,
        mitm_tls: Some(Arc::new(tls)),
        https_mitm_enabled: https_mitm,
        gguf_classifier_path,
        intercept_broker: None,
        intercept_event_tx: None,
        intercept_targets: Arc::new(RwLock::new(InterceptTargetFlags::default())),
        ca_pem_path_hint: Some(cert_path.display().to_string()),
    });

    if std::env::var("ADI_SETUP_INSTALL_CA").as_deref() == Ok("1") {
        install_ca_macos(&cert_path)
            .await
            .context("failed installing CA into macOS trust store")?;
    }

    let service = std::env::var("ADI_MACOS_NETWORK_SERVICE").unwrap_or_else(|_| "Wi-Fi".to_owned());
    let proxy_enabled_by_adi = std::env::var("ADI_SETUP_PROXY_ON").as_deref() == Ok("1");
    if proxy_enabled_by_adi {
        configure_system_proxy_macos(
            &service,
            &MacOsProxyConfig {
                host: "127.0.0.1".to_owned(),
                port: listen_addr.port(),
            },
        )
        .await
        .with_context(|| format!("failed enabling macOS proxy for service {service}"))?;
    }

    if std::env::var("ADI_SETUP_PROXY_OFF").as_deref() == Ok("1") {
        disable_system_proxy_macos(&service)
            .await
            .with_context(|| format!("failed disabling macOS proxy for service {service}"))?;
    }

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let server_handle = tokio::spawn(async move { server.run_with_shutdown(shutdown_rx).await });
    tokio::signal::ctrl_c()
        .await
        .context("failed waiting for ctrl-c signal")?;
    info!("ctrl-c received, shutting down ADI core");
    let _ = shutdown_tx.send(true);
    let result = server_handle
        .await
        .context("proxy task join failed")?
        .context("proxy server exited with error");

    let restore_proxy = std::env::var("ADI_RESTORE_PROXY_ON_EXIT")
        .unwrap_or_else(|_| "1".to_owned())
        == "1";
    if proxy_enabled_by_adi && restore_proxy {
        disable_system_proxy_macos(&service)
            .await
            .with_context(|| format!("failed restoring proxy for service {service}"))?;
    }

    result
}
