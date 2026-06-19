use std::convert::Infallible;
use std::io::ErrorKind;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, anyhow};
use bytes::Bytes;
use http::header::{CONTENT_LENGTH, CONTENT_TYPE, HOST};
use http::{Method, Request, Response, StatusCode, Uri};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::upgrade::Upgraded;
use hyper_rustls::HttpsConnectorBuilder;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder as AutoBuilder;
use rcgen::{BasicConstraints, Certificate, CertificateParams, DistinguishedName, DnType, IsCa, KeyPair};
use rustls::ServerConfig;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::sync::RwLock;
use tokio::task::JoinSet;
use tokio::time::timeout;
use uuid::Uuid;
use tokio_rustls::TlsAcceptor;
use tracing::{debug, error, info, warn};
use serde_json::Value as JsonValue;

use crate::classification::ClassificationResult;
use crate::classifier::TextClassifier;
use crate::classifier_telemetry::classifier_log_external;
use crate::config::EndpointConfig;
use crate::intercept_policy::{InterceptTargetFlags, should_classify_tracked_request};
use crate::intercept_decision::{
    InterceptDecision, InterceptDecisionBroker, InterceptDetectionEvent,
};
use crate::payload::extract_text_for_classification;
use crate::trace_chunks::push_trace_chunks;

type BoxError = Box<dyn std::error::Error + Send + Sync>;
type ProxyBody = http_body_util::combinators::BoxBody<Bytes, BoxError>;
type HttpsConnector = hyper_rustls::HttpsConnector<HttpConnector>;

pub(crate) mod inspect_paths;
mod sse_stream;
use sse_stream::{SseProvider, TappedBody, is_sse_response, spawn_sse_logger};

const MAX_INSPECTION_BYTES: u64 = 1_048_576;

/// Hyper HTTP/1 default `max_buf_size` ~400 kB — ChatGPT sendet sehr lange Cookie-/Bearer-/Sentinel-Header.
/// Überschreitung → **431 Request Header Fields Too Large** am lokalen MITM-Endpunkt.
const MITM_HTTP1_MAX_HEADERS: usize = 256;
const MITM_HTTP1_MAX_BUF_SIZE: usize = 4 * 1024 * 1024;
const MITM_HTTP2_MAX_HEADER_LIST_SIZE: u32 = 32 * 1024 * 1024;

/// Klassifikator wurde auf den Request-Body angewendet (oder absichtlich nicht ausgeführt).
enum InspectOutcome {
    NotInspected,
    TimedOut,
    Completed(ClassificationResult),
}

/// Max. Wartezeit auf die Nutzerwahl, bevor die Anfrage abgebrochen wird (fail-closed für diesen Request).
const INTERCEPT_USER_DECISION_SECS: u64 = 900;
#[derive(Clone)]
pub struct ProxyConfig {
    pub listen_addr: SocketAddr,
    /// Shared host list; may be updated at runtime (e.g. when settings are saved in the desktop app).
    pub endpoints: Arc<RwLock<EndpointConfig>>,
    /// Optional Kanal für Kurzlogs (CONNECT, MITM, Klassifikator). Unbounded, damit bei Bursts nichts verloren geht.
    pub trace_tx: Option<mpsc::UnboundedSender<String>>,
    /// Local CA + keys for HTTPS interception (browser must trust `ca_cert_pem`).
    pub mitm_tls: Option<Arc<MitmTlsState>>,
    /// When true and `mitm_tls` is set, CONNECT to tracked hosts is terminated and re-encrypted upstream.
    pub https_mitm_enabled: Arc<AtomicBool>,
    /// Wenn gesetzt und die Datei existiert: lokale GGUF-Klassifikation (llama.cpp). Sonst Stub.
    pub gguf_classifier_path: Option<PathBuf>,
    /// Optional: bei `sensitive` wartet der MITM-Handler auf eine UI-Entscheidung (`resolve`).
    pub intercept_broker: Option<Arc<InterceptDecisionBroker>>,
    /// Optional: Ereignis an die Desktop-App (z. B. Tauri `emit`), wenn Nutzerentscheidung nötig ist.
    pub intercept_event_tx: Option<mpsc::UnboundedSender<InterceptDetectionEvent>>,
    /// Welche Provider/Ziel-Hosts den Klassifikator durchlaufen (Hot-Reload aus den Einstellungen).
    pub intercept_targets: Arc<RwLock<InterceptTargetFlags>>,
    /// Absoluter Pfad zur ADI-CA-PEM (für MITM-Fehlerhinweise im Protokoll).
    pub ca_pem_path_hint: Option<String>,
}

pub struct MitmTlsState {
    ca_cert: Arc<Certificate>,
    ca_key: Arc<KeyPair>,
    pub ca_cert_pem: String,
    pub ca_key_pem: String,
}

