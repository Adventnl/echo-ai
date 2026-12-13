use axum::{
    Json,
    extract::{Extension, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{ApiError, Dashboard, database};

const COOKIE: &str = "echo_ai_session";

#[derive(Deserialize)]
pub struct Credentials {
    username: String,
    password: String,
}

pub async fn login(
    State(state): State<Dashboard>,
    Json(credentials): Json<Credentials>,
) -> Result<Response, ApiError> {
    let permit = state.login_slots.try_acquire_owned().map_err(|_| {
        ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "Try signing in again in a moment.",
        )
    })?;
    let store = state.store;
    let token = database(move || {
        let _permit = permit;
        store.login(&credentials.username, &credentials.password)
    })
    .await?
    .ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, "Invalid username or password."))?;
    Ok(cookie(&token, 86400, json!({"role": "admin"})))
}

pub async fn require(
    State(state): State<Dashboard>,
    mut request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let unauthorized = || ApiError::new(StatusCode::UNAUTHORIZED, "Sign in to Echo AI.");
    let token = session_cookie(request.headers()).ok_or_else(unauthorized)?;
    if !database(move || state.store.session(token)).await? {
        return Err(unauthorized());
    }
    request.extensions_mut().insert(token);
    Ok(next.run(request).await)
}

pub async fn me() -> Json<Value> {
    Json(json!({"username": "admin", "role": "admin"}))
}

pub async fn logout(
    State(state): State<Dashboard>,
    Extension(token): Extension<Uuid>,
) -> Result<Response, ApiError> {
    database(move || state.store.logout(token)).await?;
    Ok(cookie("", 0, json!({})))
}

fn cookie(token: &str, max_age: u32, body: Value) -> Response {
    (
        [(
            header::SET_COOKIE,
            format!("{COOKIE}={token}; Path=/; Max-Age={max_age}; HttpOnly; SameSite=Strict"),
        )],
        Json(body),
    )
        .into_response()
}

fn session_cookie(headers: &HeaderMap) -> Option<Uuid> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|value| Uuid::parse_str(value.trim().strip_prefix("echo_ai_session=")?).ok())
}
