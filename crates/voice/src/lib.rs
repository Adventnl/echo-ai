mod activity;
mod pcm;
mod turn;

use async_trait::async_trait;
use bytes::Bytes;
use echo_protocol::{AudioFormat, ClientEvent, ServerEvent};
use thiserror::Error;

pub use activity::LocalActivity;
pub use turn::serve_turn;

pub const PROVIDER_AUDIO: AudioFormat = AudioFormat::Pcm16Mono24000;

#[derive(Debug)]
pub enum EndpointInput {
    Control(ClientEvent),
    Audio(Bytes),
}

#[derive(Debug)]
pub enum EndpointOutput {
    Control(ServerEvent),
    Audio(Bytes),
}

#[derive(Debug, Error)]
pub enum EndpointError {
    #[error("endpoint disconnected")]
    Disconnected,
    #[error("invalid endpoint message")]
    InvalidMessage,
}

#[async_trait]
pub trait VoiceEndpoint: Send {
    async fn receive(&mut self) -> Result<EndpointInput, EndpointError>;
    async fn send(&mut self, message: EndpointOutput) -> Result<(), EndpointError>;
}

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("voice provider rejected its credentials")]
    Authentication,
    #[error("voice provider unavailable")]
    Unavailable,
    #[error("voice provider usage limit reached")]
    UsageLimit,
    #[error("invalid or incomplete voice provider response")]
    Response,
}

#[derive(Debug)]
pub enum ProviderEvent {
    SpeechStarted,
    SpeechEnded,
    Transcript(String),
    Reply(String),
    Audio(Bytes),
    Completed,
    NoSpeech,
}

#[async_trait]
pub trait VoiceProvider: Send + Sync {
    async fn open(&self) -> Result<Box<dyn ProviderSession>, ProviderError>;
}

/// One turn using `PROVIDER_AUDIO` in both directions.
#[async_trait]
pub trait ProviderSession: Send {
    async fn append(&mut self, pcm: Bytes) -> Result<(), ProviderError>;
    async fn finish_input(&mut self) -> Result<(), ProviderError>;
    /// Must be safe to drop while waiting for an event.
    async fn next_event(&mut self) -> Result<ProviderEvent, ProviderError>;
    async fn cancel(&mut self) -> Result<(), ProviderError>;
}