impl MitmTlsState {
    pub fn bootstrap() -> anyhow::Result<Self> {
        let mut params = CertificateParams::new(vec!["adi.local".to_owned()])?;
        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, "ADI Local CA");
        params.distinguished_name = dn;
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let key_pair = KeyPair::generate()?;
        let cert = params.self_signed(&key_pair)?;
        let ca_cert = Arc::new(cert);
        let ca_key = Arc::new(key_pair);
        Ok(Self {
            ca_cert_pem: ca_cert.pem(),
            ca_key_pem: ca_key.serialize_pem(),
            ca_cert,
            ca_key,
        })
    }

    /// Reuse CA material in `runtime/certs` when present so the macOS trust entry stays valid across restarts.
    pub fn load_or_create(cert_path: &Path, key_path: &Path) -> anyhow::Result<Self> {
        if cert_path.exists() && key_path.exists() {
            let ca_cert_pem = std::fs::read_to_string(cert_path)
                .with_context(|| format!("read {}", cert_path.display()))?;
            let ca_key_pem =
                std::fs::read_to_string(key_path).with_context(|| format!("read {}", key_path.display()))?;
            let ca_key = Arc::new(KeyPair::from_pem(&ca_key_pem).context("parse CA private key PEM")?);
            let ca_params =
                CertificateParams::from_ca_cert_pem(&ca_cert_pem).context("parse CA certificate PEM")?;
            let ca_cert = Arc::new(
                ca_params
                    .self_signed(&ca_key)
                    .context("rebuild CA cert from PEM (check cert/key pair)")?,
            );
            return Ok(Self {
                ca_cert_pem: ca_cert.pem(),
                ca_key_pem: ca_key.serialize_pem(),
                ca_cert,
                ca_key,
            });
        }
        let fresh = Self::bootstrap()?;
        fresh
            .write_pem_files(cert_path, key_path)
            .context("write new CA PEM files")?;
        Ok(fresh)
    }

    pub fn write_pem_files(&self, cert_path: &Path, key_path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = cert_path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", parent.display()))?;
        }
        if let Some(parent) = key_path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", parent.display()))?;
        }
        std::fs::write(cert_path, &self.ca_cert_pem)
            .with_context(|| format!("failed to write {}", cert_path.display()))?;
        std::fs::write(key_path, &self.ca_key_pem)
            .with_context(|| format!("failed to write {}", key_path.display()))?;
        Ok(())
    }

    fn tls_config_for_host(&self, sni_host: &str, http1_only: bool) -> anyhow::Result<Arc<ServerConfig>> {
        let leaf_key = KeyPair::generate()?;
        let leaf_params = CertificateParams::new(vec![sni_host.to_owned()])?;
        let leaf_cert = leaf_params
            .signed_by(&leaf_key, &self.ca_cert, &self.ca_key)
            .with_context(|| format!("issue leaf cert for {sni_host}"))?;
        let chain = vec![leaf_cert.der().clone(), self.ca_cert.der().clone()];
        let pk = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der()));
        let mut cfg = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(chain, pk)
            .map_err(|e| anyhow!("rustls server cert: {e}"))?;
        cfg.alpn_protocols = if http1_only {
            vec![b"http/1.1".to_vec()]
        } else {
            vec![b"h2".to_vec(), b"http/1.1".to_vec()]
        };
        Ok(Arc::new(cfg))
    }
}

pub struct ProxyServer {
    config: ProxyConfig,
    classifier: TextClassifier,
    client: Client<HttpConnector, ProxyBody>,
    https_client: Client<HttpsConnector, ProxyBody>,
    /// HTTP/1.1-only client for WebSocket upgrade forwarding (HTTP/2 doesn't support Upgrade headers).
    ws_https_client: Client<HttpsConnector, ProxyBody>,
}

impl ProxyServer {
    pub fn new(config: ProxyConfig) -> Self {
        let mut connector = HttpConnector::new();
        connector.enforce_http(false);
        let client = Client::builder(TokioExecutor::new()).build(connector);

        let https = HttpsConnectorBuilder::new()
            .with_native_roots()
            .expect("failed to load native TLS roots for HTTPS upstream")
            .https_or_http()
            .enable_http1()
            .enable_http2()
            .build();
        let https_client = Client::builder(TokioExecutor::new()).build(https);

        let ws_https = HttpsConnectorBuilder::new()
            .with_native_roots()
            .expect("failed to load native TLS roots for WebSocket upstream")
            .https_or_http()
            .enable_http1()
            .build();
        let ws_https_client = Client::builder(TokioExecutor::new()).build(ws_https);

        let classifier = TextClassifier::from_optional_gguf_path(config.gguf_classifier_path.clone());
        match &classifier {
            TextClassifier::Llama(l) => {
                info!(path = %l.path().display(), "proxy classifier: llama.cpp (GGUF)");
            }
            TextClassifier::Stub(_) => {
                info!("proxy classifier: stub (kein GGUF oder Datei fehlt)");
            }
        }
        Self {
            config,
            classifier,
            client,
            https_client,
            ws_https_client,
        }
    }

    pub async fn run(self) -> anyhow::Result<()> {
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        self.run_with_shutdown(shutdown_rx).await
    }

    pub async fn run_with_shutdown(
        self,
        mut shutdown_rx: watch::Receiver<bool>,
    ) -> anyhow::Result<()> {
        let listener = TcpListener::bind(self.config.listen_addr)
            .await
            .with_context(|| format!("failed to bind proxy at {}", self.config.listen_addr))?;
        info!("proxy listening on {}", self.config.listen_addr);

        let shared = Arc::new(self);
        let mut tasks = JoinSet::new();

        loop {
            tokio::select! {
                changed = shutdown_rx.changed() => {
                    if changed.is_ok() && *shutdown_rx.borrow() {
                        info!("proxy shutdown signal received");
                        break;
                    }
                }
                accepted = listener.accept() => {
                    let (stream, peer_addr) = accepted?;
                    info!(peer = %peer_addr, "adi proxy: TCP akzeptiert");
                    if let Some(tx) = &shared.config.trace_tx {
                        let _ = tx.send(format!("Proxy: neue TCP-Verbindung von {peer_addr}"));
                    }
                    let proxy = Arc::clone(&shared);
                    tasks.spawn(async move {
                        if let Err(err) = Arc::clone(&proxy).serve_connection(stream).await {
                            warn!("connection from {peer_addr} ended with error: {err:#}");
                            if let Some(tx) = &proxy.config.trace_tx {
                                let _ = tx.send(format!(
                                    "Proxy: Verbindung von {peer_addr} beendet mit Fehler: {err:#}"
                                ));
                            }
                        }
                    });
                    while tasks.try_join_next().is_some() {}
                }
            }
        }
        Ok(())
    }

