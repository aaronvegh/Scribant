//! The push relay's process (spec 5.10, decision 0143).
//!
//!   scribant-push --config /etc/scribant-push/relay.toml

use anyhow::Context as _;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    let mut args = std::env::args().skip(1);
    let (Some("--config"), Some(path)) = (args.next().as_deref(), args.next()) else {
        anyhow::bail!("usage: scribant-push --config <relay.toml>");
    };
    let text = std::fs::read_to_string(&path).with_context(|| format!("reading {path}"))?;
    let config: scribant_push::relay::Config =
        toml::from_str(&text).with_context(|| format!("reading {path}"))?;
    scribant_push::relay::serve(config).await
}
