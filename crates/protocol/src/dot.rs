//! Wire types for the installed Dot firmware's host controller interface.
use bytes::{BufMut, Bytes, BytesMut};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const CONTROL_PATH: &str = "/control";
pub const DATA_PATH: &str = "/data";
pub const TOKEN_HEADER: &str = "x-em-token";
pub const TLS_NAME: &str = "echomuse-controller";
pub const DISCOVERY_TYPE: &str = "_emcontroller._tcp.local.";
pub const SPEAKER_PERIOD_BYTES: usize = 4096;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ControlEvent {
    Register {
        device_id: String,
        version: String,
        capabilities: Vec<String>,
    },
    Button {
        #[serde(rename = "clickType")]
        click_type: u16,
        down: bool,
        #[serde(default, rename = "heldMs")]
        held_ms: u32,
        muted: Option<bool>,
    },
    MuteState {
        muted: bool,
    },
    VolumeState {
        level: u8,
    },
    OwwWake {
        session: Option<u32>,
        #[serde(default)]
        barge: bool,
    },
    ListenState {
        state: ListenMode,
    },
    ListenEnd {
        session: u32,
        reason: ListenEndReason,
    },
    PlaybackStats,
    Stats {
        #[serde(flatten)]
        values: Map<String, Value>,
    },
    Log {
        level: String,
        message: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ListenMode {
    Local,
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListenEndReason {
    AckTimeout,
    MaxOpen,
    Muted,
    Link,
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DataHello {
    Identify { device_id: String },
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    Ack {
        device_id: String,
        features: &'static [&'static str],
        time_ms: u64,
    },
    Config {
        #[serde(flatten)]
        values: Map<String, Value>,
    },
    ListenAck {
        session: u32,
    },
    ListenClose {
        session: u32,
        reason: &'static str,
    },
    MicStart {
        lock_mic: bool,
    },
    MicStop,
    SpeakerFlush,
    VolumeSet {
        level: u8,
    },
    Identify,
    LedAnim {
        anim: Animation,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct Animation {
    pub pattern: &'static str,
    pub colors: Vec<[u8; 3]>,
    #[serde(rename = "periodMs")]
    pub period_ms: u32,
    #[serde(rename = "ttlSec")]
    pub ttl_seconds: u32,
    pub listening: bool,
}

#[derive(Debug, PartialEq)]
pub enum Capture {
    Pcm {
        session: Option<u32>,
        sequence: u16,
        samples: Bytes,
    },
    SpeechEnded,
    NoSpeech,
}

impl Capture {
    pub fn decode(frame: Bytes) -> Option<Self> {
        let (session, header) = match *frame.first()? {
            1 if frame.len() == 4 => {
                return match frame[3] {
                    4 => Some(Self::SpeechEnded),
                    5 => Some(Self::NoSpeech),
                    _ => None,
                };
            }
            1 if frame.len() >= 3 => (None, 3),
            7 if frame.len() >= 7 => (Some(u32::from_be_bytes(frame[1..5].try_into().ok()?)), 7),
            _ => return None,
        };
        let len = frame.len() - header;
        if len == 0 || len > super::MAX_FRAME_BYTES || !len.is_multiple_of(2) {
            return None;
        }
        Some(Self::Pcm {
            session,
            sequence: u16::from_be_bytes(frame[header - 2..header].try_into().ok()?),
            samples: frame.slice(header..),
        })
    }
}

pub fn speaker_period(pcm: &[u8]) -> Option<Bytes> {
    if pcm.is_empty() || pcm.len() > SPEAKER_PERIOD_BYTES || !pcm.len().is_multiple_of(2) {
        return None;
    }
    let mut frame = BytesMut::with_capacity(SPEAKER_PERIOD_BYTES + 1);
    frame.put_u8(2);
    frame.extend_from_slice(pcm);
    frame.resize(SPEAKER_PERIOD_BYTES + 1, 0);
    Some(frame.freeze())
}

pub const SPEAKER_END: Bytes = Bytes::from_static(&[3]);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_pcm_and_direction_specific_frames() {
        assert_eq!(
            Capture::decode(Bytes::from_static(&[7, 0, 0, 0, 9, 255, 255, 1, 2])),
            Some(Capture::Pcm {
                session: Some(9),
                sequence: u16::MAX,
                samples: Bytes::from_static(&[1, 2])
            })
        );
        assert_eq!(
            Capture::decode(Bytes::from_static(&[1, 0, 3, 4])),
            Some(Capture::SpeechEnded)
        );
        assert_eq!(
            Capture::decode(Bytes::from_static(&[1, 0, 4, 5])),
            Some(Capture::NoSpeech)
        );
        assert_eq!(Capture::decode(Bytes::from_static(&[1, 0, 0, 3])), None);
        assert_eq!(Capture::decode(SPEAKER_END), None);
        let output = speaker_period(&[1, 2]).unwrap();
        assert_eq!(&output[..4], &[2, 1, 2, 0]);
        assert_eq!(output.len(), SPEAKER_PERIOD_BYTES + 1);
    }
}