    async fn serve_connection(self: Arc<Self>, stream: TcpStream) -> anyhow::Result<()> {
        let io = TokioIo::new(stream);
        let service = service_fn(move |req| {
            let proxy = Arc::clone(&self);
            async move { proxy.handle_request(req).await }
        });
        AutoBuilder::new(TokioExecutor::new())
            .serve_connection_with_upgrades(io, service)
            .await
            .map_err(|err| anyhow!("serve_connection_with_upgrades failed: {err}"))?;
        Ok(())
    }

    async fn handle_request(
        self: Arc<Self>,
        req: Request<Incoming>,
    ) -> Result<Response<ProxyBody>, Infallible> {
        if req.method() == Method::GET && req.uri().path() == "/__adi/health" {
            debug!("adi proxy: GET /__adi/health (interner Health-Check, kein CONNECT)");
            return Ok(text_response(StatusCode::OK, "ok"));
        }
        if req.method() == Method::CONNECT {
            let response = self.handle_connect(req).await;
            return Ok(response);
        }

        let host = extract_host(req.headers().get(HOST), req.uri());
        let method = req.method().clone();
        let pq = req
            .uri()
            .path_and_query()
            .map(|p| p.as_str())
            .unwrap_or("/")
            .to_owned();
        let host_tracked = match host.as_deref() {
            Some(h) => self.config.endpoints.read().await.host_matches(h),
            None => false,
        };

        if let Some(tx) = &self.config.trace_tx {
            let h = host.as_deref().unwrap_or("?");
            if host_tracked {
                let _ = tx.send(format!("→ {method} https://{h}{pq}"));
            } else {
                let _ = tx.send(format!(
                    "HTTP {method} via Proxy → {h}{pq} (nicht in Endpunktliste, nur Durchleitung)"
                ));
            }
        }

        let host_for_policy = host.as_deref().unwrap_or("");
        let intercept_flags = self.config.intercept_targets.read().await.clone();
        let should_classify = host_tracked
            && should_classify_tracked_request(host_for_policy, &method, &pq, &intercept_flags);

        if host_tracked
            && matches!(
                method,
                Method::POST | Method::PUT | Method::PATCH
            )
            && !should_classify
        {
            if let Some(tx) = &self.config.trace_tx {
                let _ = tx.send(format!(
                    "HTTP-Proxy: {method} https://{}{pq} — Deny-Pfad oder Ziel deaktiviert, Klassifikation übersprungen.",
                    host.as_deref().unwrap_or("?")
                ));
            }
        }

        let should_inspect = should_classify && !inspect_skipped_for_size(req.headers());

        if should_classify && inspect_skipped_for_size(req.headers()) {
            if let Some(tx) = &self.config.trace_tx {
                let h = host.as_deref().unwrap_or("?");
                let _ = tx.send(format!(
                    "Skip body read {method} https://{h}{pq}: Content-Length > {} MiB",
                    MAX_INSPECTION_BYTES / 1_048_576
                ));
            }
        }

        let trace = self.config.trace_tx.as_ref();
        let (request, inspect_outcome) = if should_inspect {
            inspect_with_classifier(req, &self.classifier, trace).await
        } else {
            if should_classify {
                info!("skipping inspection because request body is too large/unknown");
            }
            (
                req.map(incoming_to_boxed_body),
                InspectOutcome::NotInspected,
            )
        };

        let request = normalize_proxy_request(request);

        if let InspectOutcome::Completed(ref classified) = inspect_outcome {
            if let Some(tx) = trace {
                let _ = tx.send(format!(
                    "HTTP-Proxy: Klassifikation fertig — sensitive={} reason={}",
                    classified.sensitive,
                    classified.reason.chars().take(200).collect::<String>()
                ));
            }
            if classified.sensitive {
                if let (Some(broker), Some(ev_tx)) = (
                    &self.config.intercept_broker,
                    &self.config.intercept_event_tx,
                ) {
                    let host_s = host.clone().unwrap_or_else(|| "(unbekannt)".to_owned());
                    let (event, rx) = broker
                        .begin_wait(
                            classified.reason.clone(),
                            classified.categories.clone(),
                            host_s,
                            method.as_str().to_owned(),
                            pq.clone(),
                        )
                        .await;
                    let decision_id = Uuid::parse_str(&event.decision_id).ok();
                    let notify_ok = ev_tx.send(event).is_ok();
                    if !notify_ok {
                        warn!("intercept_event_tx send failed (HTTP) — fail-open weiterleiten.");
                        if let Some(id) = decision_id {
                            broker.forget(id).await;
                        }
                        drop(rx);
                    } else {
                        let wait =
                            timeout(Duration::from_secs(INTERCEPT_USER_DECISION_SECS), rx).await;
                        if let Some(id) = decision_id {
                            match &wait {
                                Ok(Ok(InterceptDecision::Forward)) => {}
                                _ => {
                                    broker.forget(id).await;
                                }
                            }
                        }
                        match wait {
                            Ok(Ok(InterceptDecision::Forward)) => {}
                            Ok(Ok(InterceptDecision::Abort)) | Err(_) | Ok(Err(_)) => {
                                if let Some(tx) = trace {
                                    let _ = tx.send(
                                        "HTTP-Proxy: Nutzer hat die Anfrage abgebrochen oder nicht rechtzeitig entschieden — kein Upstream-Call."
                                            .to_owned(),
                                    );
                                }
                                return Ok(text_response(
                                    StatusCode::FORBIDDEN,
                                    "ADI: Anfrage abgebrochen (sensible Inhalte — keine Weiterleitung zum Zielhost).",
                                ));
                            }
                        }
                    }
                } else if let Some(tx) = trace {
                    let _ = tx.send(
                        "HTTP-Proxy: sensible Inhalte, aber keine Nutzerentscheidung verdrahtet — Weiterleitung (CLI/ohne UI)."
                            .to_owned(),
                    );
                }
            }
        }

        info!(
            method = %method,
            path = %pq,
            host = host.clone().unwrap_or_else(|| "<unknown>".to_owned()),
            inspected = should_inspect,
            "forwarding request",
        );

        match self.client.request(request).await {
            Ok(response) => {
                if host_tracked {
                    if let Some(tx) = &self.config.trace_tx {
                        let status = response.status();
                        let cl = response
                            .headers()
                            .get(CONTENT_LENGTH)
                            .and_then(|v| v.to_str().ok());
                        let _ = tx.send(format!(
                            "← {method} {pq} status={status} content-length={cl:?}"
                        ));
                    }
                }
                Ok(response.map(incoming_to_boxed_body))
            }
            Err(err) => {
                error!("forwarding failed: {err:#}");
                if host_tracked {
                    if let Some(tx) = &self.config.trace_tx {
                        let _ = tx.send(format!("← {method} {pq} upstream error: {err:#}"));
                    }
                }
                Ok(text_response(
                    StatusCode::BAD_GATEWAY,
                    "upstream forwarding failed",
                ))
            }
        }
    }

