mod app;
mod config;
mod routes;
mod shutdown;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    app::run().await
}
