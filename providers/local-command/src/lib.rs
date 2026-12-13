mod process;

use std::{future::pending, path::PathBuf, process::Stdio, sync::Arc};

use async_trait::async_trait;
use bytes::Bytes;
use echo_protocol::{MAX_FRAME_BYTES, MAX_INPUT_SECONDS, MAX_OUTPUT_SECONDS};
use echo_voice::{
    LocalActivity, PROVIDER_AUDIO, ProviderError, ProviderEvent, ProviderSession, VoiceProvider,
};
use tokio::{process::Command, task::JoinHandle};

const INPUT_LIMIT: usize = PROVIDER_AUDIO.bytes_per_second() * MAX_INPUT_SECONDS;
const OUTPUT_LIMIT: usize = PROVIDER_AUDIO.bytes_per_second() * MAX_OUTPUT_SECONDS;

pub struct LocalCommandProvider {
    command: Arc<CommandSpec>,
}

struct CommandSpec {
    program: PathBuf,
    script: PathBuf,
}

impl LocalCommandProvider {
    pub fn new(program: PathBuf, script: PathBuf) -> Self {
        Self {
            command: Arc::new(CommandSpec { program, script }),
        }
    }
}

#[async_trait]
impl VoiceProvider for LocalCommandProvider {
    async fn open(&self) -> Result<Box<dyn ProviderSession>, ProviderError> {
        Ok(Box::new(LocalTurn {
            command: self.command.clone(),
            activity: LocalActivity::default(),
            input: Vec::new(),
            reported_end: false,
            reply: None,
            audio: Bytes::new(),
        }))
    }
}

struct LocalTurn {
    command: Arc<CommandSpec>,
    activity: LocalActivity,
    input: Vec<u8>,
    reported_end: bool,
    reply: Option<JoinHandle<Result<Bytes, ProviderError>>>,
    audio: Bytes,
}

impl Drop for LocalTurn {
    fn drop(&mut self) {
        if let Some(reply) = &self.reply {
            reply.abort();
        }
    }
}

#[async_trait]
impl ProviderSession for LocalTurn {
    async fn append(&mut self, pcm: Bytes) -> Result<(), ProviderError> {
        if !self.activity.finished() {
            if self.input.len() + pcm.len() > INPUT_LIMIT {
                return Err(ProviderError::Response);
            }
            self.input.extend_from_slice(&pcm);
            self.activity.append(&pcm);
        }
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
            self.reply = Some(tokio::spawn(render(
                self.command.clone(),
                std::mem::take(&mut self.input),
            )));
            return Ok(ProviderEvent::SpeechEnded);
        }
        if let Some(reply) = &mut self.reply {
            let result = reply.await;
            self.reply = None;
            self.audio = result.map_err(|_| ProviderError::Unavailable)??;
        }
        if self.audio.is_empty() {
            return Ok(ProviderEvent::Completed);
        }
        let pcm = self.audio.split_to(self.audio.len().min(MAX_FRAME_BYTES));
        Ok(ProviderEvent::Audio(pcm))
    }

    async fn cancel(&mut self) -> Result<(), ProviderError> {
        if let Some(reply) = self.reply.take() {
            reply.abort();
            let _ = reply.await;
        }
        Ok(())
    }
}

async fn render(command: Arc<CommandSpec>, input: Vec<u8>) -> Result<Bytes, ProviderError> {
    let files = tokio::task::spawn_blocking(tempfile::tempdir)
        .await
        .map_err(|_| ProviderError::Unavailable)?
        .map_err(|_| ProviderError::Unavailable)?;
    let incoming = files.path().join("input.pcm");
    let outgoing = files.path().join("reply.pcm");
    tokio::fs::write(&incoming, input)
        .await
        .map_err(|_| ProviderError::Unavailable)?;
    let mut child = Command::new(&command.program);
    child
        .arg(&command.script)
        .arg(incoming)
        .arg(&outgoing)
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    let status = process::LocalProcess::spawn(&mut child)
        .map_err(|_| ProviderError::Unavailable)?
        .wait()
        .await
        .map_err(|_| ProviderError::Unavailable)?;
    match status.code() {
        Some(0) => {}
        Some(3) => return Err(ProviderError::Authentication),
        Some(4) => return Err(ProviderError::UsageLimit),
        _ => return Err(ProviderError::Unavailable),
    }
    let len = tokio::fs::metadata(&outgoing)
        .await
        .map_err(|_| ProviderError::Response)?
        .len();
    if len == 0 || len > OUTPUT_LIMIT as u64 || !len.is_multiple_of(2) {
        return Err(ProviderError::Response);
    }
    tokio::fs::read(outgoing)
        .await
        .map(Bytes::from)
        .map_err(|_| ProviderError::Response)
}

#[cfg(test)]
mod tests;
