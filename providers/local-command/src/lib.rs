mod process;

use std::{future::pending, path::PathBuf, process::Stdio, sync::Arc};

use async_trait::async_trait;
use bytes::Bytes;
use echo_protocol::{
    MAX_FRAME_BYTES, MAX_INPUT_SECONDS, MAX_OUTPUT_SECONDS, MAX_REPLY_CHARS, MAX_TRANSCRIPT_CHARS,
};
use echo_voice::{
    LocalActivity, PROVIDER_AUDIO, ProviderError, ProviderEvent, ProviderSession, VoiceProvider,
};
use tokio::{io::AsyncReadExt, process::Command, task::JoinHandle};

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
            reply_text: None,
            audio: Bytes::new(),
            result: Ok(()),
        }))
    }
}

struct LocalTurn {
    command: Arc<CommandSpec>,
    activity: LocalActivity,
    input: Vec<u8>,
    reported_end: bool,
    reply: Option<JoinHandle<Result<Rendered, ProviderError>>>,
    reply_text: Option<String>,
    audio: Bytes,
    result: Result<(), ProviderError>,
}

struct Rendered {
    audio: Bytes,
    transcript: Option<String>,
    reply_text: Option<String>,
    result: Result<(), ProviderError>,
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
            let rendered = result.map_err(|_| ProviderError::Unavailable)??;
            self.audio = rendered.audio;
            self.result = rendered.result;
            self.reply_text = rendered.reply_text;
            if let Some(text) = rendered.transcript {
                return Ok(ProviderEvent::Transcript(text));
            }
        }
        if let Some(text) = self.reply_text.take() {
            return Ok(ProviderEvent::Reply(text));
        }
        if self.audio.is_empty() {
            std::mem::replace(&mut self.result, Ok(()))?;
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

async fn render(command: Arc<CommandSpec>, input: Vec<u8>) -> Result<Rendered, ProviderError> {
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
    let result = match status.code() {
        Some(0) => Ok(()),
        Some(3) => Err(ProviderError::Authentication),
        Some(4) => Err(ProviderError::UsageLimit),
        Some(5) => Err(ProviderError::Response),
        _ => Err(ProviderError::Unavailable),
    };
    let transcript =
        read_text(&outgoing.with_extension("transcript"), MAX_TRANSCRIPT_CHARS).await?;
    let reply_text = match status.code() {
        Some(0 | 4 | 5 | 6) => read_text(&outgoing.with_extension("txt"), MAX_REPLY_CHARS).await?,
        _ => None,
    };
    let (audio, result) = match status.code() {
        Some(0) => match read_audio(&outgoing).await {
            Ok(audio) => (audio, result),
            Err(error) => (Bytes::new(), Err(error)),
        },
        Some(4 | 6) => (read_audio(&outgoing).await.unwrap_or_default(), result),
        _ => (Bytes::new(), result),
    };
    Ok(Rendered {
        audio,
        transcript,
        reply_text,
        result,
    })
}

async fn read_audio(outgoing: &std::path::Path) -> Result<Bytes, ProviderError> {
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

async fn read_text(
    path: &std::path::Path,
    max_chars: usize,
) -> Result<Option<String>, ProviderError> {
    let max_bytes = (max_chars * 4) as u64;
    let file = match tokio::fs::File::open(path).await {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(ProviderError::Response),
    };
    let mut text = String::new();
    file.take(max_bytes + 1)
        .read_to_string(&mut text)
        .await
        .map_err(|_| ProviderError::Response)?;
    if text.len() as u64 > max_bytes || text.chars().count() > max_chars || text.trim().is_empty() {
        return Err(ProviderError::Response);
    }
    Ok(Some(text))
}

#[cfg(test)]
mod tests;
