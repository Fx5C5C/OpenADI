use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;

pub use crate::classification::ClassificationResult;
use crate::llama_gguf::LlamaGgufClassifier;

#[derive(Debug, Clone, Default)]
pub struct StubClassifier;

impl StubClassifier {
    pub async fn classify(&self, _payload_text: &str) -> ClassificationResult {
        ClassificationResult {
            sensitive: false,
            categories: Vec::new(),
            reason: "No sensitive content detected by stub classifier.".to_owned(),
            anonymised: String::new(),
        }
    }
}

/// Klassifikation: Stub oder lokales GGUF über llama.cpp.
#[derive(Clone)]
pub enum TextClassifier {
    Stub(StubClassifier),
    Llama(Arc<LlamaGgufClassifier>),
}

impl TextClassifier {
    /// Wählt Llama, wenn `path` existiert, sonst Stub.
    pub fn from_optional_gguf_path(path: Option<PathBuf>) -> Self {
        if let Some(p) = path {
            if p.exists() {
                tracing::info!(path = %p.display(), "using local GGUF classifier (llama.cpp)");
                return TextClassifier::Llama(Arc::new(LlamaGgufClassifier::new(p)));
            }
            tracing::warn!(
                path = %p.display(),
                "GGUF path configured but file missing, using stub classifier",
            );
        }
        TextClassifier::Stub(StubClassifier)
    }

    pub fn classification_timeout(&self) -> Duration {
        match self {
            TextClassifier::Stub(_) => Duration::from_secs(2),
            // Länger als nötig blockiert MITM-Requests; bei Bedarf später konfigurierbar machen.
            TextClassifier::Llama(_) => Duration::from_secs(90),
        }
    }

    pub async fn classify(
        &self,
        payload_text: &str,
        trace: Option<&mpsc::UnboundedSender<String>>,
    ) -> ClassificationResult {
        match self {
            TextClassifier::Stub(s) => {
                if let Some(tx) = trace {
                    let _ = tx.send(
                        "Klassifikator (Stub): kein lokales LLM — nur Heuristik/Logik.".to_owned(),
                    );
                }
                s.classify(payload_text).await
            }
            TextClassifier::Llama(l) => {
                let inner = Arc::clone(l);
                let text = payload_text.to_owned();
                let trace_cl = trace.cloned();
                match tokio::task::spawn_blocking(move || {
                    inner.classify_blocking(&text, trace_cl.as_ref())
                })
                .await
                {
                    Ok(r) => r,
                    Err(join_err) => ClassificationResult {
                        sensitive: false,
                        categories: Vec::new(),
                        reason: format!("Klassifikator-Task fehlgeschlagen (fail-open): {join_err}"),
                        anonymised: String::new(),
                    },
                }
            }
        }
    }

    pub fn is_llama(&self) -> bool {
        matches!(self, TextClassifier::Llama(_))
    }

    pub fn gguf_path(&self) -> Option<&std::path::Path> {
        match self {
            TextClassifier::Stub(_) => None,
            TextClassifier::Llama(l) => Some(l.path()),
        }
    }
}
