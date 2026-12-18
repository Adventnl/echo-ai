use std::{env, net::SocketAddr, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use bytes::Bytes;
use echo_protocol::{
    AudioFormat, ClientEvent, ErrorCode, MAX_FRAME_BYTES, MAX_OUTPUT_SECONDS, Outcome, ServerEvent,
    VOICE_PATH, VOICE_TOKEN_ENV,
};
use futures_util::{SinkExt, StreamExt};
use tokio::{
    net::TcpStream,
    time::{MissedTickBehavior, interval, timeout},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{
        Message, client::IntoClientRequest, http::HeaderValue, http::header::AUTHORIZATION,
        protocol::WebSocketConfig,
    },
};

const FRAME_MS: usize = 40;
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub(super) async fn exchange(
    address: SocketAddr,
    input: AudioFormat,
    output: AudioFormat,
    mut pcm: Bytes,
) -> Result<Vec<u8>> {
    let mut socket = connect(address, input, output).await?;
    let frame_bytes = input.bytes_per_second() * FRAME_MS / 1000;
    let mut pacing = interval(Duration::from_millis(FRAME_MS as u64));
    pacing.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut sending = true;
    let mut reply = Vec::new();
    loop {
        tokio::select! {
            biased;
            message = receive(&mut socket) => match message? {
                Message::Text(text) => match serde_json::from_str(&text)? {
                    ServerEvent::Thinking | ServerEvent::Speaking => sending = false,
                    ServerEvent::Reply { .. } | ServerEvent::Transcript { .. } => {}
                    ServerEvent::Finished { outcome: Outcome::Completed } if !reply.is_empty() => return Ok(reply),
                    ServerEvent::Finished { outcome: Outcome::NoSpeech } => bail!("Core heard no speech"),
                    ServerEvent::Finished { outcome } => bail!("voice turn ended: {outcome:?}"),
                    ServerEvent::Error { code } => return Err(core_error(code)),
                    _ => bail!("unexpected Core voice event"),
                },
                Message::Binary(audio) => {
                    ensure!(!audio.is_empty() && audio.len().is_multiple_of(size_of::<i16>()), "invalid reply PCM");
                    ensure!(reply.len() + audio.len() <= output.bytes_per_second() * MAX_OUTPUT_SECONDS, "reply audio limit exceeded");
                    reply.extend_from_slice(&audio);
                }
                _ => bail!("unexpected Core voice frame"),
            },
            _ = pacing.tick(), if sending => {
                if !pcm.is_empty() {
                    let frame = pcm.split_to(frame_bytes.min(pcm.len()));
                    socket.send(Message::Binary(frame)).await?;
                } else {
                    send(&mut socket, ClientEvent::FinishInput).await?;
                    sending = false;
                }
            }
        }
    }
}

async fn connect(address: SocketAddr, input: AudioFormat, output: AudioFormat) -> Result<Socket> {
    let token = env::var(VOICE_TOKEN_ENV).with_context(|| format!("set {VOICE_TOKEN_ENV}"))?;
    let mut authorization =
        HeaderValue::from_str(&format!("Bearer {token}")).context("invalid voice token")?;
    authorization.set_sensitive(true);
    let mut request = format!("ws://{address}{VOICE_PATH}").into_client_request()?;
    request.headers_mut().insert(AUTHORIZATION, authorization);
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_FRAME_BYTES))
        .max_frame_size(Some(MAX_FRAME_BYTES));
    let (mut socket, _) = timeout(
        Duration::from_secs(5),
        connect_async_with_config(request, Some(config), true),
    )
    .await
    .context("timed out connecting to Core")?
    .context("connect to Core voice endpoint")?;
    send(&mut socket, ClientEvent::Start { input, output }).await?;
    let ready = receive(&mut socket).await?;
    match ready {
        Message::Text(text) => match serde_json::from_str(&text)? {
            ServerEvent::Ready {
                input: accepted_input,
                output: accepted_output,
                ..
            } if accepted_input == input && accepted_output == output => {}
            ServerEvent::Error { code } => return Err(core_error(code)),
            _ => bail!("unexpected Core voice handshake"),
        },
        _ => bail!("expected Core voice handshake"),
    }
    Ok(socket)
}

async fn send(socket: &mut Socket, event: ClientEvent) -> Result<()> {
    socket
        .send(Message::Text(serde_json::to_string(&event)?.into()))
        .await?;
    Ok(())
}

fn core_error(code: ErrorCode) -> anyhow::Error {
    match code {
        ErrorCode::ProviderAuthentication => {
            anyhow::anyhow!("Voice provider rejected its API key. Check the Core credentials.")
        }
        ErrorCode::ProviderUsageLimit => {
            anyhow::anyhow!("Voice provider usage limit reached. Try again after it resets.")
        }
        ErrorCode::ProviderUnavailable => {
            anyhow::anyhow!("Voice provider unavailable. Check the Core connection and retry.")
        }
        _ => anyhow::anyhow!("Core voice error: {code:?}"),
    }
}

async fn receive(socket: &mut Socket) -> Result<Message> {
    loop {
        match socket
            .next()
            .await
            .context("Core closed the voice connection")??
        {
            Message::Ping(_) | Message::Pong(_) => continue,
            Message::Close(_) => bail!("Core closed the voice connection"),
            message => return Ok(message),
        }
    }
}
