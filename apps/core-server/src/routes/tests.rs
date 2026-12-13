use std::{net::SocketAddr, sync::Arc, time::Duration};

use echo_protocol::{AudioFormat, ClientEvent, ErrorCode, Outcome, ServerEvent};
use echo_provider_mock::MockProvider;
use futures_util::{SinkExt, StreamExt};
use tokio::{
    net::{TcpListener, TcpStream},
    task::JoinHandle,
    time::timeout,
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
    tungstenite::{Error, Message, client::IntoClientRequest, http::header::AUTHORIZATION},
};

use super::*;

const TOKEN: &str = "test-voice-token-for-local-contract-tests";
type Client = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct TestCore {
    address: SocketAddr,
    listener: JoinHandle<()>,
}

impl TestCore {
    async fn start(slots: usize) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let state = CoreState::new(Arc::new(MockProvider), TOKEN.into(), slots);
        let listener =
            tokio::spawn(async move { axum::serve(listener, router(state)).await.unwrap() });
        Self { address, listener }
    }

    async fn connect(&self, token: Option<&str>) -> Result<Client, Error> {
        let mut request = format!("ws://{}{VOICE_PATH}", self.address).into_client_request()?;
        if let Some(token) = token {
            request
                .headers_mut()
                .insert(AUTHORIZATION, format!("Bearer {token}").parse().unwrap());
        }
        timeout(Duration::from_secs(2), connect_async(request))
            .await
            .unwrap()
            .map(|(socket, _)| socket)
    }

    async fn status(&self, path: &str) -> (StatusCode, Status) {
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let response = client
            .get(format!("http://{}{path}", self.address))
            .send()
            .await
            .unwrap();
        let code = response.status();
        (
            code,
            response.json::<StatusResponse>().await.unwrap().status,
        )
    }
}

impl Drop for TestCore {
    fn drop(&mut self) {
        self.listener.abort();
    }
}

async fn send(client: &mut Client, event: ClientEvent) {
    client
        .send(Message::Text(serde_json::to_string(&event).unwrap().into()))
        .await
        .unwrap();
}

