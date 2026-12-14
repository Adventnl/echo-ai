use std::time::Duration;

use async_trait::async_trait;
use axum::extract::ws::{Message, WebSocket};
use echo_protocol::ServerEvent;
use echo_voice::{EndpointError, EndpointInput, EndpointOutput, VoiceEndpoint};
use tokio::time::timeout;

pub(super) struct WsEndpoint {
    socket: WebSocket,
    reply_text: bool,
    transcript_text: bool,
}

impl WsEndpoint {
    pub(super) fn new(socket: WebSocket, reply_text: bool, transcript_text: bool) -> Self {
        Self {
            socket,
            reply_text,
            transcript_text,
        }
    }

    pub(super) async fn close(mut self) {
        // A microphone frame can be in flight while Core sends the final audio.
        // Complete the WebSocket close before dropping the underlying connection.
        let _ = timeout(Duration::from_secs(1), async {
            if self.socket.send(Message::Close(None)).await.is_ok() {
                while let Some(Ok(message)) = self.socket.recv().await {
                    if matches!(message, Message::Close(_)) {
                        break;
                    }
                }
            }
        })
        .await;
    }
}

#[async_trait]
impl VoiceEndpoint for WsEndpoint {
    async fn receive(&mut self) -> Result<EndpointInput, EndpointError> {
        loop {
            match self.socket.recv().await {
                Some(Ok(Message::Text(text))) => {
                    return serde_json::from_str(&text)
                        .map(EndpointInput::Control)
                        .map_err(|_| EndpointError::InvalidMessage);
                }
                Some(Ok(Message::Binary(pcm))) => return Ok(EndpointInput::Audio(pcm)),
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                Some(Ok(Message::Close(_)) | Err(_)) | None => {
                    return Err(EndpointError::Disconnected);
                }
            }
        }
    }

    async fn send(&mut self, message: EndpointOutput) -> Result<(), EndpointError> {
        let message = match message {
            EndpointOutput::Control(ServerEvent::Reply { .. }) if !self.reply_text => return Ok(()),
            EndpointOutput::Control(ServerEvent::Transcript { .. }) if !self.transcript_text => {
                return Ok(());
            }
            EndpointOutput::Control(event) => Message::Text(
                serde_json::to_string(&event)
                    .map_err(|_| EndpointError::InvalidMessage)?
                    .into(),
            ),
            EndpointOutput::Audio(pcm) => Message::Binary(pcm),
        };
        self.socket
            .send(message)
            .await
            .map_err(|_| EndpointError::Disconnected)
    }
}
