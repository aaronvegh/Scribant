//! Logs and traces (spec 6.12): `tracing` to standard error, or to a file on iOS while measuring,
//! filtered by `RUST_LOG`. Traces are exported with OpenTelemetry only when
//! `SCRIBANT_OTLP_ENDPOINT` names a collector, as in development: nothing about the user leaves
//! the device by default (decision 0017).

use std::sync::Mutex;

use opentelemetry::trace::TracerProvider as _;
use opentelemetry_otlp::WithExportConfig as _;
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::trace::SdkTracerProvider;
use tracing_subscriber::fmt::writer::BoxMakeWriter;
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;
use tracing_subscriber::{EnvFilter, Layer as _};

/// Keeps the exporter running; dropping it flushes and stops it.
pub(crate) struct Telemetry {
    provider: Option<SdkTracerProvider>,
}

impl Drop for Telemetry {
    fn drop(&mut self) {
        if let Some(provider) = self.provider.take()
            && let Err(error) = provider.shutdown()
        {
            eprintln!("could not flush traces: {error}");
        }
    }
}

/// Sets up logging, and trace export if a collector is named. Must run inside a Tokio runtime
/// when exporting.
///
/// # Errors
/// If `RUST_LOG` is not a valid filter, the exporter cannot be built, or logging is already
/// set up.
pub(crate) fn init() -> anyhow::Result<Telemetry> {
    let filter = match std::env::var("RUST_LOG") {
        Ok(filter) => EnvFilter::try_new(filter)?,
        Err(_) => EnvFilter::try_new("info")?,
    };
    // On iOS a run started to be measured writes its log to a file in the app's caches, for a
    // script to copy to the Mac (decision 0157): nothing else brings it back.
    let writer = match measure_log() {
        Some(file) => BoxMakeWriter::new(Mutex::new(file)),
        None => BoxMakeWriter::new(std::io::stderr),
    };
    let fmt = tracing_subscriber::fmt::layer()
        .with_writer(writer)
        .with_filter(filter);
    let Some(endpoint) = std::env::var("SCRIBANT_OTLP_ENDPOINT")
        .ok()
        .filter(|e| !e.is_empty())
    else {
        tracing_subscriber::registry().with(fmt).try_init()?;
        return Ok(Telemetry { provider: None });
    };
    let exporter = opentelemetry_otlp::SpanExporter::builder()
        .with_tonic()
        .with_endpoint(endpoint)
        .build()?;
    let provider = SdkTracerProvider::builder()
        .with_batch_exporter(exporter)
        .with_resource(
            Resource::builder()
                .with_service_name("scribant-app")
                .build(),
        )
        .build();
    let tracer = provider.tracer("scribant-app");
    tracing_subscriber::registry()
        .with(fmt)
        .with(tracing_opentelemetry::layer().with_tracer(tracer))
        .try_init()?;
    Ok(Telemetry {
        provider: Some(provider),
    })
}

/// On iOS, while measuring, a new log in the app's caches: `Library/Caches/scribant-measure.log`.
/// Elsewhere, or if it cannot be made, none, and the log goes to standard error.
#[cfg(target_os = "ios")]
fn measure_log() -> Option<std::fs::File> {
    if !crate::measure::on() {
        return None;
    }
    let home = std::path::PathBuf::from(std::env::var_os("HOME")?);
    std::fs::File::create(home.join("Library/Caches/scribant-measure.log")).ok()
}

#[cfg(not(target_os = "ios"))]
const fn measure_log() -> Option<std::fs::File> {
    None
}
