use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use echo_protocol::dot::Command;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiError, Dashboard, database};
use crate::ring::{self, Phase};

type Reply = Result<Json<Value>, ApiError>;

pub async fn list(State(dashboard): State<Dashboard>) -> Json<Value> {
    let dot = &dashboard.live.shared().dot;
    let state = dashboard.live.state();
    Json(json!([{
        "device_id": dot.id, "label": dot.label, "approved": true,
        "connected": state.control.is_some(), "linkTls": state.control.is_some(),
        "firmware_ver": state.firmware.as_deref().unwrap_or(&dot.firmware),
        "ip": state.control.as_ref().map(|link| link.peer),
        "muted": state.muted, "rttMs": state.rtt_ms,
        "volume": state.volume.map(ring::volume_fraction), "stats": state.stats,
        "wake_word": dot.config.get("wakeWordEnabled"),
        "listening": state.phase == Some(Phase::Listening),
        "thinking": state.phase == Some(Phase::Thinking),
        "speaking": state.phase == Some(Phase::Speaking),
    }]))
}

pub async fn status(State(dashboard): State<Dashboard>) -> Json<Value> {
    let shared = dashboard.live.shared();
    let core = shared.core.healthy().await;
    let state = dashboard.live.state();
    let ready = state.data.is_some()
        && state.muted == Some(false)
        && state.capable("mic")
        && state.capable("speaker");
    Json(json!({
        "core": core, "mode": shared.core.mode, "audio": {&shared.dot.id: ready},
        "chatGptModelSettings": dashboard.model.is_some(),
        "wakeModels": {&shared.dot.id: shared.dot.config.get("owwModel")},
    }))
}

pub async fn ring(State(dashboard): State<Dashboard>, Path(id): Path<String>) -> Reply {
    check(&dashboard, &id)?;
    let state = dashboard.live.state();
    Ok(Json(json!({
        "defaults": dashboard.live.shared().defaults, "phases": state.palettes,
        "count": ring::LED_COUNT, "supported": state.control.is_none() || state.capable("led_anim"),
    })))
}

#[derive(Deserialize)]
pub struct Palette {
    colors: Vec<String>,
}

pub async fn save_ring(
    State(dashboard): State<Dashboard>,
    Path((id, phase)): Path<(String, Phase)>,
    Json(body): Json<Value>,
) -> Reply {
    check(&dashboard, &id)?;
    let raw = body.get("colors").ok_or_else(invalid_palette)?;
    let colors = if raw.is_null() {
        None
    } else {
        Some(palette(
            serde_json::from_value(raw.clone()).map_err(|_| invalid_palette())?,
        )?)
    };
    let committed = colors.clone();
    let store = dashboard.store;
    let live = dashboard.live.clone();
    let guard = dashboard.palette_write.lock_owned().await;
    database(move || {
        let _guard = guard;
        store.save_palette(phase, committed.as_deref())?;
        let mut state = live.state();
        match committed {
            Some(colors) => {
                state.palettes.insert(phase, colors);
            }
            None => {
                state.palettes.remove(&phase);
            }
        }
        if phase == Phase::Listening && state.capable("led_anim") {
            let anim = ring::animation(phase, live.colors(&state, phase));
            let values =
                serde_json::Map::from_iter([("listeningAnim".into(), serde_json::to_value(anim)?)]);
            state.command(Command::Config { values });
        }
        Ok(())
    })
    .await?;
    Ok(Json(json!({"colors": colors})))
}

pub async fn preview(
    State(dashboard): State<Dashboard>,
    Path(id): Path<String>,
    Json(body): Json<Palette>,
) -> Reply {
    check(&dashboard, &id)?;
    let colors = palette(body.colors)?;
    let state = dashboard.live.state();
    if !state.capable("led_anim") || state.phase.is_some() || state.muted != Some(false) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "The Echo must be online, idle, and unmuted to preview the ring.",
        ));
    }
    sent(state.command(Command::LedAnim {
        anim: ring::preview(&colors),
    }))?;
    Ok(Json(json!({"seconds": 3})))
}

#[derive(Deserialize)]
pub struct Volume {
    percent: u8,
}

pub async fn volume(
    State(dashboard): State<Dashboard>,
    Path(id): Path<String>,
    Json(body): Json<Volume>,
) -> Reply {
    check(&dashboard, &id)?;
    if body.percent > 100 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Choose a volume from 0 to 100%.",
        ));
    }
    sent(dashboard.live.state().command(Command::VolumeSet {
        level: ring::volume_level(body.percent),
    }))?;
    Ok(Json(json!({})))
}

pub async fn identify(State(dashboard): State<Dashboard>, Path(id): Path<String>) -> Reply {
    check(&dashboard, &id)?;
    let state = dashboard.live.state();
    if !state.capable("identify_ring") {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "Identify requires a connected Echo with ring support.",
        ));
    }
    sent(state.command(Command::Identify))?;
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
pub struct History {
    before: Option<i64>,
    limit: Option<u16>,
}

pub async fn logs(
    State(dashboard): State<Dashboard>,
    Path(id): Path<String>,
    Query(query): Query<History>,
) -> Reply {
    check(&dashboard, &id)?;
    let entries = database(move || {
        dashboard.store.logs(
            query.before.unwrap_or(i64::MAX),
            query.limit.unwrap_or(100).clamp(1, 200),
        )
    })
    .await?;
    Ok(Json(json!(entries)))
}

fn check(dashboard: &Dashboard, id: &str) -> Result<(), ApiError> {
    if dashboard.live.shared().dot.id == id {
        Ok(())
    } else {
        Err(ApiError::new(StatusCode::NOT_FOUND, "Echo not found."))
    }
}

fn invalid_palette() -> ApiError {
    ApiError::new(
        StatusCode::BAD_REQUEST,
        "Choose one color or 12 LED colors.",
    )
}

fn palette(colors: Vec<String>) -> Result<Vec<String>, ApiError> {
    ring::normalize(colors).ok_or_else(invalid_palette)
}

fn sent(sent: bool) -> Result<(), ApiError> {
    if sent {
        Ok(())
    } else {
        Err(ApiError::new(
            StatusCode::CONFLICT,
            "Reconnect the Echo and try again.",
        ))
    }
}
