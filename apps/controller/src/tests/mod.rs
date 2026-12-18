mod fixture;
mod simulator;

use std::{sync::Arc, time::Duration};

use anyhow::{Context, Result};
use axum::Router;
use serde_json::{Value, json};
use tokio::{net::TcpListener, sync::mpsc};
use tokio_util::sync::CancellationToken;

use crate::{
    dashboard, link,
    live::Live,
    store::{Store, import_dot, tls},
    turn::Core,
};
use fixture::{Fixture, ID, VOICE_TOKEN};
use simulator::{Dot, start_core};

#[tokio::test]
async fn import_login_and_reset() -> Result<()> {
    let fixture = Fixture::new()?;
    let target = fixture.state();
    let mut input = fixture.import();
    input.ring_database = target.with_extension("missing");
    assert!(import_dot(&target, input).await.is_err());
    assert!(!target.exists());
    import_dot(&target, fixture.import()).await?;
    assert!(import_dot(&target, fixture.import()).await.is_err());
    let store = Store::new(target);
    assert_eq!(store.dot()?.config["owwModel"], "hey_jarvis_v0.1");
    assert_eq!(store.dot()?.config["startupVolume"], 85);
    assert_eq!(
        store.palettes()?[&crate::ring::Phase::Listening],
        ["#00abcd"]
    );
    assert_eq!(store.logs(i64::MAX, 10)?[0].message, "Legacy connected");
    assert!(store.password_ready().is_err());
    store.set_password("fixture-password")?;
    assert!(store.login("admin", "incorrect")?.is_none());
    let session = store.login("admin", "fixture-password")?.unwrap().parse()?;
    assert!(store.session(session)?);
    store.set_password("replacement")?;
    assert!(!store.session(session)?);
    assert!(store.login("admin", "fixture-password")?.is_none());
    assert!(store.login("admin", "replacement")?.is_some());
    Ok(())
}

