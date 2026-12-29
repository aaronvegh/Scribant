//! The Scribant server binary: `scribant-server --config <file>` (decision 0010).

use std::path::PathBuf;

use anyhow::Context as _;
use scribant_server::{Config, Server, telemetry};
use scribant_store::Store;

const USAGE: &str = "usage: scribant-server --config <file>";

fn config_path() -> anyhow::Result<Option<PathBuf>> {
    let mut args = std::env::args_os().skip(1);
    match args.next() {
        Some(flag) if flag == "--config" => {
            let path = args.next().context(USAGE)?;
            anyhow::ensure!(args.next().is_none(), USAGE);
            Ok(Some(PathBuf::from(path)))
        }
        Some(flag) if flag == "--version" => {
            println!("scribant-server {}", env!("CARGO_PKG_VERSION"));
            Ok(None)
        }
        _ => anyhow::bail!(USAGE),
    }
}

async fn run(config: Config) -> anyhow::Result<()> {
    let _telemetry = telemetry::init(&config.log, config.otlp_endpoint.as_deref())?;
    let store = Store::connect_with(&config.database_url, config.database_connections)
        .await
        .context("connecting to the database")?;
    let server = Server::start(&config, store).await?;
    shutdown_signal().await?;
    tracing::info!("shutting down");
    server.stop().await;
    Ok(())
}

async fn shutdown_signal() -> anyhow::Result<()> {
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        result = tokio::signal::ctrl_c() => result?,
        _ = terminate.recv() => {}
    }
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let Some(path) = config_path()? else {
        return Ok(());
    };
    let config = Config::load(&path)?;
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(run(config))
}
