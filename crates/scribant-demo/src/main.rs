//! The demo servers' processes (decision 0198).
//!
//!   scribant-demo desk --config /etc/scribant-demo/demo.toml
//!   scribant-demo place /places/1

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use scribant_demo::places::Desk;
use scribant_demo::settings::Settings;
use scribant_demo::{making, place, relay, web};
use scribant_server::config::Tls;
use tokio::sync::watch;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout()))
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["desk", "--config", path] => desk(Settings::load(Path::new(path))?).await,
        ["place", folder] => {
            let server = std::env::var_os("SCRIBANT_SERVER")
                .map_or_else(|| PathBuf::from("scribant-server"), PathBuf::from);
            place::run(Path::new(folder), &server, shutdown()).await
        }
        _ => anyhow::bail!("usage: scribant-demo desk --config <demo.toml> | place <folder>"),
    }
}

async fn desk(settings: Settings) -> anyhow::Result<()> {
    let (stop, stopping) = watch::channel(false);
    let certificate = match &settings.tls {
        Tls::Acme(acme) => {
            let (chain, key, _) = scribant_server::keep_certificate(acme, &stopping).await?;
            (chain, key)
        }
        Tls::Builtin { cert, key } => (cert.clone(), key.clone()),
        Tls::Proxy => anyhow::bail!("TLS ends in each place"),
    };
    let desk = Desk::open(settings, certificate)?;
    let settings = desk.settings();
    for (n, open) in desk.ports() {
        let at_once = settings.limits.connections;
        relay::listen(settings.port(n), settings.server(n), at_once, open).await?;
    }
    let router = web::router(std::sync::Arc::clone(&desk))?;
    let listener = tokio::net::TcpListener::bind(settings.listen)
        .await
        .with_context(|| format!("listening on {}", settings.listen))?;
    let keeping = desk.start();
    // For Compose, which starts the places once this is there: their folders are made.
    making::write(&std::env::temp_dir().join("scribant-demo.open"), b"")?;
    tracing::info!(address = %settings.listen, places = settings.places, "the desk is open");
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown())
    .await?;
    stop.send_replace(true);
    for task in keeping {
        task.abort();
    }
    Ok(())
}

async fn shutdown() {
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        () = terminate => {}
    }
}
