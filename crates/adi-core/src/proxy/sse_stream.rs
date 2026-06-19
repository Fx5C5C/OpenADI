use bytes::Bytes;
use http_body::Frame;
use serde_json::Value;
use std::fmt;
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::sync::mpsc;
use tracing::{debug, warn};

use super::BoxError;

/// Which SSE flavour the response carries.
#[derive(Debug, Clone, Copy)]
pub enum SseProvider {
    /// OpenAI / ChatGPT: `data: {"choices":[{"delta":{"content":"..."}}]}`
    ChatGpt,
    /// Anthropic / Claude: `event: content_block_delta\ndata: {"delta":{"text":"..."}}`
    Claude,
}

impl SseProvider {
    /// Heuristic: pick provider from the request host.
    pub fn from_host(host: &str) -> Option<Self> {
        let h = host.to_ascii_lowercase();
        if h.contains("openai.com") || h.contains("chatgpt.com") {
            Some(Self::ChatGpt)
        } else if h.contains("anthropic.com") || h.contains("claude.ai") {
            Some(Self::Claude)
        } else {
            None
        }
    }
}

/// Checks whether a response looks like an SSE stream.
pub fn is_sse_response(headers: &http::HeaderMap) -> bool {
    headers
        .get(http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.contains("text/event-stream"))
}

/// Extract accumulated text tokens from a buffer of raw SSE bytes.
/// Returns extracted text fragments as a `Vec<String>`.
pub fn extract_tokens_from_sse_buffer(buf: &str, provider: SseProvider) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current_event: Option<String> = None;

    for line in buf.lines() {
        if line.starts_with("event:") {
            current_event = Some(line["event:".len()..].trim().to_owned());
            continue;
        }

        if !line.starts_with("data:") {
            if line.is_empty() {
                current_event = None;
            }
            continue;
        }

        let data = line["data:".len()..].trim();
        if data == "[DONE]" {
            break;
        }

        match provider {
            SseProvider::ChatGpt => {
                if let Some(tok) = parse_chatgpt_data(data) {
                    tokens.push(tok);
                }
            }
            SseProvider::Claude => {
                if let Some(tok) = parse_claude_data(data, current_event.as_deref()) {
                    tokens.push(tok);
                }
            }
        }
    }
    tokens
}

