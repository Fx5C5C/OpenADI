use std::path::Path;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use anyhow::{Context, anyhow, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use rand::RngCore;
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const NONCE_LEN: usize = 12;
const SALT_LEN: usize = 32;
const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
const MAX_ROTATIONS: usize = 5;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionRecord {
    pub timestamp_unix_ms: u64,
    pub action: String,
    pub categories: Vec<String>,
    pub remembered: bool,
    pub payload_hash_prefix: String,
}

pub fn append_encrypted_record(
    target_path: &Path,
    key_hex: &str,
    record: &DecisionRecord,
) -> anyhow::Result<()> {
    rotate_if_needed(target_path)?;
    let key = decode_key_hex(key_hex)?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| anyhow!("invalid AES key length"))?;
    let plaintext = serde_json::to_vec(record).context("failed to serialize decision record")?;

    let mut nonce_bytes = [0_u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_slice())
        .map_err(|_| anyhow!("failed to encrypt decision record"))?;

    let mut packed = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    packed.extend_from_slice(&nonce_bytes);
    packed.extend_from_slice(&ciphertext);
    let line = BASE64.encode(packed);

    if let Some(parent) = target_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed creating {}", parent.display()))?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(target_path)
        .with_context(|| format!("failed opening {}", target_path.display()))?;
    use std::io::Write as _;
    writeln!(file, "{line}").with_context(|| format!("failed writing {}", target_path.display()))?;
    Ok(())
}

pub fn decision_pattern_hash(pattern_source: &str, category: &str, salt: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(pattern_source.as_bytes());
    hasher.update(b"::");
    hasher.update(category.as_bytes());
    hasher.update(b"::");
    hasher.update(salt);
    hex::encode(hasher.finalize())
}

pub fn load_or_create_salt(path: &Path) -> anyhow::Result<Vec<u8>> {
    if path.exists() {
        let data = std::fs::read(path).with_context(|| format!("failed reading {}", path.display()))?;
        if data.len() != SALT_LEN {
            bail!("invalid salt length in {}", path.display());
        }
        return Ok(data);
    }

    let mut salt = vec![0_u8; SALT_LEN];
    OsRng.fill_bytes(&mut salt);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed creating {}", parent.display()))?;
    }
    std::fs::write(path, &salt).with_context(|| format!("failed writing {}", path.display()))?;
    Ok(salt)
}

pub fn parse_key_from_env(key_name: &str) -> anyhow::Result<String> {
    let value = std::env::var(key_name)
        .with_context(|| format!("missing required env variable {key_name}"))?;
    decode_key_hex(&value)?;
    Ok(value)
}

pub fn generate_random_key_hex() -> String {
    let mut key = [0_u8; 32];
    OsRng.fill_bytes(&mut key);
    hex::encode(key)
}

fn rotate_if_needed(target_path: &Path) -> anyhow::Result<()> {
    let size = match std::fs::metadata(target_path) {
        Ok(meta) => meta.len(),
        Err(_) => return Ok(()),
    };
    if size < MAX_LOG_BYTES {
        return Ok(());
    }

    for i in (1..=MAX_ROTATIONS).rev() {
        let src = rotated_path(target_path, i);
        let dst = rotated_path(target_path, i + 1);
        if src.exists() {
            if i == MAX_ROTATIONS {
                let _ = std::fs::remove_file(&src);
            } else {
                let _ = std::fs::rename(&src, &dst);
            }
        }
    }
    let first = rotated_path(target_path, 1);
    let _ = std::fs::rename(target_path, first);
    Ok(())
}

fn rotated_path(base: &Path, idx: usize) -> std::path::PathBuf {
    let display = base.display().to_string();
    std::path::PathBuf::from(format!("{display}.{idx}"))
}

fn decode_key_hex(key_hex: &str) -> anyhow::Result<Vec<u8>> {
    let bytes = hex::decode(key_hex).context("failed to decode hex key")?;
    if bytes.len() != 32 {
        bail!("key must be 32 bytes (64 hex chars)");
    }
    Ok(bytes)
}