async fn receive(client: &mut Client) -> Message {
    timeout(Duration::from_secs(2), client.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
}

async fn event(client: &mut Client) -> ServerEvent {
    let Message::Text(text) = receive(client).await else {
        panic!("expected a server event")
    };
    serde_json::from_str(&text).unwrap()
}

async fn acknowledge_close(client: &mut Client) {
    assert!(matches!(receive(client).await, Message::Close(_)));
    client.flush().await.unwrap();
    assert!(
        timeout(Duration::from_secs(2), client.next())
            .await
            .unwrap()
            .is_none()
    );
}

async fn begin(client: &mut Client) {
    let input = AudioFormat::Pcm16Mono16000;
    let output = AudioFormat::Pcm16Mono48000;
    send(client, ClientEvent::Start { input, output }).await;
    assert!(
        matches!(event(client).await, ServerEvent::Ready { input: actual_in, output: actual_out, .. }
        if actual_in == input && actual_out == output)
    );
}

fn assert_http(socket: Result<Client, Error>, expected: StatusCode) {
    assert!(matches!(socket, Err(Error::Http(response)) if response.status() == expected));
}

#[tokio::test]
async fn health_and_authenticated_admission() {
    let core = TestCore::start(1).await;
    assert_eq!(core.status("/health").await, (StatusCode::OK, Status::Ok));
    assert_eq!(core.status("/ready").await, (StatusCode::OK, Status::Ready));
    assert_http(core.connect(None).await, StatusCode::UNAUTHORIZED);
    assert_http(
        core.connect(Some("incorrect")).await,
        StatusCode::UNAUTHORIZED,
    );

    let mut client = core.connect(Some(TOKEN)).await.unwrap();
    begin(&mut client).await;
    assert_eq!(
        core.status("/ready").await,
        (StatusCode::SERVICE_UNAVAILABLE, Status::Busy)
    );
    assert_http(
        core.connect(Some(TOKEN)).await,
        StatusCode::SERVICE_UNAVAILABLE,
    );
    send(&mut client, ClientEvent::Cancel).await;
    assert_eq!(
        event(&mut client).await,
        ServerEvent::Finished {
            outcome: Outcome::Cancelled
        }
    );
    acknowledge_close(&mut client).await;
    assert_eq!(core.status("/ready").await, (StatusCode::OK, Status::Ready));
}

#[tokio::test]
async fn streams_a_resampled_mock_reply() {
    let core = TestCore::start(1).await;
    let mut client = core.connect(Some(TOKEN)).await.unwrap();
    client
        .send(Message::Text(
            r#"{"type":"start","input":"pcm16_mono_16000","output":"pcm16_mono_48000"}"#.into(),
        ))
        .await
        .unwrap();
    let Message::Text(ready) = receive(&mut client).await else {
        panic!("expected Core handshake")
    };
    let ready: serde_json::Value = serde_json::from_str(&ready).unwrap();
    assert_eq!(ready["type"], "ready");
    assert_eq!(ready["input"], "pcm16_mono_16000");
    assert_eq!(ready["output"], "pcm16_mono_48000");
    client
        .send(Message::Binary(
            [1000i16.to_le_bytes(); 1280].concat().into(),
        ))
        .await
        .unwrap();
    send(&mut client, ClientEvent::FinishInput).await;

    assert_eq!(event(&mut client).await, ServerEvent::Thinking);
    let trailing_mic = Message::Binary([0u8; 2560].to_vec().into());
    let _ = client.send(trailing_mic).await;
    assert_eq!(event(&mut client).await, ServerEvent::Speaking);
    let mut bytes = 0;
    let mut found_audio = false;
    loop {
        match receive(&mut client).await {
            Message::Binary(pcm) => {
                assert!(pcm.len() <= MAX_FRAME_BYTES && pcm.len().is_multiple_of(2));
                bytes += pcm.len();
                found_audio |= pcm.iter().any(|&byte| byte != 0);
            }
            Message::Text(text) => {
                assert_eq!(
                    serde_json::from_str::<ServerEvent>(&text).unwrap(),
                    ServerEvent::Finished {
                        outcome: Outcome::Completed
                    }
                );
                break;
            }
            frame => panic!("unexpected frame {frame:?}"),
        }
    }
    assert_eq!(bytes, AudioFormat::Pcm16Mono48000.bytes_per_second() / 2);
    assert!(found_audio);
    acknowledge_close(&mut client).await;
}

#[tokio::test]
async fn invalid_audio_and_empty_turns_release_the_slot() {
    let core = TestCore::start(1).await;
    let mut invalid_format = core.connect(Some(TOKEN)).await.unwrap();
    send(
        &mut invalid_format,
        ClientEvent::Start {
            input: AudioFormat::Pcm16Mono48000,
            output: AudioFormat::Pcm16Mono16000,
        },
    )
    .await;
    assert_eq!(
        event(&mut invalid_format).await,
        ServerEvent::Error {
            code: ErrorCode::UnsupportedAudio
        }
    );
    acknowledge_close(&mut invalid_format).await;

    let mut odd_pcm = core.connect(Some(TOKEN)).await.unwrap();
    begin(&mut odd_pcm).await;
    odd_pcm.send(Message::Binary(vec![1].into())).await.unwrap();
    assert_eq!(
        event(&mut odd_pcm).await,
        ServerEvent::Error {
            code: ErrorCode::InvalidMessage
        }
    );
    acknowledge_close(&mut odd_pcm).await;

    let mut empty = core.connect(Some(TOKEN)).await.unwrap();
    begin(&mut empty).await;
    send(&mut empty, ClientEvent::FinishInput).await;
    assert_eq!(
        event(&mut empty).await,
        ServerEvent::Finished {
            outcome: Outcome::NoSpeech
        }
    );
}

#[tokio::test]
async fn disconnect_allows_a_new_session() {
    let core = TestCore::start(1).await;
    let mut client = core.connect(Some(TOKEN)).await.unwrap();
    begin(&mut client).await;
    drop(client);
    timeout(Duration::from_secs(2), async {
        loop {
            if core.status("/ready").await.1 == Status::Ready {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let mut reconnected = core.connect(Some(TOKEN)).await.unwrap();
    begin(&mut reconnected).await;
}
