use std::{env, path::PathBuf, sync::Arc};

use anyhow::{Context, Result};
use clap::Parser;
use echo_provider_local_command::LocalCommandProvider;
use echo_provider_mock::MockProvider;
use echo_provider_openai::OpenAiProvider;
use echo_voice::VoiceProvider;
use tokio::net::TcpListener;
use tracing_subscriber::{Layer, filter::filter_fn, layer::SubscriberExt, util::SubscriberInitExt};

use crate::{
    config::{self, ProviderConfig},
    routes, shutdown,
};

#[derive(Parser)]
#[command(about = "Run the Echo AI voice Core")]
struct Args {
    #[arg(long, default_value = "config/development.example.toml")]
    config: PathBuf,
}

pub(super) async fn run() -> Result<()> {
    let args = Args::parse();
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer().with_filter(filter_fn(|metadata| {
                !metadata.target().starts_with("tungstenite")
                    && !metadata.target().starts_with("tokio_tungstenite")
            })),
        )
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let config = config::Config::load(&args.config).await?;
    let token = config::voice_token()?;
    let (provider, provider_name) = build_provider(config.provider)?;
    let state = routes::CoreState::new(provider, token, config.max_turns);
    let listener = TcpListener::bind(config.listen)
        .await
        .context("bind Core address")?;
    tracing::info!(address = %listener.local_addr()?, provider = provider_name, "Core listening");
    axum::serve(listener, routes::router(state))
        .with_graceful_shutdown(shutdown::wait())
        .await
        .context("serve Core")
}

fn build_provider(config: ProviderConfig) -> Result<(Arc<dyn VoiceProvider>, &'static str)> {
    match config {
        ProviderConfig::LocalCommand { program, script } => Ok((
            Arc::new(LocalCommandProvider::new(program, script)),
            "local_command",
        )),
        ProviderConfig::Mock => Ok((Arc::new(MockProvider), "mock")),
        ProviderConfig::OpenAi { model, voice } => {
            let key =
                env::var("OPENAI_API_KEY").context("set OPENAI_API_KEY for the OpenAI provider")?;
            let provider = OpenAiProvider::new(&key, model, voice)?;
            Ok((Arc::new(provider), "openai"))
        }
    }
}
