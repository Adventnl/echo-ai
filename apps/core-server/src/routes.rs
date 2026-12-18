use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{State, WebSocketUpgrade},
    http::{HeaderMap, StatusCode, header::AUTHORIZATION},
    response::{IntoResponse, Response},
    routing::get,
};
use echo_protocol::{
    HEALTH_PATH, MAX_FRAME_BYTES, READY_PATH, REPLY_TEXT_HEADER, Status, StatusResponse,
    TRANSCRIPT_TEXT_HEADER, VOICE_PATH,
};
use echo_voice::VoiceProvider;
use subtle::ConstantTimeEq;
use tokio::sync::Semaphore;

mod endpoint;

use endpoint::WsEndpoint;

#[cfg(test)]
mod tests;

#[derive(Clone)]
pub(super) struct CoreState {
    provider: Arc<dyn VoiceProvider>,
    voice_token: Arc<str>,
    slots: Arc<Semaphore>,
}

impl CoreState {
    pub(super) fn new(provider: Arc<dyn VoiceProvider>, token: String, limit: usize) -> Self {
        Self {
            provider,
            voice_token: token.into(),
            slots: Arc::new(Semaphore::new(limit)),
        }
    }
}

pub(super) fn router(state: CoreState) -> Router {
    Router::new()
        .route(HEALTH_PATH, get(health))
        .route(READY_PATH, get(ready))
        .route(VOICE_PATH, get(voice))
        .with_state(state)
}

async fn health() -> Json<StatusResponse> {
    Json(StatusResponse { status: Status::Ok })
}

async fn ready(State(state): State<CoreState>) -> (StatusCode, Json<StatusResponse>) {
    let (code, status) = if state.slots.available_permits() > 0 {
        (StatusCode::OK, Status::Ready)
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, Status::Busy)
    };
    (code, Json(StatusResponse { status }))
}

async fn voice(
    State(state): State<CoreState>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    if !authorized(&headers, state.voice_token.as_bytes()) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Ok(permit) = state.slots.try_acquire_owned() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let reply_text = headers
        .get(REPLY_TEXT_HEADER)
        .is_some_and(|value| value == "1");
    let transcript_text = headers
        .get(TRANSCRIPT_TEXT_HEADER)
        .is_some_and(|value| value == "1");
    upgrade
        .max_message_size(MAX_FRAME_BYTES)
        .max_frame_size(MAX_FRAME_BYTES)
        .write_buffer_size(0)
        .max_write_buffer_size(2 * MAX_FRAME_BYTES)
        .on_upgrade(move |socket| async move {
            let _permit = permit;
            let mut endpoint = WsEndpoint::new(socket, reply_text, transcript_text);
            echo_voice::serve_turn(&mut endpoint, state.provider.as_ref()).await;
            endpoint.close().await;
        })
}

fn authorized(headers: &HeaderMap, token: &[u8]) -> bool {
    headers
        .get(AUTHORIZATION)
        .and_then(|value| value.as_bytes().strip_prefix(b"Bearer "))
        .is_some_and(|candidate| bool::from(candidate.ct_eq(token)))
}
