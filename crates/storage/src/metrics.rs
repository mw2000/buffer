//! OpenTelemetry instruments recorded by the journal.
//!
//! Storage only *records*; the app decides whether and where to export. With
//! no meter provider installed (the default, and always in the simulator),
//! every instrument is a no-op.

use std::sync::OnceLock;

use opentelemetry::global;
use opentelemetry::metrics::Counter;

/// The journal's instruments.
#[derive(Debug)]
pub(crate) struct Metrics {
    /// Bytes appended to the journal.
    pub(crate) journal_bytes: Counter<u64>,
    /// Snapshot compactions.
    pub(crate) compactions: Counter<u64>,
}

/// The process-wide instruments, created on first use. Install a meter
/// provider before the first call for them to export anything.
pub(crate) fn metrics() -> &'static Metrics {
    static METRICS: OnceLock<Metrics> = OnceLock::new();
    METRICS.get_or_init(|| {
        let meter = global::meter("buffer-storage");
        Metrics {
            journal_bytes: meter
                .u64_counter("buffer.journal.bytes")
                .with_unit("By")
                .with_description("Bytes appended to the journal")
                .build(),
            compactions: meter
                .u64_counter("buffer.journal.compactions")
                .with_description("Snapshot compactions")
                .build(),
        }
    })
}
