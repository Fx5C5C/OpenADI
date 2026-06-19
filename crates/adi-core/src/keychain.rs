use std::process::Stdio;

use anyhow::{Context, bail};
use tokio::process::Command;

pub async fn store_secret_macos(service: &str, account: &str, secret: &str) -> anyhow::Result<()> {
    let output = Command::new("security")
        .arg("add-generic-password")
        .arg("-U")
        .arg("-a")
        .arg(account)
        .arg("-s")
        .arg(service)
        .arg("-w")
        .arg(secret)
        .stdin(Stdio::null())
        .output()
        .await
        .context("failed to execute security add-generic-password")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("security add-generic-password failed: {}", stderr.trim());
    }
    Ok(())
}

pub async fn read_secret_macos(service: &str, account: &str) -> anyhow::Result<Option<String>> {
    let output = Command::new("security")
        .arg("find-generic-password")
        .arg("-a")
        .arg(account)
        .arg("-s")
        .arg(service)
        .arg("-w")
        .stdin(Stdio::null())
        .output()
        .await
        .context("failed to execute security find-generic-password")?;

    if output.status.success() {
        return Ok(Some(String::from_utf8_lossy(&output.stdout).trim().to_owned()));
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr.contains("could not be found") {
        return Ok(None);
    }
    bail!("security find-generic-password failed: {}", stderr.trim());
}
