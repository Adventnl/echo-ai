use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const HEALTH_PATH: &str = "/health";
pub const READY_PATH: &str = "/ready";
pub const VOICE_PATH: &str = "/v1/connect/voice";
pub const VOICE_TOKEN_ENV: &str = "ECHO_AI_VOICE_TOKEN";
pub const MAX_FRAME_BYTES: usize = 8 * 1024;
pub const REPLY_TEXT_HEADER: &str = "echo-reply-text";
pub const TRANSCRIPT_TEXT_HEADER: &str = "echo-transcript-text";
pub const MAX_REPLY_CHARS: usize = 512;
pub const MAX_TRANSCRIPT_CHARS: usize = 512;
pub const MAX_INPUT_SECONDS: usize = 30;
pub const MAX_OUTPUT_SECONDS: usize = 40;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum AudioFormat {
    #[serde(rename = "pcm16_mono_16000")]
    Pcm16Mono16000,
    #[serde(rename = "pcm16_mono_24000")]
    Pcm16Mono24000,
    #[serde(rename = "pcm16_mono_48000")]
    Pcm16Mono48000,
}

impl AudioFormat {
    pub const fn rate(self) -> u32 {
        match self {
            Self::Pcm16Mono16000 => 16_000,
            Self::Pcm16Mono24000 => 24_000,
            Self::Pcm16Mono48000 => 48_000,
        }
    }

    pub const fn bytes_per_second(self) -> usize {
        self.rate() as usize * size_of::<i16>()
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ClientEvent {
    Start {
        input: AudioFormat,
        output: AudioFormat,
    },
    FinishInput,
    Cancel,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerEvent {
    Ready {
        session_id: Uuid,
        input: AudioFormat,
        output: AudioFormat,
    },
    Thinking,
    Transcript {
        text: String,
    },
    Reply {
        text: String,
    },
    Speaking,
    Finished {
        outcome: Outcome,
    },
    Error {
        code: ErrorCode,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Completed,
    Cancelled,
    NoSpeech,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidMessage,
    UnsupportedAudio,
    AudioLimit,
    Timeout,
    ProviderAuthentication,
    ProviderUnavailable,
    ProviderUsageLimit,
    ProviderResponse,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct StatusResponse {
    pub status: Status,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ok,
    Ready,
    Busy,
}

pub mod dot;