    async fn handle_connect(self: Arc<Self>, req: Request<Incoming>) -> Response<ProxyBody> {
        let authority = if let Some(auth) = req.uri().authority() {
            auth.clone()
        } else {
            return text_response(StatusCode::BAD_REQUEST, "CONNECT without authority");
        };

        let host = authority.host().to_owned();
        let port = authority.port_u16().unwrap_or(443);
        let target = format!("{host}:{port}");
        let is_ai_host = self.config.endpoints.read().await.host_matches(&host);
        let is_websocket_host = host.starts_with("ws.") || host.starts_with("wss.");
        let mitm_on = self
            .config
            .https_mitm_enabled
            .load(Ordering::Relaxed)
            && self.config.mitm_tls.is_some();
        let do_mitm = mitm_on && is_ai_host && !is_websocket_host && port == 443;

        debug!(
            host = %host,
            is_ai_host,
            is_websocket_host,
            mitm_on,
            do_mitm,
            "received CONNECT"
        );

        if let Some(tx) = &self.config.trace_tx {
            let mitm_active = if do_mitm {
                "MITM aktiv (TLS wird an ADI beendet)"
            } else if is_websocket_host && is_ai_host {
                "WebSocket-Tunnel (Ende-zu-Ende, Browser-TLS)"
            } else if !mitm_on {
                "MITM aus (Ende-zu-Ende-Tunnel)"
            } else if !is_ai_host {
                "Host nicht in Endpunktliste"
            } else {
                "Port != 443, kein MITM"
            };
            let _ = tx.send(format!(
                "CONNECT {host}:{port} (überwacht: {}; {mitm_active})",
                if is_ai_host { "ja" } else { "nein" }
            ));
        }
        info!(
            host = %host,
            port,
            tracked = is_ai_host,
            mitm = do_mitm,
            "adi proxy: CONNECT"
        );

        if do_mitm {
            let mitm = self.config.mitm_tls.clone().expect("mitm_tls when do_mitm");
            let proxy = Arc::clone(&self);
            tokio::spawn(async move {
                match hyper::upgrade::on(req).await {
                    Ok(upgraded) => {
                        if let Err(err) = proxy.serve_mitm(upgraded, &host, mitm).await {
                            warn!("MITM error for {host}: {err:#}");
                        }
                    }
                    Err(err) => warn!("upgrade error for {target}: {err:#}"),
                }
            });
            return empty_response(StatusCode::OK);
        }

        let trace_tx = self.config.trace_tx.clone();
        let is_ws = is_websocket_host;
        let tunnel_start = std::time::Instant::now();
        tokio::spawn(async move {
            match hyper::upgrade::on(req).await {
                Ok(upgraded) => {
                    if is_ws {
                        info!(target = %target, "WebSocket tunnel established");
                        if let Some(tx) = &trace_tx {
                            let _ = tx.send(format!("TUNNEL ⇅ {target} — WebSocket-Tunnel aktiv"));
                        }
                    }
                    match tunnel(upgraded, &target).await {
                        Ok((c2s, s2c)) => {
                            let dur_ms = tunnel_start.elapsed().as_millis();
                            if is_ws {
                                info!(
                                    target = %target,
                                    client_to_server = c2s,
                                    server_to_client = s2c,
                                    duration_ms = dur_ms,
                                    "WebSocket tunnel closed cleanly"
                                );
                                if let Some(tx) = &trace_tx {
                                    let _ = tx.send(format!(
                                        "TUNNEL ✕ {target} — WebSocket-Tunnel beendet (sauber) nach {dur_ms}ms: Browser→Server {c2s}B, Server→Browser {s2c}B"
                                    ));
                                }
                            }
                        }
                        Err(err) => {
                            let dur_ms = tunnel_start.elapsed().as_millis();
                            if tunnel_error_is_benign_close(&err) {
                                debug!("tunnel end for {target} after {dur_ms}ms: {err:#}");
                                if is_ws {
                                    if let Some(tx) = &trace_tx {
                                        let _ = tx.send(format!(
                                            "TUNNEL ✕ {target} — WebSocket-Tunnel beendet nach {dur_ms}ms (gutartiger Abschluss: {err:#})"
                                        ));
                                    }
                                }
                            } else {
                                warn!("tunnel error for {target} after {dur_ms}ms: {err:#}");
                                if let Some(tx) = &trace_tx {
                                    let _ = tx.send(format!("TUNNEL ✕ {target} — Fehler nach {dur_ms}ms: {err:#}"));
                                }
                            }
                        }
                    }
                }
                Err(err) => {
                    warn!("upgrade error for {target}: {err:#}");
                    if let Some(tx) = &trace_tx {
                        let _ = tx.send(format!("TUNNEL ✕ {target} — Upgrade-Fehler: {err:#}"));
                    }
                }
            }
        });

        empty_response(StatusCode::OK)
    }

