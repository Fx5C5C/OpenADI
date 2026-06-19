use std::path::Path;

use anyhow::Context;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct EndpointConfig {
    pub hosts: Vec<String>,
}

impl EndpointConfig {
    pub fn load_from_path(path: &Path) -> anyhow::Result<Self> {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read endpoint config from {}", path.display()))?;
        let config: EndpointConfig = serde_json::from_str(&raw)
            .with_context(|| format!("failed to parse endpoint config JSON from {}", path.display()))?;
        Self::from_hosts(config.hosts)
    }

    pub fn from_hosts(hosts: Vec<String>) -> anyhow::Result<Self> {
        let mut sanitized = hosts
            .into_iter()
            .map(|host| normalize_host(&host))
            .filter(|host| !host.is_empty())
            .filter(|host| is_valid_host(host))
            .collect::<Vec<_>>();

        sanitized.sort();
        sanitized.dedup();

        if sanitized.is_empty() {
            anyhow::bail!("endpoint config contains no valid hosts");
        }
        Ok(Self { hosts: sanitized })
    }

    pub fn host_matches(&self, host: &str) -> bool {
        let normalized = normalize_host(host);
        self.hosts.iter().any(|candidate| {
            let c = normalize_host(candidate);
            normalized == c || normalized.ends_with(&format!(".{c}"))
        })
    }
}

pub fn normalize_host(host: &str) -> String {
    host.trim().trim_end_matches('.').to_ascii_lowercase()
}

pub fn is_valid_host(host: &str) -> bool {
    let host = host.trim();
    if host.is_empty() || host.len() > 253 || host.starts_with('.') || host.ends_with('.') {
        return false;
    }
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    labels.iter().all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
    })
}

#[cfg(test)]
mod tests {
    use super::EndpointConfig;

    #[test]
    fn matches_exact_and_subdomain() {
        let cfg = EndpointConfig {
            hosts: vec!["openai.com".to_owned()],
        };
        assert!(cfg.host_matches("openai.com"));
        assert!(cfg.host_matches("api.openai.com"));
        assert!(!cfg.host_matches("evilopenai.com"));
    }

    #[test]
    fn localhost_and_invalid_hosts() {
        assert!(super::is_valid_host("localhost"));
        assert!(!super::is_valid_host("-openai.com"));
        assert!(!super::is_valid_host("openai..com"));
    }
}
