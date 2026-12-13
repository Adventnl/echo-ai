mod auth;
mod device;

use std::sync::Arc;

use anyhow::Result;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde_json::json;
use tokio::sync::{Mutex, Semaphore};

use crate::{live::Live, store::Store};

#[derive(Clone)]
struct Dashboard {
    live: Live,
    store: Store,
    host: String,
    origin: String,
    login_slots: Arc<Semaphore>,
    palette_write: Arc<Mutex<()>>,
}

pub fn router(live: Live, store: Store, port: u16) -> Router {
    let host = format!("127.0.0.1:{port}");
    let state = Dashboard {
        live,
        store,
        origin: format!("http://{host}"),
        host,
        login_slots: Arc::new(Semaphore::new(2)),
        palette_write: Arc::new(Mutex::new(())),
    };
    let protected = Router::new()
        .route("/api/auth/me", get(auth::me))
        .route("/api/auth/logout", post(auth::logout))
        .route("/api/devices", get(device::list))
        .route("/api/echo/status", get(device::status))
        .route("/api/echo/{id}/ring", get(device::ring))
        .route("/api/echo/{id}/ring/{phase}", put(device::save_ring))
        .route("/api/echo/{id}/preview", post(device::preview))
        .route("/api/echo/{id}/volume", put(device::volume))
        .route("/api/devices/{id}/identify", post(device::identify))
        .route("/api/devices/{id}/logs", get(device::logs))
        .route_layer(middleware::from_fn_with_state(state.clone(), auth::require));
    Router::new()
        .merge(protected)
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
        .route("/api/auth/login", post(auth::login))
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
    if host != Some(state.host.as_str())
        || (request.method() != Method::GET
            && origin.is_some_and(|value| value.as_bytes() != state.origin.as_bytes()))
    {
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
        "ring.js" => asset(
            "text/javascript; charset=utf-8",
            include_str!("../../dashboard/ring.js"),
        ),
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
