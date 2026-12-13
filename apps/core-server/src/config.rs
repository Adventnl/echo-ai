use std::{env, net::SocketAddr, path::Path};

use anyhow::{Context, Result, ensure};
use echo_protocol::VOICE_TOKEN_ENV;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Config {
    pub(super) listen: SocketAddr,
    pub(super) max_turns: usize,
    pub(super) provider: ProviderConfig,
}

impl Config {
    pub(super) async fn load(path: &Path) -> Result<Self> {
        let contents = tokio::fs::read_to_string(path)
            .await
            .with_context(|| format!("read configuration at {}", path.display()))?;
        let config: Self = toml::from_str(&contents).map_err(|error: toml::de::Error| {
            let line = error.span().map_or(1, |span| {
                contents.as_bytes()[..span.start.min(contents.len())]
                    .iter()
                    .filter(|&&byte| byte == b'\n')
                    .count()
                    + 1
            });
            anyhow::anyhow!("invalid configuration at {}:{line}", path.display())
        })?;
        ensure!(
            config.listen.ip().is_loopback(),
            "Core must bind to a loopback address"
        );
        ensure!(
            (1..=32).contains(&config.max_turns),
            "max_turns must be between 1 and 32"
        );
        Ok(config)
    }
}

pub(super) fn voice_token() -> Result<String> {
    let token = env::var(VOICE_TOKEN_ENV)
        .with_context(|| format!("set {VOICE_TOKEN_ENV} before starting Core"))?;
    ensure!(
        (32..=256).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_graphic()),
        "{VOICE_TOKEN_ENV} must contain 32–256 visible ASCII characters"
    );
    Ok(token)
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum ProviderConfig {
    Mock,
    LocalCommand {
        program: std::path::PathBuf,
        script: std::path::PathBuf,
    },
    #[serde(rename = "openai")]
    OpenAi {
        model: String,
        voice: String,
    },
}
