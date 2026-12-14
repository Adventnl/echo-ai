use std::{
    env,
    fs::File,
    io::{ErrorKind, Read, Write},
    path::PathBuf,
};

use anyhow::{Context, Result, ensure};
use axum::{Json, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use super::{ApiError, Dashboard};

#[derive(Clone)]
pub(crate) struct ChatGptModel {
    pub(crate) path: PathBuf,
    pub(crate) fallback: String,
}

impl ChatGptModel {
    pub(crate) fn from_environment() -> Option<Self> {
        Some(Self {
            path: env::var_os("ECHO_AI_CHATGPT_MODEL_FILE")?.into(),
            fallback: env::var("ECHO_AI_CHATGPT_MODEL").ok()?,
        })
    }

    fn load(&self) -> Result<Selection> {
        let model = match File::open(&self.path) {
            Ok(file) => {
                let mut model = String::new();
                file.take(129).read_to_string(&mut model)?;
                ensure!(valid(&model), "invalid saved ChatGPT model");
                model
            }
            Err(error) if error.kind() == ErrorKind::NotFound => self.fallback.clone(),
            Err(error) => return Err(error.into()),
        };
        Ok(Selection { model })
    }

    fn save(&self, selection: Selection) -> Result<Selection> {
        let directory = self
            .path
            .parent()
            .context("missing model settings directory")?;
        let mut temporary = NamedTempFile::new_in(directory)?;
        temporary.write_all(selection.model.as_bytes())?;
        temporary.as_file().sync_all()?;
        temporary.persist(&self.path)?;
        Ok(selection)
    }
}

#[derive(Deserialize, Serialize)]
pub(super) struct Selection {
    model: String,
}

fn valid(model: &str) -> bool {
    (1..=128).contains(&model.len())
        && model.as_bytes()[0].is_ascii_alphanumeric()
        && model
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.:".contains(&byte))
}

fn settings(state: Dashboard) -> Result<ChatGptModel, ApiError> {
    state
        .model
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Start Echo AI in ChatGPT mode."))
}

async fn model_file(
    operation: impl FnOnce() -> Result<Selection> + Send + 'static,
) -> Result<Json<Selection>, ApiError> {
    let result = tokio::task::spawn_blocking(operation)
        .await
        .context("model settings task")
        .and_then(|result| result);
    match result {
        Ok(selection) => Ok(Json(selection)),
        Err(error) => {
            tracing::warn!(%error, "ChatGPT model settings operation failed");
            Err(ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "Could not access the model setting. Try again.",
            ))
        }
    }
}

pub(super) async fn load(State(state): State<Dashboard>) -> Result<Json<Selection>, ApiError> {
    let settings = settings(state)?;
    model_file(move || settings.load()).await
}

pub(super) async fn save(
    State(state): State<Dashboard>,
    Json(selection): Json<Selection>,
) -> Result<Json<Selection>, ApiError> {
    let settings = settings(state)?;
    if !valid(&selection.model) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Enter a valid model ID.",
        ));
    }
    model_file(move || settings.save(selection)).await
}
