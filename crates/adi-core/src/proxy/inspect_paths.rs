//! Welche Requests unter **überwachten** Hosts den Klassifikator sehen sollen.
//!
//! Strategie: Für überwachte Hosts ist jeder POST/PUT erstmal **relevant**, es sei
//! denn der Pfad fällt auf die explizite **Deny-Liste** (Embeddings, Audio, Telemetrie, …).
//! Damit funktioniert es auch mit unbekannten APIs / Eigenentwicklungen.

use http::Method;

fn path_only(pq: &str) -> &str {
    pq.split('?').next().unwrap_or(pq).trim()
}

/// Pfade, die sicher **kein** Nutzerprompt sind (Hilfsrouten / Asset-Upload / Meta / Telemetrie).
fn path_is_non_prompt(path_lc: &str) -> bool {
    const DENY_CONTAINS: &[&str] = &[
        // --- OpenAI / LLM-API helper routes ---
        "/embeddings",
        "/images/generations",
        "/images/edits",
        "/images/variations",
        "/audio/",
        "/realtime",
        "/moderations",
        "/files",
        "/batches",
        "/fine-tuning",
        "/fine_tuning",
        "/assistants",
        "/threads",
        "/runs",
        "/vector_stores",
        "/vector-stores",
        "/count_tokens",
        "/tokenization",
        "/engines/",
        "/deployments",
        "/usage",
        // --- Telemetrie / Analytics / Tracking / Logging ---
        "/telemetry",
        "/analytics",
        "/event_logging",
        "/event-logging",
        "/statsc/",
        "/ces/",
        "/collect",
        "/track",
        "/beacon",
        "/ping",
        "/heartbeat",
        "/sentry",
        "/datadog",
        "/dd-",
        "/log_event",
        "/logs/",
        "/monitoring",
        "/rum/",
        "/csp-report",
        // --- ChatGPT / OpenAI internal helper routes ---
        "/sentinel/",
        "/autocompletions",
        "/generate_autocompletions",
        "/conversation/prepare",
        "/conversation/init",
        "/async-status",
        "/stream_status",
        "/realtime/status",
        "/memories",
        "/aip/",
        "/connectors/",
        "/gizmos/",
        "/estuary/",
        "/user_segments",
        "/checkout_pricing",
        "/apps/sources",
        // --- Auth / Admin / Account (non-chat) ---
        "/dashboard/",
        "/login",
        "/register",
        "/billing/",
        "/invite/",
        // --- Health / Infra ---
        "/healthz",
        "/health",
        "/metrics",
        // --- Cloudflare challenges / bot-management ---
        "/cdn-cgi/",
        "/challenge-platform/",
        // --- Static assets ---
        "/static/",
        "/assets/",
        "/_next/",
        "/favicon",
        ".js",
        ".css",
        ".png",
        ".jpg",
        ".svg",
        ".woff",
        ".woff2",
        ".map",
        ".ico",
    ];
    DENY_CONTAINS.iter().any(|d| path_lc.contains(d))
        || path_lc.trim_end_matches('/').ends_with("/models")
}

/// Entscheidet nur anhand von **Methode und Pfad**, ob der Request wie ein Prompt-Submit aussieht.
/// Host-Policies (ChatGPT vs. Claude vs. API) liegen in [`crate::intercept_policy`].
pub(crate) fn path_should_classify(method: &Method, path_and_query: &str) -> bool {
    if *method != Method::POST && *method != Method::PUT && *method != Method::PATCH {
        return false;
    }
    let full_lc = path_and_query.trim().to_ascii_lowercase();
    let path_lc = path_only(&full_lc);
    if path_lc.is_empty() || path_lc == "/" {
        return false;
    }
    !path_is_non_prompt(path_lc) && !query_is_non_prompt(&full_lc)
}