    async fn serve_mitm(
        self: Arc<Self>,
        upgraded: Upgraded,
        host: &str,
        mitm: Arc<MitmTlsState>,
    ) -> anyhow::Result<()> {
        let is_ws_host = host.starts_with("ws.") || host.starts_with("wss.");
        let server_cfg = mitm.tls_config_for_host(host, is_ws_host)?;
        let acceptor = TlsAcceptor::from(server_cfg);
        let io = TokioIo::new(upgraded);
        let tls_in = match acceptor.accept(io).await {
            Ok(tls) => {
                if let Some(tx) = &self.config.trace_tx {
                    let _ = tx.send(format!(
                        "MITM: Client-TLS zu {host} OK — Browser hat das ADI-Zertifikat akzeptiert; HTTP-Anfragen sind jetzt im Klartext sichtbar."
                    ));
                }
                tls
            }
            Err(err) => {
                warn!(host = %host, "MITM client TLS handshake failed: {err:#}");
                if let Some(tx) = &self.config.trace_tx {
                    let ca_path = self
                        .config
                        .ca_pem_path_hint
                        .as_deref()
                        .unwrap_or("(Pfad siehe App-Protokoll: ADI-CA-PEM)");
                    let _ = tx.send(format!(
                        "MITM: Client-TLS zu {host} FEHLGESCHLAGEN: {err:#}. \
                        Tipp: ADI-CA importieren und SSL-Vertrauen setzen — Schlüsselbund → „ADI Local CA“ → Vertrauen → SSL → „Immer vertrauen“. \
                        CA-Datei: {ca_path}. Firefox: Zertifikat separat unter about:preferences#privacy importieren."
                    ));
                }
                return Err(anyhow!(
                    "TLS handshake with client (SNI ~ {host}): {err:#}"
                ));
            }
        };

        let proxy = Arc::clone(&self);
        let host_owned = host.to_owned();
        let service = service_fn(move |req| {
            let p = Arc::clone(&proxy);
            let h = host_owned.clone();
            async move { p.handle_mitm_https_request(req, h).await }
        });

        let mut mitm_builder = AutoBuilder::new(TokioExecutor::new());
        mitm_builder
            .http1()
            .max_headers(MITM_HTTP1_MAX_HEADERS)
            .max_buf_size(MITM_HTTP1_MAX_BUF_SIZE);
        mitm_builder
            .http2()
            .max_header_list_size(MITM_HTTP2_MAX_HEADER_LIST_SIZE);
        mitm_builder
            .serve_connection_with_upgrades(TokioIo::new(tls_in), service)
            .await
            .map_err(|e| anyhow!("MITM inner HTTP connection: {e}"))?;
        Ok(())
    }

    async fn handle_mitm_websocket_upgrade(
        self: Arc<Self>,
        mut req: Request<Incoming>,
        host: &str,
        pq: &str,
    ) -> Result<Response<ProxyBody>, Infallible> {
        if let Some(tx) = &self.config.trace_tx {
            let _ = tx.send(format!(
                "MITM ⇅ WebSocket-Upgrade: wss://{host}{pq} — Bridge wird aufgebaut …"
            ));
        }

        let browser_upgrade = hyper::upgrade::on(&mut req);

        let upstream_req = normalize_mitm_https_request(
            req.map(incoming_to_boxed_body),
            host,
        );

        let upstream_resp = match self.ws_https_client.request(upstream_req).await {
            Ok(resp) => resp,
            Err(err) => {
                warn!("WebSocket upstream request failed for {host}: {err:#}");
                if let Some(tx) = &self.config.trace_tx {
                    let _ = tx.send(format!(
                        "MITM ⇅ WebSocket: Upstream-Fehler für {host}: {err:#}"
                    ));
                }
                return Ok(text_response(
                    StatusCode::BAD_GATEWAY,
                    "WebSocket upstream connection failed",
                ));
            }
        };

        if upstream_resp.status() != StatusCode::SWITCHING_PROTOCOLS {
            if let Some(tx) = &self.config.trace_tx {
                let _ = tx.send(format!(
                    "MITM ⇅ WebSocket: Upstream hat Upgrade abgelehnt ({})",
                    upstream_resp.status()
                ));
            }
            return Ok(upstream_resp.map(incoming_to_boxed_body));
        }

        let mut browser_resp = Response::new(full_body(Bytes::new()));
        *browser_resp.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
        for (key, value) in upstream_resp.headers() {
            browser_resp.headers_mut().insert(key.clone(), value.clone());
        }

        let trace_tx = self.config.trace_tx.clone();
        let host_owned = host.to_owned();

        tokio::spawn(async move {
            let (upstream_io, browser_io) = tokio::join!(
                hyper::upgrade::on(upstream_resp),
                browser_upgrade,
            );
            match (upstream_io, browser_io) {
                (Ok(upstream), Ok(browser)) => {
                    if let Some(tx) = &trace_tx {
                        let _ = tx.send(format!(
                            "MITM ⇅ WebSocket-Bridge aktiv: wss://{host_owned} — Daten fließen bidirektional."
                        ));
                    }
                    let mut up = TokioIo::new(upstream);
                    let mut br = TokioIo::new(browser);
                    match tokio::io::copy_bidirectional(&mut br, &mut up).await {
                        Ok((client_to_server, server_to_client)) => {
                            if let Some(tx) = &trace_tx {
                                let _ = tx.send(format!(
                                    "MITM ⇅ WebSocket-Bridge beendet: wss://{host_owned} — Browser→Server {client_to_server}B, Server→Browser {server_to_client}B"
                                ));
                            }
                        }
                        Err(err) => {
                            if let Some(tx) = &trace_tx {
                                let _ = tx.send(format!(
                                    "MITM ⇅ WebSocket-Bridge Fehler: wss://{host_owned} — {err:#}"
                                ));
                            }
                        }
                    }
                }
                (Err(err), _) => {
                    warn!("WebSocket upstream upgrade failed for {host_owned}: {err:#}");
                    if let Some(tx) = &trace_tx {
                        let _ = tx.send(format!(
                            "MITM ⇅ WebSocket: Upstream-Upgrade fehlgeschlagen für {host_owned}: {err:#}"
                        ));
                    }
                }
                (_, Err(err)) => {
                    warn!("WebSocket browser upgrade failed for {host_owned}: {err:#}");
                    if let Some(tx) = &trace_tx {
                        let _ = tx.send(format!(
                            "MITM ⇅ WebSocket: Browser-Upgrade fehlgeschlagen für {host_owned}: {err:#}"
                        ));
                    }
                }
            }
        });

        Ok(browser_resp)
    }

