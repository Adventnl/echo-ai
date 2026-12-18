use std::{net::SocketAddr, sync::Arc};

use anyhow::{Context, Result, ensure};
use axum::{
    Router,
    extract::{
        State,
        ws::{Message as ServerFrame, WebSocket, WebSocketUpgrade},
    },
    routing::get,
};
use echo_protocol::{
    ClientEvent, ErrorCode, Outcome, ServerEvent, VOICE_PATH,
    dot::{TLS_NAME, TOKEN_HEADER},
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::mpsc,
};
use tokio_tungstenite::{
    Connector, MaybeTlsStream, WebSocketStream, client_async_tls_with_config,
    tungstenite::{Message, client::IntoClientRequest},
};
use uuid::Uuid;

use super::fixture::{ID, LINK_TOKEN};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub struct Dot {
    control: Socket,
    data: Socket,
}

impl Dot {
    pub async fn dial(
        address: SocketAddr,
        path: &str,
        token: &str,
        trust: Arc<rustls::ClientConfig>,
    ) -> Result<Socket> {
        let mut request = format!("wss://{TLS_NAME}:{port}{path}", port = address.port())
            .into_client_request()?;
        request.headers_mut().insert(TOKEN_HEADER, token.parse()?);
        let (socket, _) = client_async_tls_with_config(
            request,
            TcpStream::connect(address).await?,
            None,
            Some(Connector::Rustls(trust)),
        )
        .await?;
        Ok(socket)
    }

    pub async fn connect(address: SocketAddr, trust: Arc<rustls::ClientConfig>) -> Result<Self> {
        let mut control = Self::dial(address, "/control", LINK_TOKEN, trust.clone()).await?;
        control
            .send(text(
                json!({"type":"register", "device_id":ID, "version":"v2.20.0-ea.4",
            "capabilities":["mic","speaker","led_anim","identify_ring","oww_local_only"]}),
            ))
            .await?;
        let mut data = Self::dial(address, "/data", LINK_TOKEN, trust).await?;
        data.send(text(json!({"type":"identify", "device_id":ID})))
            .await?;
        let mut dot = Self { control, data };
        dot.wait_command("ack").await?;
        dot.wait_command("config").await?;
        dot.control(json!({"type":"listen_state","state":"local"}))
            .await?;
        // Data attachment precedes the device's first telemetry cycle.
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        Ok(dot)
    }

    pub async fn control(&mut self, value: Value) -> Result<()> {
        self.control.send(text(value)).await?;
        Ok(())
    }

    pub async fn wake(&mut self, session: u32) -> Result<()> {
        self.control(json!({"type":"oww_wake", "session": session}))
            .await
    }

    pub async fn button(&mut self, muted: bool) -> Result<()> {
        self.control(
            json!({"type":"button", "clickType":138, "down":false, "heldMs":18, "muted":muted}),
        )
        .await
    }

    pub async fn pcm(&mut self, marker: u8) -> Result<()> {
        self.data
            .send(Message::Binary(vec![1, 0, 1, marker, 0].into()))
            .await?;
        Ok(())
    }

    pub async fn private_pcm(&mut self, session: u32, sequence: u16, marker: u8) -> Result<()> {
        let mut bytes = vec![7];
        bytes.extend(session.to_be_bytes());
        bytes.extend(sequence.to_be_bytes());
        bytes.extend([marker, 0]);
        self.data.send(Message::Binary(bytes.into())).await?;
        Ok(())
    }

    pub async fn end_speech(&mut self) -> Result<()> {
        self.data
            .send(Message::Binary(vec![1, 0, 2, 4].into()))
            .await?;
        Ok(())
    }

    pub async fn no_speech(&mut self) -> Result<()> {
        self.data
            .send(Message::Binary(vec![1, 0, 2, 5].into()))
            .await?;
        Ok(())
    }

