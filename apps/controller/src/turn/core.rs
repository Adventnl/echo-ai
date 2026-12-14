use std::{net::SocketAddr, time::Duration};

use anyhow::{Context, Result, anyhow, ensure};
use echo_protocol::{
    AudioFormat, ClientEvent, ErrorCode, HEALTH_PATH, MAX_FRAME_BYTES, REPLY_TEXT_HEADER,
    ServerEvent, TRANSCRIPT_TEXT_HEADER, VOICE_PATH,
};
use futures_util::{SinkExt, StreamExt};
use tokio::{net::TcpStream, time::timeout};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{
        Message,
        client::IntoClientRequest,
        http::{HeaderValue, header::AUTHORIZATION},
        protocol::WebSocketConfig,
    },
};

const INPUT: AudioFormat = AudioFormat::Pcm16Mono16000;
const OUTPUT: AudioFormat = AudioFormat::Pcm16Mono48000;
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub struct Core {
    pub address: SocketAddr,
    pub mode: String,
    authorization: HeaderValue,
    health: reqwest::Client,
}

impl Core {
    pub fn new(address: SocketAddr, mode: String, token: &str) -> Result<Self> {
        ensure!(
            address.ip().is_loopback(),
            "Core must use a loopback address"
        );
        ensure!(
            (32..=256).contains(&token.len()) && token.bytes().all(|byte| byte.is_ascii_graphic()),
            "set ECHO_AI_VOICE_TOKEN to the Core voice token"
        );
        let mut authorization = HeaderValue::from_str(&format!("Bearer {token}"))?;
        authorization.set_sensitive(true);
        let health = reqwest::Client::builder()
            .timeout(Duration::from_millis(750))
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self {
            address,
            mode,
            authorization,
            health,
        })
    }

    pub async fn healthy(&self) -> bool {
        self.health
            .get(format!("http://{}{HEALTH_PATH}", self.address))
            .send()
            .await
            .is_ok_and(|response| response.status() == 200)
    }

    pub(super) async fn connect(&self) -> Result<Socket> {
        timeout(Duration::from_secs(4), self.handshake())
            .await
            .context("timed out connecting to Core")?
    }

    async fn handshake(&self) -> Result<Socket> {
        let mut request = format!("ws://{}{VOICE_PATH}", self.address).into_client_request()?;
        request
            .headers_mut()
            .insert(AUTHORIZATION, self.authorization.clone());
        request
            .headers_mut()
            .insert(REPLY_TEXT_HEADER, HeaderValue::from_static("1"));
        request
            .headers_mut()
            .insert(TRANSCRIPT_TEXT_HEADER, HeaderValue::from_static("1"));
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_FRAME_BYTES))
            .max_frame_size(Some(MAX_FRAME_BYTES));
        let (mut socket, _) = connect_async_with_config(request, Some(config), true)
            .await
            .context("connect to Core voice endpoint")?;
        send(
            &mut socket,
            ClientEvent::Start {
                input: INPUT,
                output: OUTPUT,
            },
        )
        .await?;
        let Message::Text(text) = receive(&mut socket).await? else {
            anyhow::bail!("expected Core handshake")
        };
        match serde_json::from_str(&text)? {
            ServerEvent::Ready {
                input: INPUT,
                output: OUTPUT,
                ..
            } => Ok(socket),
            ServerEvent::Error { code } => Err(voice_error(code)),
            _ => Err(anyhow!("unexpected Core voice handshake")),
        }
    }
}

pub(super) async fn send(socket: &mut Socket, event: ClientEvent) -> Result<()> {
    send_frame(socket, Message::Text(serde_json::to_string(&event)?.into())).await
}

pub(super) async fn send_frame(socket: &mut Socket, frame: Message) -> Result<()> {
    timeout(Duration::from_secs(2), socket.send(frame)).await??;
    Ok(())
}

pub(super) async fn receive(socket: &mut Socket) -> Result<Message> {
    loop {
        match socket
            .next()
            .await
            .context("Core ended the voice connection")??
        {
            Message::Ping(_) => timeout(Duration::from_secs(2), socket.flush()).await??,
            Message::Pong(_) => {}
            Message::Close(_) => anyhow::bail!("Core ended the voice connection"),
            message => return Ok(message),
        }
    }
}

pub(super) fn voice_error(code: ErrorCode) -> anyhow::Error {
    match code {
        ErrorCode::ProviderUsageLimit => {
            anyhow!("Voice provider usage limit reached. Try again after it resets.")
        }
        ErrorCode::ProviderAuthentication => anyhow!("Voice provider rejected its credentials."),
        ErrorCode::ProviderUnavailable => {
            anyhow!("Voice provider unavailable. Check the Core and retry.")
        }
        _ => anyhow!("Core voice error: {code:?}"),
    }
}