    async fn handle_mitm_https_request(
        self: Arc<Self>,
        req: Request<Incoming>,
        connect_host: String,
    ) -> Result<Response<ProxyBody>, Infallible> {
        if req.method() == Method::GET && req.uri().path() == "/__adi/health" {
            return Ok(text_response(StatusCode::OK, "ok"));
        }

        let host = extract_host(req.headers().get(HOST), req.uri())
            .unwrap_or_else(|| connect_host.to_ascii_lowercase());
        let method = req.method().clone();
        let pq = req
            .uri()
            .path_and_query()
            .map(|p| p.as_str())
            .unwrap_or("/")
            .to_owned();

        let host_tracked = self.config.endpoints.read().await.host_matches(&host);

        let is_ws_upgrade = req
            .headers()
            .get("upgrade")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));

        if is_ws_upgrade {
            return self.handle_mitm_websocket_upgrade(req, &host, &pq).await;
        }

        if let Some(tx) = &self.config.trace_tx {
            if host_tracked {
                let _ = tx.send(format!("MITM → {method} https://{host}{pq}"));
            } else {
                let _ = tx.send(format!(
                    "MITM {method} https://{host}{pq} (Host nicht in Endpunktliste, keine Inspektion)"
                ));
            }
        }

        let intercept_flags = self.config.intercept_targets.read().await.clone();
        let should_classify = host_tracked
            && should_classify_tracked_request(&host, &method, &pq, &intercept_flags);

        if host_tracked
            && matches!(
                method,
                Method::POST | Method::PUT | Method::PATCH
            )
            && !should_classify
        {
            if let Some(tx) = &self.config.trace_tx {
                let _ = tx.send(format!(
                    "MITM: {method} https://{host}{pq} — Deny-Pfad oder Ziel deaktiviert, Klassifikation übersprungen."
                ));
            }
        }

        let should_inspect = should_classify && !inspect_skipped_for_size(req.headers());

        if should_classify && inspect_skipped_for_size(req.headers()) {
            if let Some(tx) = &self.config.trace_tx {
                let _ = tx.send(format!(
                    "MITM skip body read {method} https://{host}{pq}: Content-Length > {} MiB",
                    MAX_INSPECTION_BYTES / 1_048_576
                ));
            }
        }

        let trace = self.config.trace_tx.as_ref();
        let (request, inspect_outcome) = if should_inspect {
            if let Some(tx) = trace {
                let _ = tx.send(format!(
                    "MITM ⚑ Inspektion: POST https://{host}{pq} — Body lesen, Prompt extrahieren, Klassifikator aufrufen …"
                ));
            }
            inspect_with_classifier(req, &self.classifier, trace).await
        } else {
            (req.map(incoming_to_boxed_body), InspectOutcome::NotInspected)
        };

        let request = normalize_mitm_https_request(request, &host);

        if let InspectOutcome::Completed(ref classified) = inspect_outcome {
            if let Some(tx) = trace {
                let _ = tx.send(format!(
                    "MITM: Klassifikation fertig — sensitive={} reason={}",
                    classified.sensitive,
                    classified.reason.chars().take(200).collect::<String>()
                ));
            }
            if classified.sensitive {
                if let (Some(broker), Some(ev_tx)) = (
                    &self.config.intercept_broker,
                    &self.config.intercept_event_tx,
                ) {
                    if let Some(tx) = trace {
                        let _ = tx.send(
                            "MITM: sensible Inhalte — warte auf Entscheidung im App-Overlay (Hauptfenster sollte sichtbar sein)."
                                .to_owned(),
                        );
                    }
                    let (event, rx) = broker
                        .begin_wait(
                            classified.reason.clone(),
                            classified.categories.clone(),
                            host.clone(),
                            method.as_str().to_owned(),
                            pq.clone(),
                        )
                        .await;
                    let decision_id = Uuid::parse_str(&event.decision_id).ok();
                    let notify_ok = ev_tx.send(event).is_ok();
                    if !notify_ok {
                        warn!("intercept_event_tx send failed — kein Overlay; Request wird durchgereicht (fail-open).");
                        if let Some(id) = decision_id {
                            broker.forget(id).await;
                        }
                        drop(rx);
                    } else {
                        let wait =
                            timeout(Duration::from_secs(INTERCEPT_USER_DECISION_SECS), rx).await;
                        if let Some(id) = decision_id {
                            match &wait {
                                Ok(Ok(InterceptDecision::Forward)) => {}
                                _ => {
                                    broker.forget(id).await;
                                }
                            }
                        }
                        match wait {
                            Ok(Ok(InterceptDecision::Forward)) => {}
                            Ok(Ok(InterceptDecision::Abort)) | Err(_) | Ok(Err(_)) => {
                                if let Some(tx) = trace {
                                    let _ = tx.send(
                                        "MITM: Nutzer hat die Anfrage abgebrochen oder nicht rechtzeitig entschieden — kein Upstream-Call."
                                            .to_owned(),
                                    );
                                }
                                return Ok(text_response(
                                    StatusCode::FORBIDDEN,
                                    "ADI: Anfrage abgebrochen (sensible Inhalte — keine Weiterleitung zum Zielhost).",
                                ));
                            }
                        }
                    }
                } else if let Some(tx) = trace {
                    let _ = tx.send(
                        "MITM: Klassifikator meldet sensible Inhalte, aber keine Nutzerentscheidung verdrahtet — Anfrage wird weitergeleitet (CLI/ohne UI)."
                            .to_owned(),
                    );
                }
            }
        }

        match self.https_client.request(request).await {
            Ok(response) => {
                let status = response.status();
                if host_tracked {
                    if let Some(tx) = &self.config.trace_tx {
                        let cl = response
                            .headers()
                            .get(CONTENT_LENGTH)
                            .and_then(|v| v.to_str().ok());
                        let _ = tx.send(format!(
                            "MITM ← {method} {pq} status={status} content-length={cl:?}"
                        ));
                    }
                }

                let is_sse = host_tracked && is_sse_response(response.headers());
                let provider = if is_sse {
                    SseProvider::from_host(&host)
                } else {
                    None
                };

                if let Some(provider) = provider {
                    if let Some(tx) = &self.config.trace_tx {
                        let _ = tx.send(format!(
                            "SSE → {method} {pq} — Streaming erkannt ({provider:?}), transparente Weiterleitung + Hintergrund-Logging"
                        ));
                    }
                    let tap_tx = spawn_sse_logger(
                        provider,
                        host.clone(),
                        pq.clone(),
                        self.config.trace_tx.clone(),
                    );
                    let (parts, body) = response.into_parts();
                    let tapped = TappedBody::new(body, tap_tx);
                    let boxed: ProxyBody = http_body_util::BodyExt::boxed(
                        tapped.map_err(|e| -> BoxError { e }),
                    );
                    Ok(Response::from_parts(parts, boxed))
                } else {
                    Ok(response.map(incoming_to_boxed_body))
                }
            }
            Err(err) => {
                error!("MITM upstream failed: {err:#}");
                if host_tracked {
                    if let Some(tx) = &self.config.trace_tx {
                        let _ = tx.send(format!("MITM ← {method} {pq} upstream error: {err:#}"));
                    }
                }
                Ok(text_response(
                    StatusCode::BAD_GATEWAY,
                    "MITM upstream request failed",
                ))
            }
        }
    }
}

