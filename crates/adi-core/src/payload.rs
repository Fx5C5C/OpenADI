use bytes::Bytes;
use serde_json::Value;

/// Obere Grenze für den Klartext an den Klassifikator — verhindert Minuten-Inferenz bei
/// „kompletter JSON-Body als Fallback“ (ChatGPT sendet oft riesige Konversations-JSONs).
const MAX_EXTRACT_CHARS: usize = 6_000;

/// llama.cpp `str_to_token` bricht mit „nul byte found in provided data“ ab — typisch bei Binärresten im Body.
pub(crate) fn strip_nul_bytes(s: &str) -> String {
    if !s.as_bytes().contains(&0) {
        return s.to_owned();
    }
    s.chars().filter(|&c| c != '\0').collect()
}

pub fn extract_text_for_classification(content_type: Option<&str>, raw_body: &Bytes) -> String {
    let inner = extract_text_for_classification_inner(content_type, raw_body);
    truncate_extract(strip_nul_bytes(&inner))
}

fn body_looks_like_json_object(raw_body: &[u8]) -> bool {
    raw_body
        .iter()
        .copied()
        .find(|b| !b.is_ascii_whitespace())
        .is_some_and(|b| b == b'{')
}

fn truncate_extract(s: String) -> String {
    let n = s.chars().count();
    if n <= MAX_EXTRACT_CHARS {
        return s;
    }
    let mut out: String = s.chars().take(MAX_EXTRACT_CHARS).collect();
    out.push_str(&format!(
        "\n[… Klassifikator: Text auf {MAX_EXTRACT_CHARS} von {n} Zeichen gekürzt …]"
    ));
    out
}

fn extract_text_for_classification_inner(content_type: Option<&str>, raw_body: &Bytes) -> String {
    if raw_body.is_empty() {
        return String::new();
    }

    let ct = content_type
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_default();

    let try_json = ct.contains("application/json") || body_looks_like_json_object(raw_body);
    if try_json {
        if let Some(json_text) = extract_from_json(raw_body) {
            return json_text;
        }
    }

    if ct.contains("text/")
        || ct.contains("application/x-www-form-urlencoded")
        || ct.is_empty()
    {
        return String::from_utf8_lossy(raw_body).to_string();
    }

    String::new()
}

fn is_user_message_role(role: &str) -> bool {
    role.eq_ignore_ascii_case("user")
        || role.eq_ignore_ascii_case("human")
        || role.eq_ignore_ascii_case("client")
}

fn extract_from_json(raw_body: &Bytes) -> Option<String> {
    let parsed: Value = serde_json::from_slice(raw_body).ok()?;
    let mut chunks: Vec<String> = Vec::new();

    if let Some(prompt) = parsed.get("prompt").and_then(Value::as_str) {
        chunks.push(prompt.to_owned());
    }

    if let Some(input) = parsed.get("input") {
        collect_system_or_input_text(input, &mut chunks);
    }

    if let Some(messages) = parsed.get("messages").and_then(Value::as_array) {
        let user_messages: Vec<&Value> = messages
            .iter()
            .filter(|m| {
                let role = m
                    .get("author")
                    .and_then(|a| a.get("role"))
                    .and_then(Value::as_str)
                    .or_else(|| m.get("role").and_then(Value::as_str))
                    .unwrap_or("");
                is_user_message_role(role)
            })
            .collect();

        if let Some(last_user) = user_messages.last() {
            if let Some(content) = last_user.get("content") {
                collect_content_text(content, &mut chunks);
            }
        } else {
            for message in messages {
                if let Some(content) = message.get("content") {
                    collect_content_text(content, &mut chunks);
                }
            }
        }
    }

    if chunks.is_empty() {
        if let Some(s) = extract_last_user_fallback(&parsed) {
            return Some(s);
        }
        let lossy = String::from_utf8_lossy(raw_body).to_string();
        return Some(truncate_raw_fallback(lossy));
    }

    Some(chunks.join("\n"))
}

/// Wenn `collect_content_text` nichts findet (z. B. andere Feldnamen), gezielt letzte User-Nachricht.
fn extract_last_user_fallback(parsed: &Value) -> Option<String> {
    let messages = parsed.get("messages").and_then(Value::as_array)?;
    let user_messages: Vec<&Value> = messages
        .iter()
        .filter(|m| {
            let role = m
                .get("author")
                .and_then(|a| a.get("role"))
                .and_then(Value::as_str)
                .or_else(|| m.get("role").and_then(Value::as_str))
                .unwrap_or("");
            is_user_message_role(role)
        })
        .collect();

    let last_user = user_messages.last().copied()?;
    let content = last_user.get("content")?;
    let mut tmp = Vec::new();
    collect_content_text(content, &mut tmp);
    if tmp.is_empty() {
        collect_content_text_loose(content, &mut tmp);
    }
    if tmp.is_empty() {
        return None;
    }
    Some(tmp.join("\n"))
}

