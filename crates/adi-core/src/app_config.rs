use std::path::Path;

use anyhow::Context;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DefaultModelEntry {
    pub id: String,
    pub file: String,
    pub url: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub default_model_id: String,
    pub default_model_file: String,
    pub default_model_url: String,
    pub enabled_categories: Vec<String>,
    #[serde(default)]
    pub default_models: Vec<DefaultModelEntry>,
}

impl AppConfig {
    pub fn load_from_path(path: &Path) -> anyhow::Result<Self> {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("failed reading app config {}", path.display()))?;
        serde_json::from_str(&raw)
            .with_context(|| format!("failed parsing app config {}", path.display()))
    }
}
