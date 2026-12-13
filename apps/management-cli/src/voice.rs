mod connection;
mod wav;

use std::{net::SocketAddr, path::Path, time::Duration};

use anyhow::{Context, Result};
use echo_protocol::AudioFormat;
use serde_json::json;
use tokio::time::timeout;

use connection::exchange;
use wav::{load_audio, write_audio};

const OUTPUT: AudioFormat = AudioFormat::Pcm16Mono24000;

pub async fn test(
    address: SocketAddr,
    input: Option<&Path>,
    output: Option<&Path>,
    json: bool,
) -> Result<()> {
    let (format, pcm) = tokio::task::spawn_blocking({
        let input = input.map(Path::to_path_buf);
        move || load_audio(input.as_deref())
    })
    .await??;
    let pcm = timeout(
        Duration::from_secs(85),
        exchange(address, format, OUTPUT, pcm.into()),
    )
    .await
    .context("voice test timed out")??;
    let sample_count = pcm.len() / size_of::<i16>();
    if let Some(path) = output {
        let path = path.to_path_buf();
        tokio::task::spawn_blocking(move || write_audio(&path, OUTPUT, &pcm)).await??;
    }
    if json {
        println!(
            "{}",
            json!({"status": "completed", "samples": sample_count, "rate": OUTPUT.rate()})
        );
    } else {
        println!("Received {sample_count} samples at {} Hz", OUTPUT.rate());
    }
    Ok(())
}
