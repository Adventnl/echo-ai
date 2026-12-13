use async_trait::async_trait;
use echo_voice::{PROVIDER_AUDIO, ProviderError, ProviderSession, VoiceProvider};
use echo_weather::WeatherClient;
use serde_json::{Value, json};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{
        client::IntoClientRequest,
        http::{HeaderValue, header::AUTHORIZATION},
        protocol::WebSocketConfig,
    },
};

use super::{
    session::RealtimeSession,
    weather,
    wire::{Event, VAD_SILENCE_MS, connection_error, receive, send},
};

#[cfg(test)]
mod tests;

const REALTIME_URL: &str = "wss://api.openai.com/v1/realtime";
const MAX_MESSAGE_BYTES: usize = 512 * 1024;
const INSTRUCTIONS: &str = "You are Echo AI, a voice assistant speaking through an Echo Dot. Reply in the user's language with concise, natural speech. For weather today or in the next six days, call weather_forecast before speaking. Ask for the place if it is missing. Pass the named city and any country or region the user gives. Use days_ahead=0 for today and 1 for tomorrow. If the lookup fails or the returned place differs from the request, say so and do not guess. Avoid Markdown and do not claim to have taken actions you did not take.";

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("OPENAI_API_KEY must be a non-empty API key")]
    ApiKey,
    #[error("invalid OpenAI Realtime model name")]
    Model,
    #[error("invalid OpenAI Realtime voice name")]
    Voice,
    #[error("could not initialize the weather client")]
    Weather,
}

pub struct OpenAiProvider {
    authorization: HeaderValue,
    model: String,
    voice: String,
    weather: WeatherClient,
}

impl OpenAiProvider {
    pub fn new(api_key: &str, model: String, voice: String) -> Result<Self, ConfigError> {
        if api_key.is_empty() || !api_key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(ConfigError::ApiKey);
        }
        let mut authorization =
            HeaderValue::from_str(&format!("Bearer {api_key}")).map_err(|_| ConfigError::ApiKey)?;
        authorization.set_sensitive(true);
        if !valid_name(&model) {
            return Err(ConfigError::Model);
        }
        if !valid_name(&voice) {
            return Err(ConfigError::Voice);
        }
        Ok(Self {
            authorization,
            model,
            voice,
            weather: WeatherClient::new().map_err(|_| ConfigError::Weather)?,
        })
    }

    async fn connect(&self, url: &str) -> Result<RealtimeSession, ProviderError> {
        let mut request = format!("{url}?model={}", self.model)
            .into_client_request()
            .map_err(|_| ProviderError::Unavailable)?;
        request
            .headers_mut()
            .insert(AUTHORIZATION, self.authorization.clone());
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_MESSAGE_BYTES))
            .max_frame_size(Some(MAX_MESSAGE_BYTES))
            .max_write_buffer_size(MAX_MESSAGE_BYTES);
        let (mut socket, _) = connect_async_with_config(request, Some(config), true)
            .await
            .map_err(connection_error)?;
        if !matches!(receive(&mut socket).await?, Event::SessionCreated) {
            return Err(ProviderError::Response);
        }
        send(&mut socket, &self.session_update()).await?;
        loop {
            if let Event::SessionUpdated = receive(&mut socket).await? {
                break;
            }
        }
        Ok(RealtimeSession::new(socket, self.weather.clone()))
    }

    fn session_update(&self) -> Value {
        let format = json!({ "type": "audio/pcm", "rate": PROVIDER_AUDIO.rate() });
        json!({
            "type": "session.update",
            "session": {
                "type": "realtime",
                "instructions": INSTRUCTIONS,
                "output_modalities": ["audio"],
                "max_output_tokens": 1024,
                "audio": {
                    "input": {
                        "format": format,
                        "turn_detection": {
                            "type": "server_vad",
                            "silence_duration_ms": VAD_SILENCE_MS,
                            "create_response": true,
                            "interrupt_response": false
                        }
                    },
                    "output": { "format": format, "voice": self.voice }
                },
                "tools": [weather::definition()],
                "tool_choice": "auto"
            }
        })
    }
}

#[async_trait]
impl VoiceProvider for OpenAiProvider {
    async fn open(&self) -> Result<Box<dyn ProviderSession>, ProviderError> {
        Ok(Box::new(self.connect(REALTIME_URL).await?))
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}
