use std::time::Duration;

use bytes::Bytes;
use echo_protocol::{
    AudioFormat, ClientEvent, ErrorCode, MAX_FRAME_BYTES, MAX_INPUT_SECONDS, MAX_OUTPUT_SECONDS,
    MAX_REPLY_CHARS, MAX_TRANSCRIPT_CHARS, Outcome, ServerEvent,
};
use tokio::time::{Instant, sleep_until};

use crate::{
    EndpointError, EndpointInput, EndpointOutput, PROVIDER_AUDIO, ProviderError, ProviderEvent,
    ProviderSession, VoiceEndpoint, pcm::Resampler,
};

const NO_SPEECH_TIMEOUT: Duration = Duration::from_secs(8);
const ENDPOINTING_TIMEOUT: Duration = Duration::from_secs(3);

pub(super) enum TurnError {
    Disconnected,
    Report(ErrorCode),
}

impl From<EndpointError> for TurnError {
    fn from(error: EndpointError) -> Self {
        match error {
            EndpointError::Disconnected => Self::Disconnected,
            EndpointError::InvalidMessage => Self::Report(ErrorCode::InvalidMessage),
        }
    }
}

impl From<ProviderError> for TurnError {
    fn from(error: ProviderError) -> Self {
        Self::Report(match error {
            ProviderError::Authentication => ErrorCode::ProviderAuthentication,
            ProviderError::Unavailable => ErrorCode::ProviderUnavailable,
            ProviderError::UsageLimit => ErrorCode::ProviderUsageLimit,
            ProviderError::Response => ErrorCode::ProviderResponse,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Listening,
    InputFinished,
    Thinking,
    Speaking,
}

pub(super) struct Turn {
    phase: Phase,
    speech_detected: bool,
    input: Resampler,
    output: Resampler,
    input_limit: usize,
    provider_output_limit: usize,
    pub(super) input_bytes: usize,
    pub(super) provider_output_bytes: usize,
    no_speech_deadline: Instant,
    capture_deadline: Instant,
}

impl Turn {
    pub(super) fn new(input: AudioFormat, output: AudioFormat) -> Self {
        let now = Instant::now();
        Self {
            phase: Phase::Listening,
            speech_detected: false,
            input: Resampler::new(input.rate(), PROVIDER_AUDIO.rate()),
            output: Resampler::new(PROVIDER_AUDIO.rate(), output.rate()),
            input_limit: input.bytes_per_second() * MAX_INPUT_SECONDS,
            provider_output_limit: PROVIDER_AUDIO.bytes_per_second() * MAX_OUTPUT_SECONDS,
            input_bytes: 0,
            provider_output_bytes: 0,
            no_speech_deadline: now + NO_SPEECH_TIMEOUT,
            capture_deadline: now + Duration::from_secs(MAX_INPUT_SECONDS as u64),
        }
    }

    pub(super) async fn drive(
        &mut self,
        endpoint: &mut dyn VoiceEndpoint,
        session: &mut dyn ProviderSession,
    ) -> Result<Outcome, TurnError> {
        loop {
            let capturing = matches!(self.phase, Phase::Listening | Phase::InputFinished);
            tokio::select! {
                message = endpoint.receive() => {
                    if self.handle_input(message?, session).await? {
                        return Ok(Outcome::Cancelled);
                    }
                }
                event = session.next_event() => {
                    if matches!(&event, Err(ProviderError::UsageLimit)) && self.phase == Phase::Speaking {
                        send_audio(endpoint, self.output.finish()).await?;
                    }
                    if let Some(outcome) = self.handle_provider(event?, endpoint).await? {
                        return Ok(outcome);
                    }
                }
                () = sleep_until(self.no_speech_deadline), if capturing && !self.speech_detected => {
                    return Ok(Outcome::NoSpeech);
                }
                () = sleep_until(self.capture_deadline), if capturing => {
                    return if self.speech_detected {
                        Err(TurnError::Report(ErrorCode::Timeout))
                    } else {
                        Ok(Outcome::NoSpeech)
                    };
                }
            }
        }
    }

    async fn handle_input(
        &mut self,
        input: EndpointInput,
        session: &mut dyn ProviderSession,
    ) -> Result<bool, TurnError> {
        match input {
            EndpointInput::Control(ClientEvent::Cancel) => return Ok(true),
            EndpointInput::Control(ClientEvent::Start { .. }) => {
                return Err(TurnError::Report(ErrorCode::InvalidMessage));
            }
            EndpointInput::Control(ClientEvent::FinishInput) => {
                if self.phase == Phase::Listening {
                    self.phase = Phase::InputFinished;
                    self.capture_deadline = self
                        .capture_deadline
                        .min(Instant::now() + ENDPOINTING_TIMEOUT);
                    let last_sample = self.input.finish();
                    if !last_sample.is_empty() {
                        session.append(last_sample).await?;
                    }
                    session.finish_input().await?;
                }
            }
            EndpointInput::Audio(pcm) => {
                if pcm.len() > MAX_FRAME_BYTES || !valid_pcm(&pcm) {
                    return Err(TurnError::Report(ErrorCode::InvalidMessage));
                }
                // Microphone packets already in flight can arrive after provider VAD.
                if self.phase == Phase::Listening {
                    self.input_bytes += pcm.len();
                    if self.input_bytes > self.input_limit {
                        return Err(TurnError::Report(ErrorCode::AudioLimit));
                    }
                    let pcm = self.input.convert(pcm);
                    if !pcm.is_empty() {
                        session.append(pcm).await?;
                    }
                }
            }
        }
        Ok(false)
    }

    async fn handle_provider(
        &mut self,
        event: ProviderEvent,
        endpoint: &mut dyn VoiceEndpoint,
    ) -> Result<Option<Outcome>, TurnError> {
        match event {
            ProviderEvent::SpeechStarted => self.speech_detected = true,
            ProviderEvent::SpeechEnded
                if matches!(self.phase, Phase::Listening | Phase::InputFinished) =>
            {
                self.phase = Phase::Thinking;
                send(endpoint, ServerEvent::Thinking).await?;
            }
            ProviderEvent::Transcript(text) if self.phase == Phase::Thinking => {
                if text.trim().is_empty() || text.chars().count() > MAX_TRANSCRIPT_CHARS {
                    return Err(ProviderError::Response.into());
                }
                send(endpoint, ServerEvent::Transcript { text }).await?;
            }
            ProviderEvent::Reply(text) if self.phase == Phase::Thinking => {
                if text.trim().is_empty() || text.chars().count() > MAX_REPLY_CHARS {
                    return Err(ProviderError::Response.into());
                }
                send(endpoint, ServerEvent::Reply { text }).await?;
            }
            ProviderEvent::Audio(pcm)
                if matches!(self.phase, Phase::Thinking | Phase::Speaking) =>
            {
                if !valid_pcm(&pcm) {
                    return Err(ProviderError::Response.into());
                }
                self.provider_output_bytes += pcm.len();
                if self.provider_output_bytes > self.provider_output_limit {
                    return Err(TurnError::Report(ErrorCode::AudioLimit));
                }
                if self.phase == Phase::Thinking {
                    self.phase = Phase::Speaking;
                    send(endpoint, ServerEvent::Speaking).await?;
                }
                send_audio(endpoint, self.output.convert(pcm)).await?;
            }
            ProviderEvent::Completed if self.phase == Phase::Speaking => {
                send_audio(endpoint, self.output.finish()).await?;
                return Ok(Some(Outcome::Completed));
            }
            ProviderEvent::NoSpeech if self.phase == Phase::InputFinished => {
                return Ok(Some(Outcome::NoSpeech));
            }
            _ => return Err(ProviderError::Response.into()),
        }
        Ok(None)
    }
}

fn valid_pcm(pcm: &[u8]) -> bool {
    !pcm.is_empty() && pcm.len().is_multiple_of(size_of::<i16>())
}

async fn send_audio(endpoint: &mut dyn VoiceEndpoint, pcm: Bytes) -> Result<(), EndpointError> {
    for offset in (0..pcm.len()).step_by(MAX_FRAME_BYTES) {
        let chunk = pcm.slice(offset..(offset + MAX_FRAME_BYTES).min(pcm.len()));
        endpoint.send(EndpointOutput::Audio(chunk)).await?;
    }
    Ok(())
}
pub(super) async fn send(
    endpoint: &mut dyn VoiceEndpoint,
    event: ServerEvent,
) -> Result<(), EndpointError> {
    endpoint.send(EndpointOutput::Control(event)).await
}
