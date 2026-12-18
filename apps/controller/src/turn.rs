mod core;

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use bytes::{Bytes, BytesMut};
use echo_protocol::{
    ClientEvent, ErrorCode, MAX_FRAME_BYTES, Outcome, ServerEvent,
    dot::{Capture, Command, SPEAKER_END, SPEAKER_PERIOD_BYTES, speaker_period},
};
use tokio::{
    sync::{Notify, mpsc},
    time::{Instant, sleep_until, timeout},
};
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{live::Live, ring::Phase};
pub use core::Core;

pub struct Turn {
    pub live: Live,
    pub key: Uuid,
    pub session: Option<u32>,
    pub capture: mpsc::Receiver<Capture>,
    pub stop: CancellationToken,
    pub playback: Arc<Notify>,
    pub draining: Arc<AtomicBool>,
    pub commands: mpsc::Sender<Command>,
    pub frames: mpsc::Sender<Bytes>,
}

const IO_TIMEOUT: Duration = Duration::from_secs(2);

impl Turn {
    pub async fn run(mut self) {
        let trigger = if self.session.is_some() {
            "Wake word"
        } else {
            "Action button"
        };
        self.live
            .log("info", "echo-ai", &format!("{trigger} · listening"));
        self.live.phase(self.key, Phase::Listening);
        let mut audio = Speaker::default();
        let stop = self.stop.clone();
        let mut capturing = true;
        let result = tokio::select! {
            biased;
            _ = stop.cancelled() => Ok(Outcome::Cancelled),
            attempt = timeout(Duration::from_secs(85), self.exchange(&mut audio, &mut capturing)) => {
                attempt.context("turn timed out").and_then(|result| result)
            }
        };
        let reason = match &result {
            Ok(Outcome::Completed) => "complete",
            Ok(Outcome::NoSpeech) => "no speech",
            Ok(Outcome::Cancelled) => "cancelled",
            Err(error) => {
                self.live.log("error", "echo-ai", &error.to_string());
                "error"
            }
        };
        self.cleanup(&result, &audio, capturing).await;
        self.live
            .log("info", "echo-ai", &format!("Turn ended · {reason}"));
        self.live.end_turn(self.key, self.session.is_none());
    }

    async fn exchange(&mut self, audio: &mut Speaker, capturing: &mut bool) -> Result<Outcome> {
        if let Some(session) = self.session {
            self.command(Command::ListenAck { session }).await?;
        } else {
            self.command(Command::MicStop).await?;
            self.command(Command::MicStart { lock_mic: true }).await?;
        }
        let mut core = self.live.shared().core.connect().await?;
        let mut captured = false;
        loop {
            tokio::select! {
                biased;
                message = core::receive(&mut core) => match message? {
                    Message::Text(text) => match serde_json::from_str(&text)? {
                        ServerEvent::Thinking => {
                            if *capturing { self.close_capture("end_of_speech").await?; }
                            *capturing = false;
                            self.stage(Phase::Thinking, "Thinking");
                        }
                        ServerEvent::Reply { text } => self.live.log("info", "voice-reply", &text),
                        ServerEvent::Transcript { text } => self.live.log("info", "voice-transcript", &text),
                        ServerEvent::Speaking => {
                            if *capturing { self.close_capture("end_of_speech").await?; }
                            *capturing = false;
                            self.stage(Phase::Speaking, "Speaking");
                            audio.speaking = true;
                        }
                        ServerEvent::Finished { outcome } => {
                            if outcome == Outcome::Completed && audio.speaking {
                                audio.finish(self).await?;
                            }
                            return Ok(outcome);
                        }
                        ServerEvent::Error { code } => {
                            if code == ErrorCode::ProviderUsageLimit && audio.speaking
                                && let Err(error) = audio.finish(self).await
                            {
                                self.live.log("warn", "echo-ai", &error.to_string());
                            }
                            return Err(core::voice_error(code));
                        }
                        ServerEvent::Ready { .. } => anyhow::bail!("unexpected Core handshake"),
                    },
                    Message::Binary(pcm) => {
                        ensure!(audio.speaking && !pcm.is_empty() && pcm.len() <= MAX_FRAME_BYTES
                            && pcm.len().is_multiple_of(2), "invalid Core speaker audio");
                        audio.append(self, &pcm).await?;
                    }
                    _ => anyhow::bail!("unexpected Core voice frame"),
                },
                frame = self.capture.recv(), if *capturing => match frame.context("microphone link ended")? {
                    Capture::Pcm { samples, .. } => {
                        if !captured { tracing::debug!("Dot microphone is streaming to Core"); }
                        captured = true;
                        core::send_frame(&mut core, Message::Binary(samples)).await?;
                    },
                    Capture::SpeechEnded => {
                        core::send(&mut core, ClientEvent::FinishInput).await?;
                        self.close_capture("end_of_speech").await?;
                        *capturing = false;
                    }
                    Capture::NoSpeech => {
                        let _ = core::send(&mut core, ClientEvent::Cancel).await;
                        return Ok(Outcome::NoSpeech);
                    }
                },
            }
        }
    }