fn parse_chatgpt_data(data: &str) -> Option<String> {
    let v: Value = serde_json::from_str(data).ok()?;
    v.get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("delta"))
        .and_then(|d| d.get("content"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn parse_claude_data(data: &str, event_type: Option<&str>) -> Option<String> {
    let relevant = matches!(
        event_type,
        Some("completion") | Some("content_block_delta")
    );
    if !relevant && event_type.is_some() {
        return None;
    }

    let v: Value = serde_json::from_str(data).ok()?;

    if let Some(text) = v.get("completion").and_then(Value::as_str) {
        if !text.is_empty() {
            return Some(text.to_owned());
        }
    }

    if let Some(text) = v
        .get("delta")
        .and_then(|d| d.get("text"))
        .and_then(Value::as_str)
    {
        if !text.is_empty() {
            return Some(text.to_owned());
        }
    }

    None
}

/// A wrapper body that taps every frame, sending a copy of data bytes to a
/// background channel, while forwarding the frame to the downstream client
/// without any delay.
pub struct TappedBody<B> {
    inner: B,
    tap_tx: mpsc::UnboundedSender<TapEvent>,
}

pub enum TapEvent {
    Chunk(Bytes),
    Eof,
    Error(String),
}

impl<B> TappedBody<B> {
    pub fn new(inner: B, tap_tx: mpsc::UnboundedSender<TapEvent>) -> Self {
        Self { inner, tap_tx }
    }
}

impl<B> http_body::Body for TappedBody<B>
where
    B: http_body::Body<Data = Bytes> + Unpin,
    B::Error: Into<BoxError> + fmt::Display,
{
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        let this = self.get_mut();
        let inner = Pin::new(&mut this.inner);
        match inner.poll_frame(cx) {
            Poll::Ready(Some(Ok(frame))) => {
                if let Some(data) = frame.data_ref() {
                    let _ = this.tap_tx.send(TapEvent::Chunk(data.clone()));
                }
                Poll::Ready(Some(Ok(frame)))
            }
            Poll::Ready(Some(Err(err))) => {
                let _ = this.tap_tx.send(TapEvent::Error(format!("{err}")));
                Poll::Ready(Some(Err(err.into())))
            }
            Poll::Ready(None) => {
                let _ = this.tap_tx.send(TapEvent::Eof);
                Poll::Ready(None)
            }
            Poll::Pending => Poll::Pending,
        }
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> http_body::SizeHint {
        self.inner.size_hint()
    }
}

/// Spawn a background task that collects SSE chunks and logs the assembled
/// response text when the stream ends.
pub fn spawn_sse_logger(
    provider: SseProvider,
    host: String,
    path: String,
    trace_tx: Option<mpsc::UnboundedSender<String>>,
) -> mpsc::UnboundedSender<TapEvent> {
    let (tap_tx, mut tap_rx) = mpsc::unbounded_channel::<TapEvent>();

    tokio::spawn(async move {
        let mut raw_buf = String::new();
        let mut total_bytes: usize = 0;

        while let Some(event) = tap_rx.recv().await {
            match event {
                TapEvent::Chunk(bytes) => {
                    total_bytes += bytes.len();
                    if let Ok(text) = std::str::from_utf8(&bytes) {
                        raw_buf.push_str(text);
                    }
                }
                TapEvent::Error(err) => {
                    warn!(
                        host = %host,
                        path = %path,
                        "SSE stream error during logging: {err}"
                    );
                    break;
                }
                TapEvent::Eof => break,
            }
        }

        let tokens = extract_tokens_from_sse_buffer(&raw_buf, provider);
        let assembled: String = tokens.join("");
        let token_count = tokens.len();
        let char_count = assembled.chars().count();

        debug!(
            host = %host,
            path = %path,
            total_bytes,
            token_count,
            char_count,
            "SSE stream completed"
        );

        if let Some(tx) = &trace_tx {
            let _ = tx.send(format!(
                "SSE ← {host}{path} fertig: {total_bytes} Bytes, {token_count} Tokens, {char_count} Zeichen"
            ));
            if !assembled.is_empty() {
                let preview: String = assembled.chars().take(500).collect();
                let suffix = if char_count > 500 { " …" } else { "" };
                let _ = tx.send(format!(
                    "SSE ← {host}{path} Antwort-Text (gekürzt): {preview}{suffix}"
                ));
            }
        }
    });

    tap_tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chatgpt_sse_basic() {
        let input = r#"data: {"choices":[{"delta":{"content":"Hello"}}]}

data: {"choices":[{"delta":{"content":" World"}}]}

data: [DONE]

"#;
        let tokens = extract_tokens_from_sse_buffer(input, SseProvider::ChatGpt);
        assert_eq!(tokens, vec!["Hello", " World"]);
    }

    #[test]
    fn chatgpt_sse_empty_delta() {
        let input = r#"data: {"choices":[{"delta":{}}]}

data: {"choices":[{"delta":{"content":"ok"}}]}

data: [DONE]

"#;
        let tokens = extract_tokens_from_sse_buffer(input, SseProvider::ChatGpt);
        assert_eq!(tokens, vec!["ok"]);
    }

    #[test]
    fn claude_sse_content_block_delta() {
        let input = "event: content_block_delta\ndata: {\"delta\":{\"text\":\"Hi\"}}\n\nevent: content_block_delta\ndata: {\"delta\":{\"text\":\" there\"}}\n\n";
        let tokens = extract_tokens_from_sse_buffer(input, SseProvider::Claude);
        assert_eq!(tokens, vec!["Hi", " there"]);
    }

    #[test]
    fn claude_sse_completion() {
        let input = "event: completion\ndata: {\"completion\":\"Test reply\"}\n\n";
        let tokens = extract_tokens_from_sse_buffer(input, SseProvider::Claude);
        assert_eq!(tokens, vec!["Test reply"]);
    }

    #[test]
    fn provider_from_host() {
        assert!(matches!(
            SseProvider::from_host("chatgpt.com"),
            Some(SseProvider::ChatGpt)
        ));
        assert!(matches!(
            SseProvider::from_host("api.openai.com"),
            Some(SseProvider::ChatGpt)
        ));
        assert!(matches!(
            SseProvider::from_host("claude.ai"),
            Some(SseProvider::Claude)
        ));
        assert!(matches!(
            SseProvider::from_host("api.anthropic.com"),
            Some(SseProvider::Claude)
        ));
        assert!(SseProvider::from_host("google.com").is_none());
    }
}