#[tokio::test]
async fn lan_dashboard_opens_without_credentials() -> Result<()> {
    let fixture = Fixture::new()?;
    let target = fixture.state();
    import_dot(&target, fixture.import()).await?;
    let store = Store::new(target);
    let core = Core::new("127.0.0.1:8780".parse()?, "mock".into(), VOICE_TOKEN)?;
    let (updates, _receiver) = mpsc::channel(128);
    let live = Live::new(store.dot()?, core, store.palettes()?, updates);
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let app = dashboard::router(live, store.clone(), address, dashboard::Access::Lan, None);
    let web = tokio::spawn(axum::serve(listener, app).into_future());

    let base = format!("http://{address}");
    let client = reqwest::Client::new();
    let page = client.get(&base).send().await?.error_for_status()?;
    assert_eq!(page.url().path(), "/echo");
    let page = page.text().await?;
    assert!(page.contains("Total devices"));
    assert!(page.contains(r#"id="logs" aria-label="Device logs" hidden"#));
    for (file, content_type) in [
        ("dashboard.js", "text/javascript; charset=utf-8"),
        ("history.js", "text/javascript; charset=utf-8"),
        ("inter-latin.woff2", "font/woff2"),
    ] {
        let asset = client
            .get(format!("{base}/echo-assets/{file}"))
            .send()
            .await?;
        assert_eq!(asset.status(), 200);
        assert_eq!(asset.headers()[reqwest::header::CONTENT_TYPE], content_type);
    }
    let access: Value = client
        .get(format!("{base}/api/auth/me"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert_eq!(access, json!({"role":"admin", "signInRequired":false}));
    client
        .get(format!("{base}/api/devices"))
        .send()
        .await?
        .error_for_status()?;
    assert_eq!(
        client
            .get(format!("{base}/api/echo/chatgpt-model"))
            .send()
            .await?
            .status(),
        404
    );
    assert_eq!(
        client
            .get(&base)
            .header("host", "invalid.example")
            .send()
            .await?
            .status(),
        403
    );
    let ring = format!("{base}/api/echo/{ID}/ring/listening");
    let save = || client.put(&ring).json(&json!({"colors":["#ff0000"]}));
    assert_eq!(save().send().await?.status(), 403);
    assert_eq!(
        save()
            .header("origin", "http://invalid.example")
            .send()
            .await?
            .status(),
        403
    );
    save()
        .header("origin", &base)
        .send()
        .await?
        .error_for_status()?;
    assert_eq!(
        store.palettes()?[&crate::ring::Phase::Listening],
        ["#ff0000"]
    );
    assert!(store.password_ready().is_err());
    web.abort();
    Ok(())
}

#[tokio::test]
async fn simulated_dot_tls_voice_and_dashboard() -> Result<()> {
    tokio::time::timeout(Duration::from_secs(20), simulated_dot()).await?
}

async fn simulated_dot() -> Result<()> {
    let fixture = Fixture::new()?;
    let target = fixture.state();
    import_dot(&target, fixture.import()).await?;
    let store = Store::new(target);
    store.set_password("fixture-password")?;
    let core_listener = TcpListener::bind("127.0.0.1:0").await?;
    let core = Core::new(core_listener.local_addr()?, "test".into(), VOICE_TOKEN)?;
    let mut core_starts = start_core(core_listener);
    let imported = store.dot()?;
    let tls = tls(imported.cert.clone(), imported.key.clone()).await?;
    let (updates, receive) = mpsc::channel(128);
    let writer = store.clone();
    tokio::task::spawn_blocking(move || writer.writer(receive));
    let live = Live::new(imported, core, store.palettes()?, updates);
    let stop = CancellationToken::new();
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    let tls_handle = axum_server::Handle::new();
    let server = axum_server::from_tcp_rustls(listener, tls)?
        .handle(tls_handle.clone())
        .serve(
            link::router(live.clone(), stop.clone())
                .into_make_service_with_connect_info::<std::net::SocketAddr>(),
        );
    tokio::spawn(server.into_future());
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let local = listener.local_addr()?;
    let model = dashboard::ChatGptModel {
        path: fixture.state().with_extension("model"),
        fallback: "gpt-6-luna".into(),
    };
    let app: Router = dashboard::router(
        live.clone(),
        store.clone(),
        local,
        dashboard::Access::Local,
        Some(model.clone()),
    );
    let web = tokio::spawn(axum::serve(listener, app).into_future());

    let client = reqwest::Client::new();
    let base = format!("http://{local}");
    let url = |path: &str| format!("{base}{path}");
    assert!(
        client
            .get(url("/echo"))
            .send()
            .await?
            .text()
            .await?
            .contains("Total devices")
    );
    assert_eq!(client.get(url("/api/devices")).send().await?.status(), 401);
    let model_url = url("/api/echo/chatgpt-model");
    assert_eq!(client.get(&model_url).send().await?.status(), 401);
    assert_eq!(
        client
            .get(url("/echo"))
            .header("host", "invalid.example")
            .send()
            .await?
            .status(),
        403
    );
    let response = client
        .post(url("/api/auth/login"))
        .json(&json!({"username":"admin", "password":"fixture-password"}))
        .send()
        .await?
        .error_for_status()?;
    let set_cookie = response.headers()["set-cookie"].to_str()?;
    assert!(set_cookie.contains("HttpOnly") && set_cookie.contains("SameSite=Strict"));
    let cookie = set_cookie.split(';').next().unwrap();
    let get_model = || client.get(&model_url).header("cookie", cookie);
    let save_model = |id: &str| {
        client
            .put(&model_url)
            .header("cookie", cookie)
            .json(&json!({"model": id}))
    };
    assert_eq!(
        get_model()
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?,
        json!({"model": "gpt-6-luna"})
    );
    assert_eq!(
        save_model("gpt-6.1-sol")
            .header("origin", "http://invalid.example")
            .send()
            .await?
            .status(),
        403
    );
    save_model("gpt-6.1-sol")
        .header("origin", &base)
        .send()
        .await?
        .error_for_status()?;
    assert_eq!(save_model("../wrong").send().await?.status(), 400);
    assert_eq!(std::fs::read_to_string(model.path)?, "gpt-6.1-sol");
    assert_eq!(
        get_model()
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?,
        json!({"model": "gpt-6.1-sol"})
    );
    let ring = url(&format!("/api/echo/{ID}/ring/listening"));
    assert_eq!(
        client
            .put(&ring)
            .header("cookie", cookie)
            .header("origin", "http://invalid.example")
            .json(&json!({"colors":["#ff0000"]}))
            .send()
            .await?
            .status(),
        403
    );
    client
        .put(ring)
        .header("cookie", cookie)
        .json(&json!({"colors":["#ff0000"]}))
        .send()
        .await?
        .error_for_status()?;
    assert_eq!(
        store.palettes()?[&crate::ring::Phase::Listening],
        ["#ff0000"]
    );

    let trust = Arc::new(fixture.client_tls()?);
    assert!(
        Dot::dial(address, "/control", "wrong-token", trust.clone())
            .await
            .is_err()
    );
    let mut dot = Dot::connect(address, trust.clone()).await?;
    dot.control(json!({"type":"mute_state", "muted":true}))
        .await?;
    dot.button(true).await?;
    assert!(
        tokio::time::timeout(Duration::from_millis(150), core_starts.recv())
            .await
            .is_err()
    );
    dot.control(json!({"type":"mute_state", "muted":false}))
        .await?;
    dot.wake(9).await?;
    dot.wait_command("listen_ack").await?;
    dot.private_pcm(8, 1, 3).await?; // A different private session must not reach Core.
    dot.private_pcm(9, 1, 1).await?;
    let started = tokio::time::timeout(Duration::from_secs(2), core_starts.recv())
        .await
        .context("Core did not receive simulated PCM marker 1")?;
    assert_eq!(started, Some(1));
    dot.reply().await?;
    dot.wait_command("listen_close").await?;
    idle(&live).await?;

    dot.button(false).await?;
    dot.wait_mic_start(true).await?;
    dot.pcm(2).await?;
    dot.end_speech().await?;
    let started = tokio::time::timeout(Duration::from_secs(2), core_starts.recv())
        .await
        .context("Core did not receive simulated PCM marker 2")?;
    assert_eq!(started, Some(2));
    dot.reply().await?;
    dot.wait_mic_start(false).await?;
    idle(&live).await?;

    dot.button(false).await?;
    dot.wait_mic_start(true).await?;
    dot.no_speech().await?;
    dot.wait_mic_start(false).await?;
    idle(&live).await?;
    assert!(
        tokio::time::timeout(Duration::from_millis(100), core_starts.recv())
            .await
            .is_err()
    );

    dot.button(false).await?;
    dot.wait_mic_start(true).await?;
    dot.pcm(3).await?;
    let started = tokio::time::timeout(Duration::from_secs(2), core_starts.recv())
        .await
        .context("Core did not receive simulated PCM marker 3")?;
    assert_eq!(started, Some(3));
    dot.wait_command("mic_stop").await?;
    idle(&live).await?;

    dot.button(false).await?;
    dot.wait_mic_start(true).await?;
    dot.pcm(4).await?;
    assert_eq!(core_starts.recv().await, Some(4));
    dot.reply().await?;
    dot.wait_mic_start(false).await?;
    idle(&live).await?;

    dot.control(json!({"type":"mute_state", "muted":false}))
        .await?;
    drop(dot);
    let mut replacement = Dot::connect(address, trust).await?;
    replacement.button(false).await?;
    replacement.wait_mic_start(true).await?;
    replacement.pcm(1).await?;
    let started = tokio::time::timeout(Duration::from_secs(2), core_starts.recv())
        .await
        .context("Core did not receive simulated PCM marker 1")?;
    assert_eq!(started, Some(1));
    replacement.first_speaker_period().await?;
    drop(replacement);

    let status: Value = client
        .get(url("/api/echo/status"))
        .header("cookie", cookie)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert_eq!(status["core"], true);
    let logs: Vec<Value> = client
        .get(url(&format!("/api/devices/{ID}/logs")))
        .header("cookie", cookie)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert!(
        logs.iter().any(|entry| entry["source"] == "voice-reply"
            && entry["message"] == "Simulated model reply.")
    );
    assert!(
        logs.iter()
            .any(|entry| entry["source"] == "voice-transcript"
                && entry["message"] == "Simulated user question.")
    );
    assert!(logs.iter().any(|entry| {
        entry["level"] == "error"
            && entry["message"]
                .as_str()
                .is_some_and(|message| message.contains("usage limit"))
    }));
    client
        .post(url(&format!("/api/devices/{ID}/identify")))
        .header("cookie", cookie)
        .send()
        .await?;
    client
        .post(url("/api/auth/logout"))
        .header("cookie", cookie)
        .send()
        .await?
        .error_for_status()?;
    assert_eq!(
        client
            .get(url("/api/auth/me"))
            .header("cookie", cookie)
            .send()
            .await?
            .status(),
        401
    );
    stop.cancel();
    tls_handle.shutdown();
    web.abort();
    drop(live);
    Ok(())
}

async fn idle(live: &Live) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(2), async {
        while live.state().phase.is_some() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .context("simulated turn did not end")
}

#[tokio::test]
async fn discovery_port_answers_tcp_probes_without_a_plaintext_protocol() -> Result<()> {
    use tokio::{io::AsyncReadExt, net::TcpStream};

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let probe = tokio::spawn(crate::app::accept_probes(listener));
    let mut device = TcpStream::connect(address).await?;
    let mut byte = [0];
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(1), device.read(&mut byte)).await??,
        0
    );
    probe.abort();
    Ok(())
}