    fn stage(&self, phase: Phase, label: &str) {
        self.live.phase(self.key, phase);
        self.live.log("info", "echo-ai", label);
    }

    async fn cleanup(&self, result: &Result<Outcome>, audio: &Speaker, capturing: bool) {
        if !self.live.turn_is_current(self.key) {
            return;
        }
        if capturing && let Err(error) = self.close_capture("turn_ended").await {
            self.live.log("warn", "echo-ai", &error.to_string());
        }
        if !matches!(result, Ok(Outcome::Completed)) && audio.speaking && !audio.played {
            let _ = self.command(Command::SpeakerFlush).await;
            if !audio.eos {
                let _ = self.frame(SPEAKER_END).await;
            }
        }
        match result {
            Ok(Outcome::Completed | Outcome::NoSpeech | Outcome::Cancelled) => {
                self.live.phase(self.key, Phase::Complete)
            }
            Err(_) => self.live.phase(self.key, Phase::Error),
        }
    }

    async fn close_capture(&self, reason: &'static str) -> Result<()> {
        self.command(match self.session {
            Some(session) => Command::ListenClose { session, reason },
            None => Command::MicStop,
        })
        .await
    }

    async fn command(&self, command: Command) -> Result<()> {
        timeout(IO_TIMEOUT, self.commands.send(command))
            .await?
            .context("control link ended")
    }

    async fn frame(&self, frame: Bytes) -> Result<()> {
        timeout(IO_TIMEOUT, self.frames.send(frame))
            .await?
            .context("audio link ended")
    }
}

#[derive(Default)]
struct Speaker {
    pending: BytesMut,
    next_period: Option<Instant>,
    speaking: bool,
    eos: bool,
    played: bool,
}

impl Speaker {
    async fn append(&mut self, turn: &Turn, pcm: &[u8]) -> Result<()> {
        self.pending.extend_from_slice(pcm);
        while self.pending.len() >= SPEAKER_PERIOD_BYTES {
            let period = self.pending.split_to(SPEAKER_PERIOD_BYTES);
            self.period(turn, &period).await?;
        }
        Ok(())
    }

    async fn period(&mut self, turn: &Turn, pcm: &[u8]) -> Result<()> {
        let now = Instant::now();
        let due = self
            .next_period
            .unwrap_or(now)
            .max(now - Duration::from_millis(250));
        sleep_until(due).await;
        turn.frame(speaker_period(pcm).context("invalid speaker period")?)
            .await?;
        self.next_period = Some(due + Duration::from_micros(42_667));
        Ok(())
    }

    async fn finish(&mut self, turn: &Turn) -> Result<()> {
        if !self.pending.is_empty() {
            let last = self.pending.split();
            self.period(turn, &last).await?;
        }
        turn.draining.store(true, Ordering::Release);
        turn.frame(SPEAKER_END).await?;
        self.eos = true;
        timeout(Duration::from_secs(4), turn.playback.notified())
            .await
            .context("Dot did not confirm speaker playback")?;
        self.played = true;
        Ok(())
    }
}