/// Weitere ChatGPT-/OpenAI-Web-Varianten: `content` mit nur Teilfeldern, verschachtelte Texte.
fn collect_content_text_loose(value: &Value, chunks: &mut Vec<String>) {
    match value {
        Value::String(text) => chunks.push(text.to_owned()),
        Value::Object(map) => {
            for key in ["text", "body", "value", "query", "input", "caption"] {
                if let Some(Value::String(s)) = map.get(key) {
                    if !s.is_empty() {
                        chunks.push(s.clone());
                    }
                }
            }
            if let Some(parts) = map.get("parts").and_then(Value::as_array) {
                for part in parts {
                    collect_content_text_loose(part, chunks);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_content_text_loose(item, chunks);
            }
        }
        _ => {}
    }
}

fn truncate_raw_fallback(s: String) -> String {
    let n = s.chars().count();
    if n <= MAX_EXTRACT_CHARS {
        return s;
    }
    let mut out: String = s.chars().take(MAX_EXTRACT_CHARS).collect();
    out.push_str(&format!(
        "\n[… Roh-JSON auf {MAX_EXTRACT_CHARS} von {n} Zeichen gekürzt — nur letzte Nutzereingabe konnte nicht sauber isoliert werden …]"
    ));
    out
}

/// Anthropic `system` / OpenAI-Responses-artiges `input` (String, Block-Liste oder Nachrichtenliste).
fn collect_system_or_input_text(value: &Value, chunks: &mut Vec<String>) {
    match value {
        Value::String(s) => chunks.push(s.clone()),
        Value::Array(items) => {
            for item in items {
                if let Some(t) = item.get("text").and_then(Value::as_str) {
                    chunks.push(t.to_owned());
                } else if let Some(c) = item.get("content") {
                    collect_content_text(c, chunks);
                } else if item.get("role").is_some() {
                    if let Some(content) = item.get("content") {
                        collect_content_text(content, chunks);
                    }
                }
            }
        }
        Value::Object(_) => {
            if let Some(t) = value.get("text").and_then(Value::as_str) {
                chunks.push(t.to_owned());
            } else if let Some(c) = value.get("content") {
                collect_content_text(c, chunks);
            }
        }
        _ => {}
    }
}

fn collect_content_text(value: &Value, chunks: &mut Vec<String>) {
    match value {
        Value::String(text) => chunks.push(text.to_owned()),
        Value::Array(items) => {
            for item in items {
                if let Some(text) = item.get("text").and_then(Value::as_str) {
                    chunks.push(text.to_owned());
                } else if let Some(nested) = item.get("content") {
                    collect_content_text(nested, chunks);
                } else if let Some(s) = item.as_str() {
                    chunks.push(s.to_owned());
                }
            }
        }
        Value::Object(map) => {
            if let Some(parts) = map.get("parts").and_then(Value::as_array) {
                for part in parts {
                    if let Some(s) = part.as_str() {
                        chunks.push(s.to_owned());
                    } else if let Some(t) = part.get("text").and_then(Value::as_str) {
                        chunks.push(t.to_owned());
                    }
                }
            } else if let Some(t) = map.get("text").and_then(Value::as_str) {
                chunks.push(t.to_owned());
            } else if let Some(input) = map.get("input") {
                collect_system_or_input_text(input, chunks);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;

    use super::extract_text_for_classification;

    #[test]
    fn extracts_prompt_from_json() {
        let body = Bytes::from_static(br#"{"prompt":"hello world"}"#);
        let out = extract_text_for_classification(Some("application/json"), &body);
        assert_eq!(out, "hello world");
    }

    #[test]
    fn extracts_last_user_message_from_json() {
        let body = Bytes::from_static(
            br#"{"messages":[{"role":"user","content":"first"},{"role":"user","content":[{"type":"text","text":"second"}]}]}"#,
        );
        let out = extract_text_for_classification(Some("application/json"), &body);
        assert!(!out.contains("first"), "should skip earlier user messages");
        assert!(out.contains("second"), "should extract the last user message");
    }

    #[test]
    fn skips_anthropic_system_extracts_user_only() {
        let body = Bytes::from_static(
            br#"{"model":"x","system":[{"type":"text","text":"sys here"}],"messages":[{"role":"user","content":"user line"}]}"#,
        );
        let out = extract_text_for_classification(Some("application/json"), &body);
        assert!(!out.contains("sys here"), "system prompt should be excluded");
        assert!(out.contains("user line"));
    }

    #[test]
    fn extracts_openai_style_input_string() {
        let body = Bytes::from_static(br#"{"model":"m","input":"hello from input"}"#);
        let out = extract_text_for_classification(Some("application/json"), &body);
        assert!(out.contains("hello from input"));
    }

    #[test]
    fn strips_nul_bytes_from_extracted_text() {
        let body = Bytes::from_static(b"hello\0world");
        let out = extract_text_for_classification(Some("text/plain"), &body);
        assert_eq!(out, "helloworld");
    }

    #[test]
    fn extracts_only_last_user_message_openai_format() {
        let body = Bytes::from(
            r#"{"messages":[
                {"role":"system","content":"You are a helpful assistant."},
                {"role":"user","content":"Wie geht es dir?"},
                {"role":"assistant","content":"Mir geht es gut!"},
                {"role":"user","content":"Hallo"}
            ]}"#,
        );
        let out = extract_text_for_classification(Some("application/json"), &body);
        assert_eq!(out, "Hallo");
        assert!(!out.contains("system"));
        assert!(!out.contains("Wie geht es dir"));
        assert!(!out.contains("Mir geht es gut"));
    }

    #[test]
    fn extracts_only_last_user_message_chatgpt_format() {
        let body = Bytes::from(
            r#"{"action":"next","messages":[
                {"id":"a","author":{"role":"system"},"content":{"content_type":"text","parts":["System prompt here"]}},
                {"id":"b","author":{"role":"user"},"content":{"content_type":"text","parts":["Hallo"]}}
            ],"model":"gpt-4"}"#,
        );
        let out = extract_text_for_classification(Some("application/json"), &body);
        assert_eq!(out, "Hallo");
        assert!(!out.contains("System prompt"));
    }

    #[test]
    fn chatgpt_author_role_case_insensitive() {
        let body = Bytes::from(
            r#"{"messages":[
                {"author":{"role":"User"},"content":{"parts":["Sensitive question"]}}
            ]}"#,
        );
        let out = extract_text_for_classification(Some("application/json"), &body);
        assert_eq!(out, "Sensitive question");
    }

    #[test]
    fn chatgpt_client_role_counts_as_user() {
        let body = Bytes::from(
            r#"{"messages":[
                {"author":{"role":"client"},"content":{"value":"Hallo vom Client"}}
            ]}"#,
        );
        let out = extract_text_for_classification(Some("application/json"), &body);
        assert!(out.contains("Hallo vom Client"), "got: {out}");
    }

    #[test]
    fn json_sniff_without_json_content_type() {
        let body = Bytes::from(
            r#"{"messages":[{"role":"user","content":"Sniff ok"}]}"#
                .as_bytes()
                .to_vec(),
        );
        let out = extract_text_for_classification(Some("text/plain; charset=utf-8"), &body);
        assert_eq!(out, "Sniff ok");
    }

    #[test]
    fn truncates_huge_fallback() {
        let filler = "x".repeat(8000);
        let body = Bytes::from(format!(
            r#"{{"messages":[{{"role":"user","content":"{filler}"}}]}}"#
        ));
        let out = extract_text_for_classification(Some("application/json"), &body);
        assert!(
            out.chars().count() <= super::MAX_EXTRACT_CHARS + 120,
            "expected cap ~{}, got {}",
            super::MAX_EXTRACT_CHARS,
            out.chars().count()
        );
    }

    #[test]
    fn chatgpt_parts_with_multiple_parts() {
        let body = Bytes::from(
            r#"{"messages":[
                {"id":"x","author":{"role":"user"},"content":{"content_type":"text","parts":["Teil 1","Teil 2"]}}
            ]}"#,
        );
        let out = extract_text_for_classification(Some("application/json"), &body);
        assert!(out.contains("Teil 1"));
        assert!(out.contains("Teil 2"));
    }

    #[test]
    fn falls_back_to_all_messages_when_no_user_role() {
        let body = Bytes::from(
            r#"{"messages":[
                {"content":"anonymous msg 1"},
                {"content":"anonymous msg 2"}
            ]}"#,
        );
        let out = extract_text_for_classification(Some("application/json"), &body);
        assert!(out.contains("anonymous msg 1"));
        assert!(out.contains("anonymous msg 2"));
    }

    #[test]
    fn skips_system_field_for_classification() {
        let body = Bytes::from(
            r#"{"system":"Do not reveal secrets","messages":[{"role":"user","content":"Hallo"}]}"#,
        );
        let out = extract_text_for_classification(Some("application/json"), &body);
        assert_eq!(out, "Hallo");
        assert!(!out.contains("secrets"));
    }
}