/// Query-Parameter, die auf Telemetrie/Tracking hinweisen.
fn query_is_non_prompt(full_lc: &str) -> bool {
    const DENY_QUERY: &[&str] = &["ddforward=", "sentry_key=", "sentry_dsn="];
    DENY_QUERY.iter().any(|d| full_lc.contains(d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_openai_chat() {
        assert!(path_should_classify(&Method::POST, "/v1/chat/completions"));
    }

    #[test]
    fn allows_chatgpt_web_conversation() {
        assert!(path_should_classify(
            &Method::POST,
            "/backend-api/conversation"
        ));
    }

    /// Aktueller ChatGPT-Web-Endpoint (nicht mehr nur `/backend-api/conversation`).
    #[test]
    fn allows_chatgpt_f_conversation() {
        assert!(path_should_classify(
            &Method::POST,
            "/backend-api/f/conversation"
        ));
    }

    #[test]
    fn allows_claude_web() {
        assert!(path_should_classify(
            &Method::POST,
            "/api/organizations/xxx/chat_conversations/yyy/completion"
        ));
    }

    #[test]
    fn allows_anthropic_messages() {
        assert!(path_should_classify(&Method::POST, "/v1/messages"));
    }

    #[test]
    fn denies_embeddings() {
        assert!(!path_should_classify(&Method::POST, "/v1/embeddings"));
    }

    #[test]
    fn denies_models_list() {
        assert!(!path_should_classify(&Method::POST, "/v1/models"));
    }

    #[test]
    fn denies_static_assets() {
        assert!(!path_should_classify(&Method::POST, "/_next/data/build/foo.js"));
    }

    #[test]
    fn denies_get() {
        assert!(!path_should_classify(&Method::GET, "/v1/chat/completions"));
    }

    #[test]
    fn allows_patch_chat() {
        assert!(path_should_classify(
            &Method::PATCH,
            "/backend-api/conversation/00000000-0000-0000-0000-000000000000"
        ));
    }

    #[test]
    fn denies_chatgpt_telemetry_flush() {
        assert!(!path_should_classify(&Method::POST, "/ces/statsc/flush"));
    }

    #[test]
    fn denies_chatgpt_datadog_intake() {
        assert!(!path_should_classify(
            &Method::POST,
            "/ces/v1/telemetry/intake?ddforward=%2Fapi%2Fv2%2Flogs"
        ));
    }

    #[test]
    fn denies_analytics() {
        assert!(!path_should_classify(&Method::POST, "/api/analytics/event"));
    }

    #[test]
    fn denies_sentry() {
        assert!(!path_should_classify(
            &Method::POST,
            "/api/0/envelope/?sentry_key=abc"
        ));
    }

    #[test]
    fn denies_claude_event_logging() {
        assert!(!path_should_classify(
            &Method::POST,
            "/api/event_logging/batch"
        ));
    }

    #[test]
    fn allows_claude_completion() {
        assert!(path_should_classify(
            &Method::POST,
            "/api/organizations/xxx/chat_conversations/yyy/completion"
        ));
    }

    #[test]
    fn denies_chatgpt_sentinel_prepare() {
        assert!(!path_should_classify(
            &Method::POST,
            "/backend-api/sentinel/chat-requirements/prepare"
        ));
    }

    #[test]
    fn denies_chatgpt_sentinel_finalize() {
        assert!(!path_should_classify(
            &Method::POST,
            "/backend-api/sentinel/chat-requirements/finalize"
        ));
    }

    #[test]
    fn denies_chatgpt_autocompletions() {
        assert!(!path_should_classify(
            &Method::POST,
            "/backend-api/conversation/experimental/generate_autocompletions"
        ));
    }

    #[test]
    fn denies_chatgpt_conversation_prepare() {
        assert!(!path_should_classify(
            &Method::POST,
            "/backend-api/f/conversation/prepare"
        ));
    }

    #[test]
    fn allows_chatgpt_conversation() {
        assert!(path_should_classify(
            &Method::POST,
            "/backend-api/conversation"
        ));
    }

    #[test]
    fn denies_chatgpt_async_status() {
        assert!(!path_should_classify(
            &Method::POST,
            "/backend-api/conversation/69e11492-d5b4-8388-b4ea-8828ac54ce6f/async-status"
        ));
    }

    #[test]
    fn denies_chatgpt_stream_status() {
        assert!(!path_should_classify(
            &Method::POST,
            "/backend-api/conversation/69e11492-d5b4-8388-b4ea-8828ac54ce6f/stream_status"
        ));
    }

    #[test]
    fn denies_cloudflare_challenge() {
        assert!(!path_should_classify(
            &Method::POST,
            "/cdn-cgi/challenge-platform/h/g/scripts/jsd/b0a7532ac8ec/main.js?"
        ));
    }

    #[test]
    fn denies_challenge_platform() {
        assert!(!path_should_classify(
            &Method::POST,
            "/challenge-platform/h/g/flow/ov1/something"
        ));
    }
}
