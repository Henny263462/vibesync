use anyhow::Result;
use std::io::IsTerminal;
use vibesync_server::{Config, health, serve};

#[tokio::main]
async fn main() -> Result<()> {
    let config = Config::from_env()?;
    if std::env::args().nth(1).as_deref() == Some("health") {
        return health(&config).await;
    }
    tracing_subscriber::fmt().with_max_level(tracing::Level::INFO).with_target(false).with_ansi(std::io::stdout().is_terminal()).init();
    let listener = tokio::net::TcpListener::bind(config.listen).await?;
    tracing::info!("VibeSync {} listens on {}", env!("CARGO_PKG_VERSION"), config.listen);
    serve(listener, config).await
}
