use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::STANDARD};
use bytes::Bytes;
use echo_voice::{PROVIDER_AUDIO, ProviderError, ProviderEvent, ProviderSession};
use echo_weather::WeatherClient;
use serde_json::json;

use super::{
    weather::{Call, Exchange},
    wire::{
        Event, ResponseStatus, Socket, VAD_SILENCE_MS, audio_append, connection_error, receive,
        send, send_text,
    },
};

pub(super) struct RealtimeSession {
    socket: Option<Socket>,
    response_id: Option<String>,
    ended: bool,
    weather: WeatherClient,
    weather_exchange: Option<Exchange>,
    used_weather: bool,
}

#[async_trait]
impl ProviderSession for RealtimeSession {
    async fn append(&mut self, pcm: Bytes) -> Result<(), ProviderError> {
        send_text(self.socket()?, audio_append(&pcm)).await
    }

    async fn finish_input(&mut self) -> Result<(), ProviderError> {
        // Let server VAD finish the device's last phrase without racing it
        // with a separate commit or an extra response.create.
        let bytes = PROVIDER_AUDIO.bytes_per_second() * (VAD_SILENCE_MS + 100) / 1000;
        self.append(vec![0; bytes].into()).await
    }

    async fn next_event(&mut self) -> Result<ProviderEvent, ProviderError> {
        loop {
            self.finish_weather().await?;
            match receive(self.socket()?).await? {
                Event::SpeechStarted if !self.ended => return Ok(ProviderEvent::SpeechStarted),
                Event::SpeechStopped if !self.ended => {
                    self.ended = true;
                    return Ok(ProviderEvent::SpeechEnded);
                }
                Event::ResponseCreated { response } if self.response_id.is_none() => {
                    self.response_id = Some(response.id);
                }
                Event::AudioDelta { response_id, delta } if self.matches(&response_id) => {
                    let pcm = STANDARD
                        .decode(delta)
                        .map_err(|_| ProviderError::Response)?;
                    return Ok(ProviderEvent::Audio(pcm.into()));
                }
                Event::ResponseDone { response } if self.matches(&response.id) => {
                    if self.response_done(response)? {
                        return Ok(ProviderEvent::Completed);
                    }
                }
                _ => {}
            }
        }
    }

    async fn cancel(&mut self) -> Result<(), ProviderError> {
        self.weather_exchange = None;
        let Some(mut socket) = self.socket.take() else {
            return Ok(());
        };
        if let Some(id) = self.response_id.take() {
            send(
                &mut socket,
                &json!({"type": "response.cancel", "response_id": id}),
            )
            .await?;
        }
        socket.close(None).await.map_err(connection_error)
    }
}

impl RealtimeSession {
    pub(super) fn new(socket: Socket, weather: WeatherClient) -> Self {
        Self {
            socket: Some(socket),
            response_id: None,
            ended: false,
            weather,
            weather_exchange: None,
            used_weather: false,
        }
    }

    fn socket(&mut self) -> Result<&mut Socket, ProviderError> {
        self.socket.as_mut().ok_or(ProviderError::Unavailable)
    }

    async fn finish_weather(&mut self) -> Result<(), ProviderError> {
        if let Some(exchange) = self.weather_exchange.as_mut() {
            let (socket, result) = exchange.await;
            self.socket = Some(socket);
            self.weather_exchange = None;
            result?;
        }
        Ok(())
    }

    fn response_done(&mut self, response: ResponseStatus) -> Result<bool, ProviderError> {
        self.response_id = None;
        if response.status != "completed" {
            tracing::warn!("OpenAI Realtime response ended before completion");
            return Err(ProviderError::Response);
        }
        let Some(call) = Call::from_output(response.output)? else {
            return Ok(true);
        };
        if !self.ended || self.used_weather {
            return Err(ProviderError::Response);
        }
        let socket = self.socket.take().ok_or(ProviderError::Unavailable)?;
        self.used_weather = true;
        // The turn loop can repoll next_event after reading an endpoint frame.
        self.weather_exchange = Some(call.start(self.weather.clone(), socket));
        Ok(false)
    }

    fn matches(&self, response_id: &str) -> bool {
        self.response_id.as_deref() == Some(response_id)
    }
}
