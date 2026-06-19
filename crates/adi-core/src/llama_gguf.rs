//! Lokale GGUF-Inferenz mit llama.cpp (über `llama-cpp-2`).

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use encoding_rs::UTF_8;
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{AddBos, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::LlamaToken;
use serde_json::Value;
use tokio::sync::mpsc;
use tracing::{info, warn};

use crate::classification::ClassificationResult;
use crate::classifier_telemetry::{
    classifier_log_external, classifier_log_file_hint_once, classifier_telemetry_idle,
    classifier_telemetry_log_path, classifier_telemetry_set,
};
use crate::payload::strip_nul_bytes;
use crate::trace_chunks::push_trace_chunks;

const N_CTX: u32 = 4096;
const N_GEN_MAX: u32 = 384;
const USER_TEXT_MAX_CHARS: usize = 12_000;

static LLAMA_BACKEND: OnceLock<Mutex<Option<LlamaBackend>>> = OnceLock::new();

fn emit_llama(trace: Option<&mpsc::UnboundedSender<String>>, phase: &str, detail: &str, step: u32) {
    classifier_telemetry_set(true, phase, detail, step);
    if let Some(tx) = trace {
        let _ = tx.send(format!("Llama ({phase}): {detail}"));
    }
}

struct ClassifyTelemetryGuard;

impl Drop for ClassifyTelemetryGuard {
    fn drop(&mut self) {
        classifier_telemetry_idle();
    }
}

fn backend_cell() -> &'static Mutex<Option<LlamaBackend>> {
    LLAMA_BACKEND.get_or_init(|| Mutex::new(None))
}

fn ensure_backend_locked(slot: &mut Option<LlamaBackend>) -> Result<(), String> {
    if slot.is_some() {
        return Ok(());
    }
    let mut b = LlamaBackend::init().map_err(|e| e.to_string())?;
    b.void_logs();
    *slot = Some(b);
    Ok(())
}

fn extract_json_object(raw: &str) -> Option<&str> {
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    if end >= start {
        Some(&raw[start..=end])
    } else {
        None
    }
}

fn parse_sensitive_loose(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "true" | "1" | "yes" | "ja" | "on"
        ),
        Some(Value::Number(n)) => n.as_i64().is_some_and(|i| i != 0) || n.as_f64().is_some_and(|f| f != 0.0),
        _ => false,
    }
}

/// Extrahiert das erste `{…}`-Objekt und parst es toleranter als striktes `bool`-Serde (Modell sagt oft `"false"` als String).
fn try_parse_llm_classification(raw: &str) -> Result<ClassificationResult, String> {
    let slice = extract_json_object(raw).ok_or_else(|| {
        "kein JSON-Objekt (geschweifte Klammern) in der Modellantwort gefunden".to_owned()
    })?;
    let root: Value = serde_json::from_str(slice).map_err(|e| e.to_string())?;
    let obj = root
        .as_object()
        .ok_or_else(|| "JSON-Root ist kein Objekt".to_owned())?;

    let sensitive = parse_sensitive_loose(obj.get("sensitive"));

    let categories = obj
        .get("categories")
        .map(|c| match c {
            Value::Array(items) => items
                .iter()
                .filter_map(|x| x.as_str().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()))
                .collect(),
            Value::String(s) if !s.trim().is_empty() => vec![s.trim().to_owned()],
            _ => Vec::new(),
        })
        .unwrap_or_default();

    let reason = obj
        .get("reason")
        .map(|v| match v {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            v => v.to_string(),
        })
        .unwrap_or_default();

    let anonymised = obj
        .get("anonymised")
        .or_else(|| obj.get("anonymized"))
        .map(|v| match v {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            v => v.to_string(),
        })
        .unwrap_or_default();

    Ok(ClassificationResult {
        sensitive,
        categories,
        reason,
        anonymised,
    })
}

fn truncate_chars(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push_str(&format!("\n[… {n} Zeichen gesamt, hier gekürzt auf {max} …]"));
    out
}

fn build_prompt(user_text: &str) -> String {
    let mut t = strip_nul_bytes(user_text);
    if t.chars().count() > USER_TEXT_MAX_CHARS {
        let take = USER_TEXT_MAX_CHARS;
        t = t.chars().take(take).collect::<String>();
        t.push_str("\n[… gekürzt …]");
    }
    format!(
        r#"Du bist ein Datenschutz-Assistent. Analysiere den folgenden Text (Inhalt einer Nachricht an einen KI-Dienst hinter einem Proxy).

Antworte NUR mit einem einzigen JSON-Objekt (kein Markdown, kein Code-Block, kein Fließtext davor oder danach). Exakt diese Schlüssel:
{{"sensitive":true oder false,"categories":["…"],"reason":"kurze Begründung","anonymised":""}}

Regeln:
- "categories": nur sinnvolle Einträge wenn sensitive true, sonst leeres Array.
- "anonymised": wenn du eine minimale Redaktion vorschlagen willst, sonst leerer String.

Text:
---
{t}
---
"#,
        t = t
    )
}

