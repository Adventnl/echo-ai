use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use bytes::Bytes;
use echo_voice::ProviderEvent;
use futures_util::{SinkExt, StreamExt};
use tokio::{
    net::{TcpListener, TcpStream},
    time::timeout,
};
use tokio_tungstenite::{
    WebSocketStream, accept_hdr_async,
    tungstenite::Message,
    tungstenite::handshake::server::{Request, Response},
};

use super::*;

async fn receive_json(socket: &mut WebSocketStream<TcpStream>) -> Value {
    let Message::Text(text) = socket.next().await.unwrap().unwrap() else {
        panic!("expected JSON")
    };
    serde_json::from_str(&text).unwrap()
}

async fn emit(socket: &mut WebSocketStream<TcpStream>, value: Value) {
    socket
        .send(Message::Text(value.to_string().into()))
        .await
        .unwrap();
}

#[tokio::test]
async fn realtime_websocket_contract() {
    timeout(Duration::from_secs(5), async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/v1/realtime", listener.local_addr().unwrap());
        let fake_openai = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = accept_hdr_async(stream, |request: &Request, response: Response| {
                assert_eq!(request.uri(), "/v1/realtime?model=gpt-realtime-2.1");
                assert_eq!(request.headers()[AUTHORIZATION], "Bearer test-api-key");
                assert!(request.headers().get("OpenAI-Beta").is_none());
                Ok(response)
            }).await.unwrap();

            emit(&mut socket, json!({"type": "session.created"})).await;
            let setup = receive_json(&mut socket).await;
            assert_eq!(setup["type"], "session.update");
            assert_eq!(setup["session"]["type"], "realtime");
            assert_eq!(setup["session"]["tool_choice"], "auto");
            assert_eq!(setup["session"]["tools"][0]["name"], "weather_forecast");
            assert_eq!(setup["session"]["output_modalities"], json!(["audio"]));
            for direction in ["input", "output"] {
                assert_eq!(setup["session"]["audio"][direction]["format"], json!({"type": "audio/pcm", "rate": 24000}));
            }
            assert_eq!(setup["session"]["audio"]["input"]["turn_detection"]["type"], "server_vad");
            emit(&mut socket, json!({"type": "session.updated"})).await;

            let mic = receive_json(&mut socket).await;
            assert_eq!(mic, json!({"type": "input_audio_buffer.append", "audio": "AQIDBA=="}));
            let tail = receive_json(&mut socket).await;
            assert_eq!(tail["type"], "input_audio_buffer.append");
            let padding = STANDARD.decode(tail["audio"].as_str().unwrap()).unwrap();
            assert_eq!(padding, vec![0; 31_200]);

            for event in [
                json!({"type": "input_audio_buffer.speech_started"}),
                json!({"type": "input_audio_buffer.speech_stopped"}),
                json!({"type": "response.created", "response": {"id": "resp_1"}}),
                json!({"type": "response.output_audio.delta", "response_id": "other", "delta": "ignored"}),
                json!({"type": "response.output_audio.delta", "response_id": "resp_1", "delta": "BwgJCg=="}),
            ] {
                emit(&mut socket, event).await;
            }
            assert_eq!(receive_json(&mut socket).await, json!({"type": "response.cancel", "response_id": "resp_1"}));
            assert!(matches!(socket.next().await.unwrap().unwrap(), Message::Close(_)));
        });

        let provider = OpenAiProvider::new("test-api-key", "gpt-realtime-2.1".into(), "marin".into()).unwrap();
        let mut turn = provider.connect(&url).await.unwrap();
        turn.append(Bytes::from_static(&[1, 2, 3, 4])).await.unwrap();
        turn.finish_input().await.unwrap();
        assert!(matches!(turn.next_event().await.unwrap(), ProviderEvent::SpeechStarted));
        assert!(matches!(turn.next_event().await.unwrap(), ProviderEvent::SpeechEnded));
        assert!(matches!(turn.next_event().await.unwrap(), ProviderEvent::Audio(pcm) if pcm.as_ref() == [7, 8, 9, 10]));
        turn.cancel().await.unwrap();
        fake_openai.await.unwrap();
    }).await.unwrap();
}

#[tokio::test]
async fn weather_tool_errors_are_spoken_in_the_same_turn() {
    timeout(Duration::from_secs(5), async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/v1/realtime", listener.local_addr().unwrap());
        let fake_openai = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            emit(&mut socket, json!({"type": "session.created"})).await;
            assert_eq!(receive_json(&mut socket).await["type"], "session.update");
            for event in [
                json!({"type": "session.updated"}),
                json!({"type": "input_audio_buffer.speech_stopped"}),
                json!({"type": "response.created", "response": {"id": "tool_response"}}),
                json!({"type": "response.done", "response": {
                    "id": "tool_response", "status": "completed", "output": [{
                        "type": "function_call", "name": "weather_forecast", "call_id": "call_1",
                        "arguments": r#"{"place":"Moscow","days_ahead":9}"#
                    }]
                }}),
            ] {
                emit(&mut socket, event).await;
            }
            assert_eq!(receive_json(&mut socket).await, json!({
                "type": "conversation.item.create", "item": {
                    "type": "function_call_output", "call_id": "call_1",
                    "output": r#"{"error":"invalid_location_or_day"}"#
                }
            }));
            assert_eq!(receive_json(&mut socket).await, json!({
                "type": "response.create", "response": {"tool_choice": "none"}
            }));
            for event in [
                json!({"type": "response.created", "response": {"id": "reply"}}),
                json!({"type": "response.output_audio.delta", "response_id": "reply", "delta": "AQI="}),
                json!({"type": "response.done", "response": {"id": "reply", "status": "completed", "output": [{"type": "message"}]}}),
            ] {
                emit(&mut socket, event).await;
            }
        });
        let provider = OpenAiProvider::new("test-api-key", "gpt-realtime-2.1".into(), "marin".into()).unwrap();
        let mut turn = provider.connect(&url).await.unwrap();
        assert!(matches!(turn.next_event().await.unwrap(), ProviderEvent::SpeechEnded));
        assert!(matches!(turn.next_event().await.unwrap(), ProviderEvent::Audio(pcm) if pcm.as_ref() == [1, 2]));
        assert!(matches!(turn.next_event().await.unwrap(), ProviderEvent::Completed));
        fake_openai.await.unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn authentication_error_during_session_start() {
    timeout(Duration::from_secs(5), async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/v1/realtime", listener.local_addr().unwrap());
        let fake_openai = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            emit(
                &mut socket,
                json!({
                    "type": "error",
                    "error": {"type": "invalid_request_error", "code": "invalid_api_key"}
                }),
            )
            .await;
        });
        let provider =
            OpenAiProvider::new("test-api-key", "gpt-realtime-2.1".into(), "marin".into()).unwrap();
        assert!(matches!(
            provider.connect(&url).await,
            Err(ProviderError::Authentication)
        ));
        fake_openai.await.unwrap();
    })
    .await
    .unwrap();
}

#[test]
fn audio_append_round_trips_base64_padding() {
    let pcm: Vec<u8> = (0..=255).cycle().take(1_922).collect();
    for size in [1_920, 1_921, 1_922] {
        let audio = &pcm[..size];
        let text = crate::wire::audio_append(audio);
        let event: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(event["type"], "input_audio_buffer.append");
        assert_eq!(
            STANDARD.decode(event["audio"].as_str().unwrap()).unwrap(),
            audio
        );
    }
}
