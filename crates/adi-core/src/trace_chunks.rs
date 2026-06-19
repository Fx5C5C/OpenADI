//! Mehrzeilige Texte in kurze Logzeilen für den Proxy-Trace (UnboundedSender) aufteilen.

use tokio::sync::mpsc;

/// Sendet `text` in mehrere Kurznachrichten (ohne Steuerzeichen, Zeilenumbruch → Leerzeichen).
pub fn push_trace_chunks(tx: Option<&mpsc::UnboundedSender<String>>, prefix: &str, text: &str) {
    let Some(tx) = tx else {
        return;
    };
    const MAX_CHARS: usize = 1700;
    /// Zu viele Chunks überlasten die UI-Event-Schleife — Rest nur kurz erwähnen.
    const MAX_CHUNKS: usize = 4;
    let cleaned: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if cleaned.is_empty() {
        let _ = tx.send(format!("{prefix} (leer)"));
        return;
    }
    let chars: Vec<char> = cleaned.chars().collect();
    let n = chars.len().div_ceil(MAX_CHARS);
    for (i, chunk) in chars.chunks(MAX_CHARS).enumerate().take(MAX_CHUNKS) {
        let line: String = chunk.iter().collect();
        let _ = tx.send(format!("{} [{}/{}]: {}", prefix, i + 1, n.max(1), line));
    }
    if n > MAX_CHUNKS {
        let _ = tx.send(format!(
            "{prefix}: … {n} Teile insgesamt, nur die ersten {MAX_CHUNKS} im Protokoll (vollständiger Text lief intern ans Modell)."
        ));
    }
}