fn run_completion(
    model: &LlamaModel,
    backend: &LlamaBackend,
    prompt: &str,
    trace: Option<&mpsc::UnboundedSender<String>>,
) -> Result<String, String> {
    let ctx_params = LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(N_CTX))
        .with_n_batch(512);
    let mut ctx = model
        .new_context(backend, ctx_params)
        .map_err(|e| format!("llama context: {e}"))?;
    ctx.clear_kv_cache();

    if prompt.as_bytes().contains(&0) {
        if let Some(tx) = trace {
            let _ = tx.send(
                "Klassifikator: NUL-Bytes (\\0) im Prompt entfernt — llama tokenize akzeptiert sie nicht."
                    .to_owned(),
            );
        }
    }
    let prompt_clean = strip_nul_bytes(prompt);
    let mut prompt_tokens = model
        .str_to_token(&prompt_clean, AddBos::Always)
        .map_err(|e| format!("tokenize: {e}"))?;

    let max_prompt_tokens = (N_CTX - N_GEN_MAX - 64) as usize;
    if prompt_tokens.len() > max_prompt_tokens {
        prompt_tokens = prompt_tokens[prompt_tokens.len() - max_prompt_tokens..].to_vec();
    }

    emit_llama(
        trace,
        "tokenize",
        &format!(
            "{} Prompt-Tokens (nach Kürzung), chunked encode n_batch={}",
            prompt_tokens.len(),
            ctx.n_batch()
        ),
        0,
    );

    // llama_decode verlangt: höchstens `n_batch` Tokens pro Aufruf — sonst ggml_abort (kein Rust-Panic).
    let n_batch = usize::try_from(ctx.n_batch()).unwrap_or(512).max(1);
    let prompt_len = prompt_tokens.len();
    let total_chunks = prompt_len.div_ceil(n_batch);
    let mut pos = 0usize;
    let mut chunk_idx = 0usize;
    while pos < prompt_len {
        let chunk_end = (pos + n_batch).min(prompt_len);
        let chunk = &prompt_tokens[pos..chunk_end];
        let mut batch = LlamaBatch::new(chunk.len().saturating_add(8), 1);
        for (i, tok) in chunk.iter().enumerate() {
            let global_ix = pos + i;
            let is_last_prompt_token = global_ix + 1 == prompt_len;
            let p = i32::try_from(global_ix).map_err(|_| "Prompt-Position overflow".to_string())?;
            batch
                .add(*tok, p, &[0], is_last_prompt_token)
                .map_err(|e| format!("batch add prompt @{}: {e}", global_ix))?;
        }
        ctx.decode(&mut batch).map_err(|e| {
            format!(
                "decode prompt (Tokens {}..{}, n_batch={n_batch}): {e}",
                pos, chunk_end
            )
        })?;
        chunk_idx += 1;
        let noisy = total_chunks > 12;
        let report = !noisy
            || chunk_end == prompt_len
            || chunk_idx == 1
            || chunk_idx % 2 == 0;
        if report {
            emit_llama(
                trace,
                "prompt_encode",
                &format!(
                    "Prompt-Encode {chunk_end}/{prompt_len} Tokens (Chunk {chunk_idx}/{total_chunks})"
                ),
                chunk_idx as u32,
            );
        }
        pos = chunk_end;
    }

    emit_llama(
        trace,
        "generate",
        &format!("Prompt fertig, max {N_GEN_MAX} decode-Schritte"),
        0,
    );

    let mut n_past = i32::try_from(prompt_tokens.len()).map_err(|_| "prompt too long".to_string())?;
    let mut sampler = LlamaSampler::chain_simple([LlamaSampler::greedy()]);
    let mut piece_decoder = UTF_8.new_decoder();
    let mut generated = String::new();

    for gen_i in 0..N_GEN_MAX {
        let token: LlamaToken = sampler.sample(&ctx, -1);
        if model.is_eog_token(token) {
            emit_llama(
                trace,
                "eog",
                &format!("End-of-Generation nach {gen_i} Ausgabe-Schritten"),
                gen_i,
            );
            break;
        }
        sampler.accept(token);
        let piece = model
            .token_to_piece(token, &mut piece_decoder, false, None)
            .unwrap_or_default();
        generated.push_str(&piece);

        if gen_i > 0 && gen_i % 28 == 0 {
            emit_llama(
                trace,
                "generate",
                &format!(
                    "Ausgabe … Schritt {gen_i}/{N_GEN_MAX} (noch kein gültiges JSON)"
                ),
                gen_i,
            );
        }

        if try_parse_llm_classification(&generated).is_ok() {
            emit_llama(
                trace,
                "json_ok",
                &format!("gültiges JSON nach {gen_i} Ausgabe-Schritten"),
                gen_i,
            );
            break;
        }

        let mut one = LlamaBatch::new(8, 1);
        one.add(token, n_past, &[0], true)
            .map_err(|e| format!("batch gen: {e}"))?;
        ctx.decode(&mut one).map_err(|e| format!("decode gen: {e}"))?;
        n_past = n_past.saturating_add(1);
    }

    emit_llama(
        trace,
        "infer_done",
        &format!(
            "Inferenz beendet — {} Zeichen Rohausgabe (wird geparst)",
            generated.chars().count()
        ),
        0,
    );

    Ok(generated)
}