    pub async fn wait_command(&mut self, kind: &str) -> Result<Value> {
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            loop {
                if let Message::Text(message) =
                    self.control.next().await.context("closed Dot control")??
                {
                    let value: Value = serde_json::from_str(&message)?;
                    if value["type"] == kind {
                        return Ok(value);
                    }
                }
            }
        })
        .await
        .with_context(|| format!("waiting for Dot command {kind}"))?
    }

    pub async fn wait_mic_start(&mut self, locked: bool) -> Result<()> {
        loop {
            let command = self.wait_command("mic_start").await?;
            if command["lock_mic"] == locked {
                return Ok(());
            }
        }
    }

    pub async fn first_speaker_period(&mut self) -> Result<()> {
        let Message::Binary(bytes) = self.data.next().await.context("closed Dot audio")?? else {
            anyhow::bail!("expected a speaker frame");
        };
        ensure!(
            bytes.len() == 4097 && bytes[..5] == [2, 1, 0, 2, 0],
            "invalid speaker frame"
        );
        Ok(())
    }

    pub async fn reply(&mut self) -> Result<()> {
        self.first_speaker_period().await?;
        let Message::Binary(bytes) = self.data.next().await.context("closed Dot audio")?? else {
            anyhow::bail!("expected speaker end");
        };
        ensure!(bytes[..] == [3], "invalid speaker EOS");
        self.control(json!({"type":"playback_stats","periods":1}))
            .await
    }
}

fn text(value: Value) -> Message {
    Message::Text(value.to_string().into())
}

pub fn start_core(listener: TcpListener) -> mpsc::Receiver<u8> {
    let (sender, receiver) = mpsc::channel(16);
    let app = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route(
            VOICE_PATH,
            get(
                |State(sender): State<mpsc::Sender<u8>>, upgrade: WebSocketUpgrade| async {
                    upgrade.on_upgrade(move |socket| async move {
                        let _ = mock_voice(socket, sender).await;
                    })
                },
            ),
        )
        .with_state(sender);
    tokio::spawn(axum::serve(listener, app).into_future());
    receiver
}

async fn mock_voice(mut socket: WebSocket, turns: mpsc::Sender<u8>) -> Result<()> {
    let Some(Ok(ServerFrame::Text(start))) = socket.next().await else {
        return Ok(());
    };
    let ClientEvent::Start { input, output } = serde_json::from_str(&start)? else {
        return Ok(());
    };
    event(
        &mut socket,
        ServerEvent::Ready {
            session_id: Uuid::new_v4(),
            input,
            output,
        },
    )
    .await?;
    let Some(Ok(ServerFrame::Binary(pcm))) = socket.next().await else {
        return Ok(());
    };
    let marker = pcm[0];
    turns.send(marker).await?;
    if marker == 3 {
        return event(
            &mut socket,
            ServerEvent::Error {
                code: ErrorCode::ProviderUnavailable,
            },
        )
        .await;
    }
    if marker == 2 {
        let Some(Ok(ServerFrame::Text(finish))) = socket.next().await else {
            return Ok(());
        };
        ensure!(serde_json::from_str::<ClientEvent>(&finish)? == ClientEvent::FinishInput);
    }
    event(&mut socket, ServerEvent::Thinking).await?;
    if marker == 1 {
        event(
            &mut socket,
            ServerEvent::Transcript {
                text: "Simulated user question.".into(),
            },
        )
        .await?;
        event(
            &mut socket,
            ServerEvent::Reply {
                text: "Simulated model reply.".into(),
            },
        )
        .await?;
    }
    event(&mut socket, ServerEvent::Speaking).await?;
    socket
        .send(ServerFrame::Binary(vec![1, 0, 2, 0].into()))
        .await?;
    if marker == 4 {
        return event(
            &mut socket,
            ServerEvent::Error {
                code: ErrorCode::ProviderUsageLimit,
            },
        )
        .await;
    }
    event(
        &mut socket,
        ServerEvent::Finished {
            outcome: Outcome::Completed,
        },
    )
    .await
}

async fn event(socket: &mut WebSocket, event: ServerEvent) -> Result<()> {
    socket
        .send(ServerFrame::Text(serde_json::to_string(&event)?.into()))
        .await?;
    Ok(())
}
