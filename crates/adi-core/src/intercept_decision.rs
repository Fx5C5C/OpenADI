//! Nutzerentscheidung bei sensibler Klassifikation (MITM): Proxy wartet, UI löst per `resolve` frei.
use std::collections::HashMap;
use std::sync::Arc;

use serde::Serialize;
use tokio::sync::{Mutex, oneshot};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterceptDecision {
    /// Original-Anfrage an den Upstream-Host senden.
    Forward,
    /// Kein Upstream-Call; dem Client eine klare Fehlerantwort liefern.
    Abort,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InterceptDetectionEvent {
    pub decision_id: String,
    pub reason: String,
    pub categories: Vec<String>,
    pub host: String,
    pub method: String,
    pub path: String,
}

pub struct InterceptDecisionBroker {
    pending: Mutex<HashMap<Uuid, oneshot::Sender<InterceptDecision>>>,
}

impl InterceptDecisionBroker {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            pending: Mutex::new(HashMap::new()),
        })
    }

    /// Registriert die Warteposition und liefert Event + Receiver für die Nutzerwahl.
    pub async fn begin_wait(
        &self,
        reason: String,
        categories: Vec<String>,
        host: String,
        method: String,
        path: String,
    ) -> (InterceptDetectionEvent, oneshot::Receiver<InterceptDecision>) {
        let id = Uuid::new_v4();
        let (tx, rx) = oneshot::channel();
        {
            let mut g = self.pending.lock().await;
            g.insert(id, tx);
        }
        let event = InterceptDetectionEvent {
            decision_id: id.to_string(),
            reason,
            categories,
            host,
            method,
            path,
        };
        (event, rx)
    }

    /// Entfernt einen Eintrag (z. B. nach Timeout), ohne Entscheidung zu senden.
    pub async fn forget(&self, id: Uuid) {
        let mut g = self.pending.lock().await;
        g.remove(&id);
    }

    pub async fn resolve(&self, id: Uuid, decision: InterceptDecision) -> bool {
        let tx = {
            let mut g = self.pending.lock().await;
            g.remove(&id)
        };
        if let Some(tx) = tx {
            tx.send(decision).is_ok()
        } else {
            false
        }
    }
}
