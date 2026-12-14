use std::{
    env,
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use echo_protocol::{VOICE_TOKEN_ENV, dot::DISCOVERY_TYPE};
use mdns_sd::{IfKind, ServiceDaemon, ServiceInfo};
use tokio::{net::TcpListener, signal, sync::mpsc};
use tokio_util::sync::CancellationToken;

use crate::{
    dashboard, link,
    live::Live,
    store::{Import, Store, import_dot, tls},
    turn::Core,
};

#[derive(Parser)]
#[command(about = "Run the native Echo AI Dot controller")]
struct Args {
    #[arg(long, global = true)]
    state: Option<PathBuf>,
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    ImportDot(Import),
    SetAdminPassword,
    Serve(Serve),
}

#[derive(clap::Args)]
struct Serve {
    #[arg(long)]
    wifi_ip: Ipv4Addr,
    #[arg(long, default_value = "8770")]
    device_port: u16,
    #[arg(long, default_value = "8767")]
    discovery_port: u16,
    #[arg(long, default_value = "8768")]
    dashboard_port: u16,
    #[arg(long, help = "Serve the dashboard on the Wi-Fi IP without sign-in")]
    lan_dashboard: bool,
    #[arg(long, default_value = "127.0.0.1:8780")]
    core: SocketAddr,
    #[arg(long, default_value = "custom")]
    mode: String,
}

#[tokio::main]
pub async fn run() -> Result<()> {
    let args = Args::parse();
    let path = match args.state {
        Some(path) => path,
        None => PathBuf::from(env::var_os("HOME").context("set HOME or pass --state")?)
            .join(".config/echo-ai/controller.sqlite3"),
    };
    let store = Store::new(path.clone());
    #[allow(deprecated)] // The paired Dot uses conventional TLS algorithms.
    rustls::crypto::ring::default_provider()
        .install_default()
        .map_err(|_| anyhow::anyhow!("TLS already initialized"))?;
    match args.action {
        Action::ImportDot(args) => {
            import_dot(&path, args).await?;
            println!("Dot imported.");
            Ok(())
        }
        Action::SetAdminPassword => {
            let password = rpassword::prompt_password("New password for admin: ")?;
            ensure!(
                password == rpassword::prompt_password("Confirm password: ")?,
                "passwords do not match"
            );
            store.set_password(&password)?;
            println!("Password saved for admin.");
            Ok(())
        }
        Action::Serve(args) => serve(store, args).await,
    }
}

async fn serve(store: Store, args: Serve) -> Result<()> {
    ensure!(
        !args.wifi_ip.is_unspecified() && !args.wifi_ip.is_multicast(),
        "choose a local Wi-Fi address"
    );
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let access = if args.lan_dashboard {
        dashboard::Access::Lan
    } else {
        store.password_ready()?;
        dashboard::Access::Local
    };
    let dot = store.dot()?;
    let palettes = store.palettes()?;
    let tls = tls(dot.cert.clone(), dot.key.clone()).await?;
    let core = Core::new(
        args.core,
        args.mode,
        &env::var(VOICE_TOKEN_ENV).context("set ECHO_AI_VOICE_TOKEN")?,
    )?;
    let (updates, receiver) = mpsc::channel(128);
    let live = Live::new(dot, core, palettes, updates);
    let dashboard_ip = if args.lan_dashboard {
        args.wifi_ip
    } else {
        Ipv4Addr::LOCALHOST
    };
    let dashboard_bind = TcpListener::bind((dashboard_ip, args.dashboard_port))
        .await
        .context("bind dashboard")?;
    let device_bind =
        std::net::TcpListener::bind((args.wifi_ip, args.device_port)).context("bind Dot TLS")?;
    let address = device_bind.local_addr()?;
    let probe_bind = TcpListener::bind((args.wifi_ip, args.discovery_port))
        .await
        .context("bind Dot discovery probe")?;
    let discovery_port = probe_bind.local_addr()?.port();
    let discovery = (!args.wifi_ip.is_loopback())
        .then(|| Discovery::start(address, discovery_port))
        .transpose()?;
    let writer = store.clone();
    let writer = tokio::task::spawn_blocking(move || writer.writer(receiver));
    let stop = CancellationToken::new();
    let device_handle = axum_server::Handle::new();
    let device = axum_server::from_tcp_rustls(device_bind, tls)?
        .handle(device_handle.clone())
        .serve(
            link::router(live.clone(), stop.clone())
                .into_make_service_with_connect_info::<SocketAddr>(),
        );
    let dashboard_address = dashboard_bind.local_addr()?;
    let model = (live.shared().core.mode == "chatgpt")
        .then(dashboard::ChatGptModel::from_environment)
        .flatten();
    let dashboard = axum::serve(
        dashboard_bind,
        dashboard::router(live, store, dashboard_address, access, model),
    )
    .with_graceful_shutdown(stop.clone().cancelled_owned());
    println!("Dashboard: http://{dashboard_address}/echo");
    tracing::info!(%address, "Echo AI controller listening");
    let result = tokio::select! {
        result = accept_probes(probe_bind) => result.context("Dot discovery probe stopped"),
        result = device => result.context("device server stopped"),
        result = dashboard => result.context("dashboard server stopped"),
        result = shutdown() => result,
    };
    stop.cancel();
    device_handle.shutdown();
    drop(discovery);
    if let Ok(result) = tokio::time::timeout(Duration::from_secs(3), writer).await {
        result??;
    }
    result
}

// The Dot checks this advertised TCP port before dialing the separate TLS listener.
pub(crate) async fn accept_probes(listener: TcpListener) -> std::io::Result<()> {
    loop {
        let (connection, _) = listener.accept().await?;
        drop(connection);
    }
}

struct Discovery {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Discovery {
    fn start(address: SocketAddr, discovery_port: u16) -> Result<Self> {
        let daemon = ServiceDaemon::new()?;
        let mut info = ServiceInfo::new(
            DISCOVERY_TYPE,
            "echomuse",
            "echomuse.local.",
            address.ip(),
            discovery_port,
            &[
                ("version", "1"),
                ("server", "echomuse"),
                ("tls_port", &address.port().to_string()),
            ][..],
        )?;
        info.set_interfaces(vec![IfKind::Addr(address.ip())]);
        let fullname = info.get_fullname().to_owned();
        daemon.register(info)?;
        Ok(Self { daemon, fullname })
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        if let Ok(result) = self.daemon.unregister(&self.fullname) {
            let _ = result.recv_timeout(Duration::from_millis(300));
        }
        let _ = self.daemon.shutdown();
    }
}

async fn shutdown() -> Result<()> {
    #[cfg(unix)]
    {
        let mut terminate = signal::unix::signal(signal::unix::SignalKind::terminate())?;
        tokio::select! { result = signal::ctrl_c() => result?, _ = terminate.recv() => {} }
    }
    #[cfg(not(unix))]
    signal::ctrl_c().await?;
    Ok(())
}