async fn inspect_with_classifier(
    req: Request<Incoming>,
    classifier: &TextClassifier,
    trace: Option<&mpsc::UnboundedSender<String>>,
) -> (Request<ProxyBody>, InspectOutcome) {
    let (parts, body) = req.into_parts();
    let bytes = match body.collect().await {
        Ok(collected) => collected.to_bytes(),
        Err(err) => {
            warn!("request body collection failed, forwarding empty body: {err:#}");
            Bytes::new()
        }
    };
    let payload = extract_text_for_classification(
        parts
            .headers
            .get(http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        &bytes,
    );

    if looks_like_opaque_token(&payload, &bytes) {
        if let Some(tx) = trace {
            let _ = tx.send(format!(
                "Klassifikation übersprungen — Payload sieht nach Token/Base64/PoW aus ({} Zeichen, keine natürliche Sprache)",
                payload.len()
            ));
        }
        return (
            Request::from_parts(parts, full_body(bytes)),
            InspectOutcome::NotInspected,
        );
    }

        push_trace_chunks(
            trace,
            "[Modell IN] Klassifikator-Eingabetext",
            payload.as_str(),
        );
    {
        let flat: String = payload
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let clipped: String = flat.chars().take(12_000).collect();
        classifier_log_external(&format!(
            "[klassifikator_input] zeichen={} | {clipped}",
            payload.chars().count()
        ));
    }
    if let Some(tx) = trace {
        let ct = parts
            .headers
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("(kein Content-Type)");
        let cl = parts
            .headers
            .get(CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("(kein Content-Length, z. B. HTTP/2 oder chunked)");
        let _ = tx.send(format!(
            "Inspektion: Rohbody {} Bytes · Content-Type: {} · Content-Length-Header: {}",
            bytes.len(),
            ct,
            cl
        ));
        let excerpt: String = payload
            .chars()
            .filter(|c| !c.is_control())
            .take(2000)
            .collect();
        if excerpt.is_empty() {
            let _ = tx.send(
                "Klassifikator-Eingabetext (aus Body extrahiert): (leer — ggf. falsches Content-Type oder nicht-JSON)".to_owned(),
            );
        } else {
            let _ = tx.send(format!(
                "Klassifikator-Eingabetext (gekürzt, eine Zeile): {excerpt}"
            ));
        }
    }
    let classify_deadline = classifier.classification_timeout();
    if let Some(tx) = trace {
        let _ = tx.send(format!(
            "Klassifikation: Aufruf lokales Modell · max. {}s · extrahierter Klartext {} Zeichen",
            classify_deadline.as_secs(),
            payload.chars().count()
        ));
    }
    let outcome = match timeout(
        classify_deadline,
        classifier.classify(&payload, trace),
    )
    .await
    {
        Ok(result) => {
            debug!(
                sensitive = result.sensitive,
                categories = ?result.categories,
                "classifier evaluated request",
            );
            if let Some(tx) = trace {
                let reason_short: String = result.reason.chars().take(220).collect();
                let _ = tx.send(format!(
                    "Klassifikator Ergebnis: sensitive={} categories={:?} reason={}",
                    result.sensitive,
                    result.categories,
                    reason_short
                ));
            }
            InspectOutcome::Completed(result)
        }
        Err(_) => {
            warn!(
                secs = classify_deadline.as_secs(),
                "classifier timed out, forwarding request fail-open",
            );
            if let Some(tx) = trace {
                let _ = tx.send(format!(
                    "Klassifikator: Timeout nach {}s — Anfrage wird ohne Klassifikationsergebnis weitergeleitet (fail-open). Nächste Anfrage: falls noch eine Inferenz im Hintergrund läuft, meldet der Klassifikator „besetzt“ bis diese fertig ist.",
                    classify_deadline.as_secs()
                ));
            }
            InspectOutcome::TimedOut
        }
    };
    (
        Request::from_parts(parts, full_body(bytes)),
        outcome,
    )
}

fn normalize_proxy_request(mut req: Request<ProxyBody>) -> Request<ProxyBody> {
    let host = extract_host(req.headers().get(HOST), req.uri());
    let Some(host) = host else {
        return req;
    };
    if req.uri().scheme().is_some() {
        return req;
    }
    let path_and_query = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/");
    let uri = format!("http://{host}{path_and_query}");
    if let Ok(parsed) = uri.parse::<Uri>() {
        *req.uri_mut() = parsed;
    }
    req
}

fn normalize_mitm_https_request(mut req: Request<ProxyBody>, host: &str) -> Request<ProxyBody> {
    if req.uri().scheme().is_some() {
        return req;
    }
    let path_and_query = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/");
    let uri = format!("https://{host}{path_and_query}");
    if let Ok(parsed) = uri.parse::<Uri>() {
        *req.uri_mut() = parsed;
    }
    req
}

/// Heuristic: payload is likely an opaque token (PoW, Base64 blob, CSRF) rather than
/// natural-language text that the classifier should evaluate.
///
/// Minified JSON (z. B. ChatGPT-`messages`-POSTs) hat oft fast keine Whitespaces — darf
/// nicht mit echten Token-Blobs verwechselt werden.
fn looks_like_opaque_token(payload: &str, raw_body: &Bytes) -> bool {
    if payload.len() < 200 {
        return false;
    }
    if let Ok(v) = serde_json::from_slice::<JsonValue>(raw_body) {
        if v.as_object().is_some_and(|o| {
            o.contains_key("messages")
                || o.contains_key("prompt")
                || o.contains_key("input")
                || o.contains_key("completion")
        }) {
            return false;
        }
    }
    let sample: String = payload.chars().take(2000).collect();
    let total = sample.len() as f64;
    if total == 0.0 {
        return false;
    }
    let spaces = sample.chars().filter(|c| c.is_whitespace()).count() as f64;
    let space_ratio = spaces / total;
    // Natural language typically has >10% whitespace; tokens/base64 have almost none.
    space_ratio < 0.02
}

fn extract_host(host_header: Option<&http::HeaderValue>, uri: &Uri) -> Option<String> {
    if let Some(host) = uri.host() {
        return Some(host.to_ascii_lowercase());
    }
    host_header
        .and_then(|value| value.to_str().ok())
        .map(|value| {
            value
                .split(':')
                .next()
                .unwrap_or(value)
                .trim()
                .to_ascii_lowercase()
        })
}

/// Nur bei explizit zu großem `Content-Length` wird die Inspektion übersprungen (Streaming bleibt erhalten).
/// Fehlendes `Content-Length` (HTTP/2, chunked) erlaubt — der Body wird bis zum Ende gelesen (praktisch API-klein).
fn inspect_skipped_for_size(headers: &http::HeaderMap) -> bool {
    headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .is_some_and(|len| len > MAX_INSPECTION_BYTES)
}

/// Typische Tunnel-Enden (RST, Broken pipe, EOF): keine echte Störung, nur eine Seite hat zugemacht.
fn tunnel_error_is_benign_close(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        cause.downcast_ref::<std::io::Error>().is_some_and(|e| {
            matches!(
                e.kind(),
                ErrorKind::ConnectionReset
                    | ErrorKind::ConnectionAborted
                    | ErrorKind::BrokenPipe
                    | ErrorKind::UnexpectedEof
            )
        })
    })
}

