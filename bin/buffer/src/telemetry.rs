//! Logging and OpenTelemetry setup.
//!
//! * `RUST_LOG` filters log lines on stderr (default `warn`).
//! * `BUFFER_OTEL=stdout` exports traces and metrics to stdout through
//!   batching exporters, which run on their own threads so the UI never waits
//!   on them. Unset or `off` (the default) installs no exporter at all.

use core::time::Duration;

use opentelemetry::trace::TracerProvider as _;
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::metrics::{PeriodicReader, SdkMeterProvider};
use opentelemetry_sdk::trace::SdkTracerProvider;
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;
use tracing_subscriber::{EnvFilter, Layer as _};

/// How often metrics are exported.
const METRICS_INTERVAL: Duration = Duration::from_secs(30);

/// Exporters to flush on exit.
#[derive(Debug, Default)]
pub(crate) struct Telemetry {
    tracer: Option<SdkTracerProvider>,
    meter: Option<SdkMeterProvider>,
}

impl Telemetry {
    /// Installs the subscriber and, if requested, the exporters.
    pub(crate) fn init() -> Self {
        let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
        let fmt = tracing_subscriber::fmt::layer().with_writer(std::io::stderr).with_filter(filter);
        let export = std::env::var("BUFFER_OTEL").unwrap_or_default();
        if export != "stdout" {
            tracing_subscriber::registry().with(fmt).init();
            return Self::default();
        }

        let resource = Resource::builder().with_service_name("buffer").build();
        let tracer = SdkTracerProvider::builder()
            .with_resource(resource.clone())
            .with_batch_exporter(opentelemetry_stdout::SpanExporter::default())
            .build();
        let reader = PeriodicReader::builder(opentelemetry_stdout::MetricExporter::default())
            .with_interval(METRICS_INTERVAL)
            .build();
        let meter = SdkMeterProvider::builder().with_resource(resource).with_reader(reader).build();
        opentelemetry::global::set_meter_provider(meter.clone());
        let otel = tracing_opentelemetry::layer().with_tracer(tracer.tracer("buffer")).with_filter(
            EnvFilter::new("info,buffer=debug,buffer_engine=debug,buffer_storage=debug"),
        );
        tracing_subscriber::registry().with(fmt).with(otel).init();
        Self { tracer: Some(tracer), meter: Some(meter) }
    }

    /// Flushes and stops the exporters.
    pub(crate) fn shutdown(&self) {
        if let Some(tracer) = &self.tracer {
            let _ = tracer.shutdown();
        }
        if let Some(meter) = &self.meter {
            let _ = meter.shutdown();
        }
    }
}