/// Lädt ein GGUF-Modell einmal und führt Klassifikation synchron aus (wird vom Aufrufer per `spawn_blocking` gekapselt).
#[derive(Debug)]
pub struct LlamaGgufClassifier {
    path: PathBuf,
    model_cache: Mutex<Option<Arc<LlamaModel>>>,
    infer_lock: Mutex<()>,
}

impl LlamaGgufClassifier {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            model_cache: Mutex::new(None),
            infer_lock: Mutex::new(()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn classify_blocking(
        &self,
        payload_text: &str,
        trace: Option<&mpsc::UnboundedSender<String>>,
    ) -> ClassificationResult {
        // `tokio::timeout` bricht nur die Wartefront ab — die `spawn_blocking`-Inferenz kann noch
        // laufen und hält sonst `infer_lock` endlos: Folgeanfragen würden hängen. `try_lock`:
        // bei Besetzt sofort fail-open statt Minuten warten.
        let _infer_guard = match self.infer_lock.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::WouldBlock) => {
                tracing::warn!("Llama classifier infer_lock busy — previous inference still running");
                let log_p = classifier_telemetry_log_path();
                classifier_log_external(&format!(
                    "infer_lock WouldBlock — andere Inferenz aktiv. Live-Status: App-Diagnose »classifierTelemetry« oder tail -f {}",
                    log_p.display()
                ));
                if let Some(tx) = trace {
                    let _ = tx.send(format!(
                        "Klassifikator: gesperrt — eine andere Llama-Inferenz läuft noch. Du musst nichts in den Einstellungen ändern: HTTPS wird weiter durchgereicht (fail-open). Live-Status: Übersicht (Diagnose) »GGUF-Laufzeit« oder: tail -f {}",
                        log_p.display()
                    ));
                }
                return ClassificationResult {
                    sensitive: false,
                    categories: Vec::new(),
                    reason: "Klassifikator: besetzt — vorherige Inferenz läuft noch (fail-open).".to_owned(),
                    anonymised: String::new(),
                };
            }
            Err(std::sync::TryLockError::Poisoned(_)) => {
                return ClassificationResult {
                    sensitive: false,
                    categories: Vec::new(),
                    reason: "Klassifikator: Mutex poisoned (fail-open).".to_owned(),
                    anonymised: String::new(),
                };
            }
        };

        let _tel_guard = ClassifyTelemetryGuard;
        classifier_log_file_hint_once();
        classifier_telemetry_set(true, "init", "Backend / GGUF-Session werden vorbereitet …", 0);

        let backend_slot = backend_cell();
        let mut backend_guard = match backend_slot.lock() {
            Ok(g) => g,
            Err(_) => {
                return ClassificationResult {
                    sensitive: false,
                    categories: Vec::new(),
                    reason: "Llama-Backend: Mutex poisoned (fail-open).".to_owned(),
                    anonymised: String::new(),
                };
            }
        };

        if let Err(e) = ensure_backend_locked(&mut backend_guard) {
            return ClassificationResult {
                sensitive: false,
                categories: Vec::new(),
                reason: format!("Llama-Backend nicht initialisiert: {e}"),
                anonymised: String::new(),
            };
        }

        let backend = match backend_guard.as_ref() {
            Some(b) => b,
            None => {
                return ClassificationResult {
                    sensitive: false,
                    categories: Vec::new(),
                    reason: "Llama-Backend intern fehlend nach Initialisierung (fail-open).".to_owned(),
                    anonymised: String::new(),
                };
            }
        };

