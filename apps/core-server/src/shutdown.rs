use tokio::signal::ctrl_c;

pub(super) async fn wait() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};

        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => tokio::select! {
                () = wait_for_ctrl_c() => return,
                _ = terminate.recv() => return,
            },
            Err(error) => tracing::warn!(%error, "could not register SIGTERM handler"),
        }
    }
    wait_for_ctrl_c().await;
}

async fn wait_for_ctrl_c() {
    if let Err(error) = ctrl_c().await {
        tracing::error!(%error, "could not wait for Ctrl-C");
    }
}
