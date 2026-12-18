mod auth;
mod device;
mod model;

pub(crate) use model::ChatGptModel;

use std::{net::SocketAddr, sync::Arc};

use anyhow::Result;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post, put},
};
use serde_json::json;
use tokio::sync::{Mutex, Semaphore};

use crate::{live::Live, store::Store};

#[derive(Clone, Copy)]
pub(crate) enum Access {
    Local,
    Lan,
}

#[derive(Clone)]
struct Dashboard {
    live: Live,
    store: Store,
    host: String,
    origin: String,
    access: Access,
    login_slots: Arc<Semaphore>,
    palette_write: Arc<Mutex<()>>,
    model: Option<ChatGptModel>,
}

pub(crate) fn router(
    live: Live,
    store: Store,
    address: SocketAddr,
    access: Access,
    model: Option<ChatGptModel>,
) -> Router {
    let host = address.to_string();
    let state = Dashboard {
        live,
        store,
        origin: format!("http://{host}"),
        access,
        host,
        login_slots: Arc::new(Semaphore::new(2)),
        palette_write: Arc::new(Mutex::new(())),
        model,
    };
    let devices = Router::new()
        .route("/api/devices", get(device::list))
        .route("/api/echo/status", get(device::status))
        .route("/api/echo/chatgpt-model", get(model::load).put(model::save))
        .route("/api/echo/{id}/ring", get(device::ring))
        .route("/api/echo/{id}/ring/{phase}", put(device::save_ring))
        .route("/api/echo/{id}/preview", post(device::preview))
        .route("/api/echo/{id}/volume", put(device::volume))
        .route("/api/devices/{id}/identify", post(device::identify))
        .route("/api/devices/{id}/logs", get(device::logs));
    let api = match access {
        Access::Local => devices
            .route("/api/auth/me", get(auth::me))
            .route("/api/auth/logout", post(auth::logout))
            .route_layer(middleware::from_fn_with_state(state.clone(), auth::require))
            .route("/api/auth/login", post(auth::login)),
        Access::Lan => devices.route(
            "/api/auth/me",
            get(|| async { Json(json!({"role": "admin", "signInRequired": false})) }),
        ),
    };
    api.route("/", get(|| async { Redirect::to("/echo") }))
        .route(
            "/echo",
            get(|| async {
                asset(
                    "text/html; charset=utf-8",
                    include_str!("../../dashboard/index.html"),
                )
            }),
        )
        .route("/echo-assets/{file}", get(assets))
        .layer(DefaultBodyLimit::max(4096))
        .layer(middleware::from_fn_with_state(state.clone(), local_request))
        .with_state(state)
}

async fn local_request(State(state): State<Dashboard>, request: Request, next: Next) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok());
    let origin = request.headers().get(header::ORIGIN);
    let wrong_origin = match origin {
        Some(value) => value.as_bytes() != state.origin.as_bytes(),
        None => matches!(state.access, Access::Lan),
    };
    if host != Some(state.host.as_str()) || (request.method() != Method::GET && wrong_origin) {
        return ApiError::new(StatusCode::FORBIDDEN, "Open Echo AI at its local address.")
            .into_response();
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'self'; frame-ancestors 'none'"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

async fn assets(axum::extract::Path(file): axum::extract::Path<String>) -> Response {
    match file.as_str() {
        "dashboard.css" => asset(
            "text/css; charset=utf-8",
            include_str!("../../dashboard/dashboard.css"),
        ),
        "dashboard.js" => asset(
            "text/javascript; charset=utf-8",
            include_str!("../../dashboard/dashboard.js"),
        ),
        "controller.js" => asset(
            "text/javascript; charset=utf-8",
            include_str!("../../dashboard/controller.js"),
        ),
        "activity.js" => asset(
            "text/javascript; charset=utf-8",
            include_str!("../../dashboard/activity.js"),
        ),
        "voice-settings.js" => asset(
            "text/javascript; charset=utf-8",
            include_str!("../../dashboard/voice-settings.js"),
        ),
        "ring.js" => asset(
            "text/javascript; charset=utf-8",
            include_str!("../../dashboard/ring.js"),
        ),
        "view.js" => asset(
            "text/javascript; charset=utf-8",
            include_str!("../../dashboard/view.js"),
        ),
        "fleet.js" => asset(
            "text/javascript; charset=utf-8",
            include_str!("../../dashboard/fleet.js"),
        ),
        "history.js" => asset(
            "text/javascript; charset=utf-8",
            include_str!("../../dashboard/history.js"),
        ),
        "device-settings.js" => asset(
            "text/javascript; charset=utf-8",
            include_str!("../../dashboard/device-settings.js"),
        ),
        "echomuse.js" => asset(
            "text/javascript; charset=utf-8",
            include_str!("../../dashboard/echomuse.js"),
        ),
        "echo-config.js" => asset(
            "text/javascript; charset=utf-8",
            include_str!("../../dashboard/echo-config.js"),
        ),
        "echo-network.js" => asset(
            "text/javascript; charset=utf-8",
            include_str!("../../dashboard/echo-network.js"),
        ),
        "echo-console.js" => asset(
            "text/javascript; charset=utf-8",
            include_str!("../../dashboard/echo-console.js"),
        ),
        "inter-latin.woff2" => (
            [(header::CONTENT_TYPE, "font/woff2")],
            &include_bytes!("../../dashboard/inter-latin.woff2")[..],
        )
            .into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

fn asset(content_type: &'static str, body: &'static str) -> Response {
    ([(header::CONTENT_TYPE, content_type)], body).into_response()
}

#[derive(Debug)]
struct ApiError(StatusCode, &'static str);

impl ApiError {
    fn new(status: StatusCode, message: &'static str) -> Self {
        Self(status, message)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error": self.1}))).into_response()
    }
}

async fn database<T: Send + 'static>(
    operation: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    match tokio::task::spawn_blocking(operation).await {
        Ok(Ok(value)) => Ok(value),
        error => {
            tracing::warn!(error = ?error.err(), "dashboard state operation failed");
            Err(ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "Controller state is unavailable. Try again.",
            ))
        }
    }
}
