//! Welche **überwachten** Hosts den Prompt-Klassifikator durchlaufen — getrennt nach Ziel (ChatGPT-Web, Claude-Web, APIs, …).
//!
//! Die eigentliche Pfad-Heuristik liegt in [`crate::proxy::inspect_paths`]; hier wird nur der Host einer **Policy-Schicht**
//! zugeordnet und mit den Nutzer-Schaltern verknüpft. Neue Ziele: Enum-Eintrag + Host-Mapping + Flag in [`InterceptTargetFlags`].

use http::Method;
use serde::{Deserialize, Serialize};

use crate::proxy::inspect_paths::path_should_classify;

/// Bekannte Intercept-Ziele (erweiterbar: neues Variant + Mapping + Schalter).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InterceptTarget {
    ChatgptWeb,
    ClaudeWeb,
    OpenaiApi,
    AnthropicApi,
    /// Lokale Dev-Hosts, eigene Domains in der Endpunktliste ohne feste Zuordnung, …
    OtherTracked,
}

/// Pro-Ziel-Schalter (persistiert in den Desktop-Einstellungen).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InterceptTargetFlags {
    #[serde(default = "default_true")]
    pub chatgpt_web: bool,
    #[serde(default = "default_true")]
    pub claude_web: bool,
    #[serde(default = "default_true")]
    pub openai_api: bool,
    #[serde(default = "default_true")]
    pub anthropic_api: bool,
    #[serde(default = "default_true")]
    pub other_tracked: bool,
}

fn default_true() -> bool {
    true
}

impl Default for InterceptTargetFlags {
    fn default() -> Self {
        Self {
            chatgpt_web: true,
            claude_web: true,
            openai_api: true,
            anthropic_api: true,
            other_tracked: true,
        }
    }
}

impl InterceptTargetFlags {
    pub fn enabled_for(&self, target: InterceptTarget) -> bool {
        match target {
            InterceptTarget::ChatgptWeb => self.chatgpt_web,
            InterceptTarget::ClaudeWeb => self.claude_web,
            InterceptTarget::OpenaiApi => self.openai_api,
            InterceptTarget::AnthropicApi => self.anthropic_api,
            InterceptTarget::OtherTracked => self.other_tracked,
        }
    }
}

/// Host-Header-Wert normalisieren: Kleinbuchstaben, ohne Port, IPv6 ohne Klammern für Suffix-Matches.
pub fn normalize_host_for_policy(host: &str) -> String {
    let h = host.trim().trim_end_matches('.');
    if h.is_empty() {
        return String::new();
    }
    // [IPv6]:port
    if let Some(inner) = h.strip_prefix('[') {
        if let Some(end) = inner.find(']') {
            return inner[..end].to_ascii_lowercase();
        }
    }
    // host:443 oder IPv4:port
    if let Some((base, maybe_port)) = h.rsplit_once(':') {
        if maybe_port.chars().all(|c| c.is_ascii_digit()) && !base.contains(':') {
            return base.to_ascii_lowercase();
        }
    }
    h.to_ascii_lowercase()
}

/// Ordnet einen **bereits als überwacht geltenden** Host einem Ziel zu.
pub fn classify_tracked_host(host: &str) -> InterceptTarget {
    let n = normalize_host_for_policy(host);
    if n.is_empty() {
        return InterceptTarget::OtherTracked;
    }
    if n == "claude.ai" || n.ends_with(".claude.ai") {
        return InterceptTarget::ClaudeWeb;
    }
    if n == "chatgpt.com" || n.ends_with(".chatgpt.com") {
        return InterceptTarget::ChatgptWeb;
    }
    if n == "chat.openai.com" {
        return InterceptTarget::ChatgptWeb;
    }
    if n == "api.openai.com" || n == "openai.com" {
        return InterceptTarget::OpenaiApi;
    }
    if n.ends_with(".openai.com") {
        if n.starts_with("api.") {
            return InterceptTarget::OpenaiApi;
        }
        return InterceptTarget::ChatgptWeb;
    }
    if n == "api.anthropic.com" {
        return InterceptTarget::AnthropicApi;
    }
    InterceptTarget::OtherTracked
}

/// Volle Entscheidung: Ziel erlaubt **und** Pfad/Methode sieht nach Prompt aus.
pub fn should_classify_tracked_request(
    host: &str,
    method: &Method,
    path_and_query: &str,
    flags: &InterceptTargetFlags,
) -> bool {
    let target = classify_tracked_host(host);
    if !flags.enabled_for(target) {
        return false;
    }
    path_should_classify(method, path_and_query)
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::Method;

    #[test]
    fn chatgpt_host_respects_flag() {
        let mut f = InterceptTargetFlags::default();
        f.chatgpt_web = false;
        assert!(!should_classify_tracked_request(
            "chatgpt.com",
            &Method::POST,
            "/backend-api/conversation",
            &f
        ));
        f.chatgpt_web = true;
        assert!(should_classify_tracked_request(
            "chatgpt.com",
            &Method::POST,
            "/backend-api/conversation",
            &f
        ));
    }

    #[test]
    fn claude_host_respects_flag() {
        let mut f = InterceptTargetFlags::default();
        f.claude_web = false;
        assert!(!should_classify_tracked_request(
            "claude.ai",
            &Method::POST,
            "/api/organizations/x/chat_conversations/y/completion",
            &f
        ));
    }

    #[test]
    fn api_hosts_map() {
        assert_eq!(
            classify_tracked_host("api.anthropic.com"),
            InterceptTarget::AnthropicApi
        );
        assert_eq!(
            classify_tracked_host("api.openai.com"),
            InterceptTarget::OpenaiApi
        );
    }

    #[test]
    fn strips_port() {
        assert_eq!(
            normalize_host_for_policy("claude.ai:443"),
            "claude.ai"
        );
    }
}