async fn tunnel(upgraded: Upgraded, target: &str) -> anyhow::Result<(u64, u64)> {
    let mut upgraded = TokioIo::new(upgraded);
    let start = std::time::Instant::now();
    let mut server = TcpStream::connect(target)
        .await
        .with_context(|| format!("failed to connect tunnel target {target}"))?;
    let connect_ms = start.elapsed().as_millis();
    debug!(target = %target, connect_ms, "tunnel TCP connected to upstream");
    let (client_to_server, server_to_client) = tokio::io::copy_bidirectional(&mut upgraded, &mut server)
        .await
        .map_err(|err| anyhow!("copy_bidirectional failed: {err}"))?;
    let total_ms = start.elapsed().as_millis();
    debug!(
        target = %target,
        client_to_server,
        server_to_client,
        total_ms,
        "tunnel finished"
    );
    Ok((client_to_server, server_to_client))
}

fn incoming_to_boxed_body(body: Incoming) -> ProxyBody {
    body.map_err(|err| -> BoxError { Box::new(err) }).boxed()
}

fn full_body(bytes: Bytes) -> ProxyBody {
    Full::new(bytes)
        .map_err(|never| -> BoxError { match never {} })
        .boxed()
}

fn empty_response(status: StatusCode) -> Response<ProxyBody> {
    let mut response = Response::new(full_body(Bytes::new()));
    *response.status_mut() = status;
    response
}

fn text_response(status: StatusCode, msg: &str) -> Response<ProxyBody> {
    let mut response = Response::new(full_body(Bytes::from(msg.to_owned())));
    *response.status_mut() = status;
    response
}

#[cfg(test)]
mod opaque_token_tests {
    use bytes::Bytes;

    use super::looks_like_opaque_token;

    #[test]
    fn minified_chat_json_with_messages_not_opaque() {
        let user_text = "a".repeat(250);
        let json = format!(
            r#"{{"model":"gpt-4","messages":[{{"author":{{"role":"user"}},"content":{{"parts":["{user_text}"]}}}}]}}"#,
        );
        let bytes = Bytes::from(json.clone());
        assert!(!looks_like_opaque_token(&json, &bytes));
    }

    #[test]
    fn long_base64_like_blob_still_opaque() {
        let blob: String = (0..300).map(|_| "x").collect();
        let bytes = Bytes::from(blob.clone());
        assert!(looks_like_opaque_token(&blob, &bytes));
    }
}
