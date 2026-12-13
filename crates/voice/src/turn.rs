use std::time::Duration;

use echo_protocol::{ClientEvent, ErrorCode, Outcome, ServerEvent};
use tokio::time::timeout;
use uuid::Uuid;

use crate::{EndpointInput, PROVIDER_AUDIO, ProviderError, VoiceEndpoint, VoiceProvider};

mod stream;

use stream::{Turn, TurnError, send};

const START_TIMEOUT: Duration = Duration::from_secs(5);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const CANCEL_TIMEOUT: Duration = Duration::from_millis(500);
const TURN_TIMEOUT: Duration = Duration::from_secs(80);

pub async fn serve_turn(endpoint: &mut dyn VoiceEndpoint, provider: &dyn VoiceProvider) {
    let session_id = Uuid::new_v4();
    let result = timeout(TURN_TIMEOUT, start_turn(endpoint, provider, session_id))
        .await
        .unwrap_or(Err(TurnError::Report(ErrorCode::Timeout)));

    let event = match result {
        Ok(outcome) => {
            tracing::info!(%session_id, ?outcome, "voice turn ended");
            ServerEvent::Finished { outcome }
        }
        Err(TurnError::Disconnected) => {
            tracing::debug!(%session_id, "voice endpoint disconnected");
            return;
        }
        Err(TurnError::Report(code)) => {
            tracing::warn!(%session_id, ?code, "voice turn failed");
            ServerEvent::Error { code }
        }
    };
    if !matches!(
        timeout(START_TIMEOUT, send(endpoint, event)).await,
        Ok(Ok(()))
    ) {
        tracing::debug!(%session_id, "could not deliver voice turn result");
    }
}

async fn start_turn(
    endpoint: &mut dyn VoiceEndpoint,
    provider: &dyn VoiceProvider,
    session_id: Uuid,
) -> Result<Outcome, TurnError> {
    let start = timeout(START_TIMEOUT, endpoint.receive())
        .await
        .map_err(|_| TurnError::Report(ErrorCode::Timeout))??;
    let EndpointInput::Control(ClientEvent::Start { input, output }) = start else {
        return Err(TurnError::Report(ErrorCode::InvalidMessage));
    };
    if input.rate() > PROVIDER_AUDIO.rate() || output.rate() < PROVIDER_AUDIO.rate() {
        return Err(TurnError::Report(ErrorCode::UnsupportedAudio));
    }

    let mut session = tokio::select! {
        biased;
        input = endpoint.receive() => return match input? {
            EndpointInput::Control(ClientEvent::Cancel) => Ok(Outcome::Cancelled),
            _ => Err(TurnError::Report(ErrorCode::InvalidMessage)),
        },
        session = timeout(CONNECT_TIMEOUT, provider.open()) => {
            session.map_err(|_| ProviderError::Unavailable)??
        },
    };
    send(
        endpoint,
        ServerEvent::Ready {
            session_id,
            input,
            output,
        },
    )
    .await?;
    tracing::info!(%session_id, ?input, ?output, "voice turn started");

    let mut turn = Turn::new(input, output);
    let result = turn.drive(endpoint, session.as_mut()).await;
    tracing::debug!(
        %session_id,
        microphone_bytes = turn.input_bytes,
        provider_audio_bytes = turn.provider_output_bytes,
        "voice audio transferred"
    );
    if !matches!(result, Ok(Outcome::Completed))
        && !matches!(timeout(CANCEL_TIMEOUT, session.cancel()).await, Ok(Ok(())))
    {
        tracing::debug!(%session_id, "provider did not receive cancellation before disconnect");
    }
    result
}
