use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ClassificationResult {
    pub sensitive: bool,
    pub categories: Vec<String>,
    pub reason: String,
    pub anonymised: String,
}
