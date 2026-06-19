use std::path::Path;

use anyhow::{Context, anyhow};
use futures_util::StreamExt;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use url::Url;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HuggingFaceModel {
    pub id: String,
    #[serde(default)]
    pub downloads: Option<u64>,
}

/// One page of GGUF model search results plus optional cursor for the next page (from Hub `Link` header).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HuggingFaceModelsPage {
    pub items: Vec<HuggingFaceModel>,
    pub next_cursor: Option<String>,
    /// True when a `cursor` for the next request was parsed from the Hub `Link` header.
    #[serde(default)]
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GgufFileEntry {
    pub rfilename: String,
    #[serde(default)]
    pub size: Option<u64>,
    pub url: String,
}

#[derive(Debug, Deserialize)]
struct HubSibling {
    rfilename: String,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct HubModelResponse {
    #[serde(default)]
    siblings: Vec<HubSibling>,
}

pub async fn search_gguf_models(
    query: Option<&str>,
    hf_token: Option<&str>,
) -> anyhow::Result<Vec<HuggingFaceModel>> {
    Ok(search_gguf_models_page(query, 20, None, hf_token).await?.items)
}

pub async fn search_gguf_models_page(
    query: Option<&str>,
    limit: u32,
    cursor: Option<&str>,
    hf_token: Option<&str>,
) -> anyhow::Result<HuggingFaceModelsPage> {
    let client = Client::new();
    let limit = limit.clamp(5, 100);
    let mut url = Url::parse("https://huggingface.co/api/models").context("parse hf models url")?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("filter", "gguf");
        pairs.append_pair("sort", "downloads");
        pairs.append_pair("limit", &limit.to_string());
        if let Some(q) = query {
            if !q.trim().is_empty() {
                pairs.append_pair("search", q.trim());
            }
        }
        if let Some(c) = cursor {
            if !c.trim().is_empty() {
                pairs.append_pair("cursor", c.trim());
            }
        }
    }

    let mut request = client.get(url.as_str());
    if let Some(token) = hf_token {
        request = request.bearer_auth(token);
    }

    let response = request
        .send()
        .await
        .context("huggingface model search request failed")?
        .error_for_status()
        .context("huggingface model search returned non-success status")?;

    let next_cursor = response
        .headers()
        .get(reqwest::header::LINK)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_next_cursor_from_link_header);

    let parsed = response
        .json::<Vec<HuggingFaceModel>>()
        .await
        .context("failed to parse huggingface model search response")?;

    let has_more = next_cursor.is_some();
    Ok(HuggingFaceModelsPage {
        items: parsed,
        next_cursor,
        has_more,
    })
}

/// Lists `.gguf` files for a Hub model repo via `GET /api/models/{repo_id}` (`siblings`).
pub async fn list_repo_gguf_files(
    repo_id: &str,
    hf_token: Option<&str>,
) -> anyhow::Result<Vec<GgufFileEntry>> {
    let repo_id = repo_id.trim();
    if repo_id.is_empty() || repo_id.contains("..") {
        return Err(anyhow!("invalid repo id"));
    }
    if !repo_id.contains('/') {
        return Err(anyhow!("repo id must be namespace/name"));
    }

    let api_url = format!("https://huggingface.co/api/models/{repo_id}");
    let client = Client::new();
    let mut request = client.get(&api_url);
    if let Some(token) = hf_token {
        request = request.bearer_auth(token);
    }

    let response = request
        .send()
        .await
        .context("huggingface repo metadata request failed")?
        .error_for_status()
        .context("huggingface repo metadata returned non-success status")?;

    let detail: HubModelResponse = response
        .json()
        .await
        .context("failed to parse huggingface model detail response")?;

    let mut out = Vec::new();
    for s in detail.siblings {
        if s.rfilename.ends_with(".gguf") {
            let file_url = format!(
                "https://huggingface.co/{}/resolve/main/{}",
                repo_id, s.rfilename
            );
            out.push(GgufFileEntry {
                rfilename: s.rfilename,
                size: s.size,
                url: file_url,
            });
        }
    }
    out.sort_by(|a, b| a.rfilename.cmp(&b.rfilename));
    Ok(out)
}

fn parse_next_cursor_from_link_header(link: &str) -> Option<String> {
    for part in link.split(',') {
        let part = part.trim();
        let mut next_url: Option<&str> = None;
        let mut is_next = false;
        for segment in part.split(';') {
            let segment = segment.trim();
            if let Some(inner) = segment.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
                next_url = Some(inner);
            } else if segment == r#"rel="next""# || segment == "rel='next'" {
                is_next = true;
            }
        }
        if !is_next {
            continue;
        }
        let u = next_url?;
        let parsed = Url::parse(u).ok()?;
        for (key, value) in parsed.query_pairs() {
            if key == "cursor" {
                return Some(value.into_owned());
            }
        }
    }
    None
}

pub async fn download_model_with_progress<F>(
    file_url: &str,
    target_path: &Path,
    hf_token: Option<&str>,
    mut on_progress: F,
) -> anyhow::Result<()>
where
    F: FnMut(u64, Option<u64>) + Send,
{
    let client = Client::new();
    let mut request = client.get(file_url);
    if let Some(token) = hf_token {
        request = request.bearer_auth(token);
    }
    let response = request
        .send()
        .await
        .with_context(|| format!("failed requesting model download from {file_url}"))?
        .error_for_status()
        .with_context(|| format!("download endpoint returned non-success for {file_url}"))?;

    let total = response.content_length();
    if let Some(parent) = target_path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .with_context(|| format!("failed to create model directory {}", parent.display()))?;
    }

    let mut file = tokio::fs::File::create(target_path)
        .await
        .with_context(|| format!("failed creating {}", target_path.display()))?;
    let mut downloaded = 0_u64;
    let mut stream = response.bytes_stream();

    while let Some(chunk) = stream.next().await {
        let bytes = chunk.context("download stream chunk failed")?;
        file.write_all(&bytes)
            .await
            .with_context(|| format!("failed writing to {}", target_path.display()))?;
        downloaded += u64::try_from(bytes.len()).map_err(|_| anyhow!("chunk length overflow"))?;
        on_progress(downloaded, total);
    }

    file.flush()
        .await
        .with_context(|| format!("failed flushing {}", target_path.display()))?;
    Ok(())
}
