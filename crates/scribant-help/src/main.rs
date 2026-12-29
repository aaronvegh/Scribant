//! The help form's process (decision 0194).
//!
//!   scribant-help --config /etc/scribant-help/help.toml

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
        anyhow::bail!("usage: scribant-help --config <help.toml>");
    };
    let text = std::fs::read_to_string(&path).with_context(|| format!("reading {path}"))?;
    let config: scribant_help::service::Config =
        toml::from_str(&text).with_context(|| format!("reading {path}"))?;
    scribant_help::service::serve(config).await?;
    Ok(())
}
