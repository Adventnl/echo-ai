use std::{f64::consts::TAU, future::pending, sync::LazyLock};

use async_trait::async_trait;
use bytes::Bytes;
use echo_voice::{
    LocalActivity, PROVIDER_AUDIO, ProviderError, ProviderEvent, ProviderSession, VoiceProvider,
};

const RATE: usize = PROVIDER_AUDIO.rate() as usize;
const CHUNK_SAMPLES: usize = RATE / 50;
const REPLY_SAMPLES: usize = RATE / 2;
const TONE_FREQUENCY: f64 = 440.0;
const TONE_AMPLITUDE: f64 = 2_000.0;

static REPLY_TONE: LazyLock<Vec<u8>> = LazyLock::new(|| {
    (0..REPLY_SAMPLES)
        .flat_map(|sample| {
            let amplitude = f64::sin(TAU * TONE_FREQUENCY * sample as f64 / RATE as f64);
            ((amplitude * TONE_AMPLITUDE) as i16).to_le_bytes()
        })
        .collect()
});

pub struct MockProvider;

#[async_trait]
impl VoiceProvider for MockProvider {
    async fn open(&self) -> Result<Box<dyn ProviderSession>, ProviderError> {
        Ok(Box::<MockTurn>::default())
    }
}

#[derive(Default)]
struct MockTurn {
    activity: LocalActivity,
    reported_end: bool,
    played_samples: usize,
}

#[async_trait]
impl ProviderSession for MockTurn {
    async fn append(&mut self, pcm: Bytes) -> Result<(), ProviderError> {
        self.activity.append(&pcm);
        Ok(())
    }

    async fn finish_input(&mut self) -> Result<(), ProviderError> {
        self.activity.finish();
        Ok(())
    }

    async fn next_event(&mut self) -> Result<ProviderEvent, ProviderError> {
        if self.activity.take_start() {
            return Ok(ProviderEvent::SpeechStarted);
        }
        if !self.activity.finished() {
            return pending().await;
        }
        if !self.activity.heard() {
            return Ok(ProviderEvent::NoSpeech);
        }
        if !self.reported_end {
            self.reported_end = true;
            return Ok(ProviderEvent::SpeechEnded);
        }
        if self.played_samples == REPLY_SAMPLES {
            return Ok(ProviderEvent::Completed);
        }
        let end = (self.played_samples + CHUNK_SAMPLES).min(REPLY_SAMPLES);
        let bytes = self.played_samples * size_of::<i16>()..end * size_of::<i16>();
        self.played_samples = end;
        Ok(ProviderEvent::Audio(Bytes::from_static(&REPLY_TONE[bytes])))
    }

    async fn cancel(&mut self) -> Result<(), ProviderError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn isolated_noise_peaks_do_not_hold_the_mock_turn_open() {
        let mut turn = MockTurn::default();
        let voice = vec![900_i16; CHUNK_SAMPLES];
        turn.append(pcm(voice)).await.unwrap();
        assert!(matches!(
            turn.next_event().await.unwrap(),
            ProviderEvent::SpeechStarted
        ));

        let mut quiet = vec![110_i16; CHUNK_SAMPLES];
        quiet[0] = 900;
        for _ in 0..30 {
            turn.append(pcm(quiet.iter().copied())).await.unwrap();
        }
        assert!(turn.activity.finished());
        assert!(matches!(
            turn.next_event().await.unwrap(),
            ProviderEvent::SpeechEnded
        ));
    }

    fn pcm(samples: impl IntoIterator<Item = i16>) -> Bytes {
        samples
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect::<Vec<_>>()
            .into()
    }
}
