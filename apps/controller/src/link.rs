use std::{net::SocketAddr, time::Duration};

use anyhow::{Context, Result, ensure};
use axum::{
    Router,
    extract::{
        ConnectInfo, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use bytes::Bytes;
use echo_protocol::{
    MAX_FRAME_BYTES,
    dot::{self, Capture, Command, ControlEvent, DataHello},
};
use futures_util::StreamExt;
use serde::de::DeserializeOwned;
use subtle::ConstantTimeEq;
use tokio::{
    sync::mpsc,
    time::{Instant, interval_at, sleep, timeout},
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{
    live::{Control, Data, Live},
    ring::{self, Phase},
    store::now_ms,
};

const MAX_MESSAGE: usize = MAX_FRAME_BYTES + 7;
const PING_INTERVAL: Duration = Duration::from_secs(20);
const PONG_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone)]
struct LinkState {
    live: Live,
    stop: CancellationToken,
}

pub fn router(live: Live, stop: CancellationToken) -> Router {
    Router::new()
        .route(dot::CONTROL_PATH, get(control))
        .route(dot::DATA_PATH, get(data))
        .with_state(LinkState { live, stop })
}

fn authenticated(headers: &HeaderMap, live: &Live) -> bool {
    let token = live.shared().dot.token.as_bytes();
    headers
        .get(dot::TOKEN_HEADER)
        .is_some_and(|header| bool::from(token.ct_eq(header.as_bytes())))
}

async fn control(
    State(state): State<LinkState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    if !authenticated(&headers, &state.live) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    limits(upgrade).on_upgrade(move |ws| async move {
        if let Err(error) = control_socket(ws, state, peer).await {
            tracing::debug!(%error, "control link ended");
        }
    })
}

async fn data(
    State(state): State<LinkState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    if !authenticated(&headers, &state.live) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    limits(upgrade).on_upgrade(move |ws| async move {
        if let Err(error) = data_socket(ws, state, peer).await {
            tracing::debug!(%error, "audio link ended");
        }
    })
}

fn limits(upgrade: WebSocketUpgrade) -> WebSocketUpgrade {
    upgrade
        .max_message_size(MAX_MESSAGE)
        .max_frame_size(MAX_MESSAGE)
        .max_write_buffer_size(MAX_MESSAGE * 8)
        .write_buffer_size(0)
}

async fn control_socket(mut ws: WebSocket, state: LinkState, peer: SocketAddr) -> Result<()> {
    let ControlEvent::Register {
        device_id,
        version,
        capabilities,
    } = hello(&mut ws, &state.stop).await?
    else {
        anyhow::bail!("expected Dot registration")
    };
    ensure!(device_id == state.live.shared().dot.id, "unrecognized Dot");
    let (commands, receiver) = mpsc::channel(32);
    let key = Uuid::new_v4();
    let stop = state.stop.child_token();
    send_command(
        &mut ws,
        Command::Ack {
            device_id,
            features: &["listen_session", "output_chain"],
            time_ms: now_ms() as u64,
        },
    )
    .await?;
    let mut config = state.live.shared().dot.config.clone();
    {
        let current = state.live.state();
        if let Some(level) = current.volume {
            config.insert("startupVolume".into(), level.into());
        }
        let listening = ring::animation(
            Phase::Listening,
            state.live.colors(&current, Phase::Listening),
        );
        config.insert("listeningAnim".into(), serde_json::to_value(listening)?);
    }
    send_command(&mut ws, Command::Config { values: config }).await?;
    state.live.attach_control(
        Control {
            key,
            peer: peer.ip(),
            commands,
            stop: stop.clone(),
            capabilities,
        },
        version,
    );
    let result = pump(ws, receiver, stop, Outbound::Control, |message, rtt| {
        if let Some(ms) = rtt {
            let mut live = state.live.state();
            if live
                .control
                .as_ref()
                .is_some_and(|control| control.key == key)
            {
                live.rtt_ms = Some(ms);
            }
        }
        if let Message::Text(text) = message
            && let Ok(event) = serde_json::from_str(&text)
        {
            state.live.control_event(key, event);
        }
    })
    .await;
    state.live.detach_control(key);
    result
}

async fn data_socket(mut ws: WebSocket, state: LinkState, peer: SocketAddr) -> Result<()> {
    let DataHello::Identify { device_id } = hello(&mut ws, &state.stop).await?;
    ensure!(device_id == state.live.shared().dot.id, "unrecognized Dot");
    let (frames, receiver) = mpsc::channel(8);
    let key = Uuid::new_v4();
    let stop = state.stop.child_token();
    let link = || Data {
        key,
        frames: frames.clone(),
        stop: stop.clone(),
    };
    timeout(Duration::from_secs(2), async {
        while !state.live.attach_data(link(), peer.ip()) {
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .context("audio link has no matching control link")?;
    let result = pump(ws, receiver, stop, Outbound::Pcm, |message, _| {
        if let Message::Binary(bytes) = message
            && let Some(frame) = Capture::decode(bytes)
        {
            state.live.capture(key, frame);
        }
    })
    .await;
    state.live.detach_data(key);
    result
}

enum Outbound {
    Control(Command),
    Pcm(Bytes),
}

async fn pump<T>(
    mut socket: WebSocket,
    mut queue: mpsc::Receiver<T>,
    stop: CancellationToken,
    outbound: impl Fn(T) -> Outbound,
    mut incoming: impl FnMut(Message, Option<u64>),
) -> Result<()> {
    let mut timer = interval_at(Instant::now() + PING_INTERVAL, Duration::from_secs(1));
    let mut pending = None;
    let mut next = Instant::now() + PING_INTERVAL;
    loop {
        tokio::select! {
            biased;
            _ = stop.cancelled() => return Ok(()),
            _ = timer.tick() => {
                let now = Instant::now();
                match pending {
                    Some((sent, _)) if now - sent >= PONG_TIMEOUT => anyhow::bail!("Dot ping timed out"),
                    None if now >= next => {
                        let tag = now_ms().to_be_bytes();
                        write(&mut socket, Message::Ping(Bytes::copy_from_slice(&tag))).await?;
                        pending = Some((now, tag));
                        next = now + PING_INTERVAL;
                    }
                    _ => {}
                }
            }
            message = socket.next() => match message {
                Some(Ok(Message::Pong(value))) if pending.is_some_and(|(_, tag)| value.as_ref() == tag) => {
                    let (sent, _) = pending.take().expect("matching pong");
                    incoming(Message::Pong(value), Some(sent.elapsed().as_millis() as u64));
                }
                Some(Ok(Message::Close(_))) | None => return Ok(()),
                Some(Ok(message)) => incoming(message, None),
                Some(Err(error)) => return Err(error.into()),
            },
            value = queue.recv() => match value.map(&outbound) {
                Some(Outbound::Control(command)) => send_command(&mut socket, command).await?,
                Some(Outbound::Pcm(bytes)) => write(&mut socket, Message::Binary(bytes)).await?,
                None => return Ok(()),
            },
        }
    }
}

async fn hello<T: DeserializeOwned>(socket: &mut WebSocket, stop: &CancellationToken) -> Result<T> {
    let frame = tokio::select! {
        _ = stop.cancelled() => anyhow::bail!("controller stopped"),
        frame = timeout(Duration::from_secs(10), socket.next()) => frame?,
    };
    let Message::Text(text) = frame.context("Dot closed before handshake")?? else {
        anyhow::bail!("expected Dot handshake");
    };
    Ok(serde_json::from_str(&text)?)
}

async fn send_command(socket: &mut WebSocket, command: Command) -> Result<()> {
    write(
        socket,
        Message::Text(serde_json::to_string(&command)?.into()),
    )
    .await
}

async fn write(socket: &mut WebSocket, message: Message) -> Result<()> {
    timeout(Duration::from_secs(2), socket.send(message)).await??;
    Ok(())
}
