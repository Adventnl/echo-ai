use std::{net::SocketAddr, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use echo_protocol::{Status, StatusResponse};

const MAX_STATUS_BYTES: usize = 1024;

pub(super) async fn query(address: SocketAddr, path: &str, json: bool) -> Result<()> {
    let response = reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()?
        .get(format!("http://{address}{path}"))
        .send()
        .await?;
    let code = response.status();
    let status = decode_status(response).await?;
    if json {
        println!("{}", serde_json::to_string(&status)?);
    } else {
        println!(
            "{}",
            match status.status {
                Status::Ok => "Core is running",
                Status::Ready => "Core is ready",
                Status::Busy => "Core is busy",
            }
        );
    }
    if !code.is_success() {
        bail!("Core returned HTTP {code}");
    }
    Ok(())
}

async fn decode_status(mut response: reqwest::Response) -> Result<StatusResponse> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            chunk.len() <= MAX_STATUS_BYTES - body.len(),
            "Core status response exceeds {MAX_STATUS_BYTES} bytes"
        );
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).context("invalid Core status response")
}

#[cfg(test)]
mod tests;