        let model = {
            let mut cache = match self.model_cache.lock() {
                Ok(c) => c,
                Err(_) => {
                    return ClassificationResult {
                        sensitive: false,
                        categories: Vec::new(),
                        reason: "Modell-Cache: Mutex poisoned (fail-open).".to_owned(),
                        anonymised: String::new(),
                    };
                }
            };
            if let Some(m) = cache.as_ref() {
                Arc::clone(m)
            } else {
                let params = LlamaModelParams::default();
                let loaded = match LlamaModel::load_from_file(backend, &self.path, &params) {
                    Ok(m) => Arc::new(m),
                    Err(e) => {
                        return ClassificationResult {
                            sensitive: false,
                            categories: Vec::new(),
                            reason: format!("GGUF konnte nicht geladen werden: {e}"),
                            anonymised: String::new(),
                        };
                    }
                };
                *cache = Some(Arc::clone(&loaded));
                loaded
            }
        };

        let prompt = build_prompt(payload_text);
        if let Some(tx) = trace {
            let _ = tx.send(format!(
                "[Modell IN] Prompt {} Zeichen (inkl. Anweisung), wird an llama.cpp übergeben …",
                prompt.chars().count()
            ));
        }
        push_trace_chunks(
            trace,
            "[Modell IN] Vollständiger Prompt",
            prompt.as_str(),
        );
        let raw = match run_completion(model.as_ref(), backend, &prompt, trace) {
            Ok(s) => s,
            Err(e) => {
                classifier_telemetry_set(true, "error", &format!("Inferenz: {e}"), 0);
                return ClassificationResult {
                    sensitive: false,
                    categories: Vec::new(),
                    reason: format!("Inferenz fehlgeschlagen: {e}"),
                    anonymised: String::new(),
                };
            }
        };

        classifier_telemetry_set(true, "parse", "JSON aus Modell-Antwort prüfen …", 0);
        if let Some(tx) = trace {
            let _ = tx.send("Klassifikator: Parse-Phase — prüfe JSON …".to_owned());
        }

        push_trace_chunks(trace, "[Modell OUT] Rohausgabe", raw.as_str());

        let extracted_block = extract_json_object(&raw).map(str::to_owned);
        if let Some(ref block) = extracted_block {
            let preview = truncate_chars(block, 4000);
            if let Some(tx) = trace {
                let _ = tx.send(format!(
                    "Klassifikator — extrahierter JSON-Block (Modell, max. 4000 Zeichen):\n{preview}"
                ));
            }
            info!(
                target: "adi_classifier_json",
                chars = block.len(),
                "Klassifikator: extrahierter JSON-Block (Vorschau im App-Log / Trace)"
            );
        } else if let Some(tx) = trace {
            let _ = tx.send(format!(
                "Klassifikator — kein {{…}}-Objekt in der Rohausgabe (gekürzt):\n{}",
                truncate_chars(&raw, 1200)
            ));
        }

        match try_parse_llm_classification(&raw) {
            Ok(parsed) => {
                let pretty = serde_json::to_string_pretty(&parsed).unwrap_or_else(|e| {
                    format!("{{ \"error\": \"Konnte Ergebnis nicht serialisieren: {e}\" }}")
                });
                info!(
                    target: "adi_classifier_json",
                    sensitive = parsed.sensitive,
                    categories = ?parsed.categories,
                    "Klassifikator: gültiges JSON — Ergebnis\n{pretty}"
                );
                if let Some(tx) = trace {
                    let _ = tx.send("Klassifikator — gültiges JSON, geparstes Ergebnis:".to_owned());
                }
                push_trace_chunks(trace, "[Modell OUT] Geparstes JSON", &pretty);
                classifier_log_external(&format!(
                    "[ergebnis] sensitive={} categories={:?} reason={}",
                    parsed.sensitive,
                    parsed.categories,
                    truncate_chars(&parsed.reason, 220)
                ));
                classifier_log_external(&format!(
                    "[ergebnis_json] {}",
                    pretty.chars().take(3500).collect::<String>()
                ));
                classifier_telemetry_set(
                    true,
                    "ergebnis",
                    &format!(
                        "sensitive={} categories={:?}",
                        parsed.sensitive, parsed.categories
                    ),
                    0,
                );
                return parsed;
            }
            Err(parse_err) => {
                warn!(
                    target: "adi_classifier_json",
                    error = %parse_err,
                    "Klassifikator: JSON-Parse fehlgeschlagen (fail-open)"
                );
                classifier_log_external(&format!(
                    "[parse_fehler] {parse_err} | roh_gekuerzt={}",
                    truncate_chars(&raw, 800)
                ));
                if let Some(tx) = trace {
                    let _ = tx.send(format!(
                        "Klassifikator — JSON-Parse fehlgeschlagen: {parse_err}"
                    ));
                }
            }
        }

        ClassificationResult {
            sensitive: false,
            categories: Vec::new(),
            reason: format!(
                "Modell-Antwort enthielt kein gültiges JSON (fail-open). Parse: siehe Log. Rohtext (gekürzt): {}",
                raw.chars().take(400).collect::<String>()
            ),
            anonymised: String::new(),
        }
    }
}
