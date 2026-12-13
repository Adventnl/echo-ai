use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use echo_voice::ProviderError;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::{net::TcpStream, time::timeout};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream,
    tungstenite::{Error as WsError, Message},
};

pub(super) const VAD_SILENCE_MS: usize = 550;
pub(super) type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[derive(Deserialize)]
#[serde(tag = "type")]
pub(super) enum Event {
    #[serde(rename = "session.created")]
    SessionCreated,
    #[serde(rename = "session.updated")]
    SessionUpdated,
    #[serde(rename = "input_audio_buffer.speech_started")]
    SpeechStarted,
    #[serde(rename = "input_audio_buffer.speech_stopped")]
    SpeechStopped,
    #[serde(rename = "response.created")]
    ResponseCreated { response: ResponseId },
    #[serde(rename = "response.output_audio.delta")]
    AudioDelta { response_id: String, delta: String },
    #[serde(rename = "response.done")]
    ResponseDone { response: ResponseStatus },
    #[serde(rename = "error")]
    Error { error: RealtimeError },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
pub(super) struct ResponseId {
    pub(super) id: String,
}

#[derive(Deserialize)]
pub(super) struct ResponseStatus {
    pub(super) id: String,
    pub(super) status: String,
    #[serde(default)]
    pub(super) output: Vec<ResponseItem>,
}

#[derive(Deserialize)]
#[serde(tag = "type")]
pub(super) enum ResponseItem {
    #[serde(rename = "function_call")]
    FunctionCall {
        name: String,
        call_id: String,
        arguments: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
pub(super) struct RealtimeError {
    code: Option<String>,
}

pub(super) async fn receive(socket: &mut Socket) -> Result<Event, ProviderError> {
    loop {
        match socket.next().await.transpose().map_err(connection_error)? {
            Some(Message::Text(text)) => {
                let event = serde_json::from_str(&text).map_err(|_| ProviderError::Response)?;
                if let Event::Error { error } = event {
                    if error.code.as_deref() == Some("invalid_api_key") {
                        tracing::warn!("OpenAI Realtime rejected the API key");
                        return Err(ProviderError::Authentication);
                    }
                    tracing::warn!("OpenAI Realtime rejected a request");
                    return Err(ProviderError::Response);
                }
                return Ok(event);
            }
            Some(Message::Ping(_) | Message::Pong(_)) => continue,
            Some(Message::Close(_)) | None => return Err(ProviderError::Unavailable),
            _ => return Err(ProviderError::Response),
        }
    }
}

pub(super) async fn send(socket: &mut Socket, event: &impl Serialize) -> Result<(), ProviderError> {
    let text = serde_json::to_string(event).map_err(|_| ProviderError::Response)?;
    send_text(socket, text).await
}

pub(super) fn audio_append(pcm: &[u8]) -> String {
    const PREFIX: &str = r#"{"type":"input_audio_buffer.append","audio":""#;
    const SUFFIX: &str = r#""}"#;

    let mut text = String::with_capacity(PREFIX.len() + pcm.len().div_ceil(3) * 4 + SUFFIX.len());
    text.push_str(PREFIX);
    // Standard base64 contains no JSON escape characters.
    STANDARD.encode_string(pcm, &mut text);
    text.push_str(SUFFIX);
    text
}

pub(super) async fn send_text(socket: &mut Socket, text: String) -> Result<(), ProviderError> {
    timeout(
        Duration::from_secs(3),
        socket.send(Message::Text(text.into())),
    )
    .await
    .map_err(|_| ProviderError::Unavailable)?
    .map_err(connection_error)
}

pub(super) fn connection_error(error: WsError) -> ProviderError {
    if let WsError::Http(response) = error {
        tracing::warn!(status = %response.status(), "OpenAI Realtime handshake failed");
        if response.status().as_u16() == 401 {
            return ProviderError::Authentication;
        }
    }
    ProviderError::Unavailable
}
